//! Several projects at once, in an app without a window and with agents that are threads.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emotion_agent::{About, Agent, Question, Reply};
use emotion_project::{Edit, Project};

use super::Activity;
use crate::chat::Queued;
use crate::importer::Then;
use crate::pages::Page;
use crate::studio::Studio;
use crate::templates::agent::tests::{alone, begin_with};

/// Goes on with all projects, as the window does.
fn until(s: &mut Studio, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(60), "no {what}");
        s.poll_media();
        s.poll_chat();
        s.poll_desks(start.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A project with something on its timeline, on screen.
fn project(s: &mut Studio, title: &str) -> String {
    let id = s.projects.create(title).unwrap();
    let doc = Project {
        title: title.into(),
        ..Project::demo()
    };
    s.projects.library().save(&id, &doc).unwrap();
    s.visit(&id);
    assert_eq!(s.projects.open, id);
    id
}

/// An agent in the open project that works until it is told to come to an end.
fn agent(s: &mut Studio) -> Arc<AtomicBool> {
    let over = Arc::new(AtomicBool::new(false));
    let end = over.clone();
    begin_with(s, move |link| {
        while !link.stopped() && !end.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    });
    over
}

/// What an agent does to a project: it writes the file.
fn write(s: &Studio, id: &str, label: &str) {
    let library = s.projects.library();
    let mut doc = library.load(id).unwrap();
    doc.tracks[0].name = label.into();
    library.save(id, &doc).unwrap();
}

fn label(s: &Studio, id: &str) -> String {
    s.document(id).unwrap().tracks[0].name.clone()
}

fn on_disk(s: &Studio, id: &str) -> String {
    let doc = s.projects.library().load(id).unwrap();
    doc.tracks[0].name.clone()
}

fn rename_track(s: &mut Studio, name: &str) {
    let mut track = s.history.project().tracks[0].clone();
    track.name = name.into();
    s.edit("Rename track", [Edit::SetTrack { track }]);
}

#[test]
fn agents_work_in_several_projects_and_each_change_stays_in_its_own() {
    alone(|_| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        let before = label(&s, &a);
        let end_a = agent(&mut s);
        let b = project(&mut s, "B");
        let end_b = agent(&mut s);
        let c = project(&mut s, "C");
        let end_c = agent(&mut s);
        let mut working = [a.as_str(), &b, &c];
        working.sort_unstable();
        let mut found = s.working_in();
        assert_eq!(found[0], c, "the open one is first");
        found.sort_unstable();
        assert_eq!(found, working);

        // They come to an end in another order than they began.
        write(&s, &b, "by B");
        write(&s, &a, "by A");
        end_b.store(true, Ordering::Relaxed);
        until(&mut s, "end of B", |s| {
            s.activity(&b) == Some(Activity::Done)
        });
        assert_eq!(s.activity(&a), Some(Activity::Working));
        end_a.store(true, Ordering::Relaxed);
        until(&mut s, "end of A", |s| {
            s.activity(&a) == Some(Activity::Done)
        });
        assert_eq!(s.projects.open, c);
        assert!(s.chat.is_working());
        assert_eq!([label(&s, &a), label(&s, &b)], ["by A", "by B"]);
        assert_eq!(label(&s, &c), before);
        end_c.store(true, Ordering::Relaxed);
        until(&mut s, "end of C", |s| !s.chat.is_working());

        s.visit(&a);
        assert_eq!(s.activity(&a), None, "it was seen");
        assert_eq!(s.history.project().tracks[0].name, "by A");
        assert_eq!(s.chat.chats.now().outcomes.len(), 1);
        s.undo();
        assert_eq!(s.history.project().tracks[0].name, before);
        assert!(s.history.next_undo().is_none(), "a turn is one step");
        s.save();
        s.projects.saver.flush();
        assert_eq!([on_disk(&s, &a), on_disk(&s, &b)], [before, "by B".into()]);
    });
}

#[test]
fn what_happens_elsewhere_leaves_the_screen_alone() {
    alone(|_| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        let over = Arc::new(AtomicBool::new(false));
        let end = over.clone();
        begin_with(&mut s, move |link| {
            let question = Question {
                question: "Which color?".into(),
                options: vec![("Blue".into(), String::new())],
                several: false,
            };
            let answer = link.ask(About::Questions(vec![question]));
            assert_eq!(answer, Some(Reply::Answers(vec!["Blue".into()])));
            while !end.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        });
        let b = project(&mut s, "B");
        s.set_open(crate::layout::Panel::Chat, false);
        s.chat.composer = rune::TextEdit::new("half a thought".to_owned());
        rename_track(&mut s, "by hand");
        s.seek(20);
        let clip = s.history.project().clips[0].id.clone();
        s.timeline.selected = [clip.clone()].into();
        let shown = s.engine.revision();

        until(&mut s, "question", |s| {
            s.activity(&a) == Some(Activity::Waiting)
        });
        assert_eq!(s.activity_elsewhere(), Some(Activity::Waiting));
        assert!(!s.panels.chat_open, "the question waits in its project");
        write(&s, &a, "by A");
        until(&mut s, "change", |s| label(s, &a) == "by A");
        assert_eq!(s.projects.open, b);
        assert_eq!(s.pages.now, Page::Editor);
        assert_eq!(s.engine.revision(), shown);
        assert_eq!(s.playhead(), 20);
        assert_eq!(s.chat.composer.text, "half a thought");
        assert!(s.timeline.selected.contains(&clip));
        assert_eq!(label(&s, &b), "by hand");

        s.visit(&a);
        assert!(s.chat.asking.is_some() && s.panels.chat_open);
        s.answer("Blue".into());
        s.visit(&b);
        assert_eq!(s.chat.composer.text, "half a thought");
        assert_eq!(s.playhead(), 20, "the place on the timeline is kept");
        over.store(true, Ordering::Relaxed);
        until(&mut s, "end", |s| s.activity(&a) == Some(Activity::Done));
        s.undo();
        assert_ne!(label(&s, &b), "by hand", "the steps to undo are kept");
        assert_eq!(label(&s, &a), "by A");
    });
}

#[test]
fn a_project_another_program_changed_is_read_again() {
    alone(|_| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        rename_track(&mut s, "by hand");
        let b = project(&mut s, "B");
        s.visit(&a);
        assert!(s.history.next_undo().is_some());
        s.visit(&b);
        write(&s, &a, "elsewhere");
        s.visit(&a);
        assert_eq!(label(&s, &a), "elsewhere");
        assert!(s.history.next_undo().is_none());
    });
}

#[test]
fn files_come_into_the_project_they_were_dropped_on() {
    alone(|home| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        let picture = home.join("new.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([9, 80, 200]))
            .save(&picture)
            .unwrap();
        s.import(vec![picture], Then::Nothing);
        let b = project(&mut s, "B");
        let count = |s: &Studio, id: &str| s.document(id).unwrap().assets.len();
        let before = count(&s, &b);
        until(&mut s, "import", |s| count(s, &a) == before + 1);
        until(&mut s, "save", |s| !s.is_any_desk_busy());
        s.projects.saver.flush();
        assert_eq!(count(&s, &b), before);
        let saved = s.projects.library().load(&a).unwrap();
        assert_eq!(saved.assets.len(), before + 1);
    });
}

#[test]
fn a_project_with_an_agent_keeps_its_model_and_its_messages() {
    alone(|_| {
        let mut s = Studio::new();
        s.chat.choice.agent = Agent::Claude;
        let a = project(&mut s, "A");
        let end = agent(&mut s);
        s.chat.queue.push_back(Queued {
            message: "Next".into(),
            automatic: false,
        });
        let b = project(&mut s, "B");
        assert!(s.chat.queue.is_empty());
        s.chat.choice.agent = Agent::Codex;
        s.visit(&a);
        assert_eq!(s.chat.choice.agent, Agent::Claude);
        assert_eq!(s.chat.queue.len(), 1, "it still waits for its turn");
        project(&mut s, "C");
        assert_eq!(s.chat.choice.agent, Agent::Codex, "what was chosen last");

        // No agent can be started here, so the message goes back to the person.
        for agent in [Agent::Claude, Agent::Codex] {
            let missing = crate::chat::Found::Missing(emotion_agent::Missing::SignedOut);
            s.chat.set_found(agent, missing);
        }
        end.store(true, Ordering::Relaxed);
        until(&mut s, "end", |s| s.activity(&a) == Some(Activity::Done));
        assert!(s.chat.chats.now().waiting.is_empty());
        s.visit(&a);
        assert_eq!(s.chat.chats.now().waiting[0].words, "Next");
        s.visit(&b);
        assert!(s.chat.chats.now().waiting.is_empty());
    });
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        match path.is_dir() {
            true => copy(&path, &to),
            // The links to skills lead nowhere here.
            false => drop(std::fs::copy(&path, &to)),
        }
    }
}

#[test]
fn an_agent_elsewhere_stops_when_its_folder_is_replaced() {
    alone(|home| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        let folder = s.projects.library().folder(&a);
        agent(&mut s);
        project(&mut s, "B");
        let moved = home.join("moved");
        std::fs::rename(&folder, &moved).unwrap();
        copy(&moved, &folder);
        write(&s, &a, "another project");
        until(&mut s, "end", |s| s.working_in().is_empty());
        s.projects.saver.flush();
        assert_eq!(on_disk(&s, &a), "another project");
        assert_ne!(label(&s, &a), "another project");
    });
}

#[test]
fn a_project_with_an_agent_cannot_be_moved_and_closing_keeps_its_changes() {
    alone(|_| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        agent(&mut s);
        let b = project(&mut s, "B");
        agent(&mut s);
        let count = s.projects.entries.len();
        s.trash_project(&a);
        assert!(s.projects.problem.take().unwrap().contains("stop it first"));
        s.duplicate_project(&a);
        s.start_renaming(&a);
        s.projects.renaming.as_mut().unwrap().1 = rune::TextEdit::new("Z".to_owned());
        s.finish_renaming();
        assert_eq!(s.projects.entries.len(), count);
        assert_eq!(s.document(&a).unwrap().title, "A");

        write(&s, &a, "by A");
        write(&s, &b, "by B");
        s.stop_desks();
        s.close_chat();
        s.close_desks();
        s.projects.saver.flush();
        assert!(s.working_in().is_empty());
        assert_eq!([on_disk(&s, &a), on_disk(&s, &b)], ["by A", "by B"]);
    });
}

#[test]
fn only_projects_with_nothing_going_on_are_let_go() {
    alone(|_| {
        let mut s = Studio::new();
        let a = project(&mut s, "A");
        let end = agent(&mut s);
        for n in 0..super::KEPT + 3 {
            project(&mut s, &format!("Project {n}"));
        }
        assert_eq!(s.desks.len(), super::KEPT + 1);
        assert_eq!(s.activity(&a), Some(Activity::Working));
        end.store(true, Ordering::Relaxed);
        until(&mut s, "end", |s| s.activity(&a) == Some(Activity::Done));
        project(&mut s, "Last");
        assert_eq!(s.activity(&a), Some(Activity::Done), "nobody saw it yet");
    });
}

/// Prints what the projects beside the one on screen cost at each look.
#[test]
fn looking_after_five_agents_is_quick() {
    alone(|_| {
        let mut s = Studio::new();
        for n in 0..5 {
            project(&mut s, &format!("Project {n}"));
            agent(&mut s);
        }
        project(&mut s, "On screen");
        let start = Instant::now();
        const LOOKS: u32 = 500;
        for _ in 0..LOOKS {
            s.poll_desks(0.0);
        }
        let each = start.elapsed() / LOOKS;
        println!("five projects with agents: {each:?} a look");
        assert!(each < Duration::from_millis(4), "{each:?}");
    });
}
