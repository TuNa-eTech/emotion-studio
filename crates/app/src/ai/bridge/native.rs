//! The in-process entrance shares the CLI's queue and authorization checks.
//! Only a native request can carry a draft. It never crosses the IPC boundary.
use super::*;
use crate::agent_tools;
use emotion_harness::{Editor, Picture, Stop};
use emotion_project::{Media, Project};
use std::time::Instant;

pub struct Handle {
    sender: mpsc::SyncSender<(Query, Reply)>,
    folder: PathBuf,
    wake: Option<rune::Waker>,
    generate: bool,
    budget: Duration,
    uncertain: bool,
    placements: Vec<(String, String)>,
    /// A video template is in the draft and not saved yet.
    filled: bool,
}
impl Bridge {
    pub fn native(folder: PathBuf, wake: Option<rune::Waker>, generate: bool) -> (Self, Handle) {
        let (sender, pending) = mpsc::sync_channel(4);
        let folder = folder.canonicalize().unwrap_or_default();
        let handle = Handle {
            sender: sender.clone(),
            folder: folder.clone(),
            wake,
            generate,
            budget: Duration::from_secs(300),
            uncertain: false,
            placements: vec![],
            filled: false,
        };
        (
            Self {
                listener: None,
                #[cfg(unix)]
                inbox: None,
                folder,
                pending,
                sender,
                _dir: None,
            },
            handle,
        )
    }
}
impl Studio {
    pub(crate) fn offers_media(&self) -> bool {
        let wallet = &self.account.wallet;
        self.ai.data().is_some_and(|d| {
            Task::ALL
                .into_iter()
                .any(|t| d.config.offers(t).next().is_some())
        }) || (wallet.session.is_some()
            && wallet.access.as_ref().is_some_and(|a| a.enabled)
            && wallet.catalog.items.iter().any(|i| i.op().is_some()))
    }
}

impl Handle {
    fn send(
        &mut self,
        args: &[&str],
        body: &str,
        doc: &Project,
        stopped: impl Fn() -> bool,
    ) -> Answer<Value> {
        #[cfg(test)]
        crate::emotion::cut("between");
        let writes = matches!(
            args,
            ["tools", "run" | "place"]
                | ["generate" | "propose"]
                | ["image" | "video", _]
                | ["template", "save"]
        );
        if self.uncertain && writes {
            return Err("Earlier result unknown. Do not submit again.".into());
        }
        if stopped() {
            return Err("Stopped.".into());
        }
        if body.len() > LIMIT as usize {
            return Err("Plan exceeds 128 KiB".into());
        }
        let snapshot = std::sync::Arc::new(doc.clone());
        let query = Query {
            args: args.iter().map(|s| s.to_string()).collect(),
            folder: self.folder.clone(),
            body: body.into(),
            draft: Some(std::sync::Arc::downgrade(&snapshot)),
        };
        if serde_json::to_vec(&query).map_err(|_| CLOSED)?.len() > 2 * LIMIT as usize {
            return Err("Request too large.".into());
        }
        let (reply, rx) = mpsc::channel();
        let deadline = Instant::now() + Duration::from_secs(10) + query.decode_budget();
        self.sender
            .try_send((query, reply))
            .map_err(|_| "Studio session closed or busy")?;
        if let Some(wake) = &self.wake {
            wake()
        }
        loop {
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok(answer) => {
                    return serde_json::from_str(&answer?).map_err(|_| {
                        self.uncertain |= writes;
                        UNKNOWN.into()
                    });
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline && !stopped() => {
                    continue;
                }
                Err(_) => {
                    self.uncertain |= writes;
                    return Err(UNKNOWN.into());
                }
            }
        }
    }
    fn explain(&self, reason: &str) -> String {
        let reason = reason
            .replace("studio ai ", "generate with action ")
            .replace("studio fonts ", "fonts with action ")
            .replace("studio tools run", "run_tool")
            .replace("studio tools place", "run_tool with place")
            .replace("studio tools list", "the run_tool definition");
        if reason.starts_with("Needs ") && reason.contains(" credits.") {
            "Not enough credits. Check Plans & credits.".into()
        } else {
            reason
        }
    }
}

impl Editor for Handle {
    fn operations(&mut self, _held: u64) -> (String, bool) {
        (agent_tools::operations(), self.generate)
    }
    fn wait_budget(&mut self) -> &mut Duration {
        &mut self.budget
    }
    fn invoke(
        &mut self,
        args: &[&str],
        body: &str,
        doc: &mut Project,
        stop: &Stop<'_>,
    ) -> Answer<String> {
        if let Some(answer) = crate::templates::agent::answer(args, &self.folder, doc) {
            return answer;
        }
        if let Some(words) = crate::fonts::answer(args, &self.folder, doc) {
            return Ok(words);
        }
        let mut result = self
            .send(args, body, doc, || stop.stopped())
            .map_err(|e| self.explain(&e))?;
        if let ["fonts", "release", ids @ ..] = args {
            doc.release_fonts(ids);
        }
        if let ["fonts", ..] = args {
            return Ok(result["report"].as_str().unwrap_or_default().into());
        }
        if let ["template", ..] = args {
            if result.get("filled").is_none() {
                let words = |key: &str| result[key].as_str().unwrap_or_default().to_owned();
                return Ok([words("report"), words("next")].join("\n").trim().into());
            }
            let words = crate::templates::agent::apply(doc, &result)?;
            self.filled = true;
            return Ok(words);
        }
        if result.get("before").is_some() {
            let applied = agent_tools::apply_draft(doc, &result)?;
            if let (Some(key), Some(clip)) = (
                result["operation"].as_str(),
                applied["selection"][0].as_str(),
            ) {
                self.placements.push((key.to_owned(), clip.to_owned()));
            }
            return Ok(applied.to_string());
        }
        match args {
            ["tools", "run"] if result["status"] == "awaiting_review" => {
                result["next"] =
                    json!("Waiting for review in Chat. Tell the person and do not wait.")
            }
            ["list", ..] | ["models"] => {
                result["next"] =
                    json!("Use describe with a task ID or voices with a connection ID.")
            }
            ["describe", _] => {
                result["submit"] = json!(if parse_task(args[1])?.generates_audio() {
                    "generate takes an array. Charges may apply. Audio is placed after the turn."
                } else {
                    "propose takes an array. Review required before upload."
                })
            }
            ["generate"] => result["next"] = json!("Use wait with the plan ID."),
            ["visual"] => {
                result["run"] = json!(
                    "Use image or video once per request number. For multiple images set count to the requested total. Studio handles per-job limits. Use default quality unless requested."
                );
                result["observe"] = json!(
                    "Use wait with the operation ID until Imported, Partial, Failed or ServiceCheck. Studio tracks ServiceCheck automatically. Never resubmit or ask for approval."
                );
            }
            ["image" | "video" | "observe", _] => {
                if let Some(next) = result["next"].as_str() {
                    result["next"] = json!(self.explain(next));
                }
                if result["state"] == "Failed"
                    && let Some(s) = result["detail"].as_str()
                {
                    result["detail"] = json!(self.explain(s))
                }
            }
            _ => {}
        }
        if let Some(map) = result.as_object_mut()
            && let Some(frames) = map.remove("frames_to_render_with_studio_still")
        {
            map.insert("frames_to_view_with_look".into(), frames);
        }
        Ok(result.to_string())
    }
    fn samples(&self, template: &str) -> Vec<(String, Picture)> {
        crate::templates::agent::samples(&self.folder, template)
    }
    fn notes(&self, saved: &Project) -> Vec<String> {
        crate::fonts::notes(saved, &crate::tools::files(&self.folder))
    }
    fn published(&mut self, saved: &Project, stop: &Stop<'_>) {
        if std::mem::take(&mut self.filled) {
            let _ = self.send(&["template", "filled"], "", saved, || stop.stopped());
        }
        for (key, clip) in std::mem::take(&mut self.placements) {
            let _ = self.send(&["tools", "placed", &key], &clip, saved, || stop.stopped());
        }
    }
    fn asset(&self, doc: &Project, id: &str, seconds: f64) -> Answer<Picture> {
        let asset = doc.asset(id).ok_or("Unknown asset.")?;
        if matches!(asset.media, Media::Audio { .. }) {
            return Err("Sound cannot be looked at.".into());
        }
        if !asset.media.is_playable() {
            return Err("Fonts and documents cannot be looked at.".into());
        }
        let files = crate::tools::files(&self.folder);
        let path = files.asset(asset);
        if path.canonicalize().ok().as_ref() != Some(&path)
            || path.parent() != Some(&files.assets)
            || !path.is_file()
        {
            return Err("Missing or unsafe project asset.".into());
        }
        if matches!(asset.media, Media::Image { .. }) {
            return crate::emotion::jpeg(&path);
        }
        let frame = (seconds * f64::from(doc.fps)) as u32;
        if frame >= asset.media.frames().unwrap_or_default() {
            return Err("Time outside this video.".into());
        }
        let mut source = Project::new("Preview");
        source.fps = doc.fps;
        source.assets = vec![asset.clone()];
        let (_, edits) =
            crate::media_actions::adding(&source, id, None, 0).ok_or("Cannot preview video.")?;
        for edit in edits {
            source.apply(edit).map_err(|_| "Cannot preview video.")?;
        }
        source.settle();
        let tmp = tempfile::tempdir_in(&files.cache).map_err(|_| "Cannot prepare preview.")?;
        let out = tmp.path().join("source.png");
        crate::tools::draw(&std::sync::Arc::new(source), &files, frame, None, &out)
            .map_err(|_| "Cannot draw this picture.")?;
        crate::emotion::jpeg(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_directions_preserve_reasons() {
        let temp = tempfile::tempdir().unwrap();
        let (_, handle) = Bridge::native(temp.path().into(), None, true);
        for source in [
            include_str!("../bridge.rs"),
            include_str!("../managed.rs"),
            include_str!("../mod.rs"),
            include_str!("../jobs.rs"),
            include_str!("../../agent_tools.rs"),
        ] {
            for line in source
                .lines()
                .filter(|s| s.contains("studio ai ") || s.contains("studio tools "))
            {
                let text = handle.explain(line);
                assert!(!text.contains("studio "));
                assert!(text.starts_with(line.split("studio ").next().unwrap()));
                assert!(text.contains("generate") || text.contains("run_tool"));
            }
        }
    }
    #[test]
    fn stopped_requests_expire_before_dispatch() {
        let temp = tempfile::tempdir().unwrap();
        let (bridge, mut handle) = Bridge::native(temp.path().into(), None, true);
        let checks = std::cell::Cell::new(0);
        assert!(
            handle
                .send(&["generate"], "[]", &Project::demo(), || checks.replace(1)
                    > 0)
                .is_err()
        );
        let (query, _) = bridge.pending.try_recv().unwrap();
        assert!(query.draft.unwrap().upgrade().is_none());
    }

    #[test]
    fn lost_reply_blocks_a_second_submission() {
        let temp = tempfile::tempdir().unwrap();
        let (bridge, mut handle) = Bridge::native(temp.path().into(), None, true);
        let doc = Project::demo();
        let ui = std::thread::spawn(move || {
            let (q, reply) = bridge.pending.recv().unwrap();
            assert_eq!(q.args, ["generate"]);
            drop(reply);
            assert!(
                bridge
                    .pending
                    .recv_timeout(Duration::from_millis(100))
                    .is_err()
            );
        });
        assert_eq!(
            handle
                .send(&["generate"], "[]", &doc, || false)
                .unwrap_err(),
            UNKNOWN
        );
        assert!(
            handle
                .send(&["generate"], "[]", &doc, || false)
                .unwrap_err()
                .contains("Do not submit again")
        );
        handle.operations(40000);
        assert_eq!(
            handle.explain("Insufficient credits"),
            "Insufficient credits"
        );
        assert_eq!(
            handle.explain("Needs 500 credits. You have 100 and need 400 more."),
            "Not enough credits. Check Plans & credits."
        );
        drop(handle);
        ui.join().unwrap();
    }

    #[test]
    fn look_uses_only_local_visual_assets() {
        let temp = tempfile::tempdir().unwrap();
        let (_, handle) = Bridge::native(temp.path().into(), None, false);
        let mut doc = Project::demo();
        let assets = temp.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        image::RgbImage::new(32, 32)
            .save(assets.join("one.png"))
            .unwrap();
        doc.assets.push(emotion_project::Asset {
            id: "new".into(),
            file: "one.png".into(),
            name: "One".into(),
            media: Media::Image {
                width: 32,
                height: 32,
            },
        });
        assert_eq!(handle.asset(&doc, "new", 0.).unwrap().mime, "image/jpeg");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(assets.join("one.png"), assets.join("link.png")).unwrap();
            doc.assets.last_mut().unwrap().file = "link.png".into();
            assert!(handle.asset(&doc, "new", 0.).is_err());
        }
        doc.assets.last_mut().unwrap().media = Media::Audio { frames: 5 };
        assert!(
            handle
                .asset(&doc, "new", 0.)
                .err()
                .unwrap()
                .contains("Sound")
        );
    }
}
