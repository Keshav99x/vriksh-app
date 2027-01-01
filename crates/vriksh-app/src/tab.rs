//! One chat and its agent. Nothing here draws, so it can be tested without a window.

use crate::calls::Helper;
use crate::app::browsing::OwnAsk;
use crate::programs::{Programs, CODEX_SANDBOX};
use vriksh_core::accounts::Accounts;
use vriksh_core::agent::*;
use vriksh_core::everywhere::{self, Change, Everywhere};
use vriksh_core::link::{self, Access, Call, Link, Links};
use vriksh_core::secrets::{covered, hide, hide_typed, types};
use vriksh_core::servers::Offer;
use vriksh_core::skills::Kept;
use vriksh_core::{manners, naming, todo};
use vriksh_core::memory::{self, Entry, Notes, Told, TooLong};
use vriksh_core::projects::Project;
use vriksh_core::session::{Jobs, Session};
use vriksh_core::copies::Copy;
use vriksh_core::store::{folder_key, held_notes, Chat, Role, Store};
use vriksh_core::usage::Counted;
use vriksh_core::{changed, claude, codex, grok, opencode};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub mod files;
pub mod forks;
mod handover;
pub mod inside;
mod models;
pub mod rest;
mod points;
pub mod resets;
pub mod own;
pub mod queue;
pub mod reading;
pub(crate) mod side;
pub use side::{Quote, Side};
pub use models::plain_name;
pub(crate) use models::tidy;

/// How long an agent gets to stop by itself before it is ended.
const STOP_PATIENCE: Duration = Duration::from_secs(3);

/// After this long without a word from the agent, the user is told and may try again.
pub const QUIET: Duration = Duration::from_secs(30);

pub enum Agent {
    Claude(claude::Claude),
    Codex(codex::Codex),
    OpenCode(opencode::OpenCode),
    Grok(grok::Grok),
}

macro_rules! each {
    ($self:expr, $agent:ident => $act:expr) => {
        match $self {
            Agent::Claude($agent) => $act,
            Agent::Codex($agent) => $act,
            Agent::OpenCode($agent) => $act,
            Agent::Grok($agent) => $act,
        }
    };
}

impl Adapter for Agent {
    fn command(&self) -> Command {
        each!(self, a => a.command())
    }
    fn start(&mut self) {
        each!(self, a => a.start())
    }
    fn line(&mut self, line: &str) -> Vec<Event> {
        each!(self, a => a.line(line))
    }
    fn send(&mut self, prompt: &Prompt) {
        each!(self, a => a.send(prompt))
    }
    fn add(&mut self, id: &str, prompt: &Prompt) -> bool {
        each!(self, a => a.add(id, prompt))
    }
    fn change(&mut self, settings: &Settings) -> bool {
        each!(self, a => a.change(settings))
    }
    fn answer(&mut self, id: &str, answer: &Answer) {
        each!(self, a => a.answer(id, answer))
    }
    fn stop(&mut self) {
        each!(self, a => a.stop())
    }
    fn only_talks(&self) -> bool {
        each!(self, a => a.only_talks())
    }
    fn must_stay(&self) -> bool {
        each!(self, a => a.must_stay())
    }
    fn outgoing(&mut self) -> Vec<String> {
        each!(self, a => a.outgoing())
    }
}

pub fn modes(kind: AgentKind) -> &'static [Mode] {
    match kind {
        AgentKind::Claude => claude::MODES,
        AgentKind::Codex => codex::MODES,
        AgentKind::OpenCode => opencode::MODES,
        AgentKind::Grok => grok::MODES,
    }
}

/// The mode a new chat starts in: it asks before anything risky.
pub fn first_mode(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "default",
        _ => "ask",
    }
}

/// Whether the user is asked in this mode before a file of the project changes, or none is changed.
pub fn asks_first(kind: AgentKind, mode: &str) -> bool {
    matches!(mode, "default" | "plan" | "read-only" | "ask-first") || mode == "ask" && kind != AgentKind::Codex
}

/// One message on screen.
pub struct Shown {
    pub id: Option<i64>,
    /// The agent's own name for it, while it is still being written.
    pub item: String,
    pub role: Role,
    pub text: String,
    pub images: Vec<String>,
    /// When it was written, in seconds. 0 if that is not known.
    pub at: i64,
    /// Whether the user likes it, and whether the agent has been told so.
    pub liked: Option<bool>,
    pub told: bool,
    /// What it saved to the memory of all projects, if that can be taken back.
    pub undo: Option<Vec<Change>>,
    /// The same for project.md.
    pub page: Option<memory::Saved>,
    pub sent_memory: Option<Vec<(String, String)>>,
    /// What the turn that ends here changed in the project.
    pub files: Option<files::Files>,
    /// The user opened it to see more.
    pub open: bool,
    /// On the first of several steps: the user opened all of them.
    pub steps_open: bool,
    pub status: Option<ToolStatus>,
    /// What a command said, and what a helper did.
    pub inside: inside::Inside,
    /// Width and height when last drawn, so far-away messages need no drawing.
    pub drawn: Option<(f32, f32)>,
    /// Drawing it failed once. Plain text is used from then on.
    pub plain: bool,
    /// The agent read it in the middle of its work, so it belongs to the request before it.
    pub added: bool,
}

impl Shown {
    fn new(id: Option<i64>, role: Role, text: String) -> Self {
        Self { id, item: String::new(), role, text, images: Vec::new(), at: now_seconds(), liked: None, told: false, undo: None, page: None, sent_memory: None, files: None, open: false, steps_open: false, status: None, inside: Default::default(), drawn: None, plain: false, added: false }
    }

    /// A message of the user that began a turn.
    pub fn is_request(&self) -> bool {
        self.role == Role::User && !self.added
    }

    /// One of the agent's own steps. A helper it asked says more, so that one stands alone.
    pub fn is_step(&self) -> bool {
        self.role == Role::Tool && !self.text.starts_with("Asked ")
    }

    /// Words that never came. Nothing is drawn for them.
    pub(crate) fn is_nothing(&self) -> bool {
        self.role == Role::Agent && self.text.trim().is_empty()
    }

    /// What the user should see: an agent's notes for project.md are left out.
    pub fn visible(&self) -> String {
        if self.role == Role::Agent { visible(&self.text) } else { self.text.clone() }
    }
}

fn visible(reply: &str) -> String {
    if naming::arriving(reply) {
        return String::new();
    }
    let mut shown = memory::split_notes(reply).0;
    // The start of the hidden block, while it is still arriving.
    if let Some(at) = shown.rfind("```") {
        let start = shown[at..].trim_end();
        if start.len() > 3 && memory::FENCES.iter().any(|fence| fence.starts_with(start)) {
            shown.truncate(at);
        }
    }
    let line = shown.rfind('\n').map_or(0, |at| at + 1);
    if shown.len() - line > 3 && [memory::TAG, memory::COMMENT].iter().any(|mark| mark.starts_with(shown[line..].trim_end())) {
        shown.truncate(line);
    }
    shown
}

/// A message of the user that is being changed. The first one stays in the chat as it was.
pub struct Edit {
    pub at: usize,
    pub text: String,
    /// It has just been opened.
    pub new: bool,
}

/// What stands where a reply would have been.
pub const STOPPED: &str = "Stopped";
/// The same when Vriksh itself ended in the middle of it.
pub const INTERRUPTED: &str = "Interrupted: Vriksh ended before this reply was complete";
/// At most this much of a reply is lost when Vriksh or the PC ends in the middle of it.
const WRITE_EVERY: Duration = Duration::from_secs(2);

pub struct Asking {
    pub id: String,
    pub ask: Ask,
    /// The options chosen so far, for each question.
    pub chosen: BTreeMap<String, Vec<String>>,
    /// What was typed instead, for each question.
    pub typed: BTreeMap<String, String>,
    /// Title and detail without what looks like a password or a key, if there is any.
    pub covered: Option<(String, String)>,
    /// The user wants to see it all the same.
    pub uncovered: bool,
    pub helper_choice: Option<crate::calls::Choice>,
}

impl Asking {
    pub fn new(id: String, ask: Ask) -> Self {
        let covered = match &ask {
            Ask::Permission { title, detail, .. } => {
                let (all, typed) = (format!("{title}\n{detail}"), types(title));
                let hidden = if typed { hide_typed(&all) } else { hide(&all) };
                (hidden != all).then(|| hidden.split_once('\n').map(|(title, detail)| (title.to_owned(), detail.to_owned()))).flatten()
            }
            Ask::Questions(_) => None,
        };
        Self { id, ask, chosen: BTreeMap::new(), typed: BTreeMap::new(), covered, uncovered: false, helper_choice: None }
    }
}

pub type Tell = Arc<dyn Fn(i64, u64, Event) + Send + Sync>;

/// What the user has added for a chat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kit {
    pub tools: Vec<Offer>,
    pub skills: Vec<Kept>,
    /// Vriksh's own server for Blender is on.
    pub blender: bool,
}

/// What the user did since the last message, as it was told to the agent.
#[derive(Default)]
struct News {
    likes: Vec<(i64, bool)>,
    undone: String,
    /// It was asked for the notes that it owes.
    notes: bool,
    /// All that Vriksh said, and whether that begins a conversation.
    said: String,
    anew: bool,
}

pub struct Tab {
    pub(crate) accounts: Accounts,
    pub chat: Chat,
    pub messages: Vec<Shown>,
    /// Why its messages could not be read. They are still there, so it is never treated as empty.
    pub unread: Option<String>,
    pub draft: String,
    /// The earlier message that the arrow up put into the box, and which one it is.
    recalled: Option<(usize, String)>,
    /// A selected part of the chat that goes with the next message.
    pub quote: Option<Quote>,
    pub images: Vec<PathBuf>,
    pub editing: Option<Edit>,
    /// Messages that were written while the agent worked, in their order.
    pub queue: Vec<queue::Waiting>,
    /// What of the message box is saved, and since when.
    unsent: queue::Unsent,
    unsent_at: Instant,
    /// The last message that this agent knows from before. It goes on with its own conversation, and has not answered yet.
    pub goes_on: Option<i64>,
    /// The agent of this chat was here before.
    pub earlier: Option<own::Earlier>,
    /// What the user made of the handover. It goes as it is, once.
    pub handed: Option<String>,
    /// Files whose copies are being made for the message.
    pub reading: Vec<reading::Reading>,
    /// The user sent the message before they were done.
    pub sends_then: bool,
    pub models: Vec<Model>,
    /// The names of models that were told before, for a chat whose agent is not connected yet.
    pub(crate) known_names: HashMap<String, String>,
    /// The exact model that answers in this chat, once it has told.
    pub using: Option<String>,
    pub skills: Vec<Skill>,
    pub asks: Vec<Asking>,
    /// What this chat has used, as far as it was counted.
    pub tokens: Option<Counted>,
    pub account: Option<(bool, String)>,
    pub sign_in: Option<String>,
    /// A sign-in was started and waits for the user's browser.
    pub signing_in: bool,
    /// Its page. Only kept in memory, and never logged or saved.
    pub sign_in_page: Option<String>,
    /// Why notes for project.md are still waiting.
    pub unsaved: Option<String>,
    pub limit: Option<String>,
    /// When that limit starts anew, if the agent said so.
    pub resets_at: Option<i64>,
    /// The user lets the chat go on by itself then.
    pub goes_on_at: Option<resets::GoesOn>,
    pub busy: bool,
    pub(crate) automated: bool,
    pub(crate) last_outcome: Option<Outcome>,
    pub last_failed: bool,
    pub thinking: bool,
    /// The agent's own to-do list for this turn, if it keeps one.
    pub plan: Vec<Point>,
    /// The user sees only the point in progress.
    pub plan_folded: bool,
    /// Since when one of the agent's steps has been running.
    pub step_since: Option<Instant>,
    pub stopping: Option<Instant>,
    /// When the user's message was sent.
    pub since: Option<Instant>,
    /// When the agent last did something in this turn.
    pub heard: Option<Instant>,
    /// Why the agent waits, in its own words. It goes on by itself.
    pub trouble: Option<String>,
    /// Warnings the user closed, with what they said. Each comes back when it happens again or says something else.
    pub hidden: BTreeMap<&'static str, String>,
    /// Something the app could not do, shown until the next message.
    pub problem: Option<String>,
    /// A page the user's browser should open.
    pub open_page: Option<String>,
    /// The user chose the sandbox of their Codex settings over the app's choice.
    pub usual_sandbox: bool,
    /// How this chat's agent reaches the app to ask another agent.
    pub links: Option<Arc<Links>>,
    /// What the user made of its folder, if it is in a project.
    pub project: Option<Project>,
    /// project.md is too long to send all of it each time.
    pub too_long: Option<TooLong>,
    /// How many older messages of this chat are not in `messages`, and the first of those.
    left_out: usize,
    first: Vec<Shown>,
    /// Agents may search this project's documents and code.
    pub search: bool,
    /// The memory of all projects.
    pub memory: Option<Arc<Everywhere>>,
    /// Copies of the project's files, to see and undo what the agent changed.
    pub(crate) snapshots: Option<Arc<vriksh_core::snapshots::Snapshots>>,
    turn: files::Now,
    /// It works in a copy of the project, beside others that do the same job.
    pub copy: Option<Arc<Copy>>,
    /// It is one of several on a job. Without its copy it does not begin.
    pub in_job: bool,
    /// This chat is beside another one.
    pub side: Option<Side>,
    /// The version of this agent did not pass its trial, so it may only read and talk.
    pub only_talks: bool,
    /// Where the part stands that the user selected in the main chat, for the agent.
    pub selected: String,
    /// The running agent was started with the tool that looks into it.
    pub(crate) recalls: bool,
    session_project: String,
    /// Lines for `about-me.md` that the user has not decided on.
    pub proposals: Vec<(i64, String)>,
    /// The folder has a project.md of the user, who has not said yet whether Vriksh may add to it.
    pub page_asked: bool,
    /// The user opened or closed something in the chat, so for a few frames the page stays where it is.
    pub steady: u8,
    /// The user sent something, so for a few frames the chat goes to its end, wherever it was.
    pub to_end: u8,
    /// The message that the user wants to see, by its id, and when it came into view.
    pub look_at: Option<(i64, Option<f64>)>,
    /// Its agent was ended because nobody used it. It starts again when the user begins to write.
    pub rests: bool,
    pub(crate) used: rest::Used,
    /// How many tokens the agent reads again with each message, as far as it has told since it started.
    pub(crate) size: Option<u64>,
    /// It shortens the chat by itself right now, and how long that was before.
    pub(crate) shortens: Option<u64>,
    /// How long the chat was before it was shortened, and what the first message after that read.
    shorter: Option<(u64, Option<u64>)>,
    /// Commands that still ran when their turn was over, by the agent's name and the number of the message. Codex tells later how they end.
    goes_past: Vec<(String, i64)>,
    /// The words that are marked, while the user searches in this chat.
    pub sought: crate::app::searching::Sought,
    /// Why something for the memory is still waiting.
    pub unkept: Option<String>,
    /// A question of the browser that the user has not answered yet.
    own_asks: Vec<OwnAsk>,
    /// Git keeps the private notes of this project.
    pub(crate) in_git: crate::private::Warning,
    /// What the user has added for this chat.
    pub kit: Kit,
    /// Which switches of added tools and skills are on.
    pub on: BTreeSet<String>,
    /// Skills that the user did not want here when they were named.
    pub unwanted: BTreeSet<String>,
    /// The skill that fits the draft.
    pub fitting: crate::app::added::Fitting,
    /// The skills that Grok Build was told about.
    skills_told: Vec<String>,
    /// Whether the running agent was started with the tools for searching.
    offered: (bool, Kit, bool),
    /// The models of this PC that the running OpenCode was started with.
    local: Vec<vriksh_core::free::Local>,
    /// The names of the models that cost nothing, as far as OpenCode has said.
    pub free: Arc<std::collections::HashSet<String>>,
    /// Whom the user called into their last message with an @. Each may be asked once without another question.
    pub(crate) called_in: Vec<String>,
    /// Agents may ask each other here without asking the user first.
    pub auto_calls: bool,
    /// An account of these kinds ran out in this chat, so another one is only used when the user says so.
    pub(crate) ran_out: Vec<AgentKind>,
    /// A call the user has not decided on yet.
    pub(crate) waiting: Option<Call>,
    pub(crate) helper: Option<Helper>,
    /// Counts the helpers.
    pub(crate) calls: u64,
    /// The agent runs only to look at its account, because there is no project yet.
    session: Option<Session<Agent>>,
    /// Counts sessions, so the last words of an ended one are not mistaken for the new one's.
    run: u64,
    /// A conversation that the agent has begun but not used. It keeps none before the first answer.
    pub begun: Option<String>,
    /// The agent has no conversation that goes with this chat, so its next message brings the chat along.
    forgotten: bool,
    asked: String,
    /// What the agent was really given for it, with the earlier chat after a switch.
    given: Prompt,
    sent_memory: Option<Vec<(String, String)>>,
    /// The primary and the other folders that the agent was told about in this conversation.
    pub told: Option<Vec<String>>,
    /// The same in a message that it has not answered yet.
    telling: Option<Vec<String>>,
    /// The lines of the memory that it was given in this conversation. `None` if it may not know them any more, or if a
    /// version of Vriksh before 0.21 told it.
    rules: Option<Told>,
    /// The same in a message that it has not answered yet.
    telling_rules: Option<Told>,
    /// The same for what the user did since the last message.
    telling_news: Option<News>,
    /// What Vriksh has said in this conversation since it was opened, so that no line of the memory comes twice.
    known: String,
    asked_images: Vec<PathBuf>,
    turn_from: usize,
    /// When the user sent the message of this turn, by the clock that files have.
    begun_at: SystemTime,
    /// The agent has to be started once more.
    again: bool,
    /// Its account was signed in or out, or got a key, since the agent started. It only looks for that when it starts.
    pub(crate) old_keys: bool,
    /// The message with text that is not saved yet, and when the last was.
    unwritten: Option<usize>,
    written: Instant,
    /// The last turn left no notes that could be saved, so the agent is asked for them with the next message.
    owes_notes: bool,
    /// The agent was asked for a name for this chat and has not given it yet.
    naming: bool,
}

/// A message as it is shown.
fn show(m: vriksh_core::store::Message) -> Shown {
    // Older chats were saved as they were. That stays so, and only the view leaves out what looks like a key.
    let text = if m.role == Role::Tool { covered(&m.text) } else { m.text };
    let mut shown = Shown::new(Some(m.id), m.role, text);
    (shown.images, shown.at, shown.liked, shown.told) = (m.images, m.at, m.liked, m.told);
    shown
}

impl Tab {
    pub fn open(store: &Store, chat: Chat) -> Self {
        let mut unread = None;
        let messages = store.messages(chat.id, None, 2000).unwrap_or_else(|error| {
            unread = Some(format!("The messages of this chat could not be read, so nothing can be sent here. Nothing was deleted. {error}"));
            Vec::new()
        });
        // If it cannot be read, the user is asked, which is the careful choice.
        let auto_calls = matches!(store.calls(chat.id), Ok(Some(calls)) if calls == "auto");
        // A new agent also gets the first requests, however long the chat is.
        let begin = messages.first().map_or(0, |m| m.id);
        let left_out = store.count_before(chat.id, begin).unwrap_or(0);
        let first = if left_out > 0 { store.first_messages(chat.id, begin, 400).unwrap_or_default() } else { Vec::new() };
        let (messages, first) = (messages.into_iter().map(show), first.into_iter().map(show).collect());
        let chat_id = chat.id;
        let mut tab = Self {
            accounts: store.accounts.clone(),
            messages: messages.collect(),
            problem: unread.clone(),
            unread,
            chat,
            draft: String::new(),
            quote: None,
            copy: None,
            in_job: false,
            side: None,
            only_talks: false,
            selected: String::new(),
            images: Vec::new(),
            editing: None,
            queue: Vec::new(),
            unsent: Default::default(),
            recalled: None,
            unsent_at: Instant::now(),
            goes_on: None,
            earlier: None,
            handed: None,
            reading: Vec::new(),
            sends_then: false,
            models: Vec::new(),
            using: None,
            skills: Vec::new(),
            asks: Vec::new(),
            tokens: None,
            known_names: HashMap::new(),
            account: None,
            sign_in: None,
            signing_in: false,
            sign_in_page: None,
            unsaved: None,
            limit: None,
            resets_at: None,
            goes_on_at: None,
            busy: false,
            automated: false,
            last_outcome: None,
            last_failed: false,
            thinking: false,
            plan: Vec::new(),
            plan_folded: false,
            step_since: None,
            stopping: None,
            since: None,
            heard: None,
            trouble: None,
            hidden: BTreeMap::new(),
            open_page: None,
            usual_sandbox: false,
            links: None,
            project: None,
            too_long: None,
            left_out: 0,
            first: Vec::new(),
            search: false,
            memory: None,
            snapshots: None,
            turn: None,
            recalls: false,
            session_project: String::new(),
            proposals: Vec::new(),
            page_asked: false,
            steady: 0,
            to_end: 0,
            look_at: None,
            sought: Default::default(),
            rests: false,
            used: Default::default(),
            size: None,
            shortens: None,
            shorter: None,
            goes_past: Vec::new(),
            unkept: None,
            own_asks: Vec::new(),
            in_git: Default::default(),
            kit: Kit::default(),
            on: BTreeSet::new(),
            unwanted: BTreeSet::new(),
            fitting: Default::default(),
            called_in: Vec::new(),
            skills_told: Vec::new(),
            offered: Default::default(),
            local: Vec::new(),
            free: Default::default(),
            auto_calls,
            ran_out: Vec::new(),
            waiting: None,
            helper: None,
            calls: 0,
            session: None,
            run: 0,
            begun: None,
            forgotten: false,
            asked: String::new(),
            given: Prompt::default(),
            sent_memory: None,
            told: None,
            telling: None,
            rules: None,
            telling_rules: None,
            telling_news: None,
            known: String::new(),
            asked_images: Vec::new(),
            turn_from: 0,
            begun_at: SystemTime::now(),
            again: false,
            old_keys: false,
            unwritten: None,
            written: Instant::now(),
            owes_notes: false,
            naming: false,
        };
        (tab.left_out, tab.first) = (left_out, first);
        tab.forgotten = tab.chat.conversation.is_none();
        tab.told = tab.keep(store.told_folders(tab.chat.id)).flatten().filter(|_| !tab.forgotten);
        let rules = tab.keep(store.setting(&told_setting(tab.chat.id))).flatten();
        tab.rules = rules.filter(|_| tab.told.is_some()).and_then(|rules| serde_json::from_str(&rules).ok());
        if let Some(words) = tab.keep(store.setting(&git_setting(&tab.chat.project))).flatten() {
            tab.hidden.insert("git", words);
        }
        if tab.unread.is_none() {
            tab.read_unsent(store);
            tab.read_go_on(store);
        }
        tab.recall_names(store);
        tab.tokens = tab.keep(store.tokens(chat_id)).flatten();
        tab.read_proposals(store);
        let all = tab.messages.len();
        tab.read_about(store, all);
        if tab.unread.is_none() && tab.keep(store.setting(&turn_setting(chat_id))).flatten().is_some() {
            tab.note(store, INTERRUPTED.into());
            tab.keep(store.drop_setting(&turn_setting(chat_id)));
        }
        tab.arrive_again(store);
        tab.owes_notes = tab.messages.last().is_some_and(|m| m.role == Role::Note && was_cut_off(&m.text));
        // Notes that could not be written last time.
        tab.write_notes(store);
        tab
    }

    /// What is known of the first `count` messages beside their words.
    fn read_about(&mut self, store: &Store, count: usize) {
        let chat = self.chat.id;
        let saved = self.keep(store.saved(chat)).unwrap_or_default();
        let mut pages = self.keep(store.page_saved(chat)).unwrap_or_default();
        let range = &self.messages[..count];
        let from = range.first().and_then(|m| m.id).unwrap_or(0);
        let to = range.last().and_then(|m| m.id).unwrap_or(0);
        let mut sent = self.keep(store.sent_memory(chat, from, to)).unwrap_or_default();
        let failed = self.keep(store.failed_steps(chat)).unwrap_or_default();
        let added = self.keep(store.added(chat)).unwrap_or_default();
        for shown in self.messages[..count].iter_mut().chain(&mut self.first) {
            shown.added = shown.id.is_some_and(|id| added.contains(&id));
        }
        for (message, changes) in saved {
            if let Some(shown) = self.messages[..count].iter_mut().find(|m| m.id == Some(message)) {
                shown.undo = Some(changes);
            }
        }
        for shown in &mut self.messages[..count] {
            let Some(id) = shown.id else { continue };
            shown.page = pages.remove(&id);
            shown.sent_memory = sent.remove(&id);
            if failed.contains(&id) {
                shown.status = Some(ToolStatus::Failed);
            }
        }
    }

    /// Makes sure that a message is shown, however old it is. While the agent works, the messages stay as they are.
    pub fn reach(&mut self, store: &Store, message: i64) -> bool {
        if self.messages.iter().any(|m| m.id == Some(message)) {
            return true;
        }
        let Some(begin) = self.messages.first().and_then(|m| m.id).filter(|begin| message < *begin && !self.busy) else { return false };
        // With a few before it.
        let Some(earlier) = self.keep(store.messages_since(self.chat.id, message, 40, begin)) else { return false };
        let count = earlier.len();
        self.messages.splice(0..0, earlier.into_iter().map(show));
        self.read_about(store, count);
        self.left_out = self.left_out.saturating_sub(count);
        if self.left_out == 0 {
            self.first.clear();
        } else if let Some(begin) = self.messages[0].id {
            self.first.retain(|m| m.id < Some(begin));
        }
        self.turn_from += count;
        if let Some(edit) = &mut self.editing {
            edit.at += count;
        }
        if let Some(at) = &mut self.unwritten {
            *at += count;
        }
        self.messages.iter_mut().for_each(|m| m.drawn = None);
        self.messages.iter().any(|m| m.id == Some(message))
    }

    /// Whether the user should make project.md shorter.
    pub fn look_at_length(&mut self) {
        let project = Path::new(&self.chat.project);
        self.too_long = if self.chat.project.is_empty() || memory::is_the_users(project) { None } else { memory::too_long(project, self.chat.id) };
    }

    /// The user's name for the agent of this chat.
    pub fn agent_name(&self) -> String {
        self.accounts.name(&self.chat.account)
    }

    /// Where the messages of the last turn begin.
    pub fn turn_from(&self) -> usize {
        self.turn_from
    }

    pub fn started(&self) -> bool {
        !self.messages.is_empty() || self.unread.is_some()
    }

    pub fn connected(&self) -> bool {
        self.session.is_some()
    }

    /// Whether an agent has written something here.
    pub fn answered(&self) -> bool {
        self.messages.iter().any(|m| m.role == Role::Agent)
    }

    pub fn mode(&self) -> &'static Mode {
        let modes = modes(self.chat.agent);
        if self.side.is_some() || self.only_talks {
            let id = side::side_mode(self.chat.agent);
            return modes.iter().find(|m| m.id == id).unwrap_or(&modes[0]);
        }
        modes.iter().find(|m| m.id == self.chat.mode).unwrap_or_else(|| {
            let first = first_mode(self.chat.agent);
            modes.iter().find(|m| m.id == first).unwrap_or(&modes[0])
        })
    }

    pub fn asks_first(&self) -> bool {
        asks_first(self.chat.agent, self.mode().id)
    }

    /// Whether this chat may change files, for the warning about two chats in one folder.
    pub fn may_write(&self) -> bool {
        self.side.is_none() && !self.only_talks && !matches!(self.mode().id, "plan" | "read-only")
    }

    /// Codex may wait for a Windows permission prompt that is hidden behind other windows.
    pub fn may_wait_for_windows(&self) -> bool {
        self.chat.agent == AgentKind::Codex && self.usual_sandbox && self.step_since.is_some_and(|since| since.elapsed() > Duration::from_secs(15))
    }

    fn settings(&self) -> Settings {
        Settings { model: self.chat.model.clone(), effort: self.chat.effort.clone(), mode: self.mode().id.to_owned() }
    }

    /// The program of an account, ready to start in this chat's folder.
    pub(crate) fn agent(
        &self,
        programs: &Programs,
        account: &str,
        settings: &Settings,
        resume: Option<String>,
        brief: &str,
        link: Option<Link>,
        beside: bool,
    ) -> Result<Agent, String> {
        let entry = self.accounts.get(account).ok_or_else(|| {
            format!("{} was removed from Vriksh. This chat stays here to read. Pick another agent below to carry on with it.", self.accounts.name(account))
        })?;
        let cli = programs.of(&entry)?;
        let kind = entry.kind;
        let desk = self.chat.id < 0 && self.chat.project.is_empty();
        let project = self.working_folder(programs)?;
        if self.chat.project.is_empty() {
            std::fs::create_dir_all(&project).map_err(|error| format!("The working folder for this chat could not be made: {error}"))?;
        }
        let only_talks = programs.only_talks.contains(&kind);
        // Whatever the chat has chosen, the mode that changes nothing comes on top.
        let settings = if only_talks { &Settings { mode: side::side_mode(kind).to_owned(), ..settings.clone() } } else { settings };
        let launch = Launch {
            program: cli.program,
            project,
            resume,
            brief: brief.to_owned(),
            settings: settings.clone(),
            account_home: cli.home,
            keeps_variables: cli.keeps_variables,
            link,
            skills: if beside { Vec::new() } else { self.kit.skills.clone() },
            side: beside,
            only_talks,
            local: programs.local.clone(),
        };
        Ok(match kind {
            AgentKind::Claude => Agent::Claude(claude::Claude::new(launch)),
            AgentKind::Codex => {
                let codex = codex::Codex::new(launch);
                let codex = if desk { codex.only_account() } else if self.chat.project.is_empty() && !self.started() { codex.defer_thread() } else { codex };
                // Only one can control Blender. The settings of the user stay as they are.
                let own = if self.kit.blender { programs.own_blenders(&entry) } else { Vec::new() };
                let codex = own.iter().fold(codex, |codex, name| codex.config(&format!("mcp_servers.{name}.enabled=false")));
                Agent::Codex(if self.usual_sandbox { codex } else { codex.config(CODEX_SANDBOX) })
            }
            AgentKind::OpenCode => Agent::OpenCode(opencode::OpenCode::new(launch)),
            AgentKind::Grok => Agent::Grok(grok::Grok::new(launch)),
        })
    }

    /// The agent of this chat once more, only to write something for Vriksh. It reads nothing of the chat and changes nothing.
    pub(crate) fn writer(&self, programs: &Programs, tell: &Tell, run: u64, brief: &str) -> Result<Session<Agent>, String> {
        let settings = Settings { mode: side::side_mode(self.chat.agent).to_owned(), ..self.settings() };
        let agent = self.agent(programs, &self.chat.account, &settings, None, brief, None, true)?;
        let (tell, chat) = (tell.clone(), self.chat.id);
        Session::start(agent, &Jobs, move |event| tell(chat, run, event)).map_err(|error| format!("{} could not be started: {error}", self.agent_name()))
    }

    pub(crate) fn working_folder(&self, programs: &Programs) -> Result<PathBuf, String> {
        if !self.chat.project.is_empty() {
            return Ok(PathBuf::from(self.place()));
        }
        let data = programs.data.as_ref().ok_or("Vriksh has no data folder for this chat.")?;
        if self.chat.id < 0 {
            return Ok(data.join("sign-in"));
        }
        let chat = self.side.as_ref().map_or(self.chat.id, |side| side.main);
        Ok(data.join("standalone").join(chat.to_string()))
    }

    /// A way for an agent to use the app's tools, if there are any for it.
    pub(crate) fn link(&self, may_ask: bool) -> std::io::Result<Option<Link>> {
        let Some(links) = self.links.as_ref().filter(|_| may_ask || self.search) else { return Ok(None) };
        let project = PathBuf::from(&self.chat.project);
        if let Some(side) = &self.side {
            // It looks into the main chat, and has none of the other tools: each one costs tokens with every message.
            let main = Some(side.main);
            return links.open(Access { chat: self.chat.id, project, may_ask: false, extras: false, browser: false, memory: false, earlier: false, old: false, main, list: false, tools: Vec::new() }).map(Some);
        }
        links.open(Access { chat: self.chat.id, project, may_ask, extras: self.search, browser: may_ask, memory: may_ask && self.recalls, earlier: may_ask && self.carries_on(), old: may_ask && !self.chat.project.is_empty(), main: None, list: may_ask && self.chat.agent == AgentKind::Claude, tools: if may_ask { self.kit.tools.clone() } else { Vec::new() } }).map(Some)
    }

    /// Whether the agent did something in its last turn, so that files may have changed.
    pub fn worked(&self) -> bool {
        self.messages[self.turn_from.min(self.messages.len())..].iter().any(|m| m.role == Role::Tool)
    }

    /// Starts the agent's program if it is not running. This uses none of the account's limits.
    pub fn connect(&mut self, programs: &Programs, tell: &Tell) {
        if self.unread.is_some() {
            return;
        }
        let no_project = self.chat.project.is_empty();
        let only_talks = programs.only_talks.contains(&self.chat.agent);
        if std::mem::replace(&mut self.only_talks, only_talks) != only_talks && !self.busy && !self.signing_in {
            self.disconnect();
        }
        if self.session.is_some() {
            if self.session_project == self.place() || self.signing_in {
                return;
            }
            self.disconnect();
        }
        if !no_project && self.side.is_none() {
            crate::private::look_after(Path::new(&self.chat.project), &self.in_git);
            if let Some(snapshots) = &self.snapshots {
                snapshots.prepare(&self.paths());
            }
        }
        self.offered = (self.search, self.kit.clone(), programs.short_style);
        self.local.clone_from(&programs.local);
        self.recalls = self.may_recall();
        let about = if self.memory.is_some() { everywhere::ABOUT_BRIEF } else { "" };
        let memory_brief = if no_project { everywhere::STANDALONE_BRIEF } else { memory::BRIEF };
        let brief = [memory_brief, about, if self.remembers().is_some() { everywhere::BRIEF } else { "" }, "\n\n", manners::short(programs.short_style), todo::BRIEF, manners::small(programs.short_style), &self.about_copy()].concat();
        let brief = if self.side.is_some() { side::BRIEF.to_owned() } else { brief };
        let link = self.link(true).unwrap_or_else(|error| {
            self.problem = Some(format!("This agent cannot use the tools of Vriksh: {error}"));
            None
        });
        // A conversation without a message was never kept by the agent.
        let resume = self.chat.conversation.clone().filter(|_| self.started());
        let agent = match self.agent(programs, &self.chat.account, &self.settings(), resume, &brief, link, self.side.is_some()) {
            Ok(agent) => agent,
            Err(error) => {
                self.problem = Some(error);
                return;
            }
        };
        self.run += 1;
        (self.begun, self.old_keys, self.rests) = (None, false, false);
        self.used.started();
        let (tell, chat, run) = (tell.clone(), self.chat.id, self.run);
        match Session::start(agent, &Jobs, move |event| tell(chat, run, event)) {
            Ok(session) => self.session = Some(session),
            Err(error) => self.problem = Some(format!("{} could not be started: {error}", self.agent_name())),
        }
        self.session_project = self.place();
    }

    /// Its project works in another folder now. Claude Code and OpenCode look for a conversation only in the folder
    /// where it was, so there a new one begins, with what was said here. The saved chat was changed the same way.
    pub fn moved_to(&mut self, folder: &str) {
        self.disconnect();
        self.chat.project = folder.to_owned();
        if self.chat.agent != AgentKind::Codex {
            self.chat.conversation = None;
            (self.goes_on, self.earlier) = (None, None);
            self.forgotten = true;
            (self.told, self.rules) = (None, None);
        }
    }

    /// Its copy goes, and it works in the project itself from now on. There it asks first again.
    pub(crate) fn leave_copy(&mut self, store: &Store) {
        (self.copy, self.in_job) = (None, false);
        self.chat.mode = first_mode(self.chat.agent).into();
        if self.started() {
            self.note(store, LEFT_COPY.into());
        }
        let project = self.chat.project.clone();
        self.moved_to(&project);
        self.tell_again(store);
        self.save(store);
    }

    /// Ends the agent's program and everything it started.
    pub fn disconnect(&mut self) {
        self.session = None;
        // Dropping these ends the helper and tells the agent that its call was ended.
        self.waiting = None;
        self.helper = None;
        if let Some(links) = &self.links {
            links.close(self.chat.id);
        }
        self.run += 1;
        (self.size, self.shortens) = (None, None);
        self.goes_past.clear();
        self.lost();
        self.asks.clear();
        (self.signing_in, self.sign_in_page) = (false, None);
    }

    /// Returns false if nothing was sent.
    pub fn send(&mut self, store: &Store, programs: &Programs, tell: &Tell) -> bool {
        let text = side::with_quote(self.quote.as_ref(), self.draft.trim());
        if self.busy || (text.is_empty() && self.images.is_empty()) {
            return false;
        }
        if self.chat.agent == AgentKind::Codex && (self.signing_in || self.sign_in.is_some()) {
            self.hidden.remove("sign-in");
            // It cannot work, so the text stays where it is. The user may have signed in elsewhere.
            if !self.signing_in {
                self.connect(programs, tell);
                self.codex(codex::Codex::read_account);
            }
            return false;
        }
        if self.unread.is_some() {
            // What is said now would stand alone, and take the place of the title and the conversation.
            self.problem.clone_from(&self.unread);
            return false;
        }
        self.problem = None;
        self.limit = None;
        if (self.search, &self.kit, programs.short_style) != (self.offered.0, &self.offered.1, self.offered.2) || self.recalls != self.may_recall() || self.old_keys || self.chat.agent == AgentKind::OpenCode && self.local != programs.local {
            // An agent learns about its tools and how to work only when it starts.
            self.disconnect();
        }
        self.connect(programs, tell);
        let images = self.images.clone();
        if self.session.is_none() {
            return false;
        }
        // Before they are put into words, so that a change at this very moment comes with the next message.
        let rules = self.rules_now();
        let (mut before, said, sent) = self.parts_in(&self.messages, &text);
        let mut said = self.wired(&said);
        // A command must stand alone, so the rest waits for the message after it.
        let command = self.is_command(&text);
        let likes = if command { String::new() } else { self.likes() };
        let undone = if command { String::new() } else { self.undone() };
        let telling = (!command).then(|| self.folders());
        // What Vriksh adds goes with the rest of its words, if there are any.
        let apart = matches!(self.chat.agent, AgentKind::Codex | AgentKind::OpenCode);
        let mut add = |words: &str| match words.trim() {
            "" => {}
            // These keep the words of Vriksh and of the user apart.
            trimmed if apart && before.is_empty() => before = trimmed.to_owned(),
            trimmed if apart => before = format!("{trimmed}\n\n{before}"),
            _ => said.push_str(words),
        };
        add(&likes);
        add(&undone);
        let mut news = News { likes: if likes.is_empty() { Vec::new() } else { self.new_likes() }, undone, anew: self.needs_rules(), ..News::default() };
        // Until an agent has answered, the chat has only the first words of the user as its name.
        let naming = !self.automated && !command && self.side.is_none() && !self.messages.iter().any(|m| m.role == Role::Agent && !m.is_nothing());
        if naming {
            add(naming::ASK);
        }
        if !command && self.side.is_none() && self.page_choice(store).as_deref() != Some(NOT_HERE) {
            if memory::may_be_wish(&text) {
                add(memory::WISH);
            }
            if let Some(ask) = memory::unsorted(Path::new(&self.chat.project)) {
                add(&ask);
            }
            if self.owes_notes {
                add(memory::NOTES_AGAIN);
                news.notes = true;
            }
        }
        let called_in = if command || self.side.is_some() || self.links.is_none() { Vec::new() } else { crate::calls::called_in(&text, &self.accounts.all()) };
        if !called_in.is_empty() {
            let names: Vec<String> = called_in.iter().map(|a| format!("{} (\"{}\")", a.name, a.id)).collect();
            said.push_str(&format!("\n\n[Vriksh: with the @ the user calls {} into this. Ask with {}: give it the part that is for it, with all it needs to know, and use its answer.]", names.join(" and "), vriksh_core::link::TOOL));
        }
        let prompt = Prompt { before, text: said, images };
        news.said.clone_from(&prompt.before);
        let Some(session) = &self.session else { return false };
        // Before it is sent: a fast agent may change a file while the message is still being saved.
        self.begun_at = SystemTime::now();
        session.with(|a| a.send(&prompt));

        let alone = self.lacks_the_chat() && self.is_command(&text);
        self.was_sent(store, text);
        if self.goes_on_at.is_some() {
            // The user was faster.
            self.plan_go_on(store, None);
        }
        self.called_in = called_in.into_iter().map(|a| a.id).collect();
        self.naming = naming;
        self.given = prompt;
        self.sent_memory = Some(sent);
        self.telling = telling;
        if let Some(side) = &mut self.side {
            side.sent();
        }
        self.telling_rules = rules.filter(|_| !command);
        self.telling_news = Some(news);
        if self.asked.split_whitespace().next() == Some("/compact") {
            // Not every agent says when it is done.
            self.shortened(store);
        }
        if !command && self.chat.agent == AgentKind::Grok {
            self.skills_told = self.skill_names();
        }
        if alone {
            self.note(store, "This command runs without the earlier chat. The agent gets that with your next message.".into());
        }
        self.tell_left_out(store);
        true
    }

    /// The user has just sent something, and wants to see it and what comes, wherever the chat was. What Vriksh sends by itself
    /// leaves the page where it is.
    pub fn show_end(&mut self) {
        if self.busy {
            (self.to_end, self.steady) = (4, 0);
        }
    }

    pub fn edit(&mut self, at: usize) {
        if let Some(shown) = self.messages.get(at).filter(|m| m.role == Role::User && !self.busy) {
            self.editing = Some(Edit { at, text: shown.text.clone(), new: true });
        }
    }

    /// Sends a changed message at the end of the chat, with the pictures of the first one. What is in the message box stays there.
    pub fn send_edit(&mut self, store: &Store, programs: &Programs, tell: &Tell) {
        let Some(edit) = self.editing.take() else { return };
        let images = self.messages.get(edit.at).map(|m| m.images.iter().map(PathBuf::from).collect()).unwrap_or_default();
        let kept = (std::mem::replace(&mut self.draft, edit.text), std::mem::replace(&mut self.images, images));
        let quote = self.quote.take();
        let gone = self.images.iter().filter(|p| !p.is_file()).count();
        self.images.retain(|p| p.is_file());
        let sent = self.send(store, programs, tell);
        let text = std::mem::replace(&mut self.draft, kept.0);
        self.images = kept.1;
        self.quote = quote;
        self.keep_unsent(store, true);
        if !sent {
            self.editing = Some(Edit { text, new: true, ..edit });
        } else if gone > 0 {
            self.problem = Some(format!("{gone} picture(s) of that message are no longer there, so it was sent without them."));
        }
    }

    /// The same again takes it back. The agent is told with the next message, not at once.
    pub fn like(&mut self, store: &Store, at: usize, good: bool) {
        let Some(shown) = self.messages.get_mut(at) else { return };
        shown.liked = if shown.liked == Some(good) { None } else { Some(good) };
        shown.told = false;
        let (id, liked) = (shown.id, shown.liked);
        if let Some(id) = id {
            self.keep(store.set_liked(id, liked));
        }
    }

    /// A few words about the replies that the user liked or not, for the end of a message.
    fn likes(&self) -> String {
        let last = self.messages.iter().rposition(|m| m.role == Role::Agent).filter(|_| !self.lacks_the_chat());
        let mut said = String::new();
        for (at, shown) in self.messages.iter().enumerate().filter(|(_, m)| !m.told) {
            let Some(good) = shown.liked else { continue };
            let which = if Some(at) == last { "your last reply".into() } else { format!("the reply \u{201c}{}\u{201d}", first_line(&shown.visible(), 40)) };
            let more = if good { ". If that work is worth repeating, add a recipe to your notes" } else { "" };
            said.push_str(&format!(" The user {} {which}{more}.", if good { "liked" } else { "disliked" }));
        }
        if said.is_empty() { said } else { format!("\n\n[Vriksh:{said}]") }
    }

    fn new_likes(&self) -> Vec<(i64, bool)> {
        self.messages.iter().filter(|m| !m.told).filter_map(|m| m.id.zip(m.liked)).collect()
    }

    /// The agent has begun to answer, so it knows them. What the user changed meanwhile is news again.
    fn news_told(&mut self, store: &Store, news: News) {
        if news.anew {
            self.known.clear();
        }
        self.known.push_str(&news.said);
        for (id, liked) in news.likes {
            if let Some(shown) = self.messages.iter_mut().find(|m| m.id == Some(id) && m.liked == Some(liked)) {
                shown.told = true;
                self.keep(store.set_like_told(id));
            }
        }
        if !news.undone.is_empty() && news.undone == self.undone() {
            self.undone_told();
        }
        self.owes_notes &= !news.notes;
    }

    /// Shows and saves the user's message.
    pub fn sent(&mut self, store: &Store, text: String) {
        self.begun_at = SystemTime::now();
        self.was_sent(store, text);
    }

    fn was_sent(&mut self, store: &Store, text: String) {
        let images = std::mem::take(&mut self.images);
        self.begin(store, text, images);
        self.draft.clear();
        self.quote = None;
        // So that it does not come back after a sudden end.
        self.keep_unsent(store, true);
    }

    fn show_own(&mut self, store: &Store, text: &str, images: &[PathBuf]) -> Option<i64> {
        let images: Vec<String> = images.iter().map(|p| p.display().to_string()).collect();
        let id = self.keep(store.add_message(self.chat.id, Role::User, text, &images));
        let mut shown = Shown::new(id, Role::User, text.to_owned());
        shown.images = images;
        self.messages.push(shown);
        id
    }

    /// A turn of the agent begins with this message.
    fn begin(&mut self, store: &Store, text: String, images: Vec<PathBuf>) {
        if self.messages.is_empty() && !self.automated {
            // The user's own words say more than what they selected.
            let words = match side::quote_of(&text) {
                (Some(quote), "") => quote,
                (_, words) => words.to_owned(),
            };
            self.chat.title = first_line(if words.is_empty() { "Picture" } else { &words }, 48);
            self.save(store);
        }
        self.show_own(store, &text, &images);
        self.asked_images = images;
        // It belongs to the last request.
        self.plan.clear();
        self.plan_folded = false;
        self.given = Prompt { before: String::new(), text: text.clone(), images: self.asked_images.clone() };
        self.sent_memory = None;
        self.asked = text;
        self.turn_from = self.messages.len();
        self.begin_files();
        self.last_failed = false;
        self.busy = true;
        self.used.now();
        self.thinking = false;
        self.keep(store.set_setting(&turn_setting(self.chat.id), "working"));
        self.listen();
    }

    fn listen(&mut self) {
        (self.since, self.heard, self.trouble) = (Some(Instant::now()), Some(Instant::now()), None);
    }

    /// Says once for each kind of agent which of the PC's variables it does not get.
    fn tell_left_out(&mut self, store: &Store) {
        if self.accounts.get(&self.chat.account).is_none_or(|a| !a.leaves_out) {
            return;
        }
        let names = left_out(self.chat.agent);
        let key = format!("left-out-{:?}", self.chat.agent);
        if names.is_empty() || !matches!(store.setting(&key), Ok(None)) {
            return;
        }
        let name = self.agent_name();
        self.note(store, format!(
            "Windows has settings that send {name} to another server, key or model: {}. Vriksh leaves them out, so {name} uses its normal sign-in. Your Windows settings are unchanged.",
            names.join(", ")
        ));
        self.turn_from = self.messages.len();
        self.keep(store.set_setting(&key, "told"));
    }

    /// How long the agent has been silent, if that is unusual. A running step or a question is a reason to be silent.
    pub fn quiet(&self) -> Option<Duration> {
        let silent = self.heard.filter(|_| self.busy && self.stopping.is_none())?.elapsed();
        let has_reason = !self.asks.is_empty()
            || self.waiting.is_some()
            || self.helper.is_some()
            || self.this_turn().iter().any(|m| m.status == Some(ToolStatus::Running));
        (silent >= QUIET && !has_reason).then_some(silent)
    }

    fn this_turn(&self) -> &[Shown] {
        &self.messages[self.turn_from.min(self.messages.len())..]
    }

    /// Whether the message can be sent again without doing any work twice.
    pub fn may_try_again(&self) -> bool {
        self.busy && self.stopping.is_none() && !self.this_turn().iter().any(|m| matches!(m.role, Role::Agent | Role::Tool))
    }

    /// Starts the agent anew and gives it the same message again.
    pub fn try_again(&mut self, store: &Store, programs: &Programs, tell: &Tell) {
        if !self.may_try_again() {
            return;
        }
        self.disconnect();
        self.connect(programs, tell);
        let prompt = self.given.clone();
        match &self.session {
            Some(session) => session.with(|a| a.send(&prompt)),
            None => return self.finish(store, Outcome::Failed, "The agent could not be started again."),
        }
        self.thinking = false;
        self.listen();
    }

    /// The last lines the agent's program wrote about itself.
    pub fn complaints(&self) -> String {
        self.session.as_ref().map(Session::complaints).unwrap_or_default()
    }

    /// Before the tab or the window closes. What the agent wrote so far is kept.
    pub fn end(&mut self, store: &Store) {
        // Before the message of a turn that ends here comes back into the box. It was sent.
        self.keep_unsent(store, true);
        self.finish(store, Outcome::Stopped, "");
        self.disconnect();
    }

    /// Saves the text that came since the last time.
    fn write_text(&mut self, store: &Store) {
        if let Some(at) = self.unwritten.take().filter(|at| *at < self.messages.len()) {
            self.save_message(store, at);
            self.written = Instant::now();
        }
    }

    /// Text goes on arriving, or has stopped for a while. Call it now and then.
    /// Returns whether some text still waits.
    pub fn check_writing(&mut self, store: &Store) -> bool {
        if self.unwritten.is_some() && self.written.elapsed() >= WRITE_EVERY {
            self.write_text(store);
        }
        self.unwritten.is_some()
    }

    /// Why the agent would begin its work here without rules that are there but cannot be read.
    pub fn missing_rules(&self) -> Option<String> {
        if !self.needs_rules() {
            return None;
        }
        let project = if self.chat.project.is_empty() { None } else { memory::unreadable(Path::new(&self.chat.project)) };
        let why: Vec<String> = project.into_iter().chain(self.memory.as_ref().and_then(|memory| memory.unreadable())).collect();
        (!why.is_empty()).then(|| why.join("\n\n"))
    }

    /// The name of the chat never stays in a reply. Only the first one counts.
    fn take_name(&mut self, store: &Store, at: usize) {
        let Some(name) = naming::take(&mut self.messages[at].text) else { return };
        if std::mem::take(&mut self.naming) && !name.is_empty() {
            self.chat.title = name;
            self.save(store);
        }
    }

    fn arrived(&mut self, store: &Store, at: usize) {
        self.messages[at].drawn = None;
        if self.unwritten.is_some_and(|before| before != at) {
            self.write_text(store);
        }
        self.unwritten = Some(at);
        self.check_writing(store);
    }

    pub fn stop(&mut self, store: &Store) {
        if let (true, None, Some(session)) = (self.busy, self.stopping, &self.session) {
            session.with(|a| a.stop());
            self.stopping = Some(Instant::now());
            self.end_call(store, Err("The user stopped this.".into()));
        }
    }

    /// Ends an agent that does not stop when asked. Call it now and then while `stopping`.
    pub fn check_stop(&mut self, store: &Store) {
        if self.stopping.is_some_and(|since| since.elapsed() > STOP_PATIENCE) {
            self.finish(store, Outcome::Stopped, "");
        }
    }

    pub fn answer(&mut self, store: &Store, programs: &Programs, tell: &Tell, id: &str, answer: &Answer) {
        self.asks.retain(|a| a.id != id);
        if let Some(at) = self.own_asks.iter().position(|a| a.id == id) {
            let _ = self.own_asks.remove(at).answer.send(answer.clone());
            return;
        }
        if self.answer_call(store, programs, tell, id, answer) {
            return;
        }
        if let Some(session) = &self.session {
            session.with(|a| a.answer(id, answer));
        }
    }

    pub fn ask_myself(&mut self, ask: OwnAsk) {
        self.asks.retain(|a| a.id != ask.id);
        self.asks.push(Asking::new(ask.id.into(), ask.ask.clone()));
        self.own_asks.retain(|a| a.id != ask.id);
        self.own_asks.push(ask);
    }

    /// A question goes when nobody waits for it, and nobody waits for one that is gone.
    pub fn check_own_asks(&mut self) {
        let asks = &mut self.asks;
        for ask in &self.own_asks {
            if self.stopping.is_some() || ask.gone.load(std::sync::atomic::Ordering::Relaxed) {
                asks.retain(|a| a.id != ask.id);
            }
        }
        self.own_asks.retain(|ask| asks.iter().any(|a| a.id == ask.id));
    }

    fn skill_names(&self) -> Vec<String> {
        self.kit.skills.iter().map(|s| s.name.clone()).collect()
    }

    /// Uses the chosen model, effort and mode from now on.
    pub fn changed(&mut self, store: &Store) {
        if let Some(model) = self.model() {
            if self.chat.effort.as_ref().is_some_and(|e| !model.efforts.contains(e)) {
                self.chat.effort = model.default_effort.clone();
            }
        }
        self.save(store);
        let settings = self.settings();
        self.using = None;
        if self.session.as_ref().is_some_and(|s| !s.with(|a| a.change(&settings))) {
            self.disconnect();
        }
    }

    /// Codex signs in through its running program. The others have a command for it.
    pub fn sign_in(&mut self, programs: &Programs, tell: &Tell) {
        if self.chat.agent != AgentKind::Codex {
            let Some(account) = self.accounts.get(&self.chat.account) else { return };
            match programs.of(&account).map(|cli| cli.sign_in()) {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => self.problem = Some(format!("The sign-in could not be opened: {error}")),
                Err(error) => self.problem = Some(error),
            }
            // Started again with the next message, so it sees the new sign-in.
            self.disconnect();
            self.sign_in = None;
            return;
        }
        self.problem = None;
        self.connect(programs, tell);
        self.sign_in_page = None;
        self.signing_in = self.codex(codex::Codex::sign_in);
    }

    pub fn cancel_sign_in(&mut self) {
        self.codex(codex::Codex::cancel_sign_in);
        (self.signing_in, self.sign_in_page) = (false, None);
    }

    /// Asks Codex to sign this account out. Only this account's own folder is touched.
    pub fn sign_out(&mut self, programs: &Programs, tell: &Tell) {
        self.problem = None;
        self.connect(programs, tell);
        self.codex(codex::Codex::sign_out);
        (self.signing_in, self.sign_in_page) = (false, None);
    }

    /// Returns false if no Codex is running here.
    fn codex(&self, act: impl FnOnce(&mut codex::Codex)) -> bool {
        self.session.as_ref().is_some_and(|session| {
            session.with(|agent| {
                let Agent::Codex(codex) = agent else { return false };
                act(codex);
                true
            })
        })
    }

    /// Another chat found out that this account was signed in or out.
    pub fn account_changed(&mut self, account: &(bool, String)) {
        self.disconnect();
        self.set_account(account.0, account.1.clone());
    }

    fn set_account(&mut self, signed_in: bool, label: String) {
        self.sign_in = (!signed_in).then(|| "This account is not signed in yet.".to_owned());
        if signed_in {
            (self.signing_in, self.sign_in_page) = (false, None);
        }
        let account = Some((signed_in, label));
        if self.account.is_some() && self.account != account {
            // It was about the other account.
            self.limit = None;
        }
        self.account = account;
    }

    pub fn event(&mut self, store: &Store, programs: &Programs, tell: &Tell, run: u64, event: Event) {
        if run == self.run {
            if !self.automated && self.chat.conversation.is_some() && is_forgotten(&event) {
                return self.start_over(store, programs, tell);
            }
            let signed_in = matches!(event, Event::Account { signed_in: true, .. });
            self.apply(store, event);
            let again = std::mem::take(&mut self.again);
            if again && !self.automated && self.may_try_again() {
                // The agent that ended had the message, but not begun with it.
                self.try_again(store, programs, tell);
            } else if (again || signed_in && self.session_project != self.place()) && !(self.automated && self.busy) {
                self.connect(programs, tell);
            }
        } else {
            self.helped(store, programs, tell, run, event);
        }
    }

    /// The agent no longer has this conversation, or never kept it. A new one begins, with what was said here.
    fn start_over(&mut self, store: &Store, programs: &Programs, tell: &Tell) {
        let now = self.messages.iter().rposition(Shown::is_request).filter(|_| self.busy);
        let knew = !self.lacks_the_chat_in(&self.messages[..now.unwrap_or(self.messages.len())]);
        self.chat.conversation = None;
        (self.goes_on, self.earlier) = (None, None);
        self.keep(store.forget_own_chat(self.chat.id, &self.chat.account));
        self.forgotten = true;
        self.tell_again(store);
        self.save(store);
        self.disconnect();
        self.connect(programs, tell);
        if let Some(now) = now {
            let asked = self.asked.clone();
            let (before, text, sent) = self.parts_in(&self.messages[..now], &asked);
            self.sent_memory = Some(sent);
            self.given = Prompt { before, text, images: self.asked_images.clone() };
            self.telling = (!self.is_command(&asked)).then(|| self.folders());
            self.telling_rules = self.rules_now().filter(|_| !self.is_command(&asked));
            // They are not in it, so they come with the next message.
            self.telling_news = None;
            let prompt = self.given.clone();
            match &self.session {
                Some(session) => session.with(|a| a.send(&prompt)),
                None => return self.finish(store, Outcome::Failed, "The agent could not be started again."),
            }
            self.listen();
        }
        if knew {
            self.note(store, format!("{} no longer has this conversation, so it gets the latest messages of this chat again.", self.agent_name()));
            self.turn_from = self.messages.len();
        }
    }

    pub fn apply(&mut self, store: &Store, event: Event) {
        if matches!(event, Event::Text { .. } | Event::Message { .. } | Event::Tool { .. }) {
            self.forgotten &= self.is_command(&self.asked);
            if !matches!(event, Event::Tool { .. }) && !self.is_command(&self.asked) {
                (self.goes_on, self.earlier, self.handed) = (None, None, None);
            }
            if let Some(side) = &mut self.side {
                side.heard();
            }
            if let Some(folders) = self.telling.take().filter(|f| self.told.as_ref() != Some(f)) {
                self.keep(store.set_told_folders(self.chat.id, Some(&folders)));
                self.told = Some(folders);
            }
            if let Some(rules) = self.telling_rules.take().filter(|rules| self.rules.as_ref() != Some(rules)) {
                self.rules = Some(rules);
                self.save_rules(store);
            }
            if let Some(news) = self.telling_news.take() {
                self.news_told(store, news);
            }
            if let Some(id) = self.begun.take() {
                self.keep(store.forget_own_chat(self.chat.id, &self.chat.account));
                self.chat.conversation = Some(id);
                self.save(store);
            }
        }
        if matches!(event, Event::Text { .. } | Event::Message { .. } | Event::Thinking { .. } | Event::Tool { .. } | Event::Ask { .. } | Event::Alive | Event::Shortened | Event::Saying { .. } | Event::Within { .. }) {
            self.heard = Some(Instant::now());
            self.used.answers();
            self.trouble = None;
        }
        match event {
            Event::Alive => {}
            Event::Shortened => self.shortened(store),
            Event::Waiting(why) => self.trouble = self.busy.then_some(why),
            Event::Conversation { id } if self.chat.conversation.as_ref() == Some(&id) => {}
            Event::Conversation { id } => self.begun = Some(id),
            Event::Models(models) => self.take_models(store, models),
            Event::UsualModel { id } => self.settle(store, Some(&id), None),
            Event::UsualEffort { id } => self.settle(store, None, Some(&id)),
            Event::Using { model } => {
                self.settle(store, Some(&model), None);
                self.using = Some(model);
            }
            Event::Tokens(used) => {
                self.count(store, used);
                let model = self.using.clone().or(self.chat.model.clone()).unwrap_or_default();
                self.keep(store.add_used(&self.chat.account, self.chat.agent, &model, used));
            }
            Event::Size(tokens) => {
                self.size = Some(tokens);
                if let Some((_, now @ None)) = &mut self.shorter {
                    *now = Some(tokens);
                }
                self.keep(store.set_size(self.chat.id, &self.chat.account, tokens));
            }
            Event::Skills(skills) => self.skills = skills,
            Event::Account { signed_in, label } => self.set_account(signed_in, label),
            // Only a normal web page, so an agent cannot make Windows open anything else.
            Event::SignIn { url } if self.signing_in && url.starts_with("https://") => {
                self.sign_in_page = Some(url.clone());
                self.open_page = Some(url);
            }
            Event::SignIn { .. } => {}
            Event::AccountProblem { message } => {
                (self.signing_in, self.sign_in_page) = (false, None);
                self.problem = Some(message);
            }
            Event::Text { item, delta } => {
                self.thinking = false;
                let at = self.message(store, item, Role::Agent);
                self.messages[at].text.push_str(&delta);
                self.take_name(store, at);
                self.arrived(store, at);
            }
            Event::Message { item, text } => {
                let at = self.message(store, item, Role::Agent);
                self.messages[at].text = text;
                self.take_name(store, at);
                self.arrived(store, at);
            }
            Event::Thinking { .. } => self.thinking = true,
            // The helper has a row of its own, which says more.
            Event::Tool { title, status, .. } if title.contains(link::TOOL) && status != ToolStatus::Failed => self.thinking = false,
            Event::Tool { item, title, detail, status } => {
                self.thinking = false;
                let (title, detail) = crate::find::readable(title, detail);
                if status == ToolStatus::Running {
                    self.goes_past.retain(|(old, _)| *old != item);
                }
                let past = self.past_step(&item);
                let at = past.unwrap_or_else(|| self.message(store, item, Role::Tool));
                self.steps_changed(at);
                let new = self.messages[at].text.is_empty();
                self.messages[at].text = covered(&format!("{title}\n{detail}"));
                self.messages[at].status = Some(status);
                self.step_since = (status == ToolStatus::Running).then(Instant::now);
                self.messages[at].drawn = None;
                if new || status != ToolStatus::Running {
                    self.save_message(store, at);
                }
                if status != ToolStatus::Running {
                    self.step_ended(store, at);
                    self.keep_did(store, at);
                    if let Some(id) = self.messages[at].id.filter(|_| past.is_some() && status == ToolStatus::Failed) {
                        self.keep(store.step_failed(id));
                    }
                }
            }
            Event::Output { item, text } => self.said_all(store, &item, text),
            Event::Saying { item, text, all } => self.saying(&item, &text, all),
            Event::Within { step, event } => self.inside(store, &step, *event),
            Event::Ask { id, ask } => {
                self.asks.push(Asking::new(id, ask));
            }
            Event::AskWithdrawn { id } => self.asks.retain(|a| a.id != id),
            Event::Taken { id } => self.taken(store, &id),
            Event::NotTaken { id } => self.not_taken(&id),
            Event::Plan(points) => self.plan = points,
            // They belong to the account, so the window keeps them.
            Event::Usage(_) => {}
            Event::LimitReached { message, resets_at } => {
                self.resets_at = resets_at.filter(|at| *at > now_seconds());
                if self.resets_at.is_none() {
                    self.read_limits();
                }
                self.hidden.remove("limit");
                self.limit = Some(message);
                self.ran_out.push(self.chat.agent);
            }
            Event::SignInNeeded { message } => {
                self.hidden.remove("sign-in");
                self.sign_in = Some(message);
            }
            // A note would make an empty chat look like one that has begun.
            Event::Warning(message) if self.messages.is_empty() => self.problem = Some(message),
            Event::Warning(message) => self.note(store, message),
            // What the user sent meanwhile comes after it.
            Event::TurnEnded { .. } if self.shortens.is_some() => {
                let before = self.shortens.take().unwrap_or_default();
                self.was_shortened(store, before);
            }
            Event::TurnEnded { outcome, message } => {
                self.finish(store, outcome, &message);
                self.tell_what_it_saved(store);
            }
            Event::Exited { stderr, code } => {
                self.session = None;
                (self.size, self.shortens) = (None, None);
                self.goes_past.clear();
                self.lost();
                self.asks.clear();
                (self.signing_in, self.sign_in_page) = (false, None);
                if self.busy {
                    let why = if stderr.is_empty() { "It gave no reason.".to_owned() } else { stderr };
                    self.finish(store, Outcome::Failed, &format!("The agent's program ended. {why}"));
                } else if code != Some(0) && !stderr.is_empty() {
                    self.problem = Some(format!("{} ended: {stderr}", self.agent_name()));
                }
            }
        }
    }

    fn finish(&mut self, store: &Store, outcome: Outcome, message: &str) {
        let was_busy = std::mem::replace(&mut self.busy, false);
        self.thinking = false;
        self.step_since = None;
        self.stopping = None;
        (self.since, self.heard, self.trouble) = (None, None, None);
        self.end_call(store, Err("The turn is over.".into()));
        self.asks.clear();
        if !was_busy {
            return;
        }
        self.last_failed = outcome == Outcome::Failed;
        self.last_outcome = Some(outcome);
        self.hold_after(outcome);
        // A list that is done makes room for the answer.
        self.plan_folded |= self.plan.iter().all(|point| point.status == Some(ToolStatus::Done));
        let mut notes = None;
        let mut broken = false;
        // No name came in the right form. The first words may still be one.
        let first = (self.turn_from.min(self.messages.len())..self.messages.len()).find(|at| self.messages[*at].role == Role::Agent).filter(|_| self.naming);
        if let Some(name) = first.and_then(|at| naming::take_odd(&mut self.messages[at].text)) {
            self.naming = false;
            self.chat.title = name;
            self.save(store);
        }
        for at in self.turn_from.min(self.messages.len())..self.messages.len() {
            let goes_on = self.messages[at + 1..].iter().any(|m| m.role == Role::Agent && !m.is_nothing());
            let shown = &mut self.messages[at];
            if shown.status == Some(ToolStatus::Running) {
                // One that the agent left running did not fail.
                let left = outcome == Outcome::Finished && self.chat.agent == AgentKind::Codex;
                shown.status = Some(if left { ToolStatus::Done } else { ToolStatus::Failed });
                self.goes_past.extend(shown.id.filter(|_| left).map(|id| (shown.item.clone(), id)));
            }
            if shown.role == Role::Agent {
                // A light model may begin a later reply with the name once more, or write only a new one before it does something.
                let mut without = shown.text.clone();
                if naming::take_odd(&mut without).is_some_and(|name| name.eq_ignore_ascii_case(&self.chat.title) || without.is_empty() && goes_on) {
                    shown.text = without;
                }
                broken |= memory::broken_notes(&shown.text);
                let (text, found) = memory::split_notes(&shown.text);
                shown.text = text;
                notes = found.or(notes);
            }
            if shown.role == Role::Tool {
                self.inside_ended(store, at);
            }
            let shown = &mut self.messages[at];
            shown.drawn = None;
            // The next turn may use the same names again.
            shown.item.clear();
            if let Some(id) = shown.id.filter(|_| shown.status == Some(ToolStatus::Failed)) {
                self.keep(store.step_failed(id));
            }
            self.save_message(store, at);
        }
        if let Some(parts) = self.sent_memory.take().filter(|_| self.side.is_none() && !self.chat.project.is_empty()) {
            let from = self.turn_from.min(self.messages.len());
            if let Some(reply) = self.messages[from..].iter_mut().rev().find(|m| m.role == Role::Agent && !m.is_nothing()) {
                let id = reply.id;
                reply.sent_memory = Some(parts.clone());
                if let Some(id) = id { self.keep(store.set_sent_memory(id, &parts)); }
            }
        }
        self.unwritten = None;
        self.keep(store.drop_setting(&turn_setting(self.chat.id)));
        let cut_off = outcome != Outcome::Finished && self.this_turn().iter().any(|m| m.role == Role::Tool || m.role == Role::Agent && !m.is_nothing());
        // One that was asked for them and never answered still owes them.
        self.owes_notes |= notes.is_none() && (broken || cut_off);
        match outcome {
            Outcome::Finished if self.side.is_some() => {}
            Outcome::Finished => self.take_notes(store, "Finished", notes.take().unwrap_or_default()),
            Outcome::Stopped => {
                self.note(store, STOPPED.into());
                // The user may want to send it again in other words. What is there already stays.
                if self.draft.trim().is_empty() && self.images.is_empty() && self.quote.is_none() {
                    let (asked, images) = (self.asked.clone(), self.asked_images.clone());
                    self.put_back(&asked, images);
                }
                // An agent can leave the command it ran behind, so everything is ended. The next
                // message starts it again, in the same conversation.
                self.disconnect();
            }
            Outcome::Failed if self.limit.is_none() && self.sign_in.is_none() => {
                let why = if message.is_empty() { "The agent could not finish." } else { message };
                self.note(store, if cut_off && !was_cut_off(why) { format!("{CUT_OFF} {why}") } else { why.to_owned() });
            }
            Outcome::Failed => {
                // The agent never read it, so the user need not type it again.
                let answered = self.messages[self.turn_from.min(self.messages.len())..].iter().any(|m| m.role != Role::Note);
                if self.sign_in.is_some() && !answered && self.draft.is_empty() {
                    self.draft = self.asked.clone();
                }
                if cut_off {
                    // The next agent has to know, also after a restart or a second switch.
                    self.note(store, if self.limit.is_some() { format!("{CUT_OFF} It reached its limit.") } else { CUT_OFF.to_owned() });
                }
            }
        }
        // They came before the turn was cut off, and hold as much as any other.
        if let Some(notes) = notes.filter(|_| self.side.is_none()) {
            self.take_notes(store, if outcome == Outcome::Stopped { "Stopped" } else { "Failed" }, notes);
        }
        self.end_files();
    }

    fn take_notes(&mut self, store: &Store, outcome: &str, mut notes: Notes) {
        self.keep_points(store, &notes);
        let asked = notes.why == "asked";
        let worth = self.is_worth_it(&mut notes);
        self.remember_everywhere(store, &mut notes, worth, asked);
        if worth || self.chat.project.is_empty() {
            self.remember(store, outcome, notes);
        }
        self.write_kept(store);
    }

    fn remember(&mut self, store: &Store, outcome: &str, notes: Notes) {
        let standalone = self.chat.project.is_empty();
        if (standalone && self.memory.is_none()) || (!standalone && self.page_choice(store).as_deref() == Some(NOT_HERE)) {
            return;
        }
        let agent = self.agent_name();
        let asked = if standalone { String::new() } else { self.asked.clone() };
        let mut entry = Entry { when: now(), agent, asked, outcome: outcome.to_owned(), notes, chat: self.chat.id, title: self.chat.title.clone(), message: self.asked_in(self.messages.len()) };
        if standalone {
            everywhere::standalone_entry(&mut entry);
        }
        if self.keep(store.add_notes(&self.notes_key(), &entry)).is_some() {
            self.write_notes(store);
        } else {
            let saved = if standalone { self.memory.as_ref().unwrap().save_standalone(&entry) } else { entry.write(Path::new(&self.chat.project)).map(drop) };
            if let Err(error) = saved {
                self.problem = Some(format!("The chat notes could not be updated. {error}"));
            }
        }
    }

    pub(crate) fn notes_key(&self) -> String {
        if self.copy.is_some() {
            return held_notes(self.chat.id);
        }
        if self.chat.project.is_empty() { format!("{}{}", everywhere::STANDALONE_QUEUE, self.chat.id) } else { folder_key(&self.chat.project) }
    }

    /// Writes the notes that wait for this project to its project.md.
    pub fn write_notes(&mut self, store: &Store) {
        // What was done in a copy is not true of the project before the user takes it.
        if self.copy.is_none() {
            self.write_waiting(store);
        }
    }

    pub(crate) fn write_waiting(&mut self, store: &Store) {
        if self.chat.project.is_empty() {
            let Some(memory) = self.memory.clone() else { return };
            let Some(waiting) = self.keep(store.notes(&self.notes_key())) else { return };
            self.unsaved = None;
            for (id, entry) in waiting {
                if let Err(error) = memory.save_standalone(&entry) {
                    self.hidden.remove("notes");
                    self.unsaved = Some(error.to_string());
                    return;
                }
                self.keep(store.drop_notes(id));
            }
            return;
        }
        let Some(waiting) = self.keep(store.notes(&self.chat.project)) else { return };
        self.page_asked = !waiting.is_empty() && self.page_choice(store).is_none() && memory::is_the_users(Path::new(&self.chat.project));
        if self.page_asked {
            return;
        }
        self.unsaved = None;
        let from = self.messages.len();
        for (id, entry) in waiting {
            if entry.notes == Notes::default() {
                // An earlier version kept a line about every question.
                self.keep(store.drop_notes(id));
                continue;
            }
            let saved = match entry.write(Path::new(&self.chat.project)) {
                Ok(saved) => saved,
                Err(error) => {
                    self.hidden.remove("notes");
                    self.unsaved = Some(error.to_string());
                    return;
                }
            };
            self.keep(store.drop_notes(id));
            if entry.chat == self.chat.id {
                self.wrote(store, |rules| rules.wrote(&saved));
            }
            self.look_at_length();
            if !self.started() || saved.parts.is_empty() {
                continue;
            }
            crate::private::look_after(Path::new(&self.chat.project), &self.in_git);
            let recipe = entry.notes.recipe.map(|r| if r.title.is_empty() { r.goal } else { r.title });
            self.note(store, recipe.map_or(format!("Saved to {}", saved.file()), |title| format!("Saved as a recipe: {title}")));
            if let Some(message) = self.messages.last().and_then(|m| m.id) {
                if self.keep(store.set_page_saved(message, Some(&saved))).is_some() {
                    self.messages.last_mut().unwrap().page = Some(saved);
                }
            }
        }
        // It may have waited until after the user undid the files.
        if self.messages[from..].iter().any(|m| m.page.is_some()) {
            for at in 0..from {
                if self.messages[at].files.as_ref().is_some_and(|files| files.left(true) > 0) {
                    self.memory_follows(store, at);
                }
            }
        }
    }

    /// Whether anything of this turn should be kept: the project's files changed, or the agent says for which other
    /// reason. A plain question leaves nothing behind.
    fn is_worth_it(&self, notes: &mut Notes) -> bool {
        worth(notes, self.changed_files())
    }

    /// Looks at the times of the files, because a command may have changed them. An agent's own word counts too.
    /// `None` when there are too many files to look at all of them.
    fn changed_files(&self) -> Option<bool> {
        let turn = self.this_turn();
        if self.chat.project.is_empty() || !turn.iter().any(|m| m.role == Role::Tool) {
            return Some(false);
        }
        let folders = self.paths();
        let told = |m: &Shown| {
            let (title, detail) = m.text.split_once('\n').unwrap_or((&m.text, ""));
            m.status == Some(ToolStatus::Done) && m.is_step() && crate::steps::changes_files(title) && changed::inside(&folders, detail.lines().next().unwrap_or_default())
        };
        if turn.iter().any(told) { Some(true) } else { changed::since(&folders, self.begun_at) }
    }

    pub(crate) fn can_review(&self, store: &Store) -> bool {
        let choice = self.page_choice(store);
        !self.in_job && !self.chat.project.is_empty() && choice.as_deref() != Some(NOT_HERE)
            && (choice.is_some() || !memory::is_the_users(Path::new(&self.chat.project)))
    }

    /// What the user said about the project.md that was there before Vriksh.
    fn page_choice(&self, store: &Store) -> Option<String> {
        store.setting(&page_setting(&self.chat.project)).ok().flatten()
    }

    /// The user said where the notes of this project go.
    pub fn choose_page(&mut self, store: &Store, choice: PageChoice) {
        let project = PathBuf::from(&self.chat.project);
        let word = match choice {
            PageChoice::Below => "below",
            PageChoice::Apart => {
                if let Err(error) = memory::keep_apart(&project) {
                    self.problem = Some(format!("The separate file could not be made. {error}"));
                    return;
                }
                "apart"
            }
            PageChoice::Not => NOT_HERE,
        };
        if self.keep(store.set_setting(&page_setting(&self.chat.project), word)).is_none() {
            return;
        }
        self.page_asked = false;
        if choice == PageChoice::Not {
            for (id, _) in self.keep(store.notes(&self.chat.project)).unwrap_or_default() {
                self.keep(store.drop_notes(id));
            }
        }
        self.write_notes(store);
    }

    /// The first of several steps in a row is drawn for all of them.
    pub(crate) fn steps_changed(&mut self, at: usize) {
        let first = crate::steps::run_start(&self.messages, at);
        self.messages[first].drawn = None;
    }

    /// A new conversation begins, and knows nothing of the project.
    pub fn tell_again(&mut self, store: &Store) {
        (self.told, self.telling) = (None, None);
        self.shortened(store);
        self.keep(store.set_told_folders(self.chat.id, None));
    }

    /// The agent may not know any more what it was told. Its next message brings all of it again.
    fn shortened(&mut self, store: &Store) {
        (self.rules, self.telling_rules) = (None, None);
        if let Some(side) = &mut self.side {
            side.forget();
        }
        self.skills_told.clear();
        self.keep(store.drop_setting(&told_setting(self.chat.id)));
    }

    /// What the memory holds for this chat now. `None` if it cannot be read, and in a side chat, which looks it up.
    fn rules_now(&self) -> Option<Told> {
        if self.side.is_some() {
            return None;
        }
        let about = self.memory.as_ref().map_or(Some(Vec::new()), |memory| memory.about_lines());
        Told::now(Path::new(&self.chat.project), about)
    }

    fn save_rules(&mut self, store: &Store) {
        if let Some(rules) = self.rules.as_ref().and_then(|rules| serde_json::to_string(rules).ok()) {
            self.keep(store.set_setting(&told_setting(self.chat.id), &rules));
        }
    }

    /// Something of the agent's own came into the memory, so it need not be told.
    pub(crate) fn wrote(&mut self, store: &Store, add: impl FnOnce(&mut Told)) {
        if let Some(rules) = &mut self.rules {
            add(rules);
            self.save_rules(store);
        }
    }

    /// The agent does not know the rules of the project, or may not know them any more.
    fn needs_rules(&self) -> bool {
        self.told.is_none() || self.rules.is_none()
    }

    pub(crate) fn project_name(&self) -> String {
        self.project.as_ref().map_or_else(|| vriksh_core::projects::folder_name(&self.chat.project), |p| p.name.clone())
    }

    /// The folder it works in: that of its project, or its own copy of that.
    pub fn place(&self) -> String {
        self.folders().into_iter().next().unwrap_or_default()
    }

    /// For the agent, if it works in a copy.
    fn about_copy(&self) -> String {
        let Some(copy) = &self.copy else {
            if !self.messages.iter().any(|m| m.role == Role::Note && m.text == LEFT_COPY) {
                return String::new();
            }
            return format!(
                "\n\nThis chat worked in a copy of the project before. That copy is deleted, and the user may have taken only some of its files, or none. You work in {} now: look at what is \
                 really there before you count on earlier changes.",
                self.chat.project
            );
        };
        let git = if copy.git { " Its Git history is a copy too: nothing you commit there reaches the project, and never push." } else { "" };
        format!(
            "\n\nSeveral agents do this job at the same time. Each has its own copy of the project, and yours is {}. Work only there, never in {}. The user compares the copies \
             and takes what they like, file by file, so change only what the job needs.{git} Files that Git ignores, installed packages and files with keys are not in the copy. \
             Another agent may use the same port: choose a free one.",
            self.place(), self.chat.project
        )
    }

    /// The folder it works in, and the others of its project.
    pub(crate) fn folders(&self) -> Vec<String> {
        if self.chat.project.is_empty() {
            return Vec::new();
        }
        if let Some(copy) = &self.copy {
            return copy.folders();
        }
        let others = self.project.iter().flat_map(|p| p.others().cloned());
        std::iter::once(self.chat.project.clone()).chain(others).collect()
    }

    /// What the agent does not know yet: all of it in a new conversation and after it was shortened, and else only what changed.
    fn opening(&self) -> String {
        let folders = self.folders();
        let others: Vec<&str> = folders.iter().skip(1).map(String::as_str).collect();
        if self.needs_rules() {
            let project = if folders.is_empty() { String::new() } else { memory::opening(&self.project_name(), &folders[0], &others, self.chat.id) };
            return self.told_everywhere(project);
        }
        let moved = match &self.told {
            // Chats from before there were projects know only the folder they work in.
            Some(told) if *told == folders || (told.is_empty() && others.is_empty()) => String::new(),
            Some(_) if others.is_empty() => format!("[Vriksh: the project's only folder is now {}.]", folders[0]),
            _ => format!("[Vriksh: the project's folders are now {}, where you work, and {}. Open those only when the user asks.]", folders[0], others.join("; ")),
        };
        let news = match (&self.rules, self.rules_now()) {
            (Some(rules), Some(now)) => rules.news(&now, Path::new(&self.chat.project)),
            _ => String::new(),
        };
        [moved, news].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
    }

    /// Whether the agent gets this alone, because it knows a command only at the very start. Codex has no commands, only
    /// skills, which may stand anywhere, and Grok Build is told where a skill of Vriksh lies.
    fn is_command(&self, text: &str) -> bool {
        let Some((name, _)) = called(text).filter(|_| self.side.is_none()) else { return false };
        match self.chat.agent {
            AgentKind::Codex => false,
            AgentKind::Grok => self.kit.skills.iter().all(|s| s.name != name),
            AgentKind::Claude | AgentKind::OpenCode => true,
        }
    }

    /// The user calls a skill with a slash, whichever agent it is. This is how the agent itself knows it.
    pub(crate) fn wired(&self, text: &str) -> String {
        let Some((name, rest)) = called(text).filter(|_| self.side.is_none()) else { return text.to_owned() };
        let quote = text[..text.len() - side::quote_of(text).1.len()].trim_end();
        let kept = self.kit.skills.iter().find(|s| s.name == name);
        let first = match (self.chat.agent, kept) {
            // Until it has told its skills, a name after the slash is taken for one of them.
            (AgentKind::Codex, _) if kept.is_some() || self.skills.is_empty() || self.skills.iter().any(|s| s.name == name) => format!("${name} "),
            (AgentKind::Codex, _) => return text.to_owned(),
            (AgentKind::Grok, Some(kept)) => format!("Use the skill “{name}”: read {} and follow it.\n\n", kept.folder.join("SKILL.md").display()),
            _ if quote.is_empty() => return text.to_owned(),
            _ => format!("/{name} "),
        };
        // Nothing may stand before it, also not a selected part.
        [&format!("{first}{rest}"), quote].map(str::trim_end).iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
    }

    pub(crate) fn message(&mut self, store: &Store, item: String, role: Role) -> usize {
        let from = self.turn_from.min(self.messages.len());
        if let Some(at) = self.messages[from..].iter().rposition(|m| m.item == item && m.role == role) {
            return from + at;
        }
        let id = self.keep(store.add_message(self.chat.id, role, "", &[]));
        let mut shown = Shown::new(id, role, String::new());
        shown.item = item;
        self.messages.push(shown);
        self.messages.len() - 1
    }

    /// The step of an earlier turn that this is about.
    fn past_step(&self, item: &str) -> Option<usize> {
        let id = self.goes_past.iter().find(|(old, _)| old == item)?.1;
        self.messages.iter().rposition(|m| m.id == Some(id))
    }

    pub(crate) fn note(&mut self, store: &Store, text: String) {
        let id = self.keep(store.add_message(self.chat.id, Role::Note, &text, &[]));
        self.messages.push(Shown::new(id, Role::Note, text));
    }

    pub(crate) fn save_message(&mut self, store: &Store, at: usize) {
        let shown = &self.messages[at];
        if let Some(id) = shown.id {
            let saved = store.set_text(id, &shown.text);
            self.keep(saved);
        }
    }

    pub fn save(&mut self, store: &Store) {
        let saved = store.save_chat(&self.chat);
        self.keep(saved);
    }

    pub(crate) fn keep<T>(&mut self, result: Result<T, impl std::fmt::Display>) -> Option<T> {
        result.map_err(|error| self.problem = Some(format!("This chat could not be saved: {error}"))).ok()
    }
}

/// The skill or command that the user's own words begin with, and what follows it.
pub(crate) fn called(message: &str) -> Option<(&str, &str)> {
    let words = side::quote_of(message).1;
    let end = words.find(char::is_whitespace).unwrap_or(words.len());
    is_command(words).then(|| (&words[1..end], words[end..].trim_start()))
}

/// Whether the notes of a turn are kept, and gives them their reason. `changed` tells whether files were changed, if that
/// could be found out.
fn worth(notes: &mut Notes, changed: Option<bool>) -> bool {
    const REASONS: [&str; 3] = ["decision", "learned", "asked"];
    // What the user wants for good is always kept, also when the agent forgets to say why.
    if notes.why.is_empty() && notes.must_stay() {
        notes.why = "decision".into();
    }
    let nothing = |notes: &Notes| *notes == Notes { why: notes.why.clone(), summary: notes.summary.clone(), about_me: notes.about_me.clone(), elsewhere: notes.elsewhere.clone(), ..Notes::default() };
    if changed == Some(true) {
        notes.why = "files".into();
        return true;
    }
    if notes.recipe.is_some() {
        notes.why = "liked".into();
    } else if !REASONS.contains(&notes.why.as_str()) {
        // Without another reason, agents only write notes when they changed files. In a project that is too large to
        // look at, their word counts.
        if changed.is_some() || nothing(notes) {
            return false;
        }
        notes.why = "files".into();
    }
    !nothing(notes)
}

#[test]
fn notes_are_kept_when_nobody_can_tell_whether_files_changed() {
    let with = |why: &str| Notes { why: why.into(), changes: vec!["The gate is green".into()], ..Notes::default() };
    for (mut notes, changed, kept, why) in [
        (with(""), Some(true), true, "files"),
        (with(""), None, true, "files"),
        (with(""), Some(false), false, ""),
        (with("learned"), Some(false), true, "learned"),
        (Notes::default(), Some(true), true, "files"),
        (Notes::default(), None, false, ""),
    ] {
        assert_eq!((worth(&mut notes, changed), notes.why.as_str()), (kept, why), "{changed:?}");
    }
}

const LEFT_COPY: &str = "The copy of this chat is deleted. From now on it works in the project itself, and asks before it changes a file.";
const NOT_HERE: &str = "not";

/// The warning about notes in Git that the user has closed in this project.
pub(crate) fn git_setting(project: &str) -> String {
    format!("notes in git {}", folder_key(project))
}

/// There while an agent works on a message, so that a turn which ended with Vriksh is known at the next start.
fn turn_setting(chat: i64) -> String {
    format!("turn {chat}")
}

const CUT_OFF: &str = "The agent could not finish this reply.";

/// Whether a line of Vriksh says that the reply before it is not complete.
fn was_cut_off(note: &str) -> bool {
    note == STOPPED || note == INTERRUPTED || note.starts_with("The agent")
}

/// The lines of the memory that the agent of this chat knows.
fn told_setting(chat: i64) -> String {
    format!("told {chat}")
}

fn page_setting(project: &str) -> String {
    format!("page {}", folder_key(project))
}

/// Where the notes go when the folder has a project.md of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageChoice {
    Below,
    Apart,
    Not,
}

/// Whether an agent says that it does not know the conversation it should go on with.
fn is_forgotten(event: &Event) -> bool {
    let said = match event {
        Event::TurnEnded { outcome: Outcome::Failed, message } => message,
        Event::Exited { stderr, .. } => stderr,
        _ => return false,
    };
    // Codex, and Claude Code.
    ["no rollout found for thread", "No conversation found with session"].iter().any(|words| said.contains(words))
}

pub fn now_seconds() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

pub fn now() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]");
    now.format(format).unwrap_or_default()
}

#[test]
fn a_skill_is_called_with_a_slash_whichever_agent_it_is() {
    let store = Store::in_memory().unwrap();
    let chat = Chat {
        id: 1, title: String::new(), project: String::new(), agent: AgentKind::Claude, account: "claude".into(),
        model: None, effort: None, mode: "default".into(), conversation: None, open: true,
    };
    let mut tab = Tab::open(&store, chat);
    tab.kit.skills = vec![Kept { name: "tidy".into(), description: String::new(), folder: "kept".into() }];
    tab.skills = vec![Skill { name: "docx".into(), description: String::new() }];
    let read = format!("Use the skill “tidy”: read {} and follow it.\n\nnow", Path::new("kept").join("SKILL.md").display());
    let quoted = "> the table\n\n/tidy now";
    for (agent, text, wanted, command) in [
        (AgentKind::Claude, "/tidy now", "/tidy now", true),
        (AgentKind::OpenCode, "/tidy now", "/tidy now", true),
        (AgentKind::Codex, "/tidy now", "$tidy now", false),
        (AgentKind::Codex, "/docx", "$docx", false),
        (AgentKind::Codex, "/src is empty", "/src is empty", false),
        (AgentKind::Grok, "/tidy now", read.as_str(), false),
        (AgentKind::Grok, "/docx now", "/docx now", true),
        (AgentKind::Claude, quoted, "/tidy now\n\n> the table", true),
        (AgentKind::Codex, quoted, "$tidy now\n\n> the table", false),
        (AgentKind::Claude, "use /tidy now", "use /tidy now", false),
    ] {
        tab.chat.agent = agent;
        assert_eq!((tab.wired(text).as_str(), tab.is_command(text)), (wanted, command), "{agent:?} {text}");
    }
}
