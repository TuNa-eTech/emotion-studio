//! Offline provider at the real adapter boundary. Never touches the vault or a user project.
use super::*;
use crate::importer::{Done, Importer};
use emotion_library::Library;
use emotion_project::{Author, History};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy)]
enum Reply {
    Sound,
    Timeout,
    Corrupt,
    RateLimit,
    Unauthorized,
}

struct Simulator {
    reply: Reply,
    calls: AtomicUsize,
}

impl Adapter for Simulator {
    fn id(&self) -> &'static str {
        "offline"
    }
    fn title(&self) -> &'static str {
        "Test provider"
    }
    fn discover(&self, _: &str) -> Answer<Catalog> {
        Ok(Catalog {
            offers: vec![
                Offer::new(Task::Sound, "effects", false, 0),
                Offer::new(Task::Speech, "effects", false, 1),
            ],
            voices: [("personal-voice".into(), "Local fixture".into())].into(),
        })
    }
    fn generate(&self, key: &str, request: &Request, audio: Option<Audio>) -> Answer<Output> {
        assert!(key.is_empty() && audio.is_none());
        assert_eq!(request.target.provider, self.id());
        assert_eq!(request.target.model, "effects");
        self.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = match self.reply {
            Reply::Timeout => return Err("timeout after submit".into()),
            Reply::RateLimit => return Err("429".into()),
            Reply::Unauthorized => return Err("401".into()),
            Reply::Corrupt => b"RIFFbroken".to_vec(),
            Reply::Sound => {
                // One second of 8 kHz mono PCM16 silence.
                let mut wav = b"RIFF".to_vec();
                wav.extend(16036u32.to_le_bytes());
                wav.extend(b"WAVEfmt ");
                for word in [16u32, 0x00010001, 8000, 16000, 0x00100002] {
                    wav.extend(word.to_le_bytes());
                }
                wav.extend(b"data");
                wav.extend(16000u32.to_le_bytes());
                wav.resize(16044, 0);
                wav
            }
        };
        Ok(Output {
            file: Some(("wav", bytes)),
            request_id: "offline-1".into(),
            ..Default::default()
        })
    }
}

fn setup(root: &Path, reply: Reply, limit: u32) -> (Queue, Simulator) {
    let adapter = Simulator {
        reply,
        calls: AtomicUsize::new(0),
    };
    let mut queue = Queue::open(root.join("queue")).unwrap();
    queue
        .change(|d| {
            d.config.accounts.push(Account {
                id: "test".into(),
                provider: adapter.id().into(),
                label: adapter.title().into(),
                enabled: true,
                disabled: Default::default(),
                revision: "v1".into(),
                request_limit: limit,
                catalog: adapter.discover("")?,
            });
            Ok(())
        })
        .unwrap();
    (queue, adapter)
}

fn request(text: &str) -> (Request, String) {
    (
        Request {
            capability: Task::Sound,
            target: Target {
                connection: "test".into(),
                ..Default::default()
            },
            input: Input {
                text: text.into(),
                duration_ms: 1000,
                ..Default::default()
            },
            at_ms: 1000,
            after: None,
            fresh: false,
        },
        String::new(),
    )
}

fn dispatch(queue: &mut Queue, adapter: &Simulator, project: &str) {
    let job = queue.claim(project).unwrap().unwrap();
    let Event::Completed(id, result) = send(adapter, "", &job, None, queue.root()) else {
        panic!("missing worker completion")
    };
    queue.change(|d| d.complete(id, result)).unwrap();
}

#[test]
fn interrupted_speech_cache_accepts_only_the_same_verified_audio() {
    let temp = tempfile::tempdir().unwrap();
    let (mut queue, adapter) = setup(temp.path(), Reply::Sound, 1);
    let (mut step, source) = request("Narration");
    step.capability = Task::Speech;
    step.input.voice = "personal-voice".into();
    step.input.duration_ms = 0;
    queue
        .change(|d| d.generate("p", vec![(step, source)]))
        .unwrap();
    let mut job = queue.claim("p").unwrap().unwrap();
    let (_, bytes) = adapter
        .generate("", &job.request, None)
        .unwrap()
        .file
        .unwrap();
    job.request.target.connection = EMOTION.into();
    job.request.target.provider = EMOTION.into();
    job.operation = Some("original".into());
    let file = temp.path().join("staged.wav");
    std::fs::write(&file, &bytes).unwrap();
    let checksum = digest(&bytes);
    let cache = || crate::ai::speech::cache(&job, queue.root(), &file, &checksum[..16], "original");
    let first = cache().unwrap();
    // The worker wrote the file, but Studio lost its reply before updating the journal.
    assert!(crate::ai::speech::cache(&job, queue.root(), &file, &checksum[..16], "other").is_err());
    let second = cache().unwrap();
    assert_eq!(second.file, first.file);
    assert_eq!(second.checksum, checksum);
    assert_eq!(second.duration_ms, first.duration_ms);
    let stored = queue.root().join(first.file);
    let mut changed = bytes;
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(&stored, &changed).unwrap();
    assert!(cache().is_err());
    assert_eq!(std::fs::read(&stored).unwrap(), changed);
}

#[test]
fn personal_speech_never_falls_back_or_submits_twice() {
    for reply in [Reply::Sound, Reply::Timeout, Reply::Unauthorized] {
        let temp = tempfile::tempdir().unwrap();
        let (mut queue, adapter) = setup(temp.path(), reply, 1);
        let (mut step, source) = request("Personal narration");
        step.capability = Task::Speech;
        step.input.voice = "personal-voice".into();
        step.input.duration_ms = 0;
        let mut invalid = step.clone();
        invalid.target.provider = "emotion".into();
        assert!(
            queue
                .change(|d| d.generate("p", vec![(invalid, String::new())]))
                .is_err()
        );
        let id = queue
            .change(|d| d.generate("p", vec![(step, source)]))
            .unwrap();
        dispatch(&mut queue, &adapter, "p");
        assert_eq!(
            queue.data().generation_ready("p", id),
            Some(matches!(reply, Reply::Sound))
        );
        assert_eq!(adapter.calls.load(Ordering::SeqCst), 1);
        assert!(queue.claim("p").unwrap().is_none());
        assert!(
            queue
                .data()
                .jobs
                .iter()
                .all(|j| j.request.target.connection == "test")
        );
    }
}

#[test]
fn generated_sound_imports_once_survives_reopen_and_undo_preserves_usage() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path().join("library")).unwrap();
    let initial = Project::new("offline");
    let id = library.create(&initial).unwrap();
    let (mut queue, adapter) = setup(temp.path(), Reply::Sound, 1);
    let plan = queue
        .change(|d| d.generate(&id, vec![request("wind")]))
        .unwrap();
    dispatch(&mut queue, &adapter, &id);
    assert_eq!(queue.data().generation_ready(&id, plan), Some(true));
    let (paths, items) =
        placements(queue.data(), &id, plan, |o| Ok(queue.root().join(&o.file))).unwrap();
    let mut importer = Importer::spawn(&library);
    importer.import(
        &id,
        initial.fps,
        paths,
        Then::Generated(items),
        String::new(),
        Default::default(),
    );
    importer.flush();
    let Some(Done::Imported {
        mut assets,
        failed,
        then: Then::Generated(items),
        ..
    }) = importer.done().next()
    else {
        panic!("missing generated media")
    };
    importer.finish();
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(assets.len(), 1);
    let asset = assets.remove(0);
    let asset_id = asset.id.clone();
    let mut edits = vec![Edit::AddAsset { asset }];
    let clips = place(&initial, &[asset_id], &items, &mut edits).unwrap();
    let mut history = History::new(initial.clone().into());
    assert!(history.edit("Generated", Author::Agent, edits).unwrap());
    let clip = history.project().clip(&clips[0]).unwrap();
    assert_eq!((clip.start, clip.duration), (initial.fps, initial.fps));
    library.save(&id, history.project()).unwrap();
    assert_eq!(&library.load(&id).unwrap(), history.project().as_ref());
    assert!(history.undo());
    assert_eq!(history.project().as_ref(), &initial);
    assert_eq!(queue.data().counts("test", &id), (1, 1));
    assert!(
        queue
            .change(|d| d.generate(&id, vec![request("rain")]))
            .is_err()
    );
    queue
        .change(|d| d.generate(&id, vec![request("wind")]))
        .unwrap();
    assert!(queue.claim(&id).unwrap().is_none());
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn uncertain_submissions_block_replay_and_placement_after_restart() {
    for reply in [
        Reply::Timeout,
        Reply::Corrupt,
        Reply::RateLimit,
        Reply::Unauthorized,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let (mut queue, adapter) = setup(temp.path(), reply, 0);
        let plan = queue
            .change(|d| d.generate("p", vec![request("wind")]))
            .unwrap();
        dispatch(&mut queue, &adapter, "p");
        drop(queue);
        let mut queue = Queue::open(temp.path().join("queue")).unwrap();
        let job = queue.data().job(plan).unwrap();
        assert_eq!(job.state, State::Unknown);
        assert!(job.output.is_none());
        assert_eq!(queue.data().generation_ready("p", plan), Some(false));
        assert_eq!(queue.data().counts("test", "p"), (1, 1));
        assert!(
            queue
                .change(|d| d.generate("p", vec![request("wind")]))
                .is_err()
        );
        assert!(queue.claim("p").unwrap().is_none());
        assert_eq!(adapter.calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn cancelled_requests_release_budget_and_dependencies_follow_actual_audio_length() {
    let temp = tempfile::tempdir().unwrap();
    let (mut queue, adapter) = setup(temp.path(), Reply::Sound, 2);
    let cancelled = queue
        .change(|d| d.generate("p", vec![request("fire")]))
        .unwrap();
    queue.change(|d| d.cancel("p", cancelled)).unwrap();
    assert!(queue.claim("p").unwrap().is_none());
    assert_eq!(queue.data().counts("test", "p"), (0, 0));

    let mut second = request("rain");
    second.0.after = Some(0);
    second.0.at_ms = 250;
    let plan = queue
        .change(|d| d.generate("p", vec![request("wind"), second]))
        .unwrap();
    dispatch(&mut queue, &adapter, "p");
    assert_eq!(queue.data().generation_ready("p", plan), None);
    dispatch(&mut queue, &adapter, "p");
    assert_eq!(queue.data().generation_ready("p", plan), Some(true));
    let (paths, items) =
        placements(queue.data(), "p", plan, |o| Ok(queue.root().join(&o.file))).unwrap();
    assert_eq!(
        items.iter().map(|i| i.at_ms).collect::<Vec<_>>(),
        [1000, 2250]
    );
    assert!(matches!(paths.as_slice(), [a,b] if a != b && a.is_file() && b.is_file()));
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 2);
}
