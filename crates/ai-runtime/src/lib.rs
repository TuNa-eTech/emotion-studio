//! The UI owns this single-writer journal, including reservations for agent generation.
use emotion_ai_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Review,
    Queued,
    Running,
    Ready,
    Partial,
    Failed,
    Cancelled,
    Unknown,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ResultInfo {
    pub file: String,
    pub checksum: String,
    pub duration_ms: u32,
    pub text: String,
    pub captions: String,
    pub request_id: String,
    pub usage: BTreeMap<String, u64>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    pub plan: u64,
    pub project: String,
    pub request: Request,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    pub source: String,
    pub fingerprint: String,
    pub state: State,
    pub reason: String,
    pub output: Option<ResultInfo>,
    pub submitted: bool,
    /// Unix seconds for reservation, dispatch or local reuse. Old journals have no date.
    #[serde(default)]
    pub activity_at: Option<u64>,
    pub reused: Option<u64>,
}
fn now() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs())
}
impl Job {
    pub fn connection(&self) -> &str {
        &self.request.target.connection
    }
    pub fn active(&self) -> bool {
        matches!(self.state, State::Queued | State::Running)
    }
    pub fn reserved(&self) -> bool {
        self.submitted || self.state == State::Queued
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Data {
    pub config: Config,
    pub jobs: Vec<Job>,
}
fn fingerprint(request: &Request, source: &str, revision: &str) -> Answer<String> {
    // Repositioning identical media does not change what is sent to the provider.
    let bytes = serde_json::to_vec(&(
        &request.target,
        &request.input,
        request.capability,
        source,
        revision,
    ))
    .map_err(|_| "Invalid step")?;
    Ok(digest(&bytes))
}

impl Data {
    pub fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }
    fn job_mut(&mut self, id: u64) -> Answer<&mut Job> {
        self.jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or("No such job".into())
    }
    pub fn counts(&self, account: &str, project: &str) -> (usize, usize) {
        let used = || self.jobs.iter().filter(|j| j.reserved());
        (
            used().filter(|j| j.connection() == account).count(),
            used().filter(|j| j.project == project).count(),
        )
    }
    pub fn propose(&mut self, project: &str, requests: Vec<(Request, String)>) -> Answer<u64> {
        if self
            .jobs
            .iter()
            .filter(|j| j.state == State::Review)
            .count()
            + requests.len()
            > 128
        {
            return Err("Submit 1–32 steps. Review or dismiss pending plans first.".into());
        }
        self.append_plan(project, requests)
    }

    fn append_plan(&mut self, project: &str, requests: Vec<(Request, String)>) -> Answer<u64> {
        if !(1..=32).contains(&requests.len()) {
            return Err("Submit 1–32 steps.".into());
        }
        let plan = self.jobs.last().map_or(1, |j| j.id + 1);
        let mut jobs = vec![];
        for (n, (req, source)) in requests.into_iter().enumerate() {
            if req.after.is_some_and(|i| i >= n) {
                return Err("after must refer to an earlier zero-based step".into());
            }
            let (request, revision) = self.config.resolve(project, req)?;
            let fingerprint = fingerprint(&request, &source, &revision)?;
            jobs.push(Job {
                id: plan + n as u64,
                plan,
                project: project.into(),
                request,
                revision,
                operation: None,
                source,
                fingerprint,
                state: State::Review,
                reason: String::new(),
                output: None,
                submitted: false,
                activity_at: None,
                reused: None,
            });
        }
        self.jobs.extend(jobs);
        Ok(plan)
    }

    /// Only the newly submitted text-to-audio batch can reserve requests here.
    /// Never release existing drafts or upload project files through this path.
    pub fn generate(&mut self, project: &str, requests: Vec<(Request, String)>) -> Answer<u64> {
        for (r, source) in &requests {
            if !r.capability.generates_audio() || !source.is_empty() {
                return Err("Use studio ai propose for file uploads.".into());
            }
            r.validate()?;
        }
        self.reserve_new(project, requests)
    }

    /// The desktop verifies the selected project recordings before calling this.
    pub fn process_recordings(
        &mut self,
        project: &str,
        requests: Vec<(Request, String)>,
    ) -> Answer<u64> {
        for (r, source) in &requests {
            if !matches!(r.capability, Task::Transcribe | Task::Align) || source.is_empty() {
                return Err("Submit recording tasks separately from generated audio.".into());
            }
            r.validate()?;
        }
        self.reserve_new(project, requests)
    }

    fn reserve_new(&mut self, project: &str, requests: Vec<(Request, String)>) -> Answer<u64> {
        let start = self.jobs.len();
        let plan = self.append_plan(project, requests)?;
        let result = self.reserve_generation(project, plan, start);
        if result.is_err() {
            self.jobs.truncate(start);
        }
        result.map(|()| plan)
    }

    fn reserve_generation(&mut self, project: &str, plan: u64, start: usize) -> Answer<()> {
        for i in start..self.jobs.len() {
            let job = &self.jobs[i];
            if job.request.fresh {
                continue;
            }
            let previous = self.jobs[..start].iter().rev().find(|j| {
                j.project == project
                    && j.fingerprint == job.fingerprint
                    && (j.active() || matches!(j.state, State::Unknown | State::Ready))
            });
            if let Some(original) = previous {
                if original.state != State::Ready {
                    return Err(format!(
                        "Matching plan {} is {:?}. Check its status before requesting a fresh take.",
                        original.plan, original.state
                    ));
                }
                self.reuse(project, job.id, original.id)?;
            }
        }
        if self.jobs[start..].iter().any(|j| j.state == State::Review) {
            self.approve(project, plan, None)?;
        }
        Ok(())
    }
    /// A batch is eligible for automatic placement only once all its jobs
    /// finish successfully. Keep partial output available for manual recovery.
    pub fn generation_ready(&self, project: &str, plan: u64) -> Option<bool> {
        let mut jobs = self
            .jobs
            .iter()
            .filter(|j| j.project == project && j.plan == plan)
            .peekable();
        jobs.peek()?;
        let mut ready = true;
        for j in jobs {
            if j.active() || j.state == State::Review {
                return None;
            }
            ready &= j.state == State::Ready;
        }
        Some(ready)
    }

    pub fn approve(&mut self, project: &str, plan: u64, one: Option<u64>) -> Answer<()> {
        let mut reservations = BTreeMap::<String, usize>::new();
        let mut ids = vec![];
        for job in self.jobs.iter().filter(|j| {
            j.project == project
                && j.plan == plan
                && j.state == State::Review
                && one.is_none_or(|id| id == j.id)
        }) {
            self.check_target(job)?;
            let (used, project_used) = self.counts(job.connection(), project);
            let limit = self.config.account(job.connection()).unwrap().request_limit as usize;
            let extra = reservations.entry(job.connection().into()).or_default();
            *extra += 1;
            let project_limit = self.config.project_limit as usize;
            if (limit != 0 && used + *extra > limit)
                || (project_limit != 0 && project_used + ids.len() + 1 > project_limit)
            {
                return Err("Request budget exceeded. Review usage and limits.".into());
            }
            ids.push(job.id);
        }
        if ids.is_empty() {
            return Err("Nothing pending for this project".into());
        }
        for id in ids {
            let job = self.job_mut(id)?;
            job.activity_at = now();
            job.state = State::Queued
        }
        Ok(())
    }
    fn check_target(&self, j: &Job) -> Answer<()> {
        let (_, rev) = self.config.resolve(&j.project, j.request.clone())?;
        if fingerprint(&j.request, &j.source, &j.revision)? != j.fingerprint {
            return Err("Request changed. Propose a new plan.".into());
        }
        if rev != j.revision {
            return Err("Account changed. Propose a new plan.".into());
        }
        Ok(())
    }
    pub fn cancel(&mut self, project: &str, id: u64) -> Answer<()> {
        let job = self.job_mut(id)?;
        if job.project != project || !matches!(job.state, State::Review | State::Queued) {
            return Err("Only pending requests can be cancelled.".into());
        }
        job.state = State::Cancelled;
        Ok(())
    }
    fn candidate(&self, project: &str, managed_busy: bool) -> Option<u64> {
        let running: BTreeSet<_> = self
            .jobs
            .iter()
            .filter(|j| j.state == State::Running)
            .map(|j| j.connection().to_owned())
            .collect();
        if running.len() >= 3 {
            return None;
        }

        for j in &self.jobs {
            if j.project != project
                || j.state != State::Queued
                || running.contains(j.connection())
                || (managed_busy && j.connection() == EMOTION)
            {
                continue;
            }
            if let Some(i) = j.request.after
                && self
                    .job(j.plan + i as u64)
                    .is_some_and(|x| x.active() || x.state == State::Review)
            {
                continue;
            }
            return Some(j.id);
        }
        None
    }
    /// Only the live job can resume admission. Restored jobs are lookup-only.
    pub fn can_resume_speech(&self, job: &Job) -> bool {
        job.connection() == EMOTION
            && job.state == State::Running
            && job.operation.is_some()
            && self.dispatch_check(job).is_ok()
    }

    fn dispatch_check(&self, j: &Job) -> Answer<()> {
        self.check_target(j)?;
        // A batch may contain independent lines without "after" links. Do not
        // multiply holds if the service cannot deliver even the first line.
        if j.connection() == EMOTION
            && self.jobs.iter().any(|other| {
                other.plan == j.plan
                    && other.project == j.project
                    && other.connection() == EMOTION
                    && matches!(other.state, State::Unknown | State::Failed)
            })
        {
            return Err("Speech batch stopped after an earlier service failure.".into());
        }
        if let Some(i) = j.request.after
            && !self
                .job(j.plan + i as u64)
                .is_some_and(|x| x.state == State::Ready)
        {
            return Err("Prerequisite did not finish".into());
        }
        let (account_used, project_used) = self.counts(j.connection(), &j.project);
        let limit = self
            .config
            .account(j.connection())
            .ok_or("Missing account")?
            .request_limit;
        if (limit != 0 && account_used > limit as usize)
            || (self.config.project_limit != 0 && project_used > self.config.project_limit as usize)
        {
            return Err("Request cap changed. Review limits and propose a new plan.".into());
        }
        Ok(())
    }
    pub fn next(&mut self, project: &str) -> Option<Job> {
        self.next_available(project, false)
    }
    fn next_available(&mut self, project: &str, managed_busy: bool) -> Option<Job> {
        let id = self.candidate(project, managed_busy)?;
        let reason = self.dispatch_check(self.job(id)?).err();
        let j = self.job_mut(id).ok()?;
        if let Some(reason) = reason {
            j.state = State::Failed;
            j.reason = reason
        } else {
            j.state = State::Running;
            j.submitted = true;
            j.activity_at = now();
        }
        Some(j.clone())
    }
    pub fn failed_before_send(&mut self, id: u64, reason: String) -> Answer<()> {
        let j = self.job_mut(id)?;
        if j.state != State::Running {
            return Err("Stale job result".into());
        }
        j.submitted = false;
        j.state = State::Failed;
        j.reason = reason;
        Ok(())
    }
    /// A final service failure with a zero charge can also retire an older
    /// uncertain operation. Never infer this from a network error or timeout.
    pub fn speech_declined(&mut self, id: u64, key: &str, accepted: bool) -> Answer<()> {
        let job = self.job_mut(id)?;
        if job.connection() != EMOTION
            || job.operation.as_deref() != Some(key)
            || !matches!(job.state, State::Running | State::Unknown)
        {
            return Err("Stale speech failure.".into());
        }
        job.submitted = accepted;
        job.state = State::Failed;
        job.reason = "No audio delivered. No credits charged.".into();
        Ok(())
    }

    /// A lookup of the original operation can resolve an interrupted request.
    pub fn finish_speech(&mut self, id: u64, result: Answer<ResultInfo>) -> Answer<()> {
        let j = self.job_mut(id)?;
        if j.connection() != EMOTION
            || j.operation.is_none()
            || result
                .as_ref()
                .is_ok_and(|o| Some(&o.request_id) != j.operation.as_ref())
        {
            return Err("Mismatched speech result.".into());
        }
        if j.state == State::Unknown && result.is_ok() {
            j.state = State::Running;
            j.reason.clear();
        }
        self.complete(id, result)
    }
    pub fn complete(&mut self, id: u64, result: Answer<ResultInfo>) -> Answer<()> {
        let j = self.job_mut(id)?;
        if j.state != State::Running {
            return Err("Stale job result".into());
        }
        match result {
            Ok(output) => {
                if (j.request.input.timing || j.request.capability == Task::Align)
                    && output.captions.is_empty()
                {
                    j.state = State::Partial;
                    j.reason = "Missing requested timing. Check the result before using it.".into();
                } else {
                    j.state = State::Ready;
                }
                j.output = Some(output);
            }
            Err(error) => {
                j.state = State::Unknown;
                j.reason = error
            }
        }
        Ok(())
    }
    pub fn reuse(&mut self, project: &str, id: u64, source: u64) -> Answer<()> {
        let original = self.job(source).ok_or("Missing result")?;
        let dst = self.job(id).ok_or("No such job")?;
        if original.project != project
            || dst.project != project
            || dst.request.fresh
            || dst.state != State::Review
            || original.state != State::Ready
            || original.fingerprint != dst.fingerprint
        {
            return Err("Incompatible result".into());
        }
        let out = original.output.clone();
        let j = self.job_mut(id)?;
        j.state = State::Ready;
        j.output = out;
        j.reused = Some(source);
        j.activity_at = now();
        Ok(())
    }
}

pub struct Queue {
    data: Data,
    root: PathBuf,
    _lock: JournalLock,
}

struct JournalLock(File);

impl Drop for JournalLock {
    fn drop(&mut self) {
        // Between fork and exec a child may still hold a duplicate descriptor.
        // Closing our handle alone would leave the journal locked until exec.
        let _ = self.0.unlock();
    }
}

const IO: &str = "AI storage unavailable. Check permissions and disk space.";
impl Queue {
    pub fn open(root: PathBuf) -> Answer<Self> {
        let mut dirs = fs::DirBuilder::new();
        dirs.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, MetadataExt};
            dirs.mode(0o700);
            dirs.create(&root).map_err(|_| IO)?;
            let m = root.symlink_metadata().map_err(|_| IO)?;
            if !m.is_dir() || m.mode() & 0o077 != 0 {
                return Err(IO.into());
            }
        }
        #[cfg(not(unix))]
        dirs.create(&root).map_err(|_| IO)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join(".lock"))
            .map_err(|_| IO)?;
        lock.try_lock()
            .map_err(|_| "AI storage is already in use by another window.")?;
        let lock = JournalLock(lock);
        let mut data: Data = match fs::read(root.join("jobs.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| "Cannot read AI queue. Original data retained.")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(_) => return Err(IO.into()),
        };
        // Retain receipts from earlier builds while dropping retired capabilities from discovery.
        let config = &mut data.config;
        for a in &mut config.accounts {
            a.catalog.offers.retain(|o| Task::ALL.contains(&o.task));
        }
        config.defaults.retain(|t, _| Task::ALL.contains(t));
        for map in config.projects.values_mut() {
            map.retain(|t, _| Task::ALL.contains(t));
        }
        for j in &mut data.jobs {
            if matches!(j.state, State::Review | State::Queued)
                && !Task::ALL.contains(&j.request.capability)
            {
                j.state = State::Cancelled;
                j.reason = "This task is no longer available.".into();
            }
            match j.state {
                State::Running => {
                    j.state = State::Unknown;
                    j.reason =
                        "Interrupted after dispatch. Check provider history before trying again."
                            .into()
                }
                State::Queued => j.state = State::Review,
                _ => {}
            }
        }
        Ok(Self {
            data,
            root,
            _lock: lock,
        })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn data(&self) -> &Data {
        &self.data
    }
    /// Avoid cloning or writing the journal while all workers are busy.
    pub fn claim(&mut self, project: &str) -> Answer<Option<Job>> {
        self.claim_available(project, false)
    }
    pub fn set_managed(&mut self, account: Option<Account>) {
        self.data.config.managed = account;
    }
    pub fn claim_available(&mut self, project: &str, managed_busy: bool) -> Answer<Option<Job>> {
        if self.data.candidate(project, managed_busy).is_none() {
            return Ok(None);
        }
        self.change(|d| Ok(d.next_available(project, managed_busy)))
    }
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Data) -> Answer<T>) -> Answer<T> {
        let mut next = self.data.clone();
        let answer = f(&mut next)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root).map_err(|_| IO)?;
        {
            let mut writer = std::io::BufWriter::new(&mut tmp);
            serde_json::to_writer(&mut writer, &next).map_err(|_| IO)?;
            writer.flush().map_err(|_| IO)?;
        }
        tmp.as_file().sync_all().map_err(|_| IO)?;
        tmp.persist(self.root.join("jobs.json")).map_err(|_| IO)?;
        self.data = next;
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Data {
        let mut d = Data::default();
        for id in ["one", "two", "third", "fourth"] {
            d.config.accounts.push(Account {
                provider: id.into(),
                id: id.into(),
                label: id.into(),
                revision: "v1".into(),
                catalog: Catalog {
                    offers: vec![Offer::new(Task::Sound, "effects", false, 0)],
                    voices: Default::default(),
                },
                disabled: Default::default(),
                enabled: true,
                request_limit: 0,
            })
        }
        d
    }
    fn step(id: &str) -> (Request, String) {
        (
            Request {
                capability: Task::Sound,
                target: Target {
                    connection: id.into(),
                    ..Default::default()
                },
                input: Input {
                    text: "wind".into(),
                    duration_ms: 1000,
                    ..Default::default()
                },
                at_ms: 100,
                after: None,
                fresh: false,
            },
            String::new(),
        )
    }
    #[test]
    fn previous_catalog_keeps_audio_and_blocks_retired_tasks() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ai");
        let mut q = Queue::open(path.clone()).unwrap();
        q.change(|d| {
            *d = fixture();
            d.propose("p", vec![step("one")])?;
            let a = &mut d.config.accounts[0];
            a.catalog
                .offers
                .push(Offer::new(Task::Image, "retired", false, 0));
            d.config.defaults.insert(Task::Image, Target::default());
            d.jobs[0].request.capability = Task::Image;
            Ok(())
        })
        .unwrap();
        drop(q);
        let q = Queue::open(path).unwrap();
        let d = q.data();
        assert_eq!(d.config.accounts[0].catalog.offers.len(), 1);
        assert!(d.config.defaults.is_empty());
        assert_eq!(d.jobs[0].state, State::Cancelled);
        assert!(d.jobs[0].request.validate().is_err());
        assert!(d.config.resolve("p", step("one").0).is_ok());
    }
    #[test]
    fn changing_source_stops_queued_speech_and_preserves_the_original_operation() {
        let mut d = fixture();
        let mut account = d.config.accounts[0].clone();
        account.id = EMOTION.into();
        account.provider = EMOTION.into();
        account.catalog.offers = vec![Offer::new(Task::Speech, "default", false, 1)];
        account.catalog.voices.insert("echo".into(), "Echo".into());
        d.config.managed = Some(account);
        let mut speech = step(EMOTION);
        speech.0.capability = Task::Speech;
        speech.0.input = Input {
            text: "Hello".into(),
            voice: "echo".into(),
            ..Default::default()
        };
        let mut second = speech.clone();
        second.0.input.text = "Next".into();
        let id = d.generate("p", vec![speech.clone(), second]).unwrap();
        assert!(d.next_available("p", true).is_none());
        assert_eq!(d.next("p").unwrap().id, id);
        d.job_mut(id).unwrap().operation = Some("original".into());
        assert!(d.can_resume_speech(d.job(id).unwrap()));
        let mut outage = d.clone();
        outage
            .finish_speech(id, Err("Service check".into()))
            .unwrap();
        assert!(!outage.can_resume_speech(outage.job(id).unwrap()));
        let blocked = outage.next("p").unwrap();
        assert_eq!(blocked.state, State::Failed);
        assert!(!blocked.submitted);
        assert!(outage.speech_declined(id, "different", false).is_err());
        outage.speech_declined(id, "original", true).unwrap();
        assert_eq!(outage.job(id).unwrap().state, State::Failed);
        assert!(outage.generate("p", vec![speech.clone()]).is_ok());
        d.config.speech_source = SpeechSource::Personal;
        assert!(!d.can_resume_speech(d.job(id).unwrap()));
        d.finish_speech(id, Err("Lost response".into())).unwrap();
        let blocked = d.next("p").unwrap();
        assert_eq!(blocked.state, State::Failed);
        assert!(!blocked.submitted);
        d.config.speech_source = SpeechSource::Auto;
        assert!(d.generate("p", vec![speech]).is_err());
        let result = |key: &str| {
            Ok(ResultInfo {
                request_id: key.into(),
                ..Default::default()
            })
        };
        assert!(d.finish_speech(id, result("wrong")).is_err());
        assert_eq!(d.job(id).unwrap().state, State::Unknown);
        d.finish_speech(id, result("original")).unwrap();
        assert_eq!(d.job(id).unwrap().state, State::Ready);
        assert!(d.next("p").is_none());
    }

    #[test]
    fn selected_recordings_run_separately_without_releasing_saved_drafts() {
        let mut d = fixture();
        let draft = d.propose("p", vec![step("one")]).unwrap();
        d.config.accounts[0]
            .catalog
            .offers
            .push(Offer::new(Task::Transcribe, "stt", false, 0));
        let mut recording = step("one");
        recording.0.capability = Task::Transcribe;
        recording.0.input = Input {
            asset: "audio".into(),
            ..Default::default()
        };
        assert!(d.process_recordings("p", vec![recording.clone()]).is_err());
        recording.1 = "captured audio".into();
        assert!(
            d.process_recordings("p", vec![recording.clone(), step("two")])
                .is_err()
        );
        let id = d.process_recordings("p", vec![recording]).unwrap();
        assert_eq!(d.next("p").unwrap().id, id);
        assert_eq!(d.job(draft).unwrap().state, State::Review);
    }

    #[test]
    fn automatic_generation_reserves_only_the_new_batch_and_waits_for_all_outputs() {
        let mut d = fixture();
        let draft = d.propose("p", vec![step("one")]).unwrap();
        let mut next = step("two");
        next.0.after = Some(0);
        let plan = d.generate("p", vec![step("one"), next]).unwrap();
        assert_eq!(d.job(draft).unwrap().state, State::Review);
        assert_eq!(d.counts("one", "p"), (1, 2));
        assert_eq!(d.generation_ready("p", plan), None);
        assert!(d.next("other").is_none());
        assert_eq!(d.next("p").unwrap().id, plan);
        assert!(d.next("p").is_none());
        assert!(d.generate("p", vec![step("one")]).is_err());
        d.complete(plan, Ok(ResultInfo::default())).unwrap();
        assert_eq!(d.generation_ready("p", plan), None);
        assert_eq!(d.next("p").unwrap().id, plan + 1);
        d.complete(plan + 1, Ok(ResultInfo::default())).unwrap();
        assert_eq!(d.generation_ready("p", plan), Some(true));
        assert_eq!(d.generation_ready("other", plan), None);
        let mut repeat = step("one");
        repeat.0.at_ms = 900;
        let reused = d.generate("p", vec![repeat]).unwrap();
        assert_eq!(d.job(reused).unwrap().reused, Some(plan));
        assert_eq!(d.counts("one", "p"), (1, 2));
        assert_eq!(d.generation_ready("p", reused), Some(true));
        assert!(d.next("p").is_none());
    }

    #[test]
    fn automatic_generation_cannot_upload_exceed_caps_or_repeat_an_unknown_submission() {
        let mut d = fixture();
        let mut upload = step("one");
        upload.0.capability = Task::Transcribe;
        upload.0.input = Input {
            asset: "asset".into(),
            ..Default::default()
        };
        assert!(d.generate("p", vec![upload]).is_err());
        d.config.project_limit = 1;
        assert!(d.generate("p", vec![step("one"), step("two")]).is_err());
        assert!(d.jobs.is_empty());
        let id = d.generate("p", vec![step("one")]).unwrap();
        d.next("p").unwrap();
        d.complete(id, Err("timed out".into())).unwrap();
        assert_eq!(d.generation_ready("p", id), Some(false));
        d.config.project_limit = 0;
        assert!(d.generate("p", vec![step("one")]).is_err());
        assert_eq!(d.jobs.len(), 1);
        let mut fresh = step("one");
        fresh.0.fresh = true;
        assert!(d.generate("p", vec![fresh]).is_ok());
    }

    #[test]
    fn atomic_plan_and_budgets() {
        let mut d = fixture();
        assert!(d.propose("p", vec![step("one"), step("unknown")]).is_err());
        assert!(d.jobs.is_empty());
        let id = d.propose("p", vec![step("one"), step("one")]).unwrap();
        assert!(d.next("p").is_none());
        d.config.accounts[0].request_limit = 1;
        assert!(d.approve("p", id, None).is_err());
        assert!(d.approve("q", id, Some(id)).is_err());
        assert_eq!(d.counts("one", "p"), (0, 0));
        d.approve("p", id, Some(id)).unwrap();
        assert!(d.approve("p", id, Some(id)).is_err());
        d.cancel("p", id).unwrap();
        d.config.project_limit = 1;
        d.approve("p", id, None).unwrap();
        let other = d.propose("p", vec![step("two")]).unwrap();
        assert!(d.approve("p", other, None).is_err());
        assert!(d.next("q").is_none());
        assert_eq!(d.next("p").unwrap().id, id + 1);
        assert!(d.cancel("p", id + 1).is_err())
    }
    #[test]
    fn worker_limits_and_independent_steps() {
        let mut d = fixture();
        let plan = d
            .propose(
                "p",
                ["one", "one", "two", "third", "fourth"].map(step).into(),
            )
            .unwrap();
        d.approve("p", plan, None).unwrap();
        for id in [1, 3, 4] {
            assert_eq!(d.next("p").unwrap().id, id)
        }
        assert!(d.next("p").is_none());
        d.complete(1, Err("timeout".into())).unwrap();
        assert_eq!(d.job(1).unwrap().state, State::Unknown);
        assert_eq!(d.next("p").unwrap().id, 2);
        assert!(d.complete(1, Ok(ResultInfo::default())).is_err());
    }
    #[test]
    fn modified_input_and_lowered_caps_stop_queued_submissions() {
        let mut d = fixture();
        let id = d
            .propose("p", vec![step("one"), step("two"), step("third")])
            .unwrap();
        d.approve("p", id, None).unwrap();
        d.jobs[0].request.input.text = "altered".into();
        assert_eq!(d.next("p").unwrap().state, State::Failed);
        d.config.project_limit = 1;
        assert_eq!(d.next("p").unwrap().state, State::Failed);
        assert_eq!(d.counts("one", "p"), (0, 1));
        assert_eq!(d.next("p").unwrap().state, State::Running);
    }

    #[test]
    fn dependencies_and_revision_drift() {
        let mut d = fixture();
        let mut child = step("two");
        child.0.after = Some(0);
        assert!(d.propose("p", vec![child.clone()]).is_err());
        let plan = d.propose("p", vec![step("one"), child]).unwrap();
        d.approve("p", plan, None).unwrap();
        d.next("p").unwrap();
        assert!(d.next("p").is_none());
        d.complete(plan, Ok(ResultInfo::default())).unwrap();
        d.config.accounts[1].revision = "v2".into();
        assert_eq!(d.next("p").unwrap().state, State::Failed);
        assert_eq!(d.job(plan).unwrap().state, State::Ready)
    }
    #[test]
    fn local_read_failure_releases_reservation_but_timeout_does_not() {
        let mut d = fixture();
        let plan = d.propose("p", vec![step("one"), step("two")]).unwrap();
        d.approve("p", plan, None).unwrap();
        d.next("p").unwrap();
        d.next("p").unwrap();
        d.failed_before_send(plan, "changed input".into()).unwrap();
        d.complete(plan + 1, Err("timeout".into())).unwrap();
        assert_eq!(d.counts("one", "p"), (0, 1));
        assert_eq!(d.job(plan + 1).unwrap().state, State::Unknown);
        assert!(d.next("p").is_none());
    }
    #[test]
    fn closing_the_queue_releases_its_lock_even_with_a_duplicate_handle() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ai");
        let first = Queue::open(path.clone()).unwrap();
        // A concurrent fork can keep a duplicate alive until exec.
        let duplicate = first._lock.0.try_clone().unwrap();
        assert!(Queue::open(path.clone()).is_err());
        drop(first);

        let second = Queue::open(path.clone()).unwrap();
        drop(duplicate);
        assert!(Queue::open(path.clone()).is_err());
        drop(second);
        Queue::open(path).unwrap();
    }

    #[test]
    fn restart_never_resubmits_and_keeps_results() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ai");
        let mut q = Queue::open(path.clone()).unwrap();
        assert!(Queue::open(path.clone()).is_err());
        q.change(|d| {
            *d = fixture();
            let plan = d.propose("p", vec![step("one"), step("two"), step("third")])?;
            d.approve("p", plan, None)?;
            d.next("p");
            d.next("p");
            d.complete(
                1,
                Ok(ResultInfo {
                    duration_ms: 400,
                    ..Default::default()
                }),
            )
        })
        .unwrap();
        drop(q);
        let mut q = Queue::open(path.clone()).unwrap();
        assert_eq!(q.data().job(2).unwrap().state, State::Unknown);
        assert_eq!(q.data().job(3).unwrap().state, State::Review);
        q.change(|d| {
            let id = d.propose("other", vec![step("one")])?;
            assert!(d.reuse("p", id, 1).is_err());
            assert!(d.reuse("other", id, 1).is_err());
            let id = d.propose("p", vec![step("one")])?;
            d.reuse("p", id, 1)?;
            assert_eq!(d.job(id).unwrap().output.as_ref().unwrap().duration_ms, 400);
            assert_eq!(d.counts("one", "other"), (1, 0));
            Ok(())
        })
        .unwrap();
        drop(q);
        fs::write(path.join("jobs.json"), "broken").unwrap();
        assert!(Queue::open(path.clone()).is_err());
        assert_eq!(
            fs::read_to_string(path.join("jobs.json")).unwrap(),
            "broken"
        )
    }
}
