//! A desk is everything the window knows about one project: its document and undo steps, the
//! conversation, the agent at work and where the person was. One desk is on screen, in the fields
//! of [`Studio`]. The others wait beside it, and what goes on in them goes on.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::mem::swap;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use emotion_agent::Ask;
use emotion_project::{Clip, Files, History, Project};
use rune::TextEdit;

use crate::canvas::Canvas;
use crate::chat::{Asking, Chats, Choice, Queued, Working};
use crate::chat_jobs::{Job, Product};
use crate::chat_local::Review;
use crate::layout::Panel;
use crate::pages::{News, Page};
use crate::post::Editor;
use crate::request::{Attachment, Message};
use crate::scenes::Builder;
use crate::studio::Studio;
use crate::timeline::Timeline;

/// Desks with nothing going on that are kept for their undo steps.
const KEPT: usize = 10;

/// Seconds between two looks at an agent's requests.
const LOOK_EVERY: f64 = 0.1;

pub struct Desk {
    // The project
    id: String,
    trust_key: Option<String>,
    problem: Option<String>,
    history: History,
    unsaved: bool,
    save_at: Option<f64>,
    files: Arc<Files>,
    missing: HashSet<String>,
    media_problem: Option<String>,
    scenes: Builder,
    // The editor
    timeline: Timeline,
    canvas: Canvas,
    post: Editor,
    cover: crate::cover::Shown,
    mixing_draft: Option<Clip>,
    news: News,
    // The chat
    chats: Chats,
    composer: TextEdit,
    attachments: Vec<Attachment>,
    queue: VecDeque<Queued>,
    review_waiting: bool,
    working: Option<Working>,
    asking: Option<Asking>,
    queued_asks: VecDeque<Ask>,
    /// The agent and model this project works with. Another project may choose others meanwhile.
    choice: Choice,
    unfolded: BTreeSet<usize>,
    detailed: BTreeSet<usize>,
    billing: Option<usize>,
    marked: usize,
    unlisted: Option<usize>,
    away: bool,
    // Tools in the chat
    review: Option<Review>,
    agent_jobs: VecDeque<crate::chat_local::Draft>,
    agent_export: bool,
    outgoing: Option<Message>,
    notice: Option<String>,
    job: Option<Job>,
    last_result: Option<Product>,
    import_sources: Vec<Arc<tempfile::TempDir>>,
    background: bool,
    // What an agent's turn needs
    stopping: bool,
    result: Option<mpsc::Receiver<crate::emotion::Client>>,
    bills: Vec<(String, mpsc::Receiver<emotion_harness::wire::Turn>)>,
    bridge: Option<crate::ai::bridge::Bridge>,
    managed: crate::ai::managed::Managed,
    auto_place: BTreeSet<u64>,
    focus_plan: Option<u64>,
    message: String,
    fonts: crate::fonts::AgentState,
    template: Option<crate::templates::agent::Turn>,
    /// When it left the screen.
    left: Instant,
}

impl Desk {
    /// Whether something goes on here that the person waits for.
    fn is_busy(&self) -> bool {
        self.working.is_some()
            || !self.queue.is_empty()
            || self.job.is_some()
            || !self.agent_jobs.is_empty()
            || self.review.as_ref().is_some_and(|r| r.automatic)
            || self.unsaved
            || !self.bills.is_empty()
            || !self.auto_place.is_empty()
            || self.managed.goes_on()
    }

    /// Whether the person would miss it: a question, or an answer that was not seen yet.
    fn holds_something(&self) -> bool {
        self.agent_export
            || self.news != News::None
            || self.review.is_some()
            || self.outgoing.is_some()
    }

    /// Another program changed the document while nobody looked. The steps to undo are of the one
    /// before, so they go.
    fn reread(&mut self, project: Project) {
        if project == **self.history.project() {
            return;
        }
        self.timeline.changed(&project);
        self.post = Editor::open(&project.post);
        self.history = History::new(Arc::new(project));
    }
}

/// What goes on in a project, as the lists of projects show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// It cannot go on without the person.
    Waiting,
    Working,
    Failed,
    Done,
}

fn activity(asking: bool, working: bool, news: News) -> Option<Activity> {
    match news {
        _ if asking => Some(Activity::Waiting),
        News::Waiting => Some(Activity::Waiting),
        _ if working => Some(Activity::Working),
        News::Failed => Some(Activity::Failed),
        News::Done => Some(Activity::Done),
        News::None => None,
    }
}

impl Studio {
    fn new_desk(&self, id: &str, project: Project) -> Desk {
        let library = self.projects.library();
        let project = Arc::new(project);
        let scenes = Builder::spawn();
        if let Some(waker) = self.waker.get() {
            scenes.set_waker(waker.clone());
        }
        Desk {
            id: id.into(),
            trust_key: crate::projects::trust_key(library, id),
            problem: None,
            unsaved: false,
            save_at: None,
            files: Arc::new(library.files(id)),
            missing: HashSet::new(),
            media_problem: None,
            scenes,
            timeline: Timeline::new(project.fps, self.timeline.switches),
            canvas: Canvas::new(self.canvas.look),
            post: Editor::open(&project.post),
            cover: Default::default(),
            mixing_draft: None,
            news: News::None,
            history: History::new(project),
            chats: Chats::default(),
            composer: TextEdit::default(),
            attachments: Vec::new(),
            queue: VecDeque::new(),
            review_waiting: false,
            working: None,
            asking: None,
            queued_asks: VecDeque::new(),
            choice: self.chat.choice.clone(),
            unfolded: BTreeSet::new(),
            detailed: BTreeSet::new(),
            billing: None,
            marked: 0,
            unlisted: None,
            away: false,
            review: None,
            agent_jobs: Default::default(),
            agent_export: false,
            outgoing: None,
            notice: None,
            job: None,
            last_result: None,
            import_sources: Vec::new(),
            background: false,
            stopping: false,
            result: None,
            bills: Vec::new(),
            bridge: None,
            managed: Default::default(),
            auto_place: BTreeSet::new(),
            focus_plan: None,
            message: String::new(),
            fonts: Default::default(),
            template: None,
            left: Instant::now(),
        }
    }

    /// Exchanges a desk with the one in the fields of the window. Names every field, so that a
    /// new one cannot be forgotten: what stays behind would end up in another project.
    fn swap_desk(&mut self, desk: &mut Desk) {
        let Desk {
            id,
            trust_key,
            problem,
            history,
            unsaved,
            save_at,
            files,
            missing,
            media_problem,
            scenes,
            timeline,
            canvas,
            post,
            cover,
            mixing_draft,
            news,
            chats,
            composer,
            attachments,
            queue,
            review_waiting,
            working,
            asking,
            queued_asks,
            choice,
            unfolded,
            detailed,
            billing,
            marked,
            unlisted,
            away,
            review,
            agent_jobs,
            agent_export,
            outgoing,
            notice,
            job,
            last_result,
            import_sources,
            background,
            stopping,
            result,
            bills,
            bridge,
            managed,
            auto_place,
            focus_plan,
            message,
            fonts,
            template,
            left: _,
        } = desk;
        swap(id, &mut self.projects.open);
        swap(trust_key, &mut self.projects.trust_key);
        swap(problem, &mut self.projects.problem);
        swap(history, &mut self.history);
        swap(unsaved, &mut self.unsaved);
        swap(save_at, &mut self.save_at);
        swap(files, &mut self.media.files);
        swap(missing, &mut self.media.missing);
        swap(media_problem, &mut self.media.problem);
        swap(scenes, &mut self.scenes);
        swap(timeline, &mut self.timeline);
        swap(canvas, &mut self.canvas);
        swap(post, &mut self.post);
        swap(cover, &mut self.cover);
        swap(mixing_draft, &mut self.mixing_draft);
        swap(news, &mut self.pages.news);
        let chat = &mut self.chat;
        swap(chats, &mut chat.chats);
        swap(composer, &mut chat.composer);
        swap(attachments, &mut chat.attachments);
        swap(queue, &mut chat.queue);
        swap(review_waiting, &mut chat.review_waiting);
        swap(working, &mut chat.working);
        swap(asking, &mut chat.asking);
        swap(queued_asks, &mut chat.queued_asks);
        swap(choice, &mut chat.choice);
        swap(unfolded, &mut chat.unfolded);
        swap(detailed, &mut chat.detailed);
        swap(billing, &mut chat.billing);
        swap(marked, &mut chat.marked);
        swap(unlisted, &mut chat.unlisted);
        swap(away, &mut chat.away);
        let local = &mut chat.local;
        swap(review, &mut local.review);
        swap(agent_jobs, &mut local.agent_jobs);
        swap(agent_export, &mut local.agent_export);
        swap(outgoing, &mut local.outgoing);
        swap(notice, &mut local.notice);
        swap(job, &mut local.job);
        swap(last_result, &mut local.last_result);
        swap(import_sources, &mut local.import_sources);
        swap(background, &mut local.background);
        swap(stopping, &mut chat.emotion.stopping);
        swap(result, &mut chat.emotion.result);
        swap(bills, &mut chat.emotion.pending);
        swap(bridge, &mut self.ai.bridge);
        swap(managed, &mut self.ai.managed);
        swap(auto_place, &mut self.ai.auto_place);
        swap(focus_plan, &mut self.ai.focus_plan);
        swap(message, &mut self.ai.message);
        swap(fonts, &mut self.fonts.agent);
        swap(template, &mut self.templates.turn);
    }

    /// Does something in a project, on screen or not. `None` if it has no desk.
    pub fn with_desk<T>(&mut self, id: &str, run: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.projects.open == id {
            return Some(run(self));
        }
        let mut desk = self.desks.remove(id)?;
        self.swap_desk(&mut desk);
        let before = std::mem::replace(&mut self.off_screen, true);
        let done = run(self);
        self.off_screen = before;
        self.swap_desk(&mut desk);
        self.desks.insert(id.into(), desk);
        Some(done)
    }

    // Going from one to another

    /// Puts a project on screen. The one that was there goes on beside it if it is `kept`.
    /// Returns whether the project could be opened.
    pub(crate) fn sit_down(&mut self, id: &str, kept: bool) -> bool {
        if self.desks.get(id).is_some_and(|desk| desk.unsaved) {
            self.with_desk(id, Self::save);
            self.projects.saver.flush();
        }
        let key = crate::projects::trust_key(self.projects.library(), id);
        let busy = self.is_desk_busy(id);
        let old = self.desks.remove(id);
        // Another folder in its place has nothing to do with what was open.
        let mut old = old.filter(|desk| busy || desk.trust_key == key);
        let fresh = old.is_none();
        // During a turn the file is the agent's, which may be halfway through writing it.
        if old.as_ref().is_none_or(|desk| desk.working.is_none()) {
            let Some(project) = self.projects.load(id) else {
                self.desks.extend(old.map(|desk| (id.to_owned(), desk)));
                return false;
            };
            match &mut old {
                Some(desk) => desk.reread(project),
                None => old = Some(self.new_desk(id, project)),
            }
        }
        let mut desk = old.expect("read or kept");
        self.swap_desk(&mut desk);
        // What people set for the whole app is not of the project.
        self.timeline.switches = desk.timeline.switches;
        self.canvas.look = desk.canvas.look;
        let last = match self.chosen.take() {
            // Nobody chose another one since, so the one before is still what the person wants.
            Some([last, shown]) if shown == desk.choice => last,
            _ => desk.choice.clone(),
        };
        let goes_on = self.chat.is_working() || !self.chat.queue.is_empty();
        self.chat.choice.follow(&last, goes_on);
        if self.chat.choice != last {
            self.chosen = Some([last, self.chat.choice.clone()]);
        }
        if kept {
            desk.left = Instant::now();
            self.desks.insert(desk.id.clone(), desk);
            self.clear_desks();
        }
        self.show_desk(fresh);
        true
    }

    /// Starts the open project over with another document.
    pub(crate) fn show(&mut self, project: Project) {
        let mut desk = self.new_desk(&self.projects.open.clone(), project);
        self.swap_desk(&mut desk);
        self.show_desk(true);
    }

    /// Shows the desk in the fields of the window.
    fn show_desk(&mut self, fresh: bool) {
        let project = self.history.project().clone();
        // The files of the open project are wanted first.
        self.media.importer.leave();
        let problem = self.media.problem.take();
        self.media.open(self.projects.files(), &project);
        self.media.problem = problem;
        self.media.browser.used = self.catalog_usage();
        self.engine.open(project.clone(), self.media.files.clone());
        self.engine.set_region(self.timeline.region.clone());
        self.canvas.leave();
        self.scenes.saves(&project.scenes);
        self.want_scenes();
        self.pictures.want(&project, &self.media.files);
        if fresh {
            self.chat.show(self.read_chats());
        } else {
            self.chat.local.fold();
            self.chat.replies.open.clear();
        }
        self.prepare_skills(self.chat.choice.agent);
        self.review.ready = None;
        self.review.focus = false;
        self.review.photos.cache.clear();
        self.load_drafts();
        let playhead = if fresh { 0 } else { self.timeline.playhead() };
        let playhead = playhead.min(project.duration.saturating_sub(1));
        self.engine.seek(playhead);
        self.show_playhead(playhead);
        self.remember_open();
        self.wait_if_headless(playhead);
        if self.chat.asking.is_some() || self.pages.news == News::Waiting {
            // The question was held back while another project was on screen.
            self.set_open(Panel::Chat, true);
        }
    }

    /// Writes down what is half done, before another project takes the screen.
    pub(crate) fn get_up(&mut self) {
        self.finish_writing();
        self.cancel_canvas();
        self.timeline.cancel_drag();
        if self.engine.is_playing() {
            self.pause();
        }
        if self.on_cover() {
            self.leave_cover();
        }
        self.post.tab = crate::post::Tab::Video;
        self.keep_drafts();
        self.save();
        self.projects.saver.flush();
    }

    /// Lets go of the desks that only remember steps to undo, but for the last few.
    fn clear_desks(&mut self) {
        let mut idle: Vec<_> = self
            .desks
            .iter()
            .filter(|(id, desk)| !self.is_desk_busy(id) && !desk.holds_something())
            .map(|(id, desk)| (desk.left, id.clone()))
            .collect();
        idle.sort();
        idle.truncate(idle.len().saturating_sub(KEPT));
        for (_, id) in idle {
            self.desks.remove(&id);
        }
    }

    /// Whether something goes on in a project that is not on screen.
    fn is_desk_busy(&self, id: &str) -> bool {
        self.desks.get(id).is_some_and(|desk| {
            desk.is_busy()
                || self.media.importer.is_importing(id)
                || desk
                    .trust_key
                    .as_deref()
                    .is_some_and(|key| self.ai.has_queued(key))
        })
    }

    // What goes on meanwhile

    /// Goes on with the projects that are not on screen. Returns whether a list of projects has
    /// something new to show, and when to come back at the latest.
    pub fn poll_desks(&mut self, now: f64) -> (bool, Option<f64>) {
        let busy: Vec<_> = self.desks.keys().cloned().collect();
        let busy = busy.into_iter().filter(|id| self.is_desk_busy(id));
        let mut news = false;
        let mut wake: Option<f64> = None;
        for id in busy.collect::<Vec<_>>() {
            let before = self.activity(&id);
            self.with_desk(&id, |s| {
                let mut later = |at: f64| wake = Some(wake.map_or(at, |w| w.min(at)));
                s.poll_scenes();
                s.poll_fonts();
                s.poll_turn();
                s.poll_bridge();
                if s.drive_ai() || s.chat.is_working() || s.chat.local.job.is_some() {
                    later(now + LOOK_EVERY);
                }
                s.sync_media_account();
                s.drive_generation(now, later);
                if s.unsaved {
                    s.save();
                }
            });
            news |= before != self.activity(&id);
        }
        (news, wake)
    }

    /// What goes on in a project, if anything does.
    pub fn activity(&self, id: &str) -> Option<Activity> {
        if self.projects.open == id {
            let chat = &self.chat;
            return activity(chat.asking.is_some(), chat.is_working(), self.pages.news);
        }
        let desk = self.desks.get(id)?;
        activity(desk.asking.is_some(), desk.working.is_some(), desk.news)
    }

    /// What is most urgent in the projects that are not on screen.
    pub fn activity_elsewhere(&self) -> Option<Activity> {
        let all: Vec<_> = self
            .desks
            .keys()
            .filter_map(|id| self.activity(id))
            .collect();
        let order = [
            Activity::Waiting,
            Activity::Failed,
            Activity::Done,
            Activity::Working,
        ];
        order.into_iter().find(|a| all.contains(a))
    }

    /// The projects an agent works in, the open one first.
    pub fn working_in(&self) -> Vec<&str> {
        let open = self
            .chat
            .is_working()
            .then_some(self.projects.open.as_str());
        let others = self.desks.iter().filter(|(_, d)| d.working.is_some());
        let mut others: Vec<_> = others.map(|(id, _)| id.as_str()).collect();
        others.sort_unstable();
        open.into_iter().chain(others).collect()
    }

    /// Whether an agent or a tool is at work in any project.
    pub fn is_any_working(&self) -> bool {
        self.chat.is_working()
            || self.chat.local.job.is_some()
            || self
                .desks
                .values()
                .any(|d| d.working.is_some() || d.job.is_some())
    }

    /// Whether the other projects have something to lose if the app went away now.
    pub fn is_any_desk_busy(&self) -> bool {
        self.desks.keys().any(|id| self.is_desk_busy(id))
    }

    /// Whether a project cannot be renamed, copied or moved, as an agent writes in it. Says so.
    pub fn is_taken(&mut self, id: &str) -> bool {
        if id == self.projects.open {
            return self.locked();
        }
        let taken = self.desks.get(id).is_some_and(|d| d.working.is_some());
        if taken {
            self.projects.problem = Some(
                "The agent is editing this project. Wait for it to finish, or stop it first."
                    .into(),
            );
        }
        taken
    }

    /// The last document of a project that could be used, if it has a desk. The file may be half
    /// written by an agent.
    pub fn document(&self, id: &str) -> Option<&Arc<Project>> {
        if id == self.projects.open {
            return Some(self.history.project());
        }
        self.desks.get(id).map(|desk| desk.history.project())
    }

    /// Tells about a turn that ended, or that waits, where the person is not looking.
    pub(crate) fn tell(&mut self, news: News) {
        let unseen = self.off_screen || self.pages.now != Page::Editor;
        self.pages.news = if unseen { news } else { News::None };
    }

    /// Scenes that waited for the engine.
    pub(crate) fn desks_got_engine(&mut self) {
        let ids: Vec<_> = self.desks.keys().cloned().collect();
        for id in ids {
            self.with_desk(&id, |s| {
                if s.scenes.needs_engine && s.chat.is_working() {
                    s.want_scenes();
                }
            });
        }
    }

    /// Tells all agents to stop at once, as each may take a moment.
    pub(crate) fn stop_desks(&self) {
        let others = self.desks.values().filter_map(|d| d.working.as_ref());
        for working in others.chain(&self.chat.working) {
            working.run.stop();
        }
    }

    /// Ends what goes on everywhere, as the window closes. What agents changed so far stays.
    pub(crate) fn close_desks(&mut self) {
        let ids: Vec<_> = self.desks.keys().cloned().collect();
        for id in ids {
            self.with_desk(&id, |s| {
                s.close_chat();
                s.save();
            });
        }
    }
}

#[cfg(test)]
mod tests;
