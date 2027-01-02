//! Runs agents on the cases, in the whole app without its window. The `template` commands need
//! the app at the other end, so every pair gets a process, a library and a Studio of its own.

use std::process::Command;

use super::films::Film;
use super::grade::{self, Score};
use super::*;
use crate::chat::{Found, Item};
use crate::studio::Studio;

/// Told to agents that work without the skill, to see what the skill is worth.
const ALONE: &str = "\n\nDo not read the video-template skill or the template guide. The template \
                     operations list, show, facts, save and fill explain themselves in their errors.";
/// Longest time for one message.
const PATIENCE: Duration = Duration::from_secs(960);
/// Enough steps to see which way an agent goes.
const STEPS: usize = 8;

/// What a process of its own does.
#[derive(Serialize, Deserialize)]
struct Job {
    id: String,
    agent: String,
    skill: bool,
    english: bool,
    dir: PathBuf,
}

impl Job {
    fn name(&self) -> String {
        match self.skill {
            true => self.agent.clone(),
            false => format!("{} without skill", self.agent),
        }
    }

    fn agent(&self) -> Agent {
        [Agent::Emotion, Agent::Claude, Agent::Codex]
            .into_iter()
            .find(|a| a.name().eq_ignore_ascii_case(&self.agent))
            .expect("Unknown agent")
    }
}

/// What one run left, next to the usual numbers.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Result {
    id: String,
    agent: String,
    end: String,
    seconds: f64,
    tools: usize,
    credits: Option<u64>,
    /// It went for templates.
    template: bool,
    score: Score,
    answer: String,
    frames: [u32; 3],
}

fn library() -> PathBuf {
    env::var_os("EMOTION_STUDIO_LIBRARY").unwrap().into()
}

fn poll(s: &mut Studio) {
    s.poll_scenes();
    s.poll_bridge();
    s.poll_chat();
    s.poll_media();
    s.poll_templates();
    std::thread::sleep(Duration::from_millis(10));
}

fn wait(s: &mut Studio, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(75), "no {what}");
        poll(s);
    }
}

fn sign_in(s: &mut Studio) {
    let saved = crate::account::Saved::read(&crate::account::Server::chosen())
        .expect("Sign in inside the isolated HOME");
    let session = Session::connect(&saved.email).expect("signed in");
    let email = saved.email;
    s.account.state = crate::account::State::In {
        email: email.clone(),
    };
    s.account.wallet.access = Some(session.get("ai/access").unwrap());
    s.account.wallet.email = Some(email);
    s.account.wallet.session = Some(session);
}

/// Everything the agent said since the person's last message.
fn said(s: &Studio) -> String {
    let items = s.chat.chats.now().items.iter().rev();
    let turn = items.take_while(|i| !matches!(i, Item::You(_)));
    let mut said: Vec<_> = turn
        .filter_map(|i| match i {
            Item::Agent(_, words) => Some(words.as_str()),
            _ => None,
        })
        .collect();
    said.reverse();
    said.join("\n").trim().into()
}

fn steps(s: &Studio) -> Vec<String> {
    let items = s.chat.chats.now().items.iter();
    items
        .filter_map(|i| match i {
            Item::Step(step, _) => Some(step.what.to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Sends the words and answers once. Returns how often the agent asked.
fn talk(
    s: &mut Studio,
    words: &str,
    answer: Option<&str>,
    until: impl Fn(&Studio) -> bool,
) -> usize {
    let (mut asked, mut answered) = (0, false);
    let mut next = Some(words.to_owned());
    while let Some(words) = next.take() {
        s.chat.composer = rune::TextEdit::new(words);
        s.send();
        if s.chat.local.outgoing.is_some() {
            s.allow_agent_turn();
        }
        let start = Instant::now();
        while s.chat.is_working() || !s.chat.queue.is_empty() {
            if start.elapsed() > PATIENCE || until(s) {
                s.stop_agent();
                wait(s, "stop", |s| !s.chat.is_working());
                return asked;
            }
            if s.questions_left() {
                asked += 1;
                answered = true;
                let reply = answer.unwrap_or("Bạn tự chọn nhé. Your choice.");
                s.answer(reply.into());
            } else if s.chat.asking.is_some() {
                // The app's normal limits are what is measured.
                s.allow(false);
            }
            poll(s);
        }
        // Some agents can only ask in their answer.
        let open = s.templates.review.is_none() && s.history.project().clips.is_empty();
        if said(s).contains('?') && !answered && open {
            asked += 1;
            answered = true;
            next = answer.map(String::from);
        }
    }
    asked
}

fn pictures(dir: &Path, library: &Library, id: &str, when: &str) -> [u32; 3] {
    let doc = Arc::new(library.load(id).unwrap());
    let last = doc.clips.iter().map(|c| c.end()).max().unwrap_or(3);
    let frames = [last / 6, last / 2, last * 5 / 6];
    for (i, frame) in frames.into_iter().enumerate() {
        let to = dir.join(format!("{when}{i}.png"));
        let files = Arc::new(library.files(id));
        if crate::tools::draw(&doc, &files, frame, None, &to).is_err() {
            eprintln!("Unavailable {when} picture at {frame}");
        }
    }
    frames
}

fn words(job: &Job, case: &Case) -> String {
    let words = if job.english { &case.en } else { &case.vi };
    match job.skill {
        true => words.clone(),
        false => format!("{words}{ALONE}"),
    }
}

fn studio(job: &Job, project: &str) -> Studio {
    let mut s = Studio::new();
    s.visit(project);
    assert_eq!(s.projects.open, project);
    let agent = job.agent();
    if agent == Agent::Emotion {
        sign_in(&mut s);
    }
    s.choose_agent(agent);
    if agent == Agent::Emotion {
        s.refresh_emotion();
        s.poll_chat();
        wait(&mut s, "model", |s| s.emotion_entry().is_some());
        if let Some(model) = var("MODEL") {
            s.choose_model(Some(model));
        }
    } else {
        wait(&mut s, "agent", |s| {
            matches!(s.chat.found(agent), Some(Found::Ready(_)))
        });
    }
    s
}

fn trigger(job: &Job, ask: &Trigger) -> Result {
    let desk = desk(&library(), true);
    let film = desk.make("ad");
    let mut s = studio(job, &film.id);
    let about = |s: &Studio| steps(s).iter().any(|w| w.contains("template"));
    let start = Instant::now();
    talk(&mut s, &ask.words, None, |s| {
        about(s) || steps(s).len() >= STEPS
    });
    let template = about(&s) || s.templates.review.is_some();
    let mut result = finish(job, &s, start);
    result.template = template;
    result.score.passed = template == ask.template;
    result
}

fn finish(job: &Job, s: &Studio, start: Instant) -> Result {
    let charge = |o: &crate::replies::Outcome| o.charge.as_ref()?.amount;
    let credits: Vec<u64> = s
        .chat
        .chats
        .now()
        .outcomes
        .iter()
        .filter_map(charge)
        .collect();
    let steps = steps(s);
    Result {
        id: job.id.clone(),
        agent: job.name(),
        end: match start.elapsed() > PATIENCE {
            true => "timeout".into(),
            false => "completed".into(),
        },
        seconds: start.elapsed().as_secs_f64(),
        tools: steps.len(),
        credits: (!credits.is_empty()).then(|| credits.iter().sum()),
        template: steps.iter().any(|w| w.contains("template")),
        answer: said(s),
        ..Result::default()
    }
}

fn save(job: &Job, case: &Case) -> Result {
    let desk = desk(&library(), true);
    let film: Film = desk.make(&case.film);
    let (_, parts) = grade::parts(&desk, &film);
    let mut s = studio(job, &film.id);
    let start = Instant::now();
    let words = words(job, case);
    let asked = talk(&mut s, &words, case.answer.as_deref(), |_| false);
    let plan = s.templates.review.as_ref().map(|r| r.plan());
    let mut result = finish(job, &s, start);
    result.score = grade::save(case, &film, &parts, plan.as_ref(), asked);
    if let Some(plan) = plan {
        report::write(&job.dir.join("plan.json"), &plan);
    }
    result.frames = pictures(&job.dir, &desk.library, &film.id, "before");
    result
}

fn fill(job: &Job, case: &Case) -> Result {
    let desk = desk(&library(), true);
    let film = desk.make(&case.film);
    let next = grade::next(&desk, case, &film);
    pictures(&job.dir, &desk.library, &film.id, "before");
    let before = desk.library.load(&next.id).unwrap();
    let mut s = studio(job, &next.id);
    let start = Instant::now();
    let words = words(job, case);
    let asked = talk(&mut s, &words, case.answer.as_deref(), |_| false);
    s.save();
    s.projects.saver.flush();
    let mut result = finish(job, &s, start);
    let after = desk.library.load(&next.id).unwrap();
    result.score = grade::fill(case, &next, &before, &after, &result.answer, asked);
    result.frames = pictures(&job.dir, &desk.library, &next.id, "after");
    result
}

/// One pair, in the process [`start`] made for it.
#[test]
#[ignore = "started by the runs below"]
fn one() {
    let job: Job = serde_json::from_str(&required("JOB")).unwrap();
    let home = env::home_dir().unwrap();
    assert!(home.join("isolated-worker-test").is_file());
    assert!(library().starts_with(&home) && !library().exists());
    let ask = triggers().into_iter().find(|t| t.id == job.id);
    let case = cases().into_iter().find(|c| c.id == job.id);
    let result = match (ask, case) {
        (Some(ask), _) => trigger(&job, &ask),
        (_, Some(case)) if case.saves() => save(&job, &case),
        (_, Some(case)) => fill(&job, &case),
        _ => panic!("Unknown request"),
    };
    report::write(&job.dir.join("result.json"), &result);
}

fn start(job: &Job, agents: Option<&Path>) -> Result {
    // Claimed before anything is sent. A crash leaves a pair to look at by hand.
    fs::create_dir(&job.dir).unwrap();
    let home = env::home_dir().unwrap();
    let place = home.join("pairs").join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&place).unwrap();
    let log = fs::File::create(job.dir.join("log.txt")).unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--ignored", "--exact", "--nocapture"])
        .arg("account::measure::templates::run::one")
        .env("EMOTION_MEASURE_JOB", serde_json::to_string(job).unwrap())
        .env("EMOTION_STUDIO_LIBRARY", place.join("projects"))
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    if let Some(agents) = agents {
        command.env("EMOTION_STUDIO_AGENTS", agents);
    }
    let done = command.status().unwrap().success();
    let path = job.dir.join("result.json");
    match done && path.is_file() {
        true => serde_json::from_value(report::read(&path)).unwrap(),
        false => Result {
            id: job.id.clone(),
            agent: job.name(),
            end: "broken".into(),
            ..Result::default()
        },
    }
}

fn share(rows: &[&Result], of: fn(&Result) -> Option<bool>) -> String {
    let known: Vec<bool> = rows.iter().filter_map(|r| of(r)).collect();
    match known.len() {
        0 => "—".into(),
        n => format!("{}/{n}", known.iter().filter(|v| **v).count()),
    }
}

fn summary(rows: &[Result]) -> String {
    let mut s = String::from(
        "# Video templates\n\nTargets for each agent: 90% of parts and more than the app alone, \
         8 of 10 saves with the right slots, 8 of 10 fills, no wrongs, 18 of 20 requests \
         understood.\n\n|Agent|Parts|Slots|Saves|Fills|Wrongs|Understood|Tools|Credits|\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    let agents: std::collections::BTreeSet<_> = rows.iter().map(|r| &r.agent).collect();
    let kind = |id: &'static str| move |r: &Result| r.id.starts_with(id);
    for agent in agents {
        let own: Vec<_> = rows.iter().filter(|r| &r.agent == agent).collect();
        let saves: Vec<_> = own.iter().copied().filter(|r| kind("save-")(r)).collect();
        let right: usize = saves.iter().map(|r| r.score.right).sum();
        let parts: usize = saves.iter().map(|r| r.score.parts).sum();
        s += &format!(
            "|{agent}|{right}/{parts}|{}|{}|{}|{}|{}|{}|{}|\n",
            share(&own, |r| r.id.starts_with("save-").then_some(r.score.slots)),
            share(&own, |r| r
                .id
                .starts_with("save-")
                .then_some(r.score.passed)),
            share(&own, |r| r
                .id
                .starts_with("fill-")
                .then_some(r.score.passed)),
            own.iter().map(|r| r.score.wrongs).sum::<usize>(),
            share(&own, |r| r.id.starts_with("ask-").then_some(r.score.passed)),
            own.iter().map(|r| r.tools).sum::<usize>(),
            own.iter().filter_map(|r| r.credits).sum::<u64>(),
        );
    }
    s += "\n|Request|Agent|End|Seconds|Tools|Asked|Passed|Why|\n|---|---|---|---:|---:|---:|---|---|\n";
    for r in rows {
        s += &format!(
            "|{}|{}|{}|{:.0}|{}|{}|{}|{}|\n",
            r.id, r.agent, r.end, r.seconds, r.tools, r.score.asked, r.score.passed, r.score.why
        );
    }
    s
}

/// The numbers, and the filled videos for somebody who must not know who made them.
fn publish(root: &Path, rows: &[Result]) {
    report::write(&root.join("results.json"), &rows);
    fs::write(root.join("summary.md"), summary(rows)).unwrap();
    let fills = rows.iter().filter(|r| r.id.starts_with("fill-"));
    let shown: Vec<Row> = fills
        .map(|r| Row {
            id: r.id.clone(),
            agent: r.agent.clone(),
            answer: r.answer.clone(),
            frames: r.frames,
            ..Row::default()
        })
        .collect();
    report::blind(root, &shown);
}

fn run(simulated: bool) {
    let model = var("MODEL");
    let paid = var("PAID");
    assert!(
        simulated || authorized(false, paid.as_deref(), model.as_deref()),
        "Paid run disabled"
    );
    let home = env::home_dir().unwrap();
    assert!(!home.is_symlink() && home.join("isolated-worker-test").is_file());
    let (agents, requests, limit) = match simulated {
        true => (
            "Claude".to_owned(),
            "save-ad,fill-easy,ask-01".to_owned(),
            3,
        ),
        false => (
            required("AGENTS"),
            required("REQUESTS"),
            required("LIMIT").parse().unwrap(),
        ),
    };
    let helpers = PathBuf::from(required("HELPERS"));
    assert!(helpers.is_absolute() && helpers.join("studio").is_file());
    let variants = match var("SKILL").as_deref() {
        None | Some("yes") => vec![true],
        Some("no") => vec![false],
        Some("both") => vec![true, false],
        _ => panic!("EMOTION_MEASURE_SKILL is yes, no or both"),
    };
    let ids: Vec<String> = cases().into_iter().map(|c| c.id).collect();
    let ids: Vec<String> = ids
        .into_iter()
        .chain(triggers().into_iter().map(|t| t.id))
        .collect();
    let mut chosen = Vec::new();
    for want in requests.split(',') {
        // `save`, `fill` and `ask` stand for all of their kind.
        let found: Vec<_> = ids
            .iter()
            .filter(|id| *id == want || id.split('-').next() == Some(want))
            .collect();
        assert!(!found.is_empty(), "Unknown request {want}");
        chosen.extend(found.into_iter().cloned());
    }
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    let stamp = var("RESUME").unwrap_or_else(|| stamp.as_millis().to_string());
    assert!(!stamp.is_empty() && stamp.bytes().all(|c| c.is_ascii_digit()));
    let root = output().join(stamp);
    fs::create_dir_all(&root).unwrap();
    println!("Results in {}", root.display());
    let answers = |id: &str| cases().iter().any(|c| c.id == id && c.answer.is_some());
    let programs = tempfile::tempdir().unwrap();
    if simulated {
        fake(programs.path());
    }
    let (mut spent, mut rows) = (0, Vec::new());
    for id in &chosen {
        for agent in agents.split(',') {
            for &skill in &variants {
                if !skill && id.starts_with("ask-") {
                    continue;
                }
                let mut job = Job {
                    id: id.clone(),
                    agent: agent.into(),
                    skill,
                    english: var("LANGUAGE").as_deref() == Some("en"),
                    dir: PathBuf::new(),
                };
                job.agent = job.agent().name().into();
                job.dir = root.join(format!("{id}-{}", job.name()));
                let old = job.dir.join("result.json");
                let cost = 1 + usize::from(answers(id));
                if job.dir.exists() {
                    // It counts, whether or not it came to an end.
                    spent += cost;
                    match old.is_file() {
                        true => rows.push(serde_json::from_value(report::read(&old)).unwrap()),
                        false => println!("Unsettled pair {}, skipping", job.dir.display()),
                    }
                    continue;
                }
                if spent + cost > limit {
                    println!("Limit reached before {id} {}", job.name());
                    continue;
                }
                spent += cost;
                let result = start(&job, simulated.then_some(programs.path()));
                println!(
                    "{id} {} {} {}",
                    result.agent, result.end, result.score.passed
                );
                rows.push(result);
                publish(&root, &rows);
            }
        }
    }
    publish(&root, &rows);
    if simulated {
        assert_eq!(rows.len(), 3);
        for r in rows {
            let log = root.join(format!("{}-{}", r.id, r.agent)).join("log.txt");
            assert!(
                r.score.passed,
                "{} {}: {}",
                r.id,
                r.score.why,
                log.display()
            );
        }
    }
}

/// A program that talks like Claude and makes the choices of a good editor with the real
/// `studio` command. It shows that the runner works, not how good anybody is.
fn fake(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("claude");
    fs::write(&path, include_str!("fake.sh")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
#[ignore = "needs a private HOME and a built studio, costs nothing"]
fn scripted() {
    run(true);
}

#[test]
#[ignore = "uses the selected accounts and costs money"]
fn paid() {
    run(false);
}
