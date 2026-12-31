//! Scripted provider and host shared across the turn scenarios.
mod billing;
mod conversation;
mod editor;
mod edits;
mod pictures;
mod preview;
mod projects;
mod quality;
#[cfg(not(windows))]
mod script;
mod sessions;
mod stream;

use super::*;
use crate::wire::*;
use emotion_agent::{Event, Failure, Reply, Run};
use emotion_library::Library;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    sync::{Arc, Mutex, mpsc},
};

fn turn() -> Turn {
    serde_json::from_value(json!({
        "id":"turn", "status":"open", "model":"emotion-1", "feature":"chat",
        "ceilingCredits":100, "heldCredits":100, "usedCredits":0,
        "calls":0, "estimated":false, "createdAt":"", "expiresAt":""
    }))
    .unwrap()
}

fn answer(calls: Vec<Value>) -> Answer {
    let mut message = json!({"role":"assistant","content":"Done","extension":{"keep":true}});
    if !calls.is_empty() {
        message["tool_calls"] = json!(calls)
    }
    Answer {
        finish: if message["tool_calls"].is_array() {
            Finish::ToolCalls
        } else {
            Finish::Stop
        },
        message,
        usage: Usage {
            input_tokens: 12,
            output_tokens: 8,
            cached_tokens: 0,
            estimated: false,
        },
        turn: turn(),
    }
}

fn tool(name: &str, args: Value) -> Value {
    json!({"id":key(),"type":"function","extra":"kept","function":{"name":name,"arguments":args.to_string()}})
}

fn edit(e: Value) -> Value {
    tool("edit_project", json!({"edits":[e]}))
}

fn title(s: &str) -> Value {
    edit(json!({"op":"project","fields":{"title":s}}))
}

fn ask() -> Value {
    tool(
        "ask_user",
        json!({"questions":[{"question":"Which?","options":["One","Two"]}]}),
    )
}

fn refused(code: Code) -> Trouble {
    Trouble::Refused(Reason {
        code,
        message: String::new(),
        retry_after_ms: None,
        details: Default::default(),
    })
}

fn busy(code: Code, billed: bool) -> Trouble {
    Trouble::Stream(Box::new(StreamError {
        error: Reason {
            code,
            message: String::new(),
            retry_after_ms: None,
            details: Default::default(),
        },
        billed,
        turn: turn(),
    }))
}

#[derive(Default)]
struct Record {
    interrupted: bool,
    calls: Vec<Call>,
    keys: Vec<String>,
    builds: usize,
    saves: usize,
    stills: Vec<(Project, Option<u32>, usize)>,
    finishes: Vec<Outcome>,
    opened: usize,
    lookups: usize,
}
type Log = Arc<Mutex<Record>>;
#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Normal,
    Wait,
    Compile,
    Panic,
    AddAsset,
    Conflict,
    ReplaceFolder,
    ReplaceAndStop,
    Refuse,
    Between,
    SlowPicture,
    TimedPictures,
    PictureError,
    #[cfg(not(windows))]
    StopScript,
}
#[derive(Default)]
struct Script {
    block_history: Option<std::path::PathBuf>,
    finish_error: bool,
    no_vision: bool,
    context: Option<u64>,
    lost_lookups: usize,
    lookup_duration: Duration,
    replies: VecDeque<Result<Answer, Trouble>>,
    fates: VecDeque<Option<(State, bool)>>,
    mode: Mode,
    log: Log,
}

impl Script {
    fn new(actions: Vec<Vec<Value>>) -> Self {
        Self {
            replies: actions.into_iter().map(|a| Ok(answer(a))).collect(),
            ..Self::default()
        }
    }
}

impl Model for Script {
    fn interrupted(&mut self) {
        self.log.lock().unwrap().interrupted = true;
    }
    fn open(&mut self) -> Result<Terms, Trouble> {
        self.log.lock().unwrap().opened += 1;
        if self.mode == Mode::Refuse {
            return Err(refused(Code::PlanRequired));
        }
        Ok(Terms {
            vision: !self.no_vision,
            context_tokens: self.context.unwrap_or(200000),
            turn: turn(),
        })
    }
    fn call(
        &mut self,
        key: &str,
        call: &Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(Piece),
    ) -> Result<Answer, Trouble> {
        {
            let mut log = self.log.lock().unwrap();
            log.keys.push(key.into());
            log.calls.push(call.clone());
        }
        if let Some(path) = self.block_history.take() {
            std::fs::rename(&path, path.with_extension("old")).unwrap();
            std::fs::write(path, b"blocked").unwrap();
        }
        if self.mode == Mode::Wait {
            tell(Piece::Thinking {
                text: "Waiting".into(),
            });
            stop.wait(Duration::from_secs(60));
            return Err(Trouble::Stopped);
        }
        let response = self
            .replies
            .pop_front()
            .unwrap_or_else(|| Ok(answer(vec![])))?;
        if let Some(calls) = response.message["tool_calls"].as_array() {
            for (index, c) in calls.iter().enumerate() {
                tell(Piece::Tool {
                    index,
                    name: c["function"]["name"].as_str().unwrap_or_default().into(),
                    chars: 1,
                })
            }
        } else {
            tell(Piece::Text {
                text: "Done".into(),
            })
        }
        Ok(response)
    }
    fn look_up(&mut self, key: &str) -> Result<Fate, Trouble> {
        self.log.lock().unwrap().lookups += 1;
        if !self.lookup_duration.is_zero() {
            billing::advance_clock(self.lookup_duration);
        }
        if self.lost_lookups > 0 {
            self.lost_lookups -= 1;
            return Err(Trouble::Lost);
        }
        let (status, billed) = self
            .fates
            .pop_front()
            .unwrap()
            .ok_or(refused(Code::NotFound))?;
        Ok(Fate {
            key: key.into(),
            status,
            billed,
            turn: turn(),
        })
    }
    fn finish(&mut self, how: Outcome) -> Result<Bill, Trouble> {
        let mut log = self.log.lock().unwrap();
        log.saves = work::SAVES.with(|s| s.get());
        log.finishes.push(how);
        if self.finish_error {
            return Err(Trouble::Lost);
        }
        Ok(turn())
    }
}

struct Studio {
    mode: Mode,
    log: Log,
    folder: PathBuf,
}

impl Host for Studio {
    fn build(&mut self, p: &Project, stop: &Stop<'_>) -> Result<(), String> {
        self.log.lock().unwrap().builds += 1;
        match self.mode {
            Mode::Compile => {
                stop.wait(Duration::from_secs(60));
            }
            Mode::Panic => panic!("scripted host"),
            Mode::ReplaceFolder | Mode::ReplaceAndStop => {
                let old = self.folder.with_extension("original");
                fs::rename(&self.folder, &old).unwrap();
                fs::create_dir(&self.folder).unwrap();
                fs::copy(old.join("project.json"), self.folder.join("project.json")).unwrap();
                if self.mode == Mode::ReplaceAndStop {
                    stop.wait(Duration::from_secs(60));
                }
            }
            Mode::AddAsset | Mode::Conflict => {
                let mut disk = Project::new("Before");
                if self.mode == Mode::Conflict {
                    disk.title = "Outside".into()
                } else {
                    disk.assets.push(emotion_project::Asset {
                        id: "new".into(),
                        name: "still".into(),
                        file: "new.png".into(),
                        media: emotion_project::Media::Image {
                            width: 10,
                            height: 20,
                        },
                    })
                }
                emotion_library::save_project(&self.folder, &disk).unwrap()
            }
            _ => {}
        }
        if p.scenes.contains_key("sample") {
            assert!(emotion_library::scenes(&self.folder).unwrap().is_empty());
            if &*p.scenes["sample"] == "broken" {
                return Err("sample.rs:1 expected item".into());
            }
        }
        Ok(())
    }
    fn still(&mut self, project: &Project, shot: &Shot, _: &Stop<'_>) -> Result<Picture, String> {
        let frame = match shot {
            Shot::Frame { frame, .. } => Some(*frame),
            Shot::Cover => None,
        };
        self.log.lock().unwrap().stills.push((
            project.clone(),
            frame,
            work::SAVES.with(|s| s.get()),
        ));
        if self.mode == Mode::SlowPicture {
            billing::advance_clock(Duration::from_millis(3100));
        }
        if self.mode == Mode::TimedPictures {
            billing::advance_clock(Duration::from_millis(1600));
        }
        if self.mode == Mode::PictureError {
            return Err("Could not render".into());
        }
        Ok(Picture {
            mime: "image/png".into(),
            bytes: vec![0],
        })
    }
}

struct Case {
    _temp: tempfile::TempDir,
    lib: Library,
    id: String,
    base: Project,
}

struct Report {
    events: Vec<Event>,
    log: Record,
    disk: Project,
}

impl Report {
    fn session(&self) -> String {
        match &self.events[0] {
            Event::Session(id) => id.clone(),
            _ => panic!(),
        }
    }
    fn results(&self, n: usize) -> Vec<&str> {
        self.log.calls[n]
            .messages
            .iter()
            .filter(|m| m["role"] == "tool")
            .map(|m| m["content"].as_str().unwrap())
            .collect()
    }
}

impl Case {
    fn new(base: Project) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let lib = Library::open(temp.path()).unwrap();
        let id = lib.create(&base).unwrap();
        Self {
            _temp: temp,
            lib,
            id,
            base,
        }
    }
    fn request(&self) -> Request {
        let mut req = Request::new(
            self.lib.folder(&self.id),
            self.lib.load(&self.id).unwrap(),
            "Rename this project to Spring.".into(),
        );
        req.limits.retries = [Duration::ZERO; 2];
        req.limits.poll = Duration::ZERO;
        req
    }
    fn play(&self, mut script: Script, req: Request) -> Report {
        let log = script.log.clone();
        let mode = std::mem::take(&mut script.mode);
        let wait = mode == Mode::Wait;
        let compile = matches!(mode, Mode::Compile | Mode::ReplaceAndStop);
        let between = mode == Mode::Between;
        #[cfg(not(windows))]
        let stop_script = mode == Mode::StopScript;
        let refuse = mode == Mode::Refuse;
        let mut host = Studio {
            mode,
            folder: req.folder.clone(),
            log: log.clone(),
        };
        if wait || refuse {
            script.mode = if wait { Mode::Wait } else { Mode::Refuse }
        }
        let (tx, rx) = mpsc::channel();
        let run = Run::native(
            move || {
                let _ = tx.send(());
            },
            move |l| run(l, &mut script, &mut host, req),
        );
        let mut events = vec![];
        let start = Instant::now();
        let mut stopped = None;
        'outer: loop {
            assert!(start.elapsed() < Duration::from_secs(5));
            let _ = rx.recv_timeout(Duration::from_millis(5));
            if compile && log.lock().unwrap().builds > 0 && stopped.is_none() {
                run.stop();
                stopped = Some(Instant::now())
            }
            for e in run.events() {
                if let Event::Asks(q) = &e {
                    if between {
                        run.stop();
                        stopped = Some(Instant::now())
                    } else {
                        run.answer(q, &Reply::Answers(vec!["One".into()]))
                    }
                }
                if wait && matches!(e, Event::Thinking(_)) {
                    run.stop();
                    stopped = Some(Instant::now())
                }
                #[cfg(not(windows))]
                if stop_script
                    && matches!(&e,Event::Started(step) if step.what=="Work with the timeline")
                {
                    std::thread::sleep(Duration::from_millis(25));
                    run.stop();
                    stopped = Some(Instant::now());
                }
                let done = matches!(e, Event::Ended(_));
                events.push(e);
                if done {
                    break 'outer;
                }
            }
        }
        if let Some(at) = stopped {
            assert!(at.elapsed() < Duration::from_secs(1));
            assert_eq!(events.last(), Some(&Event::Ended(Err(Failure::Stopped))))
        }
        let disk = self.lib.load(&self.id).unwrap();
        disk.check().unwrap();
        assert!(
            disk.review(&self.base).is_empty()
                || disk.assets.len() > self.base.assets.len() && {
                    let mut base = self.base.clone();
                    base.assets = disk.assets.clone();
                    disk.review(&base).is_empty()
                }
        );
        let log = std::mem::take(&mut *log.lock().unwrap());
        assert_eq!(log.finishes.len(), if refuse { 0 } else { log.opened });
        Report { events, log, disk }
    }
}

fn play(actions: Vec<Vec<Value>>) -> Report {
    let c = Case::new(Project::new("Before"));
    c.play(Script::new(actions), c.request())
}

fn sample(n: usize) -> Project {
    let mut p = Project::new("Before");
    for i in 0..n {
        let clip = json!({
            "id":format!("c{i}"), "label":format!("Card {i}"), "track":"track-1",
            "start":i*30, "duration":30, "motion":[[0,0],[0,0]], "fade":[0,0],
            "content":{"Text":{
                "text":format!("Line {i}"), "x":960, "y":540, "size":72, "fill":"#ffffff"
            }}
        });
        p.clips.push(serde_json::from_value(clip).unwrap());
    }
    p.settle();
    p
}

#[test]
fn final_history_failure_preserves_answer() {
    let c = Case::new(Project::new("Before"));
    let req = c.request();
    let mut script = Script::new(vec![vec![]]);
    script.block_history = Some(req.folder.join(".cache/emotion"));
    let report = c.play(script, req);
    assert_eq!(report.events.last(), Some(&Event::Ended(Ok(()))));
    assert_eq!(report.log.finishes, vec![Outcome::Completed]);
}
