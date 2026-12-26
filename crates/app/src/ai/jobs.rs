//! A persisted intent has a single submission boundary. Any process that
//! opens it afterwards can only read status and collect its existing files.
use super::inputs::{Bundle, Input, Source};
use crate::{
    account::{
        cloud::{Job, Quote, Session, checked, credits, key},
        wallet::atomic,
    },
    importer,
    projects::trust_key,
};
use emotion_ai_core::{
    Answer, digest,
    visual::{Intent, Operation, Role},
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
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Record {
    pub key: String,
    pub job: Option<String>,
    pub scope: String,
    pub owner: String,
    pub project: String,
    pub created: u128,
    pub chat: bool,
    pub fingerprint: String,
    pub op: Operation,
    pub phase: Phase,
    pub terms: Option<Quote>,
    pub held: u64,
    pub charged: Option<u64>,
    pub error: Option<String>,
    pub outputs: Vec<Delivery>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    staged: Vec<Asset>,
    pub preview: bool,
    pub placed: Vec<String>,
    /// Only the frozen timeline input that actually supplied the source can be extended.
    #[serde(default)]
    pub source: Option<String>,
}
impl Record {
    pub fn new(ctx: &Context, intent: &Intent, inputs: &[Input], chat: bool) -> Answer<Self> {
        let fingerprint = digest(&serde_json::to_vec(&(intent, inputs)).map_err(|_| BAD)?);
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
            phase: Phase::Preparing,
            terms: None,
            held: 0,
            charged: None,
            error: None,
            outputs: vec![],
            staged: vec![],
            preview: inputs.iter().any(|i| i.preview),
            placed: vec![],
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
    pub fn report(&self) -> Value {
        json!({"operation":self.key,"state":format!("{:?}",self.phase),"detail":self.message(),
            "outputs":if self.phase==Phase::Imported{serde_json::to_value(&self.outputs).unwrap_or_default()}else{json!([])},
            "next":"Use studio tools place only for explicit timeline instructions. Never resubmit on timeout."})
    }
    pub fn message(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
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
        self.held = job.held_credits;
        self.charged = job.charged_credits;
        self.error = None;
        self.save(ctx)
    }
    /// Only the creator holding an unsubmitted record may call this method.
    pub fn create(
        &mut self,
        ctx: &Context,
        intent: &Intent,
        inputs: &[Input],
        preview: Option<&Estimate>,
        progress: impl Fn(&Record),
    ) -> Answer<()> {
        if self.phase != Phase::Preparing || !ctx.valid() {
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
        let estimate = estimate(&ctx.api, intent, materials, Some(&self.key))?;
        if preview.is_some_and(|e| !e.quote.same_terms(&estimate.quote)) {
            return Err(CHANGE.into());
        }
        self.terms = Some(estimate.quote.clone());
        progress(self);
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
        let quote = ctx
            .api
            .quote(&json!({"requestKey":self.key,"request":request}))?;
        if !estimate.quote.same_terms(&quote) {
            return Err(CHANGE.into());
        }
        let submit = json!({"requestKey":self.key,"quoteId":quote.quote_id,"request":request});
        if !ctx.valid() {
            return Err(WRONG.into());
        }
        self.terms = Some(quote);
        self.phase = Phase::Submitted;
        // This synced record, including server, user, project and intent hash,
        // must precede the only POST, even if the process dies during send.
        if let Err(e) = self.save(ctx) {
            self.phase = Phase::Preparing;
            return Err(e);
        }
        progress(self);
        match ctx.api.submit(&submit) {
            Ok(job) => self.update(ctx, &job),
            Err((false, e)) => {
                self.phase = Phase::Failed;
                Err(e)
            }
            Err((true, _)) => Err(WAIT.into()),
        }
    }
    pub fn check(&mut self, ctx: &Context) -> Answer<Vec<Asset>> {
        self.path(ctx)?;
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
        let job = ctx.api.lookup(&self.key, self.job.as_deref())?;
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
            let ext = match (self.op.video(), o.kind.as_str(), o.mime_type.as_str()) {
                (true, "video", "video/mp4") => "mp4",
                (false, "image", "image/png") => "png",
                (false, "image", "image/jpeg") => "jpg",
                _ => return Err(BAD.into()),
            };
            let path = dir.path().join(format!(
                "Emotion {} {}.{}",
                if self.op.video() { "video" } else { "image" },
                i + 1,
                ext
            ));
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
                    (self.op.video(), asset.media),
                    (true, Media::Video { .. }) | (false, Media::Image { .. })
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
        "preflight":true,"plannedAssets":bundle.files});
    if let Some(key) = key {
        data["requestKey"] = key.into();
    }
    let quote = api.quote(&data)?;
    Ok(Estimate { quote, bundle })
}
fn request(intent: &Intent, assets: Vec<Value>, audio: bool) -> Value {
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
