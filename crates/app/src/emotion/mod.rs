pub(crate) mod analysis;
mod journal;
mod writing;
pub use writing::Receipt;
#[cfg(test)]
pub(crate) fn cut(point: &str) {
    if std::env::var("EMOTION_TEST_CUT").as_deref() == Ok(point)
        && std::env::var_os("EMOTION_CRASH_CHILD").is_some()
    {
        std::process::exit(73)
    }
}
mod state;
use crate::{account::cloud::Session, tools};
use emotion_harness::{Host, Model, Picture, Shot, Stop, Terms, wire::*};
use emotion_project::Project;
pub use state::{Charge, State, refusal};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

pub struct Client {
    journal: Option<journal::Journal>,
    pub limited: bool,
    wake: Option<rune::Waker>,
    api: Arc<Session>,
    entry: Entry,
    open: Open,
    pub turn: Option<Turn>,
    id: String,
    pub refusal: Option<Reason>,
    pub bill: Option<mpsc::Receiver<Turn>>,
}
impl Client {
    pub fn track(&mut self, root: &std::path::Path, feature: Feature, chat: usize, asked: usize) {
        self.open.feature = feature;
        self.journal = Some(journal::Journal::new(root, self, chat, asked));
    }
    pub fn account(&self) -> String {
        emotion_ai_core::digest(self.api.scope.as_bytes())
    }
    pub fn new(api: Arc<Session>, entry: Entry, effort: Option<Effort>) -> Self {
        let open = Open {
            model: entry.id.clone(),
            effort: effort.or(entry.default_effort),
            feature: Feature::Chat,
            request_key: emotion_harness::key(),
        };
        Self {
            wake: None,
            journal: None,
            limited: false,
            api,
            entry,
            open,
            turn: None,
            id: String::new(),
            refusal: None,
            bill: None,
        }
    }
}
impl Model for Client {
    fn prepare(&mut self, id: &str) -> Result<(), String> {
        if let Some(j) = &mut self.journal {
            #[cfg(test)]
            cut("before-journal");
            j.start(id)?;
            #[cfg(test)]
            cut("journal");
        }
        Ok(())
    }
    fn interrupted(&mut self) {
        self.limited = true;
    }
    fn checkpoint(&mut self, doc: &Project) {
        if let Some(j) = &mut self.journal {
            #[cfg(test)]
            cut("published");
            j.saved(doc)
        }
    }
    fn open(&mut self) -> Result<Terms, Trouble> {
        let mut result = self.api.open_turn(&self.open);
        #[cfg(test)]
        cut("open-answer");
        let uncertain = matches!(result, Err(Trouble::Lost));
        if uncertain {
            result = self.api.open_turn(&self.open)
        }
        if let Err(Trouble::Refused(r)) = &result {
            if (!uncertain || journal::definite(r.code))
                && let Some(j) = &self.journal
            {
                j.remove();
            }
            self.refusal = Some(r.clone())
        }
        let turn = result?;
        if turn.status != Status::Open || turn.calls != 0 {
            return Err(Trouble::Lost);
        }
        if let Some(j) = &mut self.journal {
            if let Err(error) = j.opened(&turn.id) {
                self.id = turn.id.clone();
                self.turn = Some(turn);
                let _ = self.finish(Outcome::Failed);
                return Err(error);
            }
            #[cfg(test)]
            cut("opened");
        }
        self.id = turn.id.clone();
        self.turn = Some(turn.clone());
        Ok(Terms {
            turn,
            vision: self.entry.vision,
            context_tokens: self.entry.context_tokens,
        })
    }
    fn call(
        &mut self,
        key: &str,
        call: &Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(Piece),
    ) -> Result<Answer, Trouble> {
        if let Some(j) = &mut self.journal {
            j.call(key)?;
            #[cfg(test)]
            cut("before-call");
        }
        let writing = self.open.feature != Feature::Chat;
        let mut streamed = false;
        let result = self
            .api
            .agent_call(&self.id, key, call, stop, &mut |piece| {
                #[cfg(test)]
                cut("stream");
                if writing {
                    return;
                }
                streamed |= matches!(piece, Piece::Text { .. });
                tell(piece)
            });
        let answer = result?;
        #[cfg(test)]
        cut("done");
        if !streamed
            && (!writing
                || (answer.finish == Finish::Stop && !answer.message["tool_calls"].is_array()))
            && let Some(text) = answer.message["content"].as_str().filter(|s| !s.is_empty())
        {
            tell(Piece::Text { text: text.into() });
        }
        Ok(answer)
    }
    fn look_up(&mut self, key: &str) -> Result<Fate, Trouble> {
        self.api.agent_fate(&self.id, key)
    }
    fn finish(&mut self, how: Outcome) -> Result<Turn, Trouble> {
        #[cfg(test)]
        cut("finish");
        let (tx, rx) = mpsc::channel();
        self.bill = Some(rx);
        let api = self.api.clone();
        let id = self.id.clone();
        let wake = self.wake.clone();
        let owner = self.journal.as_ref().and_then(journal::Journal::owner);
        std::thread::spawn(move || {
            let _owner = owner;
            // Closing is a successful acknowledgement. Only transport failures count
            // against the three attempts to obtain a reply.
            let mut failures = 0;
            let mut delay = [2, 5, 10].into_iter().chain(std::iter::repeat(20));
            loop {
                match api.finish_turn(&id, how) {
                    Ok(turn)
                        if turn.id == id
                            && turn.status == Status::Settled
                            && turn.charged_credits.is_some() =>
                    {
                        let _ = tx.send(turn);
                        if let Some(wake) = wake {
                            wake()
                        }
                        return;
                    }
                    Ok(turn) if turn.id == id && turn.status == Status::Closing => failures = 0,
                    _ => {
                        failures += 1;
                        if failures >= 3 {
                            drop(tx);
                            if let Some(wake) = wake {
                                wake()
                            }
                            return;
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(delay.next().unwrap()));
            }
        });
        let mut pending = self.turn.clone().ok_or(Trouble::Lost)?;
        pending.status = Status::Closing;
        Ok(pending)
    }
}
pub struct Renderer {
    ffmpeg: Option<PathBuf>,
    editor: Option<crate::ai::bridge::Handle>,
    folder: PathBuf,
    original: emotion_project::Scenes,
}
impl Renderer {
    pub fn new(req: &emotion_harness::Request) -> Self {
        Self {
            editor: None,
            ffmpeg: None,
            folder: req.folder.clone(),
            original: req.base.scenes.clone(),
        }
    }
}
impl Host for Renderer {
    fn analyze(
        &mut self,
        p: &Project,
        args: &serde_json::Value,
        stop: &Stop<'_>,
    ) -> Result<String, String> {
        analysis::measure(&self.folder, p, args, self.ffmpeg.as_deref(), || {
            stop.stopped()
        })
    }
    fn editor(&mut self) -> Option<&mut dyn emotion_harness::Editor> {
        self.editor.as_mut().map(|e| e as _)
    }
    fn build(&mut self, p: &Project, stop: &Stop<'_>) -> Result<(), String> {
        if stop.stopped() {
            return Err("Stopped".into());
        }
        #[cfg(test)]
        cut("save");
        if p.scenes.is_empty() || p.scenes == self.original {
            return Ok(());
        }
        if emotion_scenes::Engine::find().is_none() {
            let setup = if crate::models::engine::package().is_some() {
                " Wait for the scene engine download to finish in Settings."
            } else {
                ""
            };
            return Err(format!(
                "Scenes cannot be compiled on this computer yet.{setup} Revert your scene changes and use clips instead, or explain this to the person."
            ));
        }
        emotion_scenes::build_until(&p.scenes, &self.folder.join(".cache"), || stop.stopped())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn still(&mut self, p: &Project, shot: &Shot, stop: &Stop<'_>) -> Result<Picture, String> {
        if stop.stopped() {
            return Err("Stopped".into());
        }
        let files = tools::files(&self.folder);
        let temp = tempfile::tempdir_in(&files.cache).map_err(|_| "Cannot prepare a picture")?;
        let path = temp.path().join("frame.png");
        match shot {
            Shot::Frame { frame, clip } => {
                tools::draw(&Arc::new(p.clone()), &files, *frame, clip.as_deref(), &path)
            }
            Shot::Cover => tools::draw_cover(p, &files, &path),
        }
        .map_err(|_| "Cannot draw this picture")?;
        jpeg(&path)
    }
}
pub(crate) fn jpeg(path: &std::path::Path) -> Result<Picture, String> {
    let pixels = image::open(path).map_err(|_| "Cannot read this picture")?;
    encode(&pixels)
}
fn encode(image: &image::DynamicImage) -> Result<Picture, String> {
    let frame = if image.width() > 1280 || image.height() > 1280 {
        image.thumbnail(1280, 1280).to_rgb8()
    } else {
        image.to_rgb8()
    };
    let mut bytes = Vec::new();
    for quality in [90, 84, 78, 72] {
        bytes.clear();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&frame)
            .map_err(|_| "Cannot encode this picture")?;
        if bytes.len() <= 200_000 {
            break;
        }
    }
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("Picture exceeds 2 MiB".into());
    }
    Ok(Picture {
        bytes,
        mime: "image/jpeg".into(),
    })
}

impl crate::studio::Studio {
    pub fn native_run(
        &mut self,
        folder: PathBuf,
        base: &Project,
        prompt: &str,
        asked: usize,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> emotion_agent::Run {
        use emotion_agent::{Agent, Failure, Run};
        let Some((api, entry)) = self
            .account
            .wallet
            .session
            .clone()
            .zip(self.emotion_entry().cloned())
            .filter(|_| !self.needs_consent())
        else {
            return Run::native(wake, |_| {
                Err(Failure::Other(
                    "Check your Emotion account before sending.".into(),
                ))
            });
        };
        let effort = self
            .chat
            .model()
            .1
            .and_then(|v| serde_json::from_value(v.into()).ok());
        let mut client = Client::new(api, entry, effort);
        client.wake = self.chat.waker();
        self.chat.emotion.recovery.pending = true;
        self.chat.emotion.recovery.last = None;
        client.track(&folder, Feature::Chat, self.chat.chats.index(), asked);
        self.chat
            .chats
            .now_mut()
            .keys
            .insert(asked.to_string(), client.open.request_key.clone());
        self.save_chats();
        self.projects.saver.flush();
        let chat = self.chat.chats.now();
        let mut words = prompt.to_owned();
        if let Some(crate::chat::Item::You(m)) = chat.items.get(asked) {
            words += &crate::documents::attached(base, &folder, m);
        }
        let mut req = emotion_harness::Request::new(folder.clone(), base.clone(), words);
        req.resume = chat.continued.contains(&asked);
        req.session = chat.session(Agent::Emotion).map(|s| s.id.clone());
        let mut marks = vec![];
        if client.entry.vision
            && let Some(crate::chat::Item::You(m)) = chat.items.get(asked)
        {
            for a in m.0.iter().flat_map(|r| &r.attachments) {
                if let crate::request::Attachment::Mark(mark) = a
                    && let Some(path) = crate::annotation::reference(&folder, &mark.id)
                {
                    marks.push((mark.title(), path));
                }
            }
        }
        let (tx, rx) = mpsc::channel();
        self.chat.emotion.result = Some(rx);
        let (bridge, editor) =
            crate::ai::bridge::Bridge::native(folder, self.chat.waker(), self.offers_media());
        self.ai.bridge = Some(bridge);
        let ffmpeg = crate::models::runtime::binary(&self.chat.choice.access.runtimes, "ffmpeg")
            .filter(|p| p.is_file());
        Run::native(wake, move |link| {
            for (title, path) in marks {
                req.pictures
                    .push((title, jpeg(&path).map_err(Failure::Other)?));
            }
            let mut renderer = Renderer::new(&req);
            renderer.editor = Some(editor);
            renderer.ffmpeg = ffmpeg;
            let result = emotion_harness::run(link, &mut client, &mut renderer, req);
            let _ = tx.send(client);
            result
        })
    }
}

#[test]
fn emotion_jpeg_is_readable_and_bounded() {
    for sunset in [true, false] {
        let frame = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(960, 540, |x, y| {
            let horizon = 300. + 35. * (x as f32 / 95.).sin();
            let grain = (x.wrapping_mul(16777619) ^ y.wrapping_mul(2654435761)) as u8 % 10;
            if y as f32 > horizon {
                image::Rgb([24 + grain, 70 + grain, 65 + grain])
            } else if sunset && (x as i32 - 650).pow(2) + (y as i32 - 220).pow(2) < 2304 {
                image::Rgb([255, 248, 180])
            } else {
                image::Rgb([65 + (y / 2) as u8 + grain, 125 + grain, 200 + grain])
            }
        }));
        let jpg = encode(&frame).unwrap();

        assert_eq!(jpg.mime, "image/jpeg");
        assert!(jpg.bytes.len() < 200_000);
        let decoded = image::load_from_memory(&jpg.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (960, 540));
    }
}
