//! What the chat panel does: sends messages, takes in what an agent does, and keeps its work.

use std::sync::Arc;
use std::time::Instant;

use emotion_agent::{About, Agent, Event, Failure, Missing, Reply, Run, Turn};
use emotion_project::{Author, Project};
use rune::{TextEdit, Tx};

use crate::abilities::Ability;
use crate::chat::{Asking, Chats, Found, Item, Note, Queued, Working};
use crate::layout::Panel;
use crate::pages::News;
use crate::post::Tab;
use crate::replies::{Outcome, Place};
use crate::request::{AgentTool, Attachment, Message, Pick, Request};
use crate::studio::Studio;
use crate::tools;
use crate::watch::{Read, Watcher};

/// How an agent has to work, and what a document looks like.
pub use emotion_library::skills::RULES;

/// How often an agent is asked to fix a document that cannot be used.
const FIXES: u32 = 2;
const FOLDER_CHANGED: &str =
    "The project folder changed. Copy your draft and restart Studio before sending.";
pub const STEP: &str = "Agent edit";
pub const CHAT: &str = "chat";

impl Studio {
    // What the person does

    pub fn has_agent_tool(&self) -> bool {
        !self.questions_left()
            && self
                .chat
                .attachments
                .iter()
                .any(|a| matches!(a, Attachment::Tool(_)))
    }

    /// A selection and a tool such as Split or Inspect are a complete request.
    /// Never use a tool label as script, caption text or a generation prompt.
    pub fn tool_only_request(&self) -> bool {
        use crate::local_tools::Op;
        self.has_agent_tool()
            && self.chat.attachments.iter().all(|a| match a {
                Attachment::Tool(AgentTool::Ability(a)) => !a.spec().needs_words,
                Attachment::Tool(AgentTool::Edit(op)) => !matches!(
                    op,
                    Op::Title | Op::Board | Op::Captions | Op::Speak | Op::Prompt | Op::Eleven
                ),
                Attachment::Tool(_) => false,
                _ => true,
            })
    }

    /// Sends what is typed: as an answer if the agent waits for one, else as a message, together
    /// with the requests that wait.
    pub fn send(&mut self) {
        if !self.questions_left() && self.handle_local() {
            return;
        }
        let mut words = self.chat.composer.text.trim().to_owned();
        if words.is_empty() && self.has_note_text() {
            words = "Apply the attached preview comments.".into();
        } else if words.is_empty() && self.tool_only_request() {
            words = "Use the selected tools.".into();
        }
        if words.is_empty() || !self.chat.takes_messages() {
            return;
        }
        if self.questions_left() {
            self.clear_composer();
            return self.answer(words);
        }
        if self.acknowledge_generation(&words) {
            return;
        }
        let mut request = self.request(words);
        if !self.capture_dna(&mut request) {
            return;
        }
        self.clear_composer();
        if self.has_agent_tool()
            && self.timeline.region.is_some()
            && !self
                .chat
                .attachments
                .iter()
                .any(|a| a.time().is_some() || matches!(a, Attachment::Track { .. }))
        {
            self.chat
                .attachments
                .push(Attachment::Timeline(Box::new(self.timeline_reference())));
        }
        request.attachments.append(&mut self.chat.attachments);
        request.prefer_attached_time();
        self.send_group(Some(request));
    }

    /// Sends the requests that wait. What is being typed stays.
    pub fn send_waiting(&mut self) {
        if self.chat.takes_messages() && !self.chat.chats.now().waiting.is_empty() {
            self.send_group(None);
        }
    }

    fn send_group(&mut self, new: Option<Request>) {
        let mut requests = std::mem::take(&mut self.chat.chats.now_mut().waiting);
        let restored = self.chat.review_waiting && !requests.is_empty();
        requests.extend(new);
        self.stage_message(Message(requests), restored);
    }

    pub fn send_message(&mut self, message: Message) {
        self.stage_message(message, false);
    }

    fn chat_folder_changed(&mut self) {
        self.give_back_queue();
        self.show_chat_decision();
        self.local_error(FOLDER_CHANGED);
    }

    fn stage_message(&mut self, mut message: Message, restored: bool) {
        if !self.projects.verify_trust_folder() {
            self.chat.chats.now_mut().waiting.extend(message.0);
            return self.chat_folder_changed();
        }
        if self.chat.local.outgoing.is_some() || self.chat.local.review.is_some() {
            self.chat.chats.now_mut().waiting.extend(message.0);
        } else {
            // One CLI turn has a single style scope. Leave later requests unsent,
            // even in trusted projects, and explain the split in the approval view.
            let n = message.first_scope_len();
            let split = n < message.0.len();
            if split {
                self.chat
                    .chats
                    .now_mut()
                    .waiting
                    .splice(..0, message.0.split_off(n));
            }
            if !message.dna_available(&self.dna_store()) {
                self.chat.chats.now_mut().waiting.splice(..0, message.0);
                self.local_error("Creative DNA is unavailable. Remove the affected request and select another version.");
                self.save_chats();
                return;
            }
            if !restored && !split && !self.needs_consent() && self.project_trusted() {
                return self.queue_agent_turn(message, true);
            }
            self.chat.local.outgoing = Some(message);
            self.show_chat_decision();
        }
        self.save_chats();
    }

    pub fn allow_agent_turn(&mut self) {
        if !self.projects.verify_trust_folder() {
            return self.chat_folder_changed();
        }
        if self.chat.local.outgoing.is_some() && self.needs_consent() {
            let Some(path) = self.emotion_consent() else {
                return self.local_error("Sign in before sending.");
            };
            if crate::account::wallet::atomic(&path, &true).is_err() {
                return self.local_error("Couldn’t save your choice. Try again.");
            }
        }
        if let Some(message) = self.chat.local.outgoing.take() {
            if self.chat.chats.now().waiting.is_empty() {
                self.chat.review_waiting = false;
            }
            self.queue_agent_turn(message, false);
        }
    }

    fn queue_agent_turn(&mut self, message: Message, automatic: bool) {
        self.chat.check_selected_agent();
        self.chat.queue.push_back(Queued { message, automatic });
        self.save_chats();
        self.start_next();
    }

    pub fn trust_and_send(&mut self) {
        if self.chat.local.outgoing.is_some() {
            if !self.projects.verify_trust_folder() {
                return self.chat_folder_changed();
            }
            self.set_project_trusted(true);
            if self.project_trusted() {
                self.allow_agent_turn();
            }
        }
    }

    /// The words with what is selected and shown now, which can have changed when an agent gets to
    /// them.
    pub fn request(&self, words: String) -> Request {
        let (project, frame) = (self.history.project(), self.playhead());
        // Where things are is only known while the picture stands still.
        let still = !self.engine.is_playing();
        let selected = self.timeline.selected.iter();
        let picks = selected.filter_map(|id| {
            let rect = self.canvas.find(id).filter(|_| still);
            let at = self.canvas.clicked(id, frame).filter(|_| still);
            Some(Pick::new(project.clip(id)?, rect, at))
        });
        Request {
            generation: None,
            attachments: Vec::new(),
            words,
            picks: picks.collect(),
            frame,
        }
    }

    /// Starts a message about one goal. What to say about it is up to the person.
    pub fn ask_for(&mut self, goal: Ability, tx: &mut Tx) {
        self.finish_writing();
        if !self.chat.chats.now().steps.is_empty() {
            self.set_open(Panel::Chat, true);
            return self.local_error("Finish or clear the manual steps before asking the agent.");
        }
        self.attach(Attachment::Tool(AgentTool::Ability(goal)));
        self.save_chats();
        tx.focus("composer", false);
        tx.scroll_to_bottom("attachments");
    }

    /// Leaves words about a template in the message field, for the person to send.
    pub(crate) fn start_with_template(&mut self, words: String) {
        self.set_open(Panel::Chat, true);
        self.attach(Attachment::Tool(AgentTool::Ability(Ability::VideoTemplate)));
        self.chat.composer = rune::TextEdit::new(words);
        self.chat.composer.focused = true;
        self.save_chats();
    }

    /// Keeps a request until the person sends all of them.
    pub fn add_waiting(&mut self, request: Request) {
        self.chat.chats.now_mut().waiting.push(request);
        self.save_chats();
    }

    pub fn remove_waiting(&mut self, index: usize) {
        self.chat.chats.now_mut().waiting.remove(index);
        if self.chat.chats.now().waiting.is_empty() {
            self.chat.review_waiting = false;
        }
        self.save_chats();
    }

    /// Selects a clip a message was about and goes to where it was seen.
    pub fn show_pick(&mut self, clip: &str, frame: u32) {
        let Some(found) = self.history.project().clip(clip) else {
            return;
        };
        let shows = found.start..found.end();
        let frame = match shows.contains(&frame) {
            true => frame,
            false => shows.start,
        };
        self.timeline.selected = [clip.to_owned()].into();
        self.timeline.show_selected(self.history.project());
        self.engine.pause();
        self.seek(frame.into());
    }

    /// Goes to what a turn changed.
    pub fn show_change(&mut self, place: &Place) {
        match place {
            Place::Clips { ids, frame } => {
                let project = self.history.project().clone();
                let there = ids.iter().filter(|id| project.clip(id).is_some());
                let there: std::collections::BTreeSet<_> = there.cloned().collect();
                self.show_tab(Tab::Video);
                if !there.is_empty() {
                    self.timeline.selected = there.into_iter().collect();
                    self.timeline.show_selected(&project);
                }
                self.show_time(*frame);
            }
            Place::Cover => self.show_tab(Tab::Cover),
            Place::Post => self.show_tab(Tab::Post),
        }
    }

    /// Goes to a time that an agent named.
    pub fn show_time(&mut self, frame: u32) {
        self.engine.pause();
        self.seek(frame.into());
    }

    /// Asks for a turn again that did not end well. It is approved like any message. If the turn
    /// may have cost money already, the person is asked first.
    pub fn can_continue(&self, asked: usize) -> bool {
        self.chat.choice.agent == Agent::Emotion
            && self.account.wallet.session.as_ref().is_some_and(|api| {
                self.chat.chats.now().interrupted.get(&asked.to_string())
                    == Some(&emotion_ai_core::digest(api.scope.as_bytes()))
            })
    }
    pub fn retry_turn(&mut self, asked: usize, agreed: bool) {
        if self.chat.is_working() || self.chat.local.outgoing.is_some() {
            return self.local_error("Review the pending agent request first.");
        }
        if !self.chat.takes_messages() {
            return self.local_error("Check the agent in Chat settings, then retry.");
        }
        let chat = self.chat.chats.now();
        let turn = chat.turns(None).into_iter().find(|t| t.start == asked);
        let (Some(turn), Some(Item::You(message))) = (turn, chat.items.get(asked)) else {
            return;
        };
        if self.can_continue(asked) {
            if !agreed {
                self.chat.billing = Some(asked);
                return;
            }
            if turn.end != chat.items.len()
                || self.needs_consent()
                || !message.dna_available(&self.dna_store())
                || !self.projects.verify_trust_folder()
            {
                return self.local_error("Check the project and account before continuing.");
            }
            let message = message.clone();
            self.chat.billing = None;
            self.finish_writing();
            self.cancel_canvas();
            self.timeline.cancel_drag();
            let base = self.history.project().clone();
            let chat = self.chat.chats.now_mut();
            let index = chat.items.len();
            let prompt = message.for_agent(&base, chat.catch_up(Agent::Emotion, index), true);
            chat.continued.insert(index);
            chat.items.push(Item::You(message));
            self.save_chats();
            self.work(Agent::Emotion, prompt, index, base, 0, Instant::now());
            self.wait_for_agent();
            return;
        }
        if !agreed && chat.may_bill(turn) {
            self.chat.billing = Some(asked);
            return;
        }
        let mut message = message.clone();
        self.chat.billing = None;
        // Earlier versions also returned some billed requests to the waiting list.
        let waiting = &mut self.chat.chats.now_mut().waiting;
        waiting.retain(|request| !message.0.contains(request));
        // Saved without its place in the video if it had only words.
        let frame = self.playhead();
        for request in &mut message.0 {
            if request.generation.is_none()
                && request.picks.is_empty()
                && request.attachments.is_empty()
            {
                request.frame = frame;
            }
        }
        self.send_message(message);
    }

    /// Puts a sent message back into the field, with what it pointed at. The conversation stays as
    /// it is: the agent remembers it.
    pub fn edit_message(&mut self, index: usize) {
        if !self.can_edit_messages() {
            return self.local_error("Finish the current turn and draft first.");
        }
        let Some(Item::You(message)) = self.chat.chats.now().items.get(index) else {
            return;
        };
        let mut requests = message.clone().0;
        let Some(mut last) = requests.pop() else {
            return;
        };
        self.chat.chats.now_mut().waiting.extend(requests);
        let before = last.attachments.len();
        last.attachments
            .retain(|a| !matches!(a, Attachment::Dna(_)));
        if last.attachments.len() < before {
            self.local_error("Choose the style again with @. It belonged to the earlier message.");
        }
        let project = self.history.project().clone();
        let picks = last.picks.iter().map(|pick| pick.clip.clone());
        let picks: Vec<_> = picks.filter(|id| project.clip(id).is_some()).collect();
        if !picks.is_empty() {
            self.timeline.selected = picks.into_iter().collect();
            self.timeline.show_selected(&project);
            self.show_time(last.frame);
        }
        self.chat.attachments = last.attachments;
        let mut input = TextEdit::new(last.words);
        input.focus = input.text.len();
        input.anchor = input.focus;
        input.focused = true;
        self.chat.composer = input;
        self.save_chats();
    }

    /// Whether the field is free to take a message back.
    pub fn can_edit_messages(&self) -> bool {
        // Several requests in one message wait again, and those are sent when a turn ends.
        !self.chat.is_working()
            && self.chat.composer.text.trim().is_empty()
            && self.chat.attachments.is_empty()
            && self.chat.chats.now().steps.is_empty()
            && !self.questions_left()
    }

    pub fn copy_chat(&mut self, tx: &mut Tx) {
        let words = self.chat.chats.now().transcript();
        if words.is_empty() {
            return self.local_error("There is nothing to copy yet.");
        }
        self.chat.replies.copy("chat", words, tx);
        self.local_error("Conversation copied.");
    }

    pub(crate) fn clear_composer(&mut self) {
        self.chat.local.add_open = false;
        self.chat.composer = TextEdit::default();
        self.chat.composer.focused = true;
    }

    pub fn stop_agent(&mut self) {
        if let Some(working) = &self.chat.working {
            self.chat.emotion.stopping = true;
            self.ai
                .managed
                .cancel_batch(self.chat.chats.now().items.get(working.asked));
            if working.watcher.finished() {
                self.end_turn(Err(Failure::Stopped));
            } else {
                working.run.stop();
            }
        }
        self.wait_for_agent();
    }

    /// Takes a message out of the queue.
    pub fn unqueue(&mut self, index: usize) {
        self.chat.queue.remove(index);
        self.save_chats();
    }

    pub fn new_chat(&mut self) {
        if !self.locked() && self.chat.local.job.is_none() {
            self.give_back_queue();
            self.save_review_draft();
            self.ai.managed.form = None;
            self.ai.managed.reviewing = None;
            self.chat.chats.start();
            self.load_review_draft();
            self.save_chats();
            self.chat.fold();
            self.chat.composer.focused = true;
        }
    }

    pub fn open_chat(&mut self, index: usize) {
        if !self.locked() && self.chat.local.job.is_none() {
            self.give_back_queue();
            self.save_review_draft();
            self.ai.managed.form = None;
            self.ai.managed.reviewing = None;
            self.chat.chats.open(index);
            self.load_review_draft();
            self.save_chats();
            self.chat.fold();
        }
    }

    pub(crate) fn prepare_skills(&mut self, agent: Agent) {
        if agent.cli().is_none() || !self.projects.verify_trust_folder() {
            return;
        }
        if let Err(error) = self
            .projects
            .library()
            .prepare_skills(&self.projects.open, agent == Agent::Claude)
        {
            tracing::warn!(%error, "project skill links unavailable, using built-in studio commands");
        }
    }

    pub fn choose_agent(&mut self, agent: Agent) {
        if self.chat.choice.agent != agent {
            self.give_back_queue();
        }
        self.chat.selected_agent = true;
        self.chat.choice.agent = agent;
        self.prepare_skills(agent);
        self.chat.check_selected_agent();
        self.remember_choice();
    }

    pub fn choose_model(&mut self, model: Option<String>) {
        self.give_back_queue();
        self.chat.choice.set_model(model);
        self.remember_choice();
    }

    pub fn choose_effort(&mut self, effort: Option<String>) {
        self.chat.choice.set_effort(effort);
        self.remember_choice();
    }

    pub(crate) fn remember_choice(&mut self) {
        self.remember(CHAT, &self.chat.choice.clone());
    }

    pub fn questions_left(&self) -> bool {
        let asking = self.chat.asking.as_ref();
        asking.is_some_and(|a| matches!(a.ask.about, About::Questions(_)))
    }

    fn next_decision(&mut self) {
        if self.chat.asking.is_none()
            && let Some(ask) = self.chat.queued_asks.pop_front()
        {
            self.bring_up_chat();
            self.chat.asking = Some(Asking {
                ask,
                show_details: false,
                answers: Vec::new(),
                ticked: Default::default(),
            });
        }
    }

    pub fn allow(&mut self, yes: bool) {
        if yes && !self.projects.verify_trust_folder() {
            return self.stop_agent();
        }
        if let (Some(asking), Some(working)) = (self.chat.asking.take(), &self.chat.working) {
            let reply = if yes { Reply::Allow } else { Reply::Refuse };
            working.run.answer(&asking.ask, &reply);
            self.next_decision();
            self.wait_for_agent();
        }
    }

    /// Answers the question shown and goes to the next, or tells the agent all of them.
    pub fn answer(&mut self, answer: String) {
        let Some(mut asking) = self.chat.asking.take() else {
            return;
        };
        let About::Questions(questions) = &asking.ask.about else {
            self.chat.asking = Some(asking);
            return;
        };
        asking.answers.push(answer);
        asking.ticked.clear();
        if asking.answers.len() < questions.len() {
            self.chat.asking = Some(asking);
            return;
        }
        if let Some(working) = &self.chat.working {
            let said = questions.iter().zip(&asking.answers);
            let said: Vec<_> = said.map(|(q, a)| format!("{}\n{a}", q.question)).collect();
            let chat = self.chat.chats.now_mut();
            let mut answer = Message::from(said.join("\n\n"));
            if let Some(dna) = chat.last_dna() {
                answer.0[0]
                    .attachments
                    .push(Attachment::Dna(Box::new(dna.clone())));
            }
            chat.items.push(Item::You(answer));
            let reply = Reply::Answers(asking.answers.clone());
            working.run.answer(&asking.ask, &reply);
        }
        self.next_decision();
        self.wait_for_agent();
    }

    // Turns

    /// Whether an agent is changing the project, so nobody else can. Says so in the header.
    pub fn locked(&mut self) -> bool {
        let locked = self.chat.is_working();
        if locked {
            let wait =
                "The agent is editing the project. Wait for it to finish, or stop it in Chat.";
            self.projects.problem = Some(wait.into());
        }
        locked
    }

    /// Starts on the next message if nothing is in the way.
    fn start_next(&mut self) {
        if self.chat.queue.is_empty() || self.chat.is_working() {
            return;
        }
        // The first approved turn can still be waiting for the CLI check. A failed
        // check returns the draft for review instead of auto-sending it on retry.
        match self.chat.found(self.chat.choice.agent) {
            Some(Found::Looking) => return,
            Some(Found::Ready(_)) => {}
            Some(Found::Missing(_)) | None => return self.give_back_queue(),
        }
        if self.is_importing()
            || !self.chat.local.agent_jobs.is_empty()
            || self.review.photos.saving > 0
            || self.chat.local.job.is_some()
            || self.chat.local.review.is_some()
        {
            return;
        }
        let Some(next) = self.chat.queue.front() else {
            return;
        };
        // An import, a CLI check or another turn can delay either kind of send.
        if !self.projects.verify_trust_folder() {
            return self.chat_folder_changed();
        }
        if self.needs_consent() || (next.automatic && !self.project_trusted()) {
            self.give_back_queue();
            self.show_chat_decision();
            self.local_error("Check the project and account before sending the waiting messages.");
            return;
        }
        if !next.message.dna_available(&self.dna_store()) {
            self.give_back_queue();
            self.local_error(
                "Creative DNA was removed before this turn. Review your waiting requests.",
            );
            return;
        }
        let message = self.chat.queue.pop_front().unwrap().message;
        self.finish_writing();
        self.cancel_canvas();
        self.timeline.cancel_drag();
        let agent = self.chat.choice.agent;
        let project = self.history.project().clone();
        let chat = self.chat.chats.now_mut();
        let asked = chat.items.len();
        chat.begin_scope(&message);
        let prompt = message.for_agent(
            &project,
            chat.catch_up(agent, asked),
            agent == Agent::Emotion,
        );
        chat.items.push(Item::You(message));
        self.chat.away = false;
        self.save_chats();
        self.chat.billing = None;
        self.work(agent, prompt, asked, project, 0, Instant::now());
        self.wait_for_agent();
    }

    fn work(
        &mut self,
        agent: Agent,
        prompt: String,
        asked: usize,
        before: Arc<Project>,
        fixes: u32,
        since: Instant,
    ) {
        // Session recovery and scene fixes also enter here without queueing.
        self.prepare_skills(agent);
        if self.projects.verify_trust_folder() {
            // The agent has to find what is on screen.
            self.save();
            self.projects.saver.flush();
        }
        let Some(folder) = self.projects.verified_folder() else {
            // The folder may have changed during the save. Return an unsent
            // request to drafts, but never queue a continuation or paid retry.
            let chat = self.chat.chats.now_mut();
            if chat.items.len() == asked + 1
                && !chat.continued.contains(&asked)
                && !chat.may_bill(asked..chat.items.len())
                && let Some(Item::You(message)) = chat.items.last()
            {
                self.chat.queue.push_front(Queued {
                    message: message.clone(),
                    automatic: false,
                });
                chat.items.pop();
            }
            return self.chat_folder_changed();
        };
        let known = self.known(&before);
        if let Err(error) = emotion_library::keep_before(&folder, &known) {
            tracing::warn!(%error, "the agent cannot compare with the document before");
        }
        let waker = self.chat.waker();
        let watcher = Watcher::spawn(folder.clone(), known, waker.clone());
        let wake = move || {
            if let Some(w) = &waker {
                w()
            }
        };
        self.chat.emotion.stopping = false;
        let run = if agent == Agent::Emotion {
            self.native_run(folder, &before, &prompt, asked, wake)
        } else {
            let command = match tools::install() {
                Ok(dir) => {
                    let path = dir.path().to_owned();
                    self.ai.bridge = Some(crate::ai::bridge::Bridge::open(dir, folder.clone()));
                    path
                }
                Err(error) => {
                    tracing::warn!(%error, "the agent gets no commands");
                    std::path::PathBuf::new()
                }
            };
            let (model, effort) = self.chat.model();
            let (model, effort) = (model.and_then(|m| m.id.clone()), effort.map(Into::into));
            let chat = self.chat.chats.now();
            let turn = Turn {
                agent,
                verified_project: true,
                document: folder.join("project.json"),
                folder: folder.clone(),
                command: (tools::NAME.into(), command),
                rules: RULES.into(),
                prompt: prompt.clone(),
                model,
                effort,
                session: chat.session(agent).map(|session| session.id.clone()),
            };
            Run::start(&turn, self.chat.tools(), wake)
        };
        self.chat.working = Some(Working {
            snapshot: Instant::now(),
            agent,
            run,
            watcher,
            before,
            prompt,
            asked,
            fixes,
            since,
            seconds: since.elapsed().as_secs(),
        });
    }

    /// Takes in what the agent did. Returns whether something on screen changed.
    pub fn poll_chat(&mut self) -> bool {
        // What is the same for all projects.
        let news = self.poll_service() | self.chat.poll_found();
        let news = news | self.poll_job() | self.poll_emotion();
        news | self.follow_turn() | self.drive_agent_jobs()
    }

    /// The same for a project that is not on screen, without what is there once for all.
    pub(crate) fn poll_turn(&mut self) -> bool {
        self.poll_job() | self.settle_bills() | self.follow_turn() | self.drive_agent_jobs()
    }

    fn follow_turn(&mut self) -> bool {
        let mut news = false;
        let Some(working) = &mut self.chat.working else {
            let queued = !self.chat.queue.is_empty();
            if queued {
                self.start_next();
            }
            return news | (queued && self.chat.is_working());
        };
        // Keep the turn locked while its final code compiles. Never consume an
        // intermediate watcher snapshot after the final read.
        if working.watcher.finished() {
            if self.scenes.working {
                return news;
            }
            self.end_turn(Ok(()));
            return true;
        }
        let (events, seen): (Vec<_>, _) = (working.run.events().collect(), working.watcher.seen());
        news |= !events.is_empty() || seen.is_some();
        // The time it takes is on screen.
        let seconds = working.since.elapsed().as_secs();
        let tick = std::mem::replace(&mut working.seconds, seconds) != seconds;
        news |= tick;
        let stale = (tick || seen.is_some()) && !self.projects.verify_trust_folder();
        if stale {
            working.run.stop();
        }
        let snapshot = working.agent == Agent::Emotion
            && !events.is_empty()
            && (working.snapshot.elapsed().as_secs() >= 1
                || events.iter().any(|e| matches!(e, Event::Asks(_))));
        if snapshot {
            working.snapshot = Instant::now();
        }
        if let Some(project) = seen
            && !stale
        {
            self.take(project);
        }
        for event in events {
            self.hear(event);
        }
        if snapshot && self.chat.is_working() {
            self.save_chats();
        }
        news
    }

    /// Shows the document an agent wrote. All of a turn is one step to undo.
    pub(crate) fn take(&mut self, project: Project) {
        let Some(working) = &self.chat.working else {
            return;
        };
        let before = working.before.clone();
        if self.history.take(STEP, Author::Agent, &before, project) {
            // The file has it already.
            self.show_document();
        }
    }

    /// Brings the chat into sight, as something in it waits for the person. A project that is
    /// not on screen only says so in the list of projects.
    pub(crate) fn show_chat_decision(&mut self) {
        self.bring_up_chat();
        self.tell(News::Waiting);
    }

    fn bring_up_chat(&mut self) {
        // On compact layouts only the most recently opened side panel fits.
        if !self.off_screen && (!self.panels.chat_open || !self.panels.prefers_chat) {
            self.set_open(Panel::Chat, true);
        }
    }

    fn hear(&mut self, event: Event) {
        let Some(agent) = self.chat.working.as_ref().map(|w| w.agent) else {
            return;
        };
        if let Event::Session(id) = &event {
            self.remember_cli_session(agent, id);
        }
        let chat = self.chat.chats.now_mut();
        match event {
            Event::Session(id) => chat.session_mut(agent).id = id,
            Event::Text(words) => chat.say(agent, &words),
            Event::Thinking(words) => chat.think(&words),
            Event::Started(step) => chat.begin_step(step),
            Event::Finished { id, error } => chat.end_step(&id, error),
            Event::Context { tokens, of } => {
                let session = chat.session_mut(agent);
                session.tokens = tokens;
                session.of = of.or(session.of);
            }
            Event::Asks(ask) => {
                if agent == Agent::Claude
                    && let Some(reply) =
                        ask.project_reply(&self.projects.library().folder(&self.projects.open))
                {
                    if !self.projects.verify_trust_folder() {
                        return self.stop_agent();
                    }
                    if let Some(working) = &self.chat.working {
                        working.run.answer(&ask, &reply);
                    }
                    return;
                }
                if self.chat.asking.as_ref().is_none_or(|a| a.ask != ask)
                    && !self.chat.queued_asks.contains(&ask)
                {
                    self.chat.queued_asks.push_back(ask);
                    self.next_decision();
                }
            }
            Event::Ended(how) => self.end_turn(how),
        }
    }

    fn end_turn(&mut self, mut how: Result<(), Failure>) {
        let Some(mut working) = self.chat.working.take() else {
            return;
        };
        self.chat.asking = None;
        self.chat.queued_asks.clear();
        let last = working.watcher.finish();
        let verified = self.projects.verify_trust_folder();
        if !verified {
            how = Err(Failure::Other(FOLDER_CHANGED.into()));
        } else if working.agent == Agent::Emotion {
            self.settle_placements();
        }
        self.chat.chats.now_mut().end_steps();
        let wrong = if !verified
            || (how == Err(Failure::SessionGone)
                && self.chat.chats.now().session(working.agent).is_some())
        {
            None
        } else {
            last.and_then(|read| self.keep(read, &working.before))
        };
        let new_code = self.history.project().scenes != working.before.scenes;
        if wrong.is_none()
            && new_code
            && how.is_ok()
            && working.agent != Agent::Emotion
            && working.fixes < FIXES
            && self.scenes.working
        {
            self.chat.working = Some(working);
            return;
        }
        let Working {
            agent,
            run,
            before,
            prompt,
            asked,
            fixes,
            since,
            ..
        } = working;
        drop(run);
        let chat = self.chat.chats.now_mut();

        if how == Err(Failure::SessionGone) && chat.session(agent).is_some() {
            // It starts over, with the conversation told again.
            chat.forget_session(agent);
            let earlier = chat.catch_up(agent, asked);
            let prompt = match earlier {
                Some(earlier) if !prompt.starts_with("<earlier_conversation>") => {
                    format!(
                        "<earlier_conversation>\n{earlier}\n</earlier_conversation>\n\n{prompt}"
                    )
                }
                _ => prompt,
            };
            return self.work(agent, prompt, asked, before, fixes, since);
        }

        let chat = self.chat.chats.now_mut();
        if let (Some(wrong), Ok(())) = (&wrong, &how)
            && agent != Agent::Emotion
            && fixes < FIXES
        {
            chat.items.push(Item::Note(Note::Fixing));
            chat.is_up_to_date(agent);
            let prompt = format!(
                "The app cannot use the document as you left it, so the person sees the last one \
                 that worked. Fix it.\n\n{wrong}"
            );
            return self.work(agent, prompt, asked, before, fixes + 1, since);
        }

        if let Some(mistake) = self.scenes.error.clone().filter(|_| new_code)
            && how.is_ok()
            && agent != Agent::Emotion
            && fixes < FIXES
        {
            let chat = self.chat.chats.now_mut();
            chat.items.push(Item::Note(Note::Fixing));
            chat.is_up_to_date(agent);
            let prompt = format!(
                "The scenes do not compile, so the person sees the code from before. Fix them.\n\n\
                 {mistake}"
            );
            return self.work(agent, prompt, asked, before, fixes + 1, since);
        }

        let changed = **self.history.project() != *before;
        let mut charge = None;
        let mut refused = false;
        if agent == Agent::Emotion
            && let Some(client) = self
                .chat
                .emotion
                .result
                .take()
                .and_then(|rx| rx.try_recv().ok())
        {
            let scope = client.account();
            if let Some(reason) = client.refusal {
                refused = true;
                if let Some(words) = crate::emotion::refusal(&reason) {
                    how = Err(Failure::Other(words))
                }
                self.refresh_emotion();
            }
            if let Some(turn) = client.turn {
                if client.limited || how.is_err() {
                    self.chat
                        .chats
                        .now_mut()
                        .interrupted
                        .insert(asked.to_string(), scope);
                }
                charge = Some(crate::emotion::Charge {
                    confirming: client.bill.is_some(),
                    id: turn.id.clone(),
                    ceiling: turn.ceiling_credits,
                    amount: None,
                    estimated: false,
                });
                if let Some(rx) = client.bill {
                    self.chat.emotion.pending.push((turn.id, rx))
                }
            }
        }
        let place = Place::of(&before, self.history.project());
        if verified && (wrong.is_some() || changed) {
            // In the app's own writing, and over a document that cannot be used.
            self.scenes.saves(&self.history.project().scenes);
            self.projects.save(self.history.project().clone());
        } else {
            // It may have said that the project is locked.
            self.projects.problem = None;
        }
        let chat = self.chat.chats.now_mut();
        let went_well = how.is_ok() && wrong.is_none();
        if !went_well {
            self.chat.local.agent_jobs.clear();
            self.chat.local.agent_export = false;
            self.ai.managed.cancel_batch(chat.items.get(asked));
        }
        if let Some(wrong) = wrong {
            chat.items.push(Item::Note(Note::Broken(wrong)));
        }
        // Waiting requests travel with the next message. Keep a potentially
        // billed failure in history for explicit Retry or Continue only.
        if !went_well
            && charge.is_none()
            && !chat.may_bill(asked..chat.items.len())
            && let Some(Item::You(message)) = chat.items.get(asked)
            && (refused
                || message.0.iter().any(|r| {
                    r.attachments.iter().any(|a| {
                        matches!(
                            a,
                            crate::request::Attachment::Mark(_)
                                | crate::request::Attachment::Dna(_)
                                | crate::request::Attachment::Timeline(_)
                        )
                    })
                }))
        {
            self.chat.queue.push_front(Queued {
                message: message.clone(),
                automatic: false,
            });
        }
        let stopped = how == Err(Failure::Stopped);
        if let Err(failure) = how {
            if failure == Failure::SignedOut {
                let missing = Found::Missing(Missing::SignedOut);
                self.chat.set_found(agent, missing);
            }
            let note = match failure {
                Failure::Stopped if agent == Agent::Emotion && !self.chat.emotion.stopping => {
                    Note::Interrupted
                }
                Failure::Stopped => Note::Stopped,
                Failure::SignedOut => Note::SignedOut(agent),
                Failure::Refused(what) => Note::Refused(what),
                Failure::SessionGone => Note::Failed("the conversation no longer exists".into()),
                Failure::Other(words) => Note::Failed(words),
            };
            self.chat.chats.now_mut().items.push(Item::Note(note));
        }
        let fonts = self.fonts.end_turn(&before, self.history.project());
        let chat = self.chat.chats.now_mut();
        chat.items.extend(fonts.into_iter().map(Item::Note));
        // Last, as it has the button to undo the turn.
        if changed {
            chat.items.push(Item::Note(Note::Changed));
        }
        #[cfg(test)]
        crate::emotion::cut("chat");
        chat.outcomes.push(Outcome {
            charge,
            items: asked..chat.items.len(),
            seconds: since.elapsed().as_secs(),
            place,
        });
        chat.is_up_to_date(agent);
        self.finish_template_proposal(went_well && verified);
        self.save_chats();
        // What waits for the person is still there after the turn.
        if self.pages.news != News::Waiting {
            self.tell(match went_well || stopped {
                true => News::Done,
                false => News::Failed,
            });
        }
        if went_well {
            self.start_next();
        } else {
            self.give_back_queue();
        }
    }

    /// Shows the document a turn ended with. Returns what is wrong if it cannot be used.
    fn keep(&mut self, last: Read, before: &Arc<Project>) -> Option<String> {
        match last {
            Ok(project) => {
                if self.history.take(STEP, Author::Agent, before, project) {
                    self.show_document();
                }
                None
            }
            Err(problems) => Some(tools::list(&problems)),
        }
    }

    /// After a turn that did not go well the person decides about the messages behind it.
    pub fn give_back_queue(&mut self) {
        self.cancel_outgoing();
        if self.chat.queue.is_empty() {
            return;
        }
        let queued = self.chat.queue.drain(..).flat_map(|turn| turn.message.0);
        let mut requests: Vec<_> = queued.collect();
        requests.append(&mut self.chat.chats.now_mut().waiting);
        self.chat.chats.now_mut().waiting = requests;
        self.save_chats();
    }

    /// Ends a turn as the window closes. What the agent changed so far stays.
    pub fn close_chat(&mut self) {
        self.stop_local();
        self.give_back_queue();
        if let Some(working) = &self.chat.working {
            working.run.finish();
            self.poll_turn();
            if self
                .chat
                .working
                .as_ref()
                .is_some_and(|w| w.watcher.finished())
            {
                self.end_turn(Err(Failure::Stopped));
            }
        }
    }

    // Keeping conversations

    pub fn read_chats(&self) -> Chats {
        let folder = self.projects.library().folder(&self.projects.open);
        let mut chats = Chats::load(&folder);
        chats.keep_cli_sessions(|agent, id| self.owns_cli_session(agent, id));
        chats
    }

    pub fn save_chats(&mut self) {
        // Returning a queued request must never overwrite the replacement's chat.
        if !self.projects.verify_trust_folder() {
            return;
        }
        let now = self.chat.chats.now_mut();
        now.draft.clone_from(&self.chat.attachments);
        now.typed.clone_from(&self.chat.composer.text);
        // A queued turn can be waiting for images or for another turn. If the app exits,
        // restore those requests for review, never resume a send without user input.
        let queued = self
            .chat
            .queue
            .iter()
            .map(|turn| &turn.message)
            .chain(self.chat.local.outgoing.iter())
            .flat_map(|m| m.0.iter())
            .cloned()
            .collect::<Vec<_>>();
        let n = queued.len();
        now.waiting.splice(..0, queued);
        let serialized = self.chat.chats.encode();
        self.chat.chats.now_mut().waiting.drain(..n);
        match serialized {
            Ok(json) => self.projects.save_beside(Chats::FILE, json),
            Err(error) => tracing::warn!(%error, "the conversation was not saved"),
        }
    }

    /// A snapshot shows the end of a turn, or the question it waits with.
    pub fn wait_for_agent(&mut self) {
        let clock = Instant::now();
        while rune::is_headless()
            && !self.off_screen
            && self.chat.is_working()
            // A stopped question cannot receive an answer. Give its worker time to exit
            // before taking the headless snapshot, even when rendering outruns the worker.
            && (self.chat.asking.is_none()
                || (self.chat.emotion.stopping && clock.elapsed().as_secs() < 5))
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.poll_scenes();
            self.poll_fonts();
            self.poll_chat();
            self.poll_bridge();
            self.drive_generation(clock.elapsed().as_secs_f64(), |_| {});
        }
    }
}
