//! Source review belongs to one local kit draft. Stop, leave and discard never save.
mod extract;
use crate::{
    models::runtime,
    studio::Studio,
    ui::page::{heading, muted, tile},
};
use emotion_library::brand::{Item, Kit as Profile};
use extract::Source;
use rune::{Color, El, FileDialogOptions, TextEdit, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[derive(Default)]
pub struct Sources {
    url: TextEdit,
    job: Option<Job>,
    base: Option<(String, u64, u64)>,
    proposals: Vec<(Item, bool)>,
}
struct Job {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Vec<Item>, String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn snapshot(k: &Profile) -> (String, u64, u64) {
    (k.id.clone(), k.draft, k.revision)
}

impl Sources {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn merge(&self, k: &Profile) -> Result<Profile, String> {
        if self.base != Some(snapshot(k)) {
            return Err("Draft changed. Discard these samples and read the source again.".into());
        }
        let mut next = k.clone();
        next.items.extend(
            self.proposals
                .iter()
                .filter(|(_, keep)| *keep)
                .map(|(item, _)| item.clone()),
        );
        if next.items.len() == k.items.len() {
            return Err("Choose at least one sample.".into());
        }
        Ok(next)
    }
}

impl Studio {
    fn start_source(&mut self, input: Source) {
        let Some(kit) = self.brand.kit.as_ref().filter(|_| !self.brand.editor) else {
            return;
        };
        let waker = self.chat.waker();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.brand.error = None;
        self.brand.notice = None;
        self.brand.sources.base = Some(snapshot(kit));
        self.brand.sources.job = Some(Job { stop, rx });
        std::thread::spawn(move || {
            let _ = tx.send(input.analyze(&worker));
            if let Some(w) = waker {
                w()
            }
        });
    }
    pub fn poll_brand_sources(&mut self) -> bool {
        let sources = &mut self.brand.sources;
        let Some(job) = &sources.job else {
            return false;
        };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Analysis interrupted.".into()),
        };
        sources.job = None;
        if self.brand.editor || sources.base != self.brand.kit.as_ref().map(snapshot) {
            *sources = Sources::default();
            self.brand.error = Some("Draft changed. Read the source again.".into());
        } else {
            match result {
                Ok(items) => sources.proposals = items.into_iter().map(|i| (i, false)).collect(),
                Err(e) => self.brand.error = Some(e),
            }
        }
        true
    }
    fn accept_samples(&mut self, chat: bool, tx: &mut Tx) -> Result<(), String> {
        let kit = self
            .brand
            .sources
            .merge(self.brand.kit.as_ref().ok_or("Choose a kit.")?)?;
        self.accept_brand_draft(kit)?;
        self.brand.manage = None;
        let proposals = std::mem::take(&mut self.brand.sources).proposals;
        if chat {
            if !self.brand.show_chat {
                self.open_brand_chat();
            }
            self.brand.chat.set_brand_refs(
                proposals
                    .into_iter()
                    .filter(|(_, keep)| *keep)
                    .map(|(item, _)| item.id)
                    .collect(),
            );
            self.brand.notice = Some("Samples saved. Only these colors are selected for your next message. Nothing sent yet.".into());
            tx.focus("brand-message", false);
        } else {
            self.brand.notice = Some("Samples saved in References. Use @ in Chat to choose them or edit the items directly.".into());
        }
        Ok(())
    }
    fn choose_source(&mut self, tx: &mut Tx, pdf: bool) {
        let base = self.brand.kit.as_ref().map(snapshot);
        let options = if pdf {
            FileDialogOptions::default().filter("PDF", &["pdf"])
        } else {
            FileDialogOptions::default().filter("Video", &crate::importer::VIDEOS)
        };
        tx.open_files(options, move |s: &mut Studio, answer, _| {
            if s.brand.editor || s.brand.kit.as_ref().map(snapshot) != base {
                return;
            }
            s.brand_run(|s| {
                let Some(paths) = answer.map_err(|e| e.to_string())? else {
                    return Ok(());
                };
                let [path] = paths.as_slice() else {
                    return Err("Choose one source at a time.".into());
                };
                let source = if pdf {
                    Source::Pdf(path.clone())
                } else {
                    let bin = runtime::binary(&s.chat.choice.access.runtimes, "ffmpeg")
                        .filter(|p| p.is_file())
                        .or_else(|| runtime::external("ffmpeg"))
                        .ok_or("Install the media runtime in Settings → Local models.")?;
                    Source::Video(path.clone(), bin)
                };
                s.start_source(source);
                Ok(())
            })
        })
    }
}

fn button(title: &str) -> Button {
    Button::new(title.to_owned()).variant(ButtonVariant::Outline)
}
fn discard(s: &mut Studio) {
    s.brand.sources = Sources::default();
    s.brand.error = None;
}

pub fn panel(s: &Studio, _width: f32, k: &Kit) -> El {
    let sources = &s.brand.sources;
    let mut body = tile(k)
        .w_full()
        .gap(9.)
        .padding(12.)
        .child(heading("Sample brand colors", k));
    if sources.job.is_some() {
        return body
            .child(muted("Reading source…", k).role("status"))
            .child(
                button("Stop")
                    .on_press(discard)
                    .build(k)
                    .key("brand-source-stop"),
            );
    }
    if sources.proposals.is_empty() {
        let files = row()
            .gap(8.)
            .child(
                button("Choose PDF")
                    .disabled(!cfg!(target_os = "macos"))
                    .on_press(|s: &mut Studio, t: &mut Tx| s.choose_source(t, true))
                    .build(k)
                    .key("brand-source-pdf"),
            )
            .child(
                button("Choose video")
                    .on_press(|s: &mut Studio, t: &mut Tx| s.choose_source(t, false))
                    .build(k)
                    .key("brand-source-video"),
            );
        let website = TextInput::new(&sources.url)
            .width(None)
            .label("Public website")
            .placeholder("https://example.com")
            .on_edit(|s: &mut Studio| &mut s.brand.sources.url)
            .build(k)
            .key("brand-source-url");
        let fetch = button("Fetch once")
            .disabled(sources.url.text.trim().is_empty())
            .on_press(|s: &mut Studio| {
                s.start_source(Source::Website(s.brand.sources.url.text.trim().to_owned()))
            })
            .build(k)
            .key("brand-source-fetch");
        let local = if cfg!(target_os = "macos") {
            "Files stay on this device. Scan hex codes in the first 50 PDF pages or estimate colors from the first 5 minutes of video. No AI charges."
        } else {
            "Estimate colors locally from the first 5 minutes of video using FFmpeg. PDF scanning requires macOS."
        };
        let network = "Fetch once contacts this public URL directly. It reads inline hex codes without following redirects or loading linked styles. The URL is saved with selected colors.";
        return body
            .child(muted(local, k))
            .child(files)
            .child(website)
            .child(muted(network, k))
            .child(fetch);
    }
    body = body.child(muted(
        "Choose samples to save. Check which colors belong to the brand. You can edit or remove each item after saving.",
        k,
    ));
    for (i, (item, selected)) in sources.proposals.iter().enumerate() {
        let rgb = u32::from_str_radix(item.color.trim_start_matches('#'), 16).unwrap_or_default();
        body = body
            .child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(
                        el().size(23., 23.)
                            .radius(5.)
                            .fill(Color::srgb(rgb))
                            .border(1., k.c.border_muted),
                    )
                    .child(
                        text(item.color.clone())
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(
                        button(if *selected { "Deselect" } else { "Select" })
                            .on_press(move |s: &mut Studio| {
                                if let Some((_, value)) = s.brand.sources.proposals.get_mut(i) {
                                    *value = !*value;
                                }
                            })
                            .build(k)
                            .key(format!("brand-source-select-{i}")),
                    ),
            )
            .child(muted(format!("{} · {}", item.source, item.note), k));
    }
    let count = sources.proposals.iter().filter(|(_, v)| *v).count();
    let return_to_chat = s.brand.show_chat;
    let mut actions = row().gap(8.).child(
        button(&format!("Add {count} to draft"))
            .variant(ButtonVariant::Contrast)
            .disabled(count == 0)
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.brand_run(|s| s.accept_samples(return_to_chat, tx))
            })
            .build(k)
            .key("brand-source-add"),
    );
    if !return_to_chat {
        actions = actions.child(
            button("Add and chat")
                .disabled(count == 0)
                .on_press(|s: &mut Studio, tx: &mut Tx| s.brand_run(|s| s.accept_samples(true, tx)))
                .build(k)
                .key("brand-source-chat"),
        );
    }
    body.child(
        actions.child(
            button("Discard")
                .on_press(discard)
                .build(k)
                .key("brand-source-discard"),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_samples_enter_original_draft_once() {
        let mut kit = Profile {
            id: "demo".into(),
            draft: 1,
            ..Default::default()
        };
        let mut sources = Sources {
            base: Some(snapshot(&kit)),
            proposals: vec![
                (
                    Item {
                        name: "one".into(),
                        ..Default::default()
                    },
                    false,
                ),
                (
                    Item {
                        name: "two".into(),
                        ..Default::default()
                    },
                    false,
                ),
            ],
            ..Default::default()
        };
        assert!(sources.merge(&kit).is_err());
        sources.proposals[1].1 = true;
        let draft = sources.merge(&kit).unwrap();
        assert_eq!(draft.items.len(), 1);
        assert_eq!(draft.items[0].name, "two");
        assert!(kit.items.is_empty());
        kit.draft += 1;
        assert!(sources.merge(&kit).is_err());
        kit.draft -= 1;
        kit.id = "other".into();
        assert!(sources.merge(&kit).is_err());
    }
    #[test]
    fn discard_cancels_worker_and_rejects_late_results() {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        drop(Job {
            rx,
            stop: stop.clone(),
        });
        assert!(stop.load(Ordering::Acquire));
        assert!(tx.send(Ok(Vec::new())).is_err());
    }
}
