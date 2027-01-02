//! Recover existing files by key. A live narration may resume admission on the
//! original key only after verified absence and a fresh check of the same terms.
use super::inputs::{Bundle, Input, Source};
use crate::{
    account::{
        cloud::{Admission, Job, Quote, Session, checked, credits, key},
        wallet::atomic,
    },
    importer,
    projects::trust_key,
    services::vault::Submission,
};
use emotion_ai_core::{
    Answer, digest,
    visual::{Intent, Operation, Pin, Role},
};
use emotion_library::Library;
use emotion_project::{Asset, Files, Media, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const STORAGE: &str = "Couldn’t read the generation record. Check app storage before continuing.";
const WRONG: &str = "This result belongs to another project or account.";
const BAD: &str = "Couldn’t verify the output. Check the existing job again.";
pub const WAIT: &str = "Waiting for the server to confirm the original request.";
const REATTACH: &str = "A reference is invalid or expired. Reattach it to check the new price.";
const CHANGE: &str = "The price, quality or refund policy changed. Review a new quote.";

#[derive(Clone)]
pub struct Context {
    pub api: Arc<Session>,
    pub root: PathBuf,
    pub owner: String,
    pub project: String,
    pub library: Library,
    pub doc: Arc<Project>,
    pub files: Arc<Files>,
}
impl Context {
    fn valid(&self) -> bool {
        trust_key(&self.library, &self.project).as_deref() == Some(&self.owner)
    }
    pub fn records(&self) -> Answer<Vec<Record>> {
        if !self.valid() {
            return Err(WRONG.into());
        }
        let mut rows = vec![];
        std::fs::create_dir_all(&self.root).map_err(|_| STORAGE)?;
        for file in std::fs::read_dir(&self.root).map_err(|_| STORAGE)? {
            let path = file.map_err(|_| STORAGE)?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let row: Record = serde_json::from_slice(&std::fs::read(&path).map_err(|_| STORAGE)?)
                .map_err(|_| STORAGE)?;
            if row.path(self)? != path {
                return Err(WRONG.into());
            }
            rows.push(row);
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.created));
        Ok(rows)
    }
    pub fn materials(&self, inputs: &[Input]) -> Answer<Bundle> {
        if !self.valid() {
            return Err(WRONG.into());
        }
        Bundle::prepare(&self.doc, &self.files, &self.project, inputs)
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Submitted,
    Queued,
    Running,
    Review,
    Ready,
    Imported,
    Failed,
}
impl Phase {
    pub fn poll(self) -> bool {
        matches!(
            self,
            Self::Submitted | Self::Queued | Self::Running | Self::Review | Self::Ready
        )
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Delivery {
    pub index: usize,
    pub media: String,
    pub extension_mode: Option<String>,
    pub source_duration_ms: Option<u32>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlacementGrant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_clip: Option<String>,
    pub media: String,
    pub before: String,
    pub after: String,
}

/// A Chat operation may span several separately billed single-image jobs.
/// This link is for display and lookup only. It never authorizes new work.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ImageBatch {
    pub root: String,
    pub number: u32,
    pub total: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Record {
    pub key: String,
    pub job: Option<String>,
    pub scope: String,
    pub owner: String,
    pub project: String,
    pub created: u128,
    pub chat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<ImageBatch>,
    pub fingerprint: String,
    pub op: Operation,
    pub phase: Phase,
    #[serde(default)]
    pub missing: bool,
    /// Kept across lookup failures. Only missing + reattach permits user repair.
    #[serde(default)]
    pub reattach: bool,
    pub terms: Option<Quote>,
    pub held: u64,
    pub charged: Option<u64>,
    pub error: Option<String>,
    pub outputs: Vec<Delivery>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    staged: Vec<Asset>,
    pub preview: bool,
    pub placed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_placement: Option<PlacementGrant>,
    /// Only the frozen timeline input that actually supplied the source can be extended.
    #[serde(default)]
    pub source: Option<String>,
}
impl Record {
    pub fn fingerprint(intent: &Intent, inputs: &[Input]) -> Answer<String> {
        Ok(digest(
            &serde_json::to_vec(&(intent, inputs)).map_err(|_| BAD)?,
        ))
    }
    pub fn new(ctx: &Context, intent: &Intent, inputs: &[Input], chat: bool) -> Answer<Self> {
        let fingerprint = Self::fingerprint(intent, inputs)?;
        Ok(Self {
            key: key(),
            job: None,
            scope: ctx.api.scope.clone(),
            owner: ctx.owner.clone(),
            project: ctx.project.clone(),
            created: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            fingerprint,
            op: intent.capability,
            chat,
            batch: None,
            phase: Phase::Preparing,
            missing: false,
            reattach: false,
            terms: None,
            held: 0,
            charged: None,
            error: None,
            outputs: vec![],
            staged: vec![],
            preview: inputs.iter().any(|i| i.preview),
            placed: vec![],
            pending_placement: None,
            source: inputs.iter().find_map(|i| match &i.source {
                Source::Timeline(t) if i.role == Role::Source => {
                    Some(digest(&serde_json::to_vec(t).ok()?))
                }
                _ => None,
            }),
        })
    }
    fn path(&self, ctx: &Context) -> Answer<PathBuf> {
        if self.scope != ctx.api.scope || self.owner != ctx.owner || self.project != ctx.project {
            return Err(WRONG.into());
        }
        Ok(ctx.root.join(format!("{}.json", checked(&self.key)?)))
    }
    pub fn save(&self, ctx: &Context) -> Answer<()> {
        atomic(&self.path(ctx)?, self)
    }
    pub fn agent_speech(&self) -> bool {
        self.chat && self.op == Operation::Speech
    }
    pub fn chat_key(&self) -> &str {
        self.batch.as_ref().map_or(&self.key, |b| &b.root)
    }
    pub fn report(&self) -> Value {
        // Keep the journal's Review variant compatible with existing installs.
        let (state, next) = match self.phase {
            Phase::Submitted if self.agent_speech() => (
                "Submitted".into(),
                "Studio handles speech recovery. Never resubmit or request approval.",
            ),
            Phase::Review => (
                "ServiceCheck".into(),
                "The service is checking an uncertain result. Studio tracks it automatically. Stop waiting. Never resubmit or ask the user to approve.",
            ),
            Phase::Imported => (
                "Imported".into(),
                "Saved in project Media. For a video edit, arrange these assets as clips. Use studio tools place for a specific requested placement. Never resubmit.",
            ),
            Phase::Failed => ("Failed".into(), "Report the failure. Never resubmit."),
            phase if self.missing || self.error.is_some() && phase != Phase::Submitted => (
                format!("{phase:?}"),
                "Report the issue. Only the user can recover the original request. Never resubmit.",
            ),
            phase => (
                format!("{phase:?}"),
                "Wait for this operation. Studio saves results to Media automatically. Never resubmit or ask for approval.",
            ),
        };
        json!({"operation":self.key,"state":state,"detail":self.message(),"approvalRequired":false,
            "outputs":if self.phase==Phase::Imported{serde_json::to_value(&self.outputs).unwrap_or_default()}else{json!([])},
            "next":next})
    }
    pub fn message(&self) -> String {
        if self.agent_speech() && self.missing {
            return "The service has not confirmed this narration.".into();
        }
        if self.reattach && self.missing && self.error.is_none() {
            return REATTACH.into();
        }
        if self.missing && self.error.is_none() {
            return "No job found. Check again or send the original request once.".into();
        }
        if let Some(e) = &self.error {
            if self.chat && e == CHANGE {
                return "Generation stopped because the terms changed.".into();
            }
            if self.chat && e.starts_with("Needs ") && e.contains(" credits.") {
                return "Not enough credits to generate. Check Plans & credits.".into();
            }
            return e.clone();
        }
        if self.chat {
            return match self.phase {
                Phase::Preparing => "Preparing…",
                Phase::Submitted => WAIT,
                Phase::Queued => "Queued…",
                Phase::Running => "Generating…",
                Phase::Review => "Checking with the service. No action needed.",
                Phase::Ready => "Saving to Media…",
                Phase::Imported => "Saved to Media",
                Phase::Failed => "Generation failed",
            }
            .into();
        }
        match self.phase {
            Phase::Preparing => "Checking options and credits…".into(),
            Phase::Submitted => WAIT.into(),
            Phase::Queued => format!("Queued. {} credits held.", credits(self.held)),
            Phase::Running => format!("Generating. {} credits held.", credits(self.held)),
            Phase::Review => format!(
                "Under review. {} credits held. Don’t submit again.",
                credits(self.held)
            ),
            Phase::Ready => "Saving to Media…".into(),
            Phase::Imported | Phase::Failed => {
                let state = if self.phase == Phase::Imported {
                    "Saved to Media"
                } else {
                    "Generation failed"
                };
                if let Some(charged) = self.charged {
                    format!(
                        "{state}. {} credits charged, {} released.",
                        credits(charged),
                        credits(self.held.saturating_sub(charged))
                    )
                } else {
                    state.into()
                }
            }
        }
    }
    fn update(&mut self, ctx: &Context, job: &Job) -> Answer<()> {
        checked(&job.id)?;
        if self.job.as_ref().is_some_and(|v| v != &job.id) || json!(self.op) != job.capability {
            return Err(BAD.into());
        }
        self.phase = match job.status.as_str() {
            "queued" => Phase::Queued,
            "running" => Phase::Running,
            "failed" => Phase::Failed,
            "succeeded" => Phase::Ready,
            "needs_review" => Phase::Review,
            _ => return Err(BAD.into()),
        };
        self.job = Some(job.id.clone());
        self.missing = false;
        self.reattach = false;
        self.held = job.held_credits;
        self.charged = job.charged_credits;
        self.error = None;
        self.save(ctx)?;
        self.copy(ctx)?.discard();
        Ok(())
    }
    fn copy(&self, ctx: &Context) -> Answer<Submission> {
        self.path(ctx)?;
        Ok(Submission::new(
            ctx.root.join(format!("submission-{}", self.key)),
        ))
    }
    fn saved_request(&self, ctx: &Context) -> Answer<Value> {
        let saved: Value = serde_json::from_str(&self.copy(ctx)?.read().map_err(|_| STORAGE)?)
            .map_err(|_| STORAGE)?;
        if saved["capability"] != json!(self.op) {
            return Err(BAD.into());
        }
        Ok(saved)
    }
    /// Restore the original options without the server's rejected asset IDs.
    /// The user must pick local files again. Opening the form sends nothing.
    pub fn repair_intent(&self, ctx: &Context) -> Answer<Intent> {
        if !self.reattach
            || !self.missing
            || self.phase != Phase::Submitted
            || self.job.is_some()
            || !ctx.valid()
        {
            return Err(WRONG.into());
        }
        let mut saved = self.saved_request(ctx)?;
        let options = saved["input"].as_object_mut().ok_or(BAD)?;
        options.remove("includeAudio");
        let assets = options.remove("assets").ok_or(BAD)?;
        let pins = assets
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or(BAD)?
            .iter()
            .enumerate()
            .map(|(i, a)| {
                Ok(Pin {
                    reference: i + 1,
                    role: serde_json::from_value(a["role"].clone()).map_err(|_| BAD)?,
                })
            })
            .collect::<Answer<Vec<_>>>()?;
        options.insert("capability".into(), json!(self.op));
        options.insert("references".into(), json!(pins));
        serde_json::from_value(saved["input"].take()).map_err(|_| BAD.into())
    }
    fn invalid_asset(&mut self, ctx: &Context) -> Answer<()> {
        self.reattach = true;
        self.missing = false;
        self.error = None;
        self.save(ctx)?;
        if let Some(job) = ctx.api.lookup(&self.key, None)? {
            return self.update(ctx, &job);
        }
        self.missing = true;
        self.save(ctx)?;
        Err(REATTACH.into())
    }
    /// Create once, or repair a missing upload using an explicit priced review.
    pub fn create(
        &mut self,
        ctx: &Context,
        intent: &Intent,
        inputs: &[Input],
        preview: Option<&Estimate>,
        progress: impl Fn(&Record),
    ) -> Answer<()> {
        self.path(ctx)?;
        let repair = self.reattach;
        if repair {
            if preview.is_none()
                || inputs.is_empty()
                || self.repair_intent(ctx)? != *intent
                || inputs.len() != intent.references.len()
                || inputs
                    .iter()
                    .zip(&intent.references)
                    .any(|(v, p)| v.role != p.role)
            {
                return Err("Reattach the references and review the price first.".into());
            }
            self.missing = false;
            self.error = None;
            self.save(ctx)?;
            if let Some(job) = ctx.api.lookup(&self.key, None)? {
                return self.update(ctx, &job);
            }
        } else if self.phase != Phase::Preparing || !ctx.valid() {
            return Err(WRONG.into());
        }
        let materials = if let Some(e) = preview {
            for input in inputs {
                input.verify(&ctx.doc, &ctx.files, &ctx.project)?;
            }
            e.bundle.clone()
        } else {
            Arc::new(ctx.materials(inputs)?)
        };
        // No files or manual preview for agent narration. The binding quote
        // covers the complete text and voice, so no preflight round trip.
        let direct = self.agent_speech()
            && preview.is_none()
            && inputs.is_empty()
            && materials.files.is_empty();
        let estimate = if direct {
            let quote = ctx
                .api
                .quote(&json!({"requestKey":self.key,"request":request(intent,vec![],false)}))?;
            Estimate {
                quote,
                bundle: materials,
            }
        } else {
            estimate(&ctx.api, intent, materials, Some(&self.key))?
        };
        if preview.is_some_and(|e| !e.quote.same_terms(&estimate.quote))
            || !repair
                && self.batch.as_ref().is_some_and(|b| b.number > 1)
                && !self
                    .terms
                    .as_ref()
                    .is_some_and(|q| q.same_terms(&estimate.quote))
        {
            return Err(CHANGE.into());
        }
        if !repair {
            self.terms = Some(estimate.quote.clone());
            progress(self);
        }
        let mut assets = vec![];
        for item in &estimate.bundle.files {
            if !ctx.valid()
                || item.path.is_symlink()
                || emotion_library::fingerprint(&item.path).map_err(|_| BAD)? != item.hash
            {
                return Err(BAD.into());
            }
            let id = ctx
                .api
                .upload(&item.path, item.mime_type, item.size_bytes)?;
            assets.push(json!({"role":item.role,"assetId":id}));
        }
        let request = request(
            intent,
            assets,
            estimate.bundle.files.iter().any(|f| f.has_audio),
        );
        let quote = if direct {
            estimate.quote.clone()
        } else {
            match ctx
                .api
                .quote_assets(&json!({"requestKey":self.key,"request":request}))?
            {
                Admission::Accepted(q) => q,
                Admission::InvalidAsset if repair => return self.invalid_asset(ctx),
                Admission::InvalidAsset => return Err(REATTACH.into()),
            }
        };
        if repair && let Some(job) = ctx.api.lookup(&self.key, None)? {
            return self.update(ctx, &job);
        }
        if !estimate.quote.same_terms(&quote) {
            return Err(CHANGE.into());
        }
        let submit = json!({"requestKey":self.key,"quoteId":quote.quote_id,"request":request});
        if !ctx.valid() {
            return Err(WRONG.into());
        }
        let copy = self.copy(ctx)?;
        copy.save(&submit["request"].to_string())
            .map_err(|_| STORAGE)?;
        if repair {
            // The first key represents the whole Chat request on replay. Its
            // encrypted submission contains only the first single-image job.
            let mut original = intent.clone();
            if let Some(b) = &self.batch
                && b.root == self.key
            {
                original.count = Some(b.total);
            }
            let fingerprint = Self::fingerprint(&original, inputs)?;
            // A manually replaced material cannot inherit a Chat placement grant.
            if self.fingerprint != fingerprint {
                self.chat = false;
                self.source = None;
                self.fingerprint = fingerprint;
                self.preview = inputs.iter().any(|i| i.preview);
            }
            self.reattach = false;
        }
        self.terms = Some(quote);
        self.phase = Phase::Submitted;
        // This synced record, including server, user, project and intent hash,
        // must precede the first POST, even if the process dies during send.
        if let Err(e) = self.save(ctx) {
            if !repair {
                self.phase = Phase::Preparing;
                copy.discard();
            }
            return Err(e);
        }
        progress(self);
        self.send(ctx, &submit)
    }
    fn send(&mut self, ctx: &Context, submit: &Value) -> Answer<()> {
        match ctx.api.submit(submit) {
            Ok(Admission::Accepted(job)) => self.update(ctx, &job),
            Ok(Admission::InvalidAsset) if submit["request"]["input"]["assets"].is_array() => {
                self.invalid_asset(ctx)
            }
            Ok(Admission::InvalidAsset) => Err(BAD.into()),
            Err((false, e)) => {
                // The original request could have arrived during reattachment.
                if let Some(job) = ctx.api.lookup(&self.key, None)? {
                    return self.update(ctx, &job);
                }
                self.phase = Phase::Failed;
                self.error = Some(e.clone());
                self.save(ctx)?;
                self.copy(ctx)?.discard();
                Err(e)
            }
            Err((true, _)) => Err(WAIT.into()),
        }
    }
    // Manual recovery or live narration only. Repeat a fresh lookup immediately
    // before quoting the original request. A late acceptance wins the race.
    pub fn send_missing(&mut self, ctx: &Context) -> Answer<()> {
        self.path(ctx)?;
        if self.reattach
            || !self.missing
            || self.phase != Phase::Submitted
            || self.job.is_some()
            || !ctx.valid()
        {
            return Err(WRONG.into());
        }
        self.missing = false;
        self.error = None;
        self.save(ctx)?;
        if let Some(job) = ctx.api.lookup(&self.key, None)? {
            return self.update(ctx, &job);
        }
        let request = self.saved_request(ctx)?;
        let quote = match ctx
            .api
            .quote_assets(&json!({"requestKey":self.key,"request":request}))?
        {
            Admission::Accepted(q) => q,
            Admission::InvalidAsset if request["input"]["assets"].is_array() => {
                return self.invalid_asset(ctx);
            }
            Admission::InvalidAsset => return Err(BAD.into()),
        };
        if !self.terms.as_ref().is_some_and(|q| q.same_terms(&quote)) {
            self.phase = Phase::Failed;
            self.error = Some(CHANGE.into());
            self.save(ctx)?;
            self.copy(ctx)?.discard();
            return Err(CHANGE.into());
        }
        if !ctx.valid() {
            return Err(WRONG.into());
        }
        let submit = json!({"request":request,"requestKey":self.key,"quoteId":quote.quote_id});
        self.terms = Some(quote);
        self.save(ctx)?;
        self.send(ctx, &submit)
    }
    pub fn check(&mut self, ctx: &Context) -> Answer<Vec<Asset>> {
        self.path(ctx)?;
        let confirm_absence = self.agent_speech() && self.missing && self.job.is_none();
        self.missing = false;
        if !ctx.valid() || !self.phase.poll() {
            return Err(WRONG.into());
        }
        // If the process stopped between copying and registering a file, finish
        // from the verified original. Remote results may have expired by now.
        if self.phase == Phase::Ready
            && !self.staged.is_empty()
            && self.staged.len() == self.outputs.len()
            && !ctx.files.assets.is_symlink()
            && self
                .staged
                .iter()
                .zip(&self.outputs)
                .all(|(asset, output)| {
                    let file = ctx.files.asset(asset);
                    asset.id == output.media
                        && file.parent() == Some(&ctx.files.assets)
                        && !file.is_symlink()
                        && emotion_library::fingerprint(&file).ok().as_ref() == Some(&asset.id)
                })
        {
            self.error = None;
            return Ok(self.staged.clone());
        }
        let Some(job) = ctx.api.lookup(&self.key, self.job.as_deref())? else {
            if self.phase == Phase::Submitted
                && self.terms.is_some()
                && self.copy(ctx)?.read().is_ok()
            {
                // The live retry path clears missing before each attempt.
                // Two authenticated not-found results without a POST between
                // them retire an exhausted or legacy request, never replay it.
                if confirm_absence {
                    self.phase = Phase::Failed;
                    self.charged = Some(0);
                    self.error = Some("The service did not accept this narration.".into());
                    self.save(ctx)?;
                    self.copy(ctx)?.discard();
                    return Ok(vec![]);
                }
                self.missing = true;
                self.error = None;
                self.save(ctx)?;
                return Err(self.message());
            }
            return Err("Job not found. Check the original request again.".into());
        };
        self.update(ctx, &job)?;
        if self.phase != Phase::Ready {
            return Ok(vec![]);
        }
        let dir = tempfile::tempdir().map_err(|_| STORAGE)?;
        if job.outputs.is_empty() || job.outputs.len() > 16 {
            return Err(BAD.into());
        }
        if let Some(url) = &job.result_url {
            ctx.api.verify_result(&job.id, 0, url)?;
        }
        let mut files = vec![];
        let mut outputs = vec![];
        for (i, o) in job.outputs.iter().enumerate() {
            if o.index != i
                || (self.op == Operation::Extend
                    && !matches!(o.extension_mode.as_deref(), Some("tail" | "full")))
            {
                return Err(BAD.into());
            }
            let ext = match (self.op, o.kind.as_str(), o.mime_type.as_str()) {
                (Operation::Speech, "audio", "audio/wav") if job.outputs.len() == 1 => "wav",
                (op, "video", "video/mp4") if op.video() => "mp4",
                (Operation::Image | Operation::EditImage, "image", "image/png") => "png",
                (Operation::Image | Operation::EditImage, "image", "image/jpeg") => "jpg",
                _ => return Err(BAD.into()),
            };
            let number = self.batch.as_ref().map_or(i + 1, |b| b.number as usize);
            let path = dir
                .path()
                .join(format!("Emotion {} {number}.{ext}", o.kind));
            ctx.api.download(&job.id, o, &path)?;
            verify(&path, ext)?;
            if !ctx.valid() || ctx.files.assets.is_symlink() {
                return Err(WRONG.into());
            }
            let asset = importer::import(&ctx.library, &ctx.project, ctx.doc.fps, &path, None)
                .map_err(|_| "Couldn’t import the download. Check disk space and permissions.")?;
            let file = ctx.files.asset(&asset);
            if file.is_symlink()
                || emotion_library::fingerprint(&file).map_err(|_| BAD)? != asset.id
                || !matches!(
                    (ext, asset.media),
                    ("mp4", Media::Video { .. })
                        | ("jpg" | "png", Media::Image { .. })
                        | ("wav", Media::Audio { .. })
                )
            {
                return Err(BAD.into());
            }
            outputs.push(Delivery {
                index: i,
                media: asset.id.clone(),
                extension_mode: o.extension_mode.clone(),
                source_duration_ms: o.source_duration_ms,
            });
            files.push(asset);
        }
        self.outputs = outputs;
        self.staged = files.clone();
        self.save(ctx)?;
        Ok(files)
    }
}
fn verify(path: &Path, ext: &str) -> Answer<()> {
    use std::io::Read;
    let mut head = [0; 12];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|_| BAD)?;
    if match ext {
        "wav" => &head[..4] == b"RIFF" && &head[8..12] == b"WAVE",
        "mp4" => &head[4..8] == b"ftyp",
        "png" => head.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" => head.starts_with(b"\xff\xd8\xff"),
        _ => false,
    } {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
pub struct Estimate {
    pub quote: Quote,
    pub bundle: Arc<Bundle>,
}
pub fn estimate(
    api: &Session,
    intent: &Intent,
    bundle: Arc<Bundle>,
    key: Option<&str>,
) -> Answer<Estimate> {
    let mut data = json!({"request":request(intent,vec![],bundle.files.iter().any(|f|f.has_audio)),
        "preflight":true});
    if intent.capability != Operation::Speech {
        data["plannedAssets"] = json!(bundle.files);
    }
    if let Some(key) = key {
        data["requestKey"] = key.into();
    }
    let quote = api.quote(&data)?;
    Ok(Estimate { quote, bundle })
}
fn request(intent: &Intent, assets: Vec<Value>, audio: bool) -> Value {
    if intent.capability == Operation::Speech {
        return json!({"capability":intent.capability,"input":{"text":intent.prompt,"voice":intent.voice}});
    }
    let mut input = json!(intent);
    let obj = input
        .as_object_mut()
        .expect("serialized intent is an object");
    obj.remove("capability");
    obj.remove("references");
    if !assets.is_empty() {
        input["assets"] = assets.into();
    }
    if intent.capability.video() {
        input["includeAudio"] = audio.into();
    }
    json!({"capability":intent.capability,"input":input})
}
