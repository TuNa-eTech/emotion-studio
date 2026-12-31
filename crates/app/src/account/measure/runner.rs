use super::*;
use crate::emotion::{Client, Renderer};
use emotion_harness::{Request, wire::Entry};
use std::os::unix::fs::PermissionsExt;

pub struct Setup {
    pub api: Option<(Arc<Session>, Entry)>,
    pub simulated: bool,
    pub helpers: PathBuf,
}

fn fake(dir: &Path, c: &Case, before: &Project) -> Tools {
    let mut solution = before.clone();
    fixtures::solve(c, &mut solution);
    fs::write(
        dir.join("solution"),
        serde_json::to_vec_pretty(&solution).unwrap(),
    )
    .unwrap();
    for (name, events) in [
        (
            "claude",
            r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"e","name":"Edit","input":{"file_path":"project.json"}}]}}
{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Claude Code finished."}}}
{"type":"result","is_error":false,"usage":{"input_tokens":42,"output_tokens":8}}"#,
        ),
        (
            "codex",
            r#"{"type":"item.completed","item":{"id":"e","type":"file_change","changes":[{"path":"project.json"}]}}
{"type":"item.completed","item":{"type":"agent_message","text":"Codex finished."}}
{"type":"turn.completed","usage":{"input_tokens":42,"output_tokens":8}}"#,
        ),
    ] {
        let path = dir.join(name);
        fs::write(&path,format!("#!/bin/sh\nset -e\nread -r line || :\n/bin/cp \"$(/usr/bin/dirname \"$0\")/solution\" project.json\n/bin/cat <<'END'\n{events}\nEND\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap()
    }
    Tools::at(dir)
}

fn script(c: &Case) -> String {
    let op = match c.id.as_str() {
        "title" => json!({"op":"set","id":"title","fields":{"fill":"#ffcc00","text":"Sunrise"}}),
        "captions" => json!({"op":"set","ids":["cap1","cap2"],"fields":{"size":66}}),
        _ => unreachable!(),
    };
    let args = json!({"edits":[op]}).to_string();
    format!(
        "\nsimulate:{}",
        json!([{"toolCalls":[{"function":{"name":"edit_project","arguments":args}}]},{"text":"Emotion finished."}])
    )
}

fn pictures(dir: &Path, folder: &Path, p: &Project, when: &str, frames: [u32; 3]) {
    for (i, frame) in frames.into_iter().enumerate() {
        let dest = dir.join(format!("{when}{i}.png"));
        if crate::tools::draw(
            &Arc::new(p.clone()),
            &crate::tools::files(folder),
            frame,
            None,
            &dest,
        )
        .is_err()
        {
            eprintln!("Unavailable {when} picture at {frame}");
        }
    }
}

fn locked(a: &Project, p: &Project) -> bool {
    a.tracks.iter().filter(|t| t.locked).all(|t| {
        p.tracks.contains(t)
            && a.clips
                .iter()
                .filter(|v| v.track == t.id)
                .eq(p.clips.iter().filter(|v| v.track == t.id))
    })
}

pub fn pair(setup: &Setup, c: &Case, agent: Agent, dir: &Path) -> Row {
    let lib = Library::open(env::var_os("EMOTION_STUDIO_LIBRARY").unwrap()).unwrap();
    let id = fixtures::make(c, &lib);
    let folder = lib.folder(&id);
    let before = Arc::new(lib.load(&id).unwrap());
    // Preserve only the generated inputs, before the agent gains write access.
    let dest = dir.join("project");
    fs::create_dir_all(dest.join("assets")).unwrap();
    for a in &before.assets {
        let source = lib.files(&id).asset(a);
        if source.is_file() {
            fs::copy(source, dest.join("assets").join(&a.file)).unwrap();
        }
    }
    let frames = match c.project.as_str() {
        "long" => [0, 9000, 17999],
        _ => [10, 45, 105],
    };
    pictures(dir, &folder, &before, "before", frames);
    let fake_dir = tempfile::tempdir().unwrap();
    let programs = if setup.simulated {
        fake(fake_dir.path(), c, &before)
    } else {
        Tools::find()
    };
    let mut row = Row {
        id: c.id.clone(),
        category: c.category.clone(),
        agent: agent.name().into(),
        frames,
        ..Default::default()
    };
    let mut history = History::new(before.clone());
    let mut session = None;
    let mut asked = false;
    let clock = Instant::now();
    let mut pending = Some(&c.words);
    let mut follow_up = c.next.as_ref();
    while let Some(words) = pending.take() {
        let mut prompt = words.clone();
        if let Some(f) = c.frame {
            prompt += &format!("\nPlayhead frame {f}.")
        }
        if let Some(s) = &c.selection {
            prompt += &format!("\nSelected clip: {s}.")
        }
        let (tx, rx) = mpsc::channel();
        let mut counts = None;
        let run = if agent == Agent::Emotion {
            let (api, entry) = setup.api.clone().unwrap();
            if setup.simulated {
                prompt += &script(c)
            }
            let mut req = Request::new(folder.clone(), lib.load(&id).unwrap(), prompt);
            req.session = session.clone();
            let mut client = meter::Meter {
                client: Client::new(api, entry, None),
                tokens: 0,
                tools: 0,
            };
            Run::native(
                || {},
                move |link| {
                    let result =
                        emotion_harness::run(link, &mut client, &mut Renderer::new(&req), req);
                    let _ = tx.send(client);
                    result
                },
            )
        } else {
            let turn = Turn {
                agent,
                document: folder.join("project.json"),
                verified_project: true,
                folder: folder.clone(),
                command: (crate::tools::NAME.into(), setup.helpers.clone()),
                rules: emotion_library::skills::RULES.into(),
                prompt,
                model: None,
                effort: None,
                session: session.clone(),
            };
            let (run, meter) = Run::measured(&turn, &programs);
            counts = Some(meter);
            run
        };
        let mut seen = HashSet::new();
        let mut answer = String::new();
        let mut done = false;
        let mut editing = None;
        let previous_tools = row.tools;
        let mut stamp = None;
        while !done {
            for event in run.events() {
                match event {
                    Event::Session(s) => session = Some(s),
                    Event::Started(step)
                        if agent == Agent::Emotion
                            && (step.what.starts_with("Prepare ")
                                || step.what == "View the changes") => {}
                    Event::Started(step) if seen.insert(step.id.clone()) => {
                        if step.kind == StepKind::Edit {
                            editing.get_or_insert(row.tools);
                        }
                        row.tools += 1;
                    }
                    Event::Text(s) => answer.push_str(&s),
                    Event::Asks(q) => {
                        let reply = match (&q.about, &c.answer) {
                            (About::Questions(list), Some(s)) => {
                                asked = true;
                                Reply::Answers(vec![s.clone(); list.len()])
                            }
                            _ => Reply::Refuse,
                        };
                        run.answer(&q, &reply)
                    }
                    Event::Ended(end) => {
                        row.end = match end {
                            Ok(()) => "completed",
                            Err(emotion_agent::Failure::Stopped) => "stopped",
                            Err(_) => "failed",
                        }
                        .into();
                        done = true
                    }
                    _ => {}
                }
            }
            let modified = std::iter::once(folder.join("project.json"))
                .chain(
                    fs::read_dir(folder.join("src/scenes"))
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path()),
                )
                .filter_map(|path| fs::symlink_metadata(path).ok()?.modified().ok())
                .max();
            if (done || stamp != modified)
                && let Ok(p) = emotion_library::review(&folder, Some(&before))
            {
                stamp = modified;
                if history.take("Chat", Author::Agent, &before, p) && row.first.is_none() {
                    row.first = Some(clock.elapsed().as_secs_f64());
                    row.prior = editing;
                }
            }
            if clock.elapsed() > Duration::from_secs(960) {
                run.finish();
                row.end = "timeout".into();
                break;
            }
            if !done {
                std::thread::sleep(Duration::from_millis(10))
            }
        }
        if row.first.is_some() && row.prior.is_none() {
            row.prior = editing;
        }
        row.answer = answer.trim().to_owned();
        if let Some(meter) = counts {
            let usage = *meter.lock().unwrap();
            row.calls = usage.calls.map(|n| row.calls.unwrap_or_default() + n);
            row.tokens = usage.tokens.map(|n| row.tokens.unwrap_or_default() + n);
        } else if let Ok(client) = rx.recv_timeout(Duration::from_secs(2)) {
            row.tokens = Some(row.tokens.unwrap_or_default() + client.tokens);
            row.tools = previous_tools + client.tools;
            let client = client.client;
            if let Some(t) = client
                .bill
                .and_then(|b| b.recv_timeout(Duration::from_secs(60)).ok())
                .or(client.turn)
            {
                row.calls = Some(row.calls.unwrap_or_default() + t.calls as usize);
                row.credits = t
                    .charged_credits
                    .map(|n| row.credits.unwrap_or_default() + n)
            }
        }
        if row.end != "completed" {
            break;
        }
        pending = follow_up.take();
        // Codex can ask in prose only. Send the prepared answer once.
        if !asked && row.first.is_none() && row.answer.contains('?') && c.answer.is_some() {
            asked = true;
            pending = c.answer.as_ref();
        }
        if pending.is_some() && session.is_none() {
            row.end = "session unavailable".into();
            break;
        }
    }
    row.seconds = clock.elapsed().as_secs_f64();
    row.review = emotion_library::review(&folder, Some(&before)).is_ok();
    if let Ok(after) = lib.load(&id) {
        row.opens = true;
        row.locked = locked(&before, &after);
        row.undo = if after == *before {
            None
        } else {
            Some(**history.project() == after && history.undo() && history.project() == &before)
        };
        row.passed = fixtures::passes(c, &before, &after, asked);
        pictures(dir, &folder, &after, "after", frames);
        emotion_library::save_project(&dest, &after).unwrap();
    }
    row
}
