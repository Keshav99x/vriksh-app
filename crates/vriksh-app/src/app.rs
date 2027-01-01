//! What is on screen, and what each click does.

use crate::controls::{self, hint, Icon, Row};
use crate::find;
use crate::glass::Glass;
use crate::look::OverlayScroll;
use crate::look::{self, Strength, amber, dim, on_accent, red, ink, accent};
use crate::programs::{self, Programs};
use crate::rich;
use crate::whisper;
use crate::tab::{PageChoice, first_mode, modes, now_seconds, Asking, Edit, Shown, Tab, Tell, STOPPED};
use vriksh_core::accounts::Account;
use vriksh_core::agent::*;
use vriksh_core::link::{Call, Wish, Links};
use vriksh_core::projects::{folder_name, Project};
use vriksh_core::store::{folder_key, Chat, Role, Store};
use vriksh_core::trouble::Trouble;
use vriksh_core::usage::Limits;
use vriksh_core::{everywhere::{self, Everywhere}, images, memory};
use egui::{vec2, Align, Button, Color32, Frame, Key, Label, Layout, Margin, Modifiers, RichText, ScrollArea, Sense, Ui};
use egui_commonmark::CommonMarkCache;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

pub use pictures::{no_remote_pictures, picture_uri};
use notices::{asking, notices};
use pictures::add_file;

mod accounts;
mod acts;
mod away;
mod beside;
mod files;
mod forks;
mod fold;
mod notices;
mod pictures;
mod points;
pub mod add;
mod manage;
mod marks;
mod export;
mod extras;
mod finding;
mod trials;
mod workspace;
pub use workspace::Theme;
mod strip;
mod composer;
mod updates;
mod usage_box;
mod glide;
pub mod jobs;
mod workflows;
mod at;
mod save_skill;
mod compact;
mod slash;
mod aloud;
mod menu;
mod names;
mod shortcuts;
mod usage_page;
mod writing;
pub(crate) mod searching;
mod free_page;
mod git_view;
mod editor;
mod capture;
mod pull_requests;
#[cfg(test)]
mod step_five_tests;
mod terminal_page;
mod todo;
mod voice;
pub mod message;
pub mod browsing;
pub mod downloads;
pub mod added;
pub mod settings;
mod tools_page;
pub mod memory_page;
pub mod project_box;

const COLUMN: f32 = 820.0;
/// The name of the saved setting.
const STRENGTH: &str = "glass strength";
const CODE: &str = "Vriksh";
const CODE_LIGHT: &str = "Vriksh light";
/// The name of the saved setting, and its two values.
const STYLE: &str = "working style";
/// The name of the saved setting. It is "off" when long, quiet chats are left as they are.
const SHORTEN: &str = "shorten quiet chats";
const SHORT_STYLE: &str = "short";
const OWN_STYLE: &str = "own";

pub enum News {
    Agent(i64, u64, Event),
    /// The files of a project, for the list after an @.
    Names(String, Vec<String>),
    /// The answer to a search, with its number.
    Found(u64, vriksh_core::look_up::Found),
    Version(AgentKind, Option<String>),
    /// Whether an account is signed in, and as whom, as far as its program tells.
    Account(String, Option<(bool, String)>),
    CodexSandbox(bool),
    /// How the trial of this version went.
    Trial(AgentKind, String, vriksh_core::trial::Tried),
    Newest(AgentKind, Result<Option<crate::install::Source>, String>),
    GotNewer(AgentKind, trials::GotNewer),
    /// The window of an agent's own sign-in was closed.
    WindowClosed(String),
    Got(AgentKind, Result<PathBuf, String>),
    Tried(String, Event),
    /// The sign-in folder of an agent was deleted, or could not be.
    Removed(String, Result<Option<PathBuf>, String>),
    Call(Call),
    Browse(vriksh_core::link::Browse),
    Browser(u64, vriksh_core::browse::View),
    /// Vriksh itself asks something, about the browser or an added tool.
    OwnAsk(browsing::OwnAsk),
    Use(vriksh_core::link::Use),
    /// An added server offers other tools now.
    OtherTools(i64, Vec<vriksh_core::servers::Tool>),
    Tested(Box<vriksh_core::servers::Server>, Result<Vec<vriksh_core::servers::Tool>, String>),
    /// What the list of servers said, or what is at a place with skills.
    Shop(u64, finding::Said),
    /// The page where the user signs in at an added server.
    SignInAt(i64, String),
    SignedIn(i64, String, Result<(), String>),
    /// An extra tool was loaded, or could not be.
    Extra(crate::extras::Extra, Result<extras::Got, String>),
    /// What GitHub said about the newest version, and whether the user asked.
    Release(Result<Option<crate::release::Release>, String>, bool),
    /// The newer version was loaded and waits, or could not be.
    GotUpdate(Result<(), String>),
    Find(String, find::News),
    /// Which files a turn has changed.
    Files(vriksh_core::snapshots::Told),
    /// How far the copy for a chat is.
    Copied(i64, jobs::Copied),
    /// What the agents of a job made.
    Compared(i64, u64, jobs::Found),
    /// The Git of a project has done something, or was looked at.
    Git(String, Box<git_view::Answer>),
    /// About models that cost nothing.
    Free(free_page::Said),
    /// The folders of projects that are not there.
    Missing(HashSet<String>),
}

#[derive(Clone, PartialEq)]
enum Modal {
    Quit,
    /// The window was closed while an agent works.
    Leave,
    /// Quit and start again with the new version.
    Restart,
    CloseTab(i64),
    DeleteChat(i64),
    /// To before this message, with what agents changed since.
    GoBack(usize, crate::tab::forks::Later),
    UnsafeMode(&'static str),
    /// Whether the message is a changed one.
    SameFolder(What),
    /// Rules cannot be read, for the reason given, and the message is a changed one or not.
    Unread(What, String),
    SignOut(String),
    Remove(String),
    RemoveProject(i64),
    /// The browser needs a download, for this chat.
    GetBrowser(i64),
    /// The search in a project needs downloads.
    GetSearch,
    ClearBrowser,
    ClearMemory,
    Review(PathBuf, Arc<Vec<memory::review::Suggestion>>, String),
    /// The first run of an added server.
    RunServer(i64),
    RemoveServer(i64),
    RemoveSkill(String),
    /// These files were changed again after the turn that is taken back: the place of its message, and one file or all.
    UndoFiles(usize, Option<i64>, Vec<String>),
    ClearCopies,
    EndJob(i64),
}

/// What the user sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Draft,
    Edit,
    /// A message that waits, by its id.
    Waiting(i64),
}

/// What becomes of a message that waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Do {
    /// The working agent gets it now.
    Now,
    /// It is sent after this turn.
    Next,
    /// It is sent, because no agent works.
    Send,
    /// It goes back into the message box.
    Change,
    Drop,
}

/// Clicks are gathered while drawing and carried out afterwards.
enum Act {
    New,
    /// In one of several chats that are side by side.
    In(i64, Box<Act>),
    /// Several agents do one job in the project of this chat.
    Together,
    Job(i64, jobs::Wish),
    /// The list of what was decided, refused and left open in a chat.
    Points(i64),
    /// Save this chat as a file.
    Export(i64),
    /// Goes to a message of a chat.
    GoTo(i64, i64),
    /// Goes to the message of a chat that the search found.
    Found(i64, Option<i64>),
    /// Opens a page of notes in the program of the user.
    OpenNotes(PathBuf),
    NewWith(String),
    /// A new chat in this project.
    NewIn(i64),
    /// Opens the box that makes a project.
    NewProject,
    CreateProject,
    SaveProject(Project),
    AskRemoveProject(i64),
    PickFolders,
    /// Opens the window that connects an agent.
    Add(Option<AgentKind>),
    LookUp(String),
    /// One place up, or down.
    Move(String, bool),
    LeaveOut(String, bool),
    AskRemove(String),
    Show(usize),
    /// The agent of this chat was ended because nobody used it, and is needed now.
    Wake,
    Reopen(i64),
    CloseTab(i64),
    DeleteChat(i64),
    Folder,
    Account(String),
    Model(String),
    Effort(String),
    Mode(&'static str),
    Send,
    HideUpdate,
    Quit,
    /// The agent that came back goes on with its own conversation, or begins a new one.
    GoOn(bool),
    /// Asks GitHub now for the newest version.
    LookForUpdate,
    GetUpdate,
    StopUpdate,
    AutoUpdate(bool),
    ShortStyle(bool),
    /// Whether long, quiet chats are shortened.
    ShortenQuiet(bool),
    Restart,
    Stop,
    /// A chat is unread, or put away, or no longer.
    Mark(i64, vriksh_core::forks::Mark, bool),
    Again,
    /// When the limit starts anew, or not any more.
    GoOnLater(Option<i64>),
    GoOnNow,
    Attach,
    AttachFolder,
    CaptureWindow,
    BrowserMark(String, Vec<u8>),
    DraftComment(String),
    /// The message in the box waits aside, comes back, or is deleted there.
    PutAside,
    TakeBack(u64),
    DropAside(u64),
    /// Reads this message aloud, or stops.
    ReadAloud(usize),
    DropImage(usize),
    Answer(String, Answer),
    HelperAnswer(String, Answer, String, String),
    SignIn,
    CancelSignIn,
    SignOut(String),
    SignInTo(String),
    ShowAccounts,
    /// Closes a warning. It comes back when it happens again or says something else.
    Hide(&'static str, String),
    WriteNotes,
    /// Which message, and whether it is good. The same again takes it back.
    Like(usize, bool),
    Edit(usize),
    /// Asks whether to go back to this message.
    AskGoBack(usize),
    /// A new chat with all up to this reply.
    Branch(usize),
    /// Makes a skill out of this message, or out of the one that this reply answers.
    SaveSkill(usize),
    /// A skill, on or off in all projects.
    Everywhere(String, bool),
    CancelEdit,
    SendEdit,
    /// What is in the box waits until the agent is done, or it gets it at once.
    Wait(bool),
    /// Something with a message that waits.
    Waiting(i64, Do),
    OpenMemory,
    Review,
    CompactMemory,
    OpenRecipes,
    UndoMemory,
    /// The user's long text in project.md goes to context.md.
    MoveOwnText,
    UsualSandbox,
    /// Something with the program of an agent.
    Program(AgentKind, trials::Wish),
    AutoCalls(bool),
    Search(bool),
    Strength(Strength),
    ShowBrowser(bool),
    /// Opens or closes the panel with the side chat.
    ShowSide(bool),
    /// Shows another part of that panel.
    ShowPart(beside::Part),
    /// Something in the side chat of the chat on screen.
    Side(Box<Act>),
    /// Sends this question in the side chat.
    AskBeside(&'static str),
    AddSideToDraft,
    OpenWorkflows,
    /// A new side chat takes the place of the old one.
    NewSide,
    /// What the user selected goes with their next message, in the side chat or in the chat itself.
    Quote(beside::Picked, bool),
    /// It does not go with it any more.
    Unquote,
    TakeBrowser(bool),
    Hand(vriksh_core::browse::Hand),
    /// Looks at another tab of the browser.
    LookAt(usize),
    Download(u64, downloads::Wish),
    AskClearBrowser,
    /// Opens the settings at this section.
    Settings(settings::Section),
    /// A server or a skill, on or off, and whether that is for the whole project.
    Item(String, bool, bool),
    /// The user's answer about a line for `about-me.md`.
    Remember(i64, bool),
    /// Opens or closes a line of the chat, or the whole section that begins there.
    Open(usize, bool),
    /// Where the notes of a project go that has a project.md already.
    Page(PageChoice),
    UndoSaved(usize),
    /// The files that were changed in the turn which ends with this message.
    Files(usize, files::Wish),
    /// The to-do list shows all points, or only the one in progress.
    FoldList,
    WriteKept,
    KeepOut(String, bool),
}

pub struct VrikshApp {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub store: Store,
    programs: Programs,
    news: Receiver<News>,
    tell: Tell,
    links: Option<Arc<Links>>,
    /// Search in each project that was open since the start.
    pub finding: HashMap<String, find::State>,
    extras: extras::Extras,
    free: free_page::Free,
    trials: trials::Trials,
    sender: Sender<News>,
    /// Who each account belongs to, as far as its agent has said.
    pub accounts: HashMap<String, String>,
    /// What the Accounts menu shows for each of them.
    pub known: HashMap<String, (bool, String)>,
    /// Accounts whose program gave no answer about them.
    unclear: HashSet<String>,
    /// Accounts with a sign-in in a window of its own.
    windows_open: HashSet<String>,
    adding: Option<add::Adding>,
    /// The agent that gets a new name, and what is typed.
    renaming: Option<(String, String)>,
    /// The box that makes a skill out of a message, and how many drafts were asked for.
    saving: Option<save_skill::Saving>,
    saves: u64,
    compacting: Option<compact::Compacting>,
    /// Something to say while no chat is open.
    start_problem: Option<String>,
    /// Agents whose folder is being deleted.
    removing: HashSet<String>,
    desks: HashMap<String, accounts::Desk>,
    /// How many were opened, for their numbers.
    desk_count: i64,
    ctx: egui::Context,
    /// The shared account the user no longer wants to be warned about.
    same_hidden: Option<String>,
    saved: Vec<Chat>,
    marks_of: marks::Marks,
    pub projects: Vec<Project>,
    /// Which project each chat belongs to.
    pub chat_projects: HashMap<i64, i64>,
    missing: HashSet<String>,
    draft: Option<project_box::Draft>,
    modal: Option<Modal>,
    points: Option<points::Points>,
    menu: Option<menu::Menu>,
    keyboard: shortcuts::Page,
    /// Chats that were closed since the start, the last one at the end.
    closed: Vec<i64>,
    asides: Vec<writing::Aside>,
    /// The next paste stays in the message, however long it is.
    pastes_whole: bool,
    /// The files of projects, by their folders.
    names: HashMap<String, names::Listed>,
    usage: Option<usage_page::Page>,
    pub aloud: aloud::Aloud,
    /// Another chat came to the front by a key or the menu, and its message box gets the keyboard.
    writes_next: bool,
    markdown: CommonMarkCache,
    versions: Vec<(AgentKind, String)>,
    /// Whether Codex's sandbox works on this PC, once that is known.
    pub codex_sandbox: Option<bool>,
    glass: Glass,
    /// The section of the settings that is open instead of the chats.
    pub settings: Option<settings::Section>,
    quitting: bool,
    /// The icon, the notices and the sleep of the PC. Tests that are not about them have none.
    pub outside: Option<Box<dyn crate::background::Outside>>,
    away: away::Away,
    /// Whether the app starts again once it has ended.
    restart: bool,
    /// The chat whose project.md was last looked at. Another chat may have changed the page since.
    looked_in: Option<i64>,
    /// An agent that was not used for so long is ended, if nothing is lost by that.
    pub rests_after: Duration,
    /// A quiet chat with more tokens is shortened, if the user wants that.
    pub shortens_from: Option<u64>,
    /// Another time for it. For tests.
    pub shortens_when: Option<std::ops::Range<Duration>>,
    /// Whether the window was in front in the last frame.
    focused: bool,
    /// The file that tells the version before that this one has started.
    pub started: Option<PathBuf>,
    /// Says to a second start that this window is open.
    pub held: Option<std::fs::File>,
    /// Where the app itself is. Tests have none.
    pub own: Option<PathBuf>,
    /// Whether a new version waits beside it. The user can close the line about it, and then there is no answer here.
    pub new_version: Option<bool>,
    looked: Option<std::time::Instant>,
    pub updates: updates::Updates,
    /// When something was last typed, by the clock of the window.
    typed: f64,
    acts: Vec<Act>,
    layout: workspace::Workspace,
    searching: searching::Searching,
    /// What each account last said about its limits.
    pub limits: HashMap<String, Limits>,
    voice: voice::Voice,
    /// The fonts of this PC, for the settings.
    letters: Option<(Vec<&'static str>, Vec<&'static str>)>,
    /// Scrolling with the middle mouse button.
    glide: Option<glide::Glide>,
    pub browsing: browsing::Browsing,
    /// The side chat of each chat that had one since the start.
    pub sides: HashMap<i64, Tab>,
    beside: beside::Beside,
    pub git: git_view::GitView,
    editor: Option<editor::Editor>,
    capture: Option<capture::Capture>,
    pull_requests: Option<pull_requests::Pulls>,
    pub terminals: terminal_page::Terminals,
    jobs: jobs::Jobs,
    workflows: workflows::Workflows,
    /// The memory of all projects. Tests that are not about it have none.
    memory: Option<Arc<Everywhere>>,
    /// Copies of the files that agents change. Tests that are not about it have none.
    pub snapshots: Option<Arc<vriksh_core::snapshots::Snapshots>>,
    pub page: Option<memory_page::Page>,
    /// Tools and skills that the user has added.
    pub added: added::Added,
}

impl VrikshApp {
    pub fn new(ctx: &egui::Context, chats: &Path, mut programs: Programs, mut glass: Glass) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let store = Store::open(chats)?;
        // If it cannot be read, the usual strength is a good one.
        if let Ok(Some(strength)) = store.setting(STRENGTH) {
            glass.strength = Strength::named(&strength);
        }
        programs.short_style = short_style(&store);
        let shortens_from = (store.setting(SHORTEN).ok().flatten().as_deref() != Some("off")).then_some(crate::tab::rest::LONG);
        programs.local = free_page::saved(&store);
        rich::Rich::of(ctx).set_reader(programs.own.clone());
        let (sender, news) = channel::<News>();
        let (calls, repaint) = (sender.clone(), ctx.clone());
        // Without knowing what the user keeps out, nothing is remembered.
        let memory = programs.memory.clone().and_then(|folder| Some(Arc::new(Everywhere::new(folder, store.kept_out().ok()?))));
        let mut tools = find::tools(&programs);
        tools.extend(memory.clone().map(everywhere::tool));
        tools.push(vriksh_core::earlier::tool(chats.to_owned()));
        tools.push(vriksh_core::earlier::main_tool(chats.to_owned()));
        tools.push(vriksh_core::old_chats::tool(chats.to_owned()));
        tools.push(vriksh_core::todo::tool());
        let links = Links::start(tools, move |wish| {
            let _ = calls.send(match wish {
                Wish::Call(call) => News::Call(call),
                Wish::Browse(browse) => News::Browse(browse),
                Wish::Use(wish) => News::Use(wish),
            });
            repaint.request_repaint();
        });
        let (repaint, finder) = (ctx.clone(), sender.clone());
        let tell: Tell = Arc::new(move |chat, run, event| {
            // Words come in many small pieces. Several of them are drawn at once.
            let words = matches!(event, Event::Text { .. } | Event::Thinking { .. } | Event::Saying { .. } | Event::Alive);
            // Fails only while the app is closing.
            let _ = sender.send(News::Agent(chat, run, event));
            if words {
                repaint.request_repaint_after(Duration::from_millis(33));
            } else {
                repaint.request_repaint();
            }
        });
        let mut markdown = CommonMarkCache::default();
        markdown.add_syntax_theme_from_bytes(CODE, look::CODE_THEME)?;
        markdown.add_syntax_theme_from_bytes(CODE_LIGHT, look::CODE_THEME_LIGHT)?;
        let saved = store.chats()?;
        let asides = writing::asides(&store);
        let mut open: Vec<Chat> = saved.iter().filter(|c| c.open).cloned().collect();
        open.sort_by_key(|c| c.id);
        let added = added::Added::load(&store, &programs);
        let own = programs.own.clone();
        let updates = updates::Updates::load(&store);
        let layout = workspace::Workspace::load(&store);
        ctx.set_zoom_factor(layout.zoom() as f32 / 100.);
        let letters = layout.letters();
        if letters != (None, None) {
            look::set_letters(ctx, letters.0, letters.1);
        }
        let mut voice = voice::Voice::default();
        (voice.choice, voice.data) = (layout.dictation(), programs.data.clone());
        let mut app = Self {
            marks_of: Default::default(),
            added,
            layout,
            searching: searching::Searching::start(chats, &store, finder.clone(), ctx),
            limits: store.limits().unwrap_or_default().into_iter().collect(),
            known: HashMap::new(),
            unclear: HashSet::new(),
            windows_open: HashSet::new(),
            adding: None,
            renaming: None,
            saving: None,
            saves: 0,
            compacting: None,
            start_problem: None,
            removing: HashSet::new(),
            desks: HashMap::new(),
            desk_count: 0,
            ctx: ctx.clone(),
            same_hidden: None,
            voice,
            letters: None,
            glide: None,
            browsing: Default::default(),
            sides: HashMap::new(),
            beside: beside::Beside::new(ctx),
            git: Default::default(),
            editor: None,
            capture: None,
            pull_requests: None,
            terminals: Default::default(),
            jobs: jobs::Jobs::load(&store, programs.data.as_deref()),
            workflows: workflows::Workflows::load(&store, now_seconds()),
            memory,
            snapshots: None,
            page: None,
            tabs: Vec::new(),
            active: 0,
            store,
            programs,
            news,
            tell,
            links: None,
            finding: HashMap::new(),
            extras: Default::default(),
            free: Default::default(),
            trials: Default::default(),
            sender: finder,
            accounts: HashMap::new(),
            saved,
            projects: Vec::new(),
            chat_projects: HashMap::new(),
            missing: HashSet::new(),
            draft: None,
            modal: None,
            points: None,
            menu: None,
            keyboard: Default::default(),
            closed: Vec::new(),
            asides,
            pastes_whole: false,
            names: HashMap::new(),
            usage: None,
            aloud: Default::default(),
            writes_next: false,
            markdown,
            versions: Vec::new(),
            codex_sandbox: None,
            glass,
            settings: None,
            quitting: false,
            outside: None,
            away: Default::default(),
            restart: false,
            looked_in: None,
            rests_after: crate::tab::rest::REST_AFTER,
            shortens_from,
            shortens_when: None,
            focused: true,
            started: None,
            held: None,
            own,
            new_version: Some(false),
            looked: None,
            updates,
            typed: f64::NEG_INFINITY,
            acts: Vec::new(),
        };
        let mut problem = None;
        match links {
            Ok(links) => {
                app.links = Some(Arc::new(links));
                app.tell_agents();
            }
            Err(error) => problem = Some(format!("Agents cannot ask each other for help: {error}")),
        }
        app.open_snapshots(app.programs.data.clone().as_deref());
        app.load_trials();
        ask_versions(&app.programs, &app.sender, ctx);
        app.load_projects();
        app.load_marks();
        for chat in open {
            app.open_tab(chat);
        }
        if app.tabs.is_empty() {
            app.new_tab(None, None)?;
        }
        app.active = app.tabs.len().saturating_sub(1);
        if let Some(tab) = app.tabs.get_mut(app.active) {
            tab.problem = tab.problem.take().or(problem);
        }
        app.connect();
        Ok(app)
    }

    /// Looks now and then whether a new version waits. It is taken when the app starts.
    pub fn look_for_update(&mut self) {
        if self.new_version.is_some() && self.looked.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(20)) {
            self.looked = Some(std::time::Instant::now());
            self.new_version = Some(self.own.as_deref().is_some_and(crate::update::waits));
        }
        self.look_at_releases();
    }

    /// Tells the agents who can be asked for help.
    fn tell_agents(&self) {
        if let Some(links) = &self.links {
            links.set_agents(self.store.accounts.all().into_iter().map(|a| (a.id, a.name)).collect());
        }
    }

    fn open_tab(&mut self, chat: Chat) -> &mut Tab {
        let mut tab = Tab::open(&self.store, chat);
        tab.links = self.links.clone();
        tab.memory = self.memory.clone();
        tab.use_snapshots(self.snapshots.clone());
        self.into_job(&mut tab);
        // What could not be written last time.
        tab.write_kept(&self.store);
        if tab.chat.project.is_empty() {
            tab.write_notes(&self.store);
        }
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        &mut self.tabs[self.active]
    }

    /// Starts a standalone chat unless the caller chose a project.
    fn new_tab(&mut self, account: Option<&str>, project: Option<i64>) -> Result<(), Box<dyn Error + Send + Sync>> {
        let like = self.tabs.get(self.active).map(|t| &t.chat).or(self.saved.first());
        let project = project.and_then(|id| self.projects.iter().find(|p| p.id == id));
        let folder = project.map(|p| &p.primary).filter(|p| Path::new(p).is_dir()).cloned();
        let project = project.filter(|_| folder.is_some()).map(|p| p.id);
        let accounts = &self.store.accounts;
        let account = account.or(like.map(|c| c.account.as_str())).and_then(|id| accounts.get(id));
        let Some(Account { id: account, kind: agent, .. }) = account.or_else(|| accounts.all().into_iter().next()) else { return Ok(()) };
        let (model, effort) = self.store.last_model(&account)?;
        let mut chat = Chat {
            id: 0,
            title: "New chat".into(),
            project: folder.unwrap_or_default(),
            agent,
            account,
            model,
            effort,
            mode: first_mode(agent).into(),
            conversation: None,
            open: true,
        };
        chat.id = self.store.add_chat(&chat)?;
        if let Some(project) = project {
            self.store.set_chat_project(chat.id, project)?;
            self.chat_projects.insert(chat.id, project);
        }
        self.open_tab(chat);
        Ok(())
    }

    /// How search stands in a project. The saved choice is read once.
    fn find_state(&mut self, project: &str) -> &mut find::State {
        let store = &self.store;
        self.finding.entry(folder_key(project)).or_insert_with(|| {
            // If it cannot be read, it stays off, as it is for a new project.
            find::State { on: store.searched(project).unwrap_or(false), ..find::State::default() }
        })
    }

    /// Reads what is new in a project, if search is on there.
    fn update_search(&mut self, project: &str, ctx: &egui::Context) {
        let state = self.find_state(project);
        if !state.on {
            return;
        }
        if std::mem::replace(&mut state.running, true) {
            state.again = true;
            return;
        }
        state.again = false;
        state.problem = None;
        state.stop = Arc::default();
        let stop = state.stop.clone();
        let (sender, ctx, key) = (self.sender.clone(), ctx.clone(), folder_key(project));
        find::update(&self.programs, project.into(), stop, move |news| {
            let _ = sender.send(News::Find(key.clone(), news));
            ctx.request_repaint();
        });
    }

    fn set_search(&mut self, project: &str, on: bool, ctx: &egui::Context) {
        let saved = self.store.set_searched(project, on);
        let state = self.find_state(project);
        state.on = on;
        if let Err(error) = saved {
            state.problem = Some(format!("This choice could not be saved: {error}"));
        }
        if on {
            self.update_search(project, ctx);
        } else {
            state.stop.store(true, Ordering::Relaxed);
            (state.again, state.problem, state.summary) = (false, None, None);
        }
        self.mark_search();
    }

    /// Tells each tab whether its agent may search.
    fn mark_search(&mut self) {
        for at in 0..self.tabs.len() {
            let project = self.tabs[at].chat.project.clone();
            self.tabs[at].search = !project.is_empty() && !self.tabs[at].in_job && self.find_state(&project).on;
        }
    }

    /// Ends agents that nobody used for long. One starts again when the user writes to it.
    fn rest_agents(&mut self, ctx: &egui::Context) {
        let after = self.rests_after;
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()) {
            if let Some(from) = self.shortens_from {
                // Only a plan has limits, and with an API key the cheap time is over after 5 minutes. Close to the end of a limit
                // it would do harm.
                let used: Vec<f64> = self.limits.get(&tab.chat.account).into_iter().flat_map(|l| l.current(now_seconds())).map(|u| u.used_percent).collect();
                if !used.is_empty() && used.iter().all(|used| *used < 90.) {
                    tab.shorten(from, self.shortens_when.clone());
                }
            }
            tab.rest(after);
        }
        let types = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Ime(_) | egui::Event::Paste(_))));
        let Some(tab) = self.tabs.get_mut(self.active).filter(|t| types && ctx.memory(|m| m.has_focus(composer::draft_id(t.chat.id)))) else { return };
        tab.used.now();
        if tab.rests {
            self.wake();
        }
    }

    fn wake(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.rests = false;
        }
        self.connect();
    }

    fn connect(&mut self) {
        self.mark_search();
        self.mark_projects();
        self.mark_tools();
        let (programs, tell) = (&self.programs, &self.tell);
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| !t.rests) {
            tab.connect(programs, tell);
        }
        // All that are side by side show their models.
        if let Some(job) = self.job() {
            let chats = self.jobs.chats(job);
            self.tabs.iter_mut().filter(|t| chats.contains(&t.chat.id)).for_each(|t| t.connect(&self.programs, &self.tell));
        }
    }

    pub fn take_news(&mut self, ctx: &egui::Context) {
        // A project that was not open before may have changed since the last time.
        if let Some(project) = self.tabs.get(self.active).map(|t| t.chat.project.clone()).filter(|p| !p.is_empty()) {
            if !std::mem::replace(&mut self.find_state(&project).begun, true) {
                self.update_search(&project, ctx);
                self.mark_search();
            }
        }
        self.look_who_works();
        let mut turns_over = Vec::new();
        let (mut changed, mut ended, mut renamed) = (Vec::new(), Vec::new(), false);
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::Agent(_, run, event) if self.drafted(run, &event) || self.compaction_event(run, &event) => {}
                News::Agent(chat, run, event) => {
                    let (store, programs, tell) = (&self.store, &self.programs, &self.tell);
                    let desks = self.desks.values_mut().map(|d| &mut d.tab);
                    let Some(tab) = self.tabs.iter_mut().chain(desks).chain(self.sides.values_mut()).find(|t| t.chat.id == chat) else { continue };
                    let (was_busy, was, title) = (tab.busy, tab.account.clone(), tab.chat.title.clone());
                    if let Event::Usage(news) = &event {
                        let limits = self.limits.entry(tab.chat.account.clone()).or_default();
                        limits.take(news.clone(), now_seconds());
                        // They are only a help for the next start.
                        let _ = self.store.set_limits(&tab.chat.account, limits);
                    }
                    // One message that cannot be handled must not take the window down.
                    if catch_unwind(AssertUnwindSafe(|| tab.event(store, programs, tell, run, event))).is_err() {
                        tab.problem = Some("One message from the agent could not be read, so it was skipped.".into());
                    }
                    renamed |= tab.chat.title != title;
                    if was_busy && !tab.busy && tab.search && tab.worked() {
                        changed.push(tab.chat.project.clone());
                    }
                    if was_busy && !tab.busy && tab.side.is_none() {
                        turns_over.push(chat);
                    }
                    if was_busy && !tab.busy && tab.in_job {
                        ended.push(chat);
                    }
                    if let Some(page) = tab.open_page.take() {
                        ctx.open_url(egui::OpenUrl::new_tab(page));
                    }
                    if tab.account != was {
                        if let Some(account) = tab.account.clone() {
                            let id = tab.chat.account.clone();
                            self.account_changed(chat, id, &account);
                        }
                    }
                }
                News::Version(kind, Some(version)) => {
                    self.versions.retain(|v| v.0 != kind);
                    self.versions.push((kind, version.clone()));
                    self.try_version(kind, &version);
                }
                News::WindowClosed(id) => {
                    self.windows_open.remove(&id);
                    self.keys_changed(&id);
                }
                News::Free(said) => self.free_said(said),
                News::Got(kind, got) => self.got_program(kind, got),
                News::Removed(id, deleted) => self.removed(&id, deleted),
                News::Tried(id, event) => self.tried(&id, event),
                News::Version(_, None) => {}
                News::Trial(kind, version, tried) => self.tried_version(kind, &version, tried),
                News::Newest(kind, said) => self.newest_said(kind, said),
                News::GotNewer(kind, got) => self.got_newer(kind, got),
                News::Account(id, Some(account)) => {
                    self.unclear.remove(&id);
                    self.known.insert(id, account);
                }
                News::Account(id, None) => _ = self.unclear.insert(id),
                News::CodexSandbox(works) => self.codex_sandbox = Some(works),
                News::Missing(folders) => self.missing = folders,
                News::Find(project, news) => {
                    if let Some(state) = self.finding.get_mut(&project) {
                        state.apply(news);
                        if !state.running && state.again {
                            changed.push(project);
                        }
                    }
                }
                News::Names(place, names) => self.names_listed(place, names),
                News::Found(id, found) => self.searching.found(id, found),
                News::Files(told) => self.told_files(told),
                News::Copied(chat, said) => self.copied(chat, said),
                News::Compared(job, run, found) => self.compared(job, run, found),
                News::Git(project, answer) => self.git_says(&project, *answer),
                News::Browse(wish) => self.browse(wish),
                News::Browser(run, view) => self.browser_says(run, view),
                News::Release(said, asked) => self.release_said(said, asked),
                News::GotUpdate(got) => self.got_update(got),
                News::Extra(extra, got) => self.got_extra(extra, got, ctx),
                News::Use(wish) => self.use_tool(wish),
                News::OtherTools(id, tools) => self.other_tools(id, tools),
                News::Shop(asked, said) => self.shop_said(asked, said),
                News::SignInAt(id, page) => self.sign_in_at(id, page, ctx),
                News::SignedIn(id, url, done) => self.signed_in(id, &url, done),
                News::Tested(server, found) => self.tested(&server, found),
                News::OwnAsk(ask) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == ask.chat) {
                        tab.ask_myself(ask);
                    }
                }
                // Dropping a call whose chat is gone tells the agent that it was ended.
                News::Call(call) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == call.chat) {
                        tab.called(&self.store, &self.programs, &self.tell, call);
                    }
                }
            }
        }
        if renamed {
            self.reload();
        }
        for chat in ended {
            self.worked_in_job(chat);
        }
        for project in changed {
            self.update_search(&project, ctx);
        }
        self.rest_agents(ctx);
        let mut anew = false;
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()) {
            tab.check_stop(&self.store);
            tab.check_own_asks();
            if tab.old_keys && !tab.busy && !tab.signing_in {
                tab.disconnect();
                tab.old_keys = false;
                anew = true;
            }
            if tab.check_writing(&self.store) {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
            if tab.check_call(&self.store) {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        if anew {
            self.connect();
        }
        if self.tabs.iter().chain(self.sides.values()).any(|t| t.stopping.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        self.update_marks(&turns_over, ctx);
        self.tick_workflows(ctx);
        self.go_on(ctx);
        self.look_outside(ctx);
    }

    /// Chats that use the same account learn that it was signed in or out.
    fn account_changed(&mut self, chat: i64, id: String, account: &(bool, String)) {
        let same = |t: &&mut Tab| t.chat.id != chat && t.chat.account == id && !t.busy && !t.signing_in;
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()).filter(same) {
            if tab.account.as_ref().is_some_and(|known| known != account) {
                tab.account_changed(account);
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.chat.id != chat && t.chat.account == id) {
            tab.connect(&self.programs, &self.tell);
        }
        if !account.0 || self.accounts.get(&id).is_some_and(|old| old != &account.1) {
            self.limits.remove(&id);
            let _ = self.store.forget_limits(&id);
        }
        if self.known.get(&id).is_some_and(|old| old != account) {
            self.same_hidden = None;
        }
        self.known.insert(id.clone(), account.clone());
        // An API key has no name to compare.
        if account.0 && account.1.contains('@') {
            self.accounts.insert(id, account.1.clone());
        } else {
            self.accounts.remove(&id);
        }
    }

    /// The chats that are open, and their side chats.
    fn everyone(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().chain(self.sides.values_mut())
    }

    fn working(&self) -> usize {
        self.tabs.iter().chain(self.sides.values()).filter(|t| t.busy).count() + self.workflows.checking()
    }

    /// Whether something would be lost with the window. What is typed or attached is kept.
    fn unsaved(&self) -> bool {
        !self.voice.idle() || self.saving.is_some() || self.unsaved_settings()
    }

    /// Sends what waits in chats whose agent is done, and writes down what is typed.
    fn go_on(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        let mut sent = false;
        for tab in &mut self.tabs {
            if self.workflows.owns(tab.chat.id) || self.workflows.check_at(&tab.place()).is_some() { continue; }
            let Some(id) = tab.next_waiting() else { continue };
            if let Some(why) = tab.missing_rules() {
                // The user decides about this, as with every other message.
                tab.hold();
                tab.problem = Some(format!("Some of your rules cannot be read, so the next message waits. {why}"));
                continue;
            }
            sent |= tab.send_waiting(&self.store, &self.programs, &self.tell, id);
        }
        sent |= self.go_on_after_limits(ctx);
        let beside: Vec<(i64, i64)> = self.sides.iter().filter_map(|(main, side)| Some((*main, side.next_waiting()?))).collect();
        for (main, id) in beside {
            self.ask_side_of(main, What::Waiting(id));
        }
        if sent {
            self.reload();
        }
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()) {
            if tab.keep_unsent(&self.store, false) {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    /// Chats that wait for their limit to start anew.
    fn go_on_after_limits(&mut self, ctx: &egui::Context) -> bool {
        let (now, mut sent) = (now_seconds(), false);
        for at in 0..self.tabs.len() {
            let tab = &mut self.tabs[at];
            if self.workflows.owns(tab.chat.id) { continue; }
            if tab.limit.is_some() && tab.resets_at.is_none() {
                // Codex tells it apart from the limit. All that are used up have to start anew.
                let used_up = self.limits.get(&tab.chat.account).into_iter().flat_map(|limits| limits.current(now)).filter(|u| u.used_percent >= 99.5);
                tab.resets_at = used_up.filter_map(|u| u.resets_at).max();
            }
            if let Some(on) = tab.goes_on_at.filter(|on| !on.missed) {
                ctx.request_repaint_after(Duration::from_secs(u64::try_from(on.at - now).unwrap_or(0).clamp(5, 3600)));
            }
            if !tab.is_time_to_go_on() || self.same_folder_as(at).is_some() {
                continue;
            }
            let tab = &mut self.tabs[at];
            if let Some(why) = tab.missing_rules() {
                tab.plan_go_on(&self.store, None);
                tab.problem = Some(format!("Some of your rules cannot be read, so the chat did not go on by itself. {why}"));
                continue;
            }
            sent |= tab.go_on_now(&self.store, &self.programs, &self.tell);
        }
        sent
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.everyone().for_each(Tab::disconnect);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Another chat that is working in this chat's folder, where both may change files.
    fn same_folder(&self) -> Option<&str> {
        self.same_folder_as(self.active)
    }

    fn same_folder_as(&self, at: usize) -> Option<&str> {
        let tab = self.tabs.get(at).filter(|t| !t.chat.project.is_empty())?;
        let same = |a: &str, b: &str| a.trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.trim_end_matches(['\\', '/']));
        let other = |t: &&Tab| t.chat.id != tab.chat.id && t.busy && t.may_write() && same(&t.place(), &tab.place());
        tab.may_write().then(|| self.tabs.iter().find(other)).flatten().map(|t| t.chat.title.as_str())
            .or_else(|| self.workflows.check_at(&tab.place()))
    }

    /// Sends unless the agent would begin without rules that are there but cannot be read.
    fn send_with_rules(&mut self, what: What) {
        match self.tabs.get(self.active).and_then(Tab::missing_rules) {
            Some(why) => self.modal = Some(Modal::Unread(what, why)),
            None => self.send(what),
        }
    }

    fn send(&mut self, what: What) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        match what {
            What::Draft => _ = tab.send(&self.store, &self.programs, &self.tell),
            What::Edit => tab.send_edit(&self.store, &self.programs, &self.tell),
            What::Waiting(id) => _ = tab.send_waiting(&self.store, &self.programs, &self.tell, id),
        }
        tab.show_end();
        self.reload();
    }

    /// The user chose a folder for the chat on screen. It works in the project of that folder from now on.
    pub fn choose_folder(&mut self, folder: &Path) {
        match self.store.project_for(&folder.display().to_string()) {
            Ok(project) => self.put_into(self.active, project.id, &project.primary),
            Err(error) => self.tell_problem(format!("The project could not be saved: {error}")),
        }
    }

    fn write_notes(&mut self, at: usize) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        tab.write_notes(&self.store);
        if tab.unsaved.is_none() {
            let key = tab.notes_key();
            self.tabs.iter_mut().filter(|t| t.notes_key() == key).for_each(|t| t.unsaved = None);
        }
    }

    /// Whoever comes back to the window may just have allowed Vriksh in Windows Security. While it is not allowed,
    /// Windows shows a message at every try, so this is not done all the time.
    fn try_waiting_notes(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if !std::mem::replace(&mut self.focused, focused) && focused {
            // A folder may have been moved, or be back.
            self.load_projects();
            for at in 0..self.tabs.len() {
                if self.tabs[at].unsaved.is_some() {
                    self.write_notes(at);
                }
                if self.tabs[at].unkept.is_some() {
                    self.tabs[at].write_kept(&self.store);
                }
            }
        }
    }

    fn reload(&mut self) {
        if let Ok(saved) = self.store.chats() {
            self.saved = saved;
            self.layout.refresh(&self.store);
            self.search_chats();
        }
        self.load_marks();
    }

    fn close_tab(&mut self, chat: i64) {
        if self.workflows.active(chat) { self.stop_workflow(chat, Some("The job chat was closed.")); }
        let Some(at) = self.tabs.iter().position(|t| t.chat.id == chat) else { return };
        self.closed.push(chat);
        // Dropping the tab ends its agent.
        let mut tab = self.tabs.remove(at);
        tab.end(&self.store);
        tab.plan_go_on(&self.store, None);
        if tab.started() {
            tab.chat.open = false;
            tab.save(&self.store);
        } else {
            match self.store.delete_if_empty(chat) {
                Ok(true) => self.forget_copy(chat),
                Ok(false) => {
                    // Something is typed in it.
                    tab.chat.open = false;
                    tab.name_unsent(&self.store);
                    tab.save(&self.store);
                }
                Err(_) => {}
            }
        }
        if self.active > at || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.end_side(chat);
        self.end_browsing(chat);
        self.added.runner.close(chat);
        self.reload();
        if self.tabs.is_empty() && !self.store.accounts.is_empty() {
            self.acts.push(Act::New);
        }
    }

    /// Lets another agent carry on in a chat.
    fn switch_agent(&mut self, at: usize, id: &str, beside: bool) {
        let Some(main) = self.tabs.get(at).map(|t| t.chat.clone()) else { return };
        let tab = if beside { self.sides.get_mut(&main.id) } else { self.tabs.get_mut(at) };
        let (Some(account), Some(tab)) = (self.store.accounts.get(id), tab) else { return };
        if tab.busy || tab.signing_in || tab.chat.account == id {
            return;
        }
        if tab.unread.is_some() {
            // The next agent could not be told what was said.
            tab.problem.clone_from(&tab.unread);
            return;
        }
        let (asked_first, previous) = (tab.asks_first(), tab.agent_name());
        if tab.started() {
            tab.note(&self.store, format!("Switched from {} to {}", tab.agent_name(), account.name));
        }
        tab.leave(&self.store);
        tab.disconnect();
        tab.plan_go_on(&self.store, None);
        tab.set_auto_calls(&self.store, false);
        tab.usual_sandbox = false;
        tab.last_failed = false;
        tab.chat.account = account.id;
        tab.chat.agent = account.kind;
        tab.chat.mode = first_mode(account.kind).into();
        if !beside && tab.started() && asked_first && !tab.asks_first() {
            tab.note(&self.store, format!("{} changes files here without asking first, unlike {} before. You can choose \u{201c}Ask first\u{201d} below.", tab.agent_name(), previous));
        }
        (tab.chat.model, tab.chat.effort) = self.store.last_model(&tab.chat.account).unwrap_or_default();
        if beside {
            Self::light_model(&self.store, tab, &main);
        }
        tab.recall_names(&self.store);
        tab.arrive(&self.store);
        // What one agent was allowed does not count for the next.
        self.added.runner.ask_again(tab.chat.id);
        (tab.account, tab.sign_in, tab.limit, tab.problem) = (None, None, None, None);
        tab.models.clear();
        tab.using = None;
        tab.skills.clear();
        tab.save(&self.store);
        tab.connect(&self.programs, &self.tell);
        if !beside {
            self.mode_in_job(at);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.take_news(&ctx);
        self.try_waiting_notes(&ctx);
        self.mark_free();
        if !self.in_front() {
            self.long_paste(&ctx);
        }
        self.pictures(&ctx);
        self.files_read(&ctx);
        self.follow_look(&ctx);
        self.glass.draw(ui);
        self.shortcuts(&ctx);
        self.follow_voice();
        self.list_names(&ctx);
        // Before anything else that Escape may do.
        if !self.voice.idle() && ctx.input(|i| i.key_pressed(Key::Escape)) && self.voice.cancel() {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        self.find_keys(&ctx);
        glide::check(&mut self.glide, &ctx);
        self.turn_tabs(&ctx);
        self.voice.check_setup();
        self.voice.leave_other_chats(self.tabs.get(self.active).map(|t| t.chat.id));
        self.update_browsing(&ctx);
        self.workspace(ui);
        self.selection(&ctx);
        self.rest_sides();
        self.close_desks(&ctx);
        self.draw_points(&ctx);
        self.draw_menu(&ctx);
        self.dialog(&ctx);
        self.add_dialog(&ctx);
        self.rename_dialog(&ctx);
        self.skill_dialog(&ctx);
        self.compact_dialog(&ctx);
        self.editor_dialog(&ctx);
        self.capture_dialog(&ctx);
        self.browsing.mark_dialog(&ctx, self.tabs.get(self.active).map(|t| t.chat.id), &mut self.acts);
        self.pull_dialog(&ctx);
        self.workflow_dialog(&ctx);
        glide::draw(&self.glide, &ctx);

        for act in std::mem::take(&mut self.acts) {
            self.act(act, &ctx);
        }
        if std::mem::take(&mut self.writes_next) {
            self.beside.focus = self.tabs.get(self.active).map(|t| t.chat.id);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.working() > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.outside.is_none() {
                self.modal = Some(Modal::Quit);
            } else if self.layout.keep_working() {
                self.work_without_window(&ctx);
            } else {
                self.modal = Some(Modal::Leave);
            }
        }
    }

    /// The chat that is active. In a column it stands beside others, and only one of those is the one the user is in.
    fn chat(&mut self, ui: &mut Ui, column: Option<bool>) {
        let blur_header = self.glass.blur_header() && column.is_none();
        let main = column.unwrap_or(true);
        // What the title bar covers.
        let top = if column.is_some() { 4. } else { 54. };

        if self.tabs.is_empty() {
            return self.first_start(ui);
        }
        self.mark_words();
        let earlier = self.tabs.get(self.active).map(|t| self.chats_beside(t)).unwrap_or_default();
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        if main && self.looked_in.replace(tab.chat.id) != Some(tab.chat.id) {
            tab.look_at_length();
        }
        let acts = &mut self.acts;
        let no_sandbox = self.codex_sandbox == Some(false);
        let only_talks = self.trials.why_only_talks(tab.chat.agent).filter(|_| tab.only_talks);
        let label = self.accounts.get(&tab.chat.account);
        let others = self.store.accounts.of(tab.chat.agent).into_iter().filter(|a| a.id != tab.chat.account);
        let new_version = self.new_version == Some(true);
        let same_account = others.into_iter().find(|a| label.is_some() && self.accounts.get(&a.id) == label).map(|a| a.name);
        let same_account = same_account.filter(|_| !tab.started());
        let same_account = same_account.filter(|_| self.same_hidden.as_ref() != label).zip(label.cloned());
        let id = tab.chat.id;
        let area = ui.max_rect();
        let progress = if column.is_some() { 1. } else { look::moved(ui.ctx(), egui::Id::unique(("sent", id)), tab.started(), 0.27) };
        let height_id = ui.scope_id().with(("composer height", id));
        let height = ui.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(102.);
        let bottom = area.bottom() - 10.;
        let y = egui::lerp((area.center().y - height * 0.4)..=(bottom - height), progress)
            .max(area.top() + top)
            .min(bottom - height.min(area.height() - top));
        let markdown = &mut self.markdown;
        self.beside.marks.clear();
        if tab.started() {
            let (above, rail, margin) = if column.is_some() { (8., 4., 14.) } else { (70., 48., 34.) };
            let room = message::Room { area, above, below: height + 32., rail, margin, beside: false };
            let (browsing, open) = (&self.browsing, self.layout.beside());
            message::all(ui, tab, room, markdown, &mut self.glide, acts, &mut self.beside.marks, |ui, acts| {
                if !open {
                    browsing.line(ui, id, acts);
                }
            });
            glide::begin(&mut self.glide, ui, area.with_max_y(y), id);
            if blur_header {
                workspace::blur(ui, area);
            }
        }
        self.beside.over = area.with_max_y(y);
        let w = (area.width() - if column.is_some() { 16. } else { 48. }).min(COLUMN);
        let rect = egui::Rect::from_min_max(egui::pos2(area.center().x - w / 2., y), egui::pos2(area.center().x + w / 2., bottom));
        if !tab.started() && column.is_none() {
            let mut head = ui.new_child(egui::UiBuilder::new().max_rect(rect.translate(vec2(0., -52.))));
            head.vertical_centered(|ui| {
                ui.label(RichText::new("What should we work on?").font(egui::FontId::new(23., look::bold())));
            });
        }
        let mut dock = ui.new_child(egui::UiBuilder::new().id_salt(("dock", id)).max_rect(rect));
        dock.spacing_mut().item_spacing.y = 5.;
        if tab.started() {
            let mut shadow = rect;
            // The line around a column stays whole.
            shadow.max.y = area.bottom() - if column.is_some() { 2. } else { 0. };
            shadow.min.y += 20.;
            dock.painter().rect_filled(shadow, 0., look::dock());
        }
        // A question gets more room, so that its buttons are in view in a small window too.
        let share = if tab.asks.is_empty() && !self.browsing.asks(id) { 0.48 } else { 0.7 };
        ScrollArea::vertical().id_salt("alerts").max_height((area.height() * share).max(110.)).overlay(&mut dock, |ui| {
            if !main {
                // Once is enough.
            } else if new_version {
                notices::new_version(ui, acts);
            } else {
                self.updates.line(ui, acts);
            }
            if let Some((title, why)) = only_talks {
                notices::only_talks(ui, tab.chat.agent, &title, &why, acts);
            }
            notices(ui, tab, look::raised(), no_sandbox, same_account, acts);
            for ask in &mut tab.asks {
                asking(ui, ask, look::raised(), acts);
            }
            self.browsing.files(ui, &tab.chat, self.programs.downloads.as_deref(), acts);
            if tab.page_asked {
                notices::whose_page(ui, acts);
            }
            for (id, line) in &tab.proposals {
                ui.push_id(("propose", id), |ui| memory_page::propose(ui, *id, line, acts));
            }
        });
        // Who types a slash chooses for themself.
        if let Some(name) = self.added.fitting(tab).filter(|_| tab.asks.is_empty() && !tab.draft.starts_with('/')) {
            notices::fitting_skill(&mut dock, &name, &mut tab.unwanted, acts);
        }
        writing::lines(&mut dock, &self.asides, id, acts);
        let accounts = self.store.accounts.all();
        // Before the agents, which leave to it only what was chosen with the arrows.
        let named = names::look(&mut dock, tab, names::files_of(&self.names, tab), &earlier, at::some(tab, &accounts)).filter(|_| !self.voice.records(id));
        let calls = at::choices(&mut dock, tab, &accounts);
        self.voice.words(&mut dock, id);
        let choices = slash::all(tab, &self.added.skills);
        let list = slash::look(&mut dock, tab, &choices).filter(|_| !self.voice.records(id));
        let rest = list.as_ref().map_or("", |list| list.rest.as_str());
        let place = composer::compose(&mut dock, tab, acts, &self.limits, &self.accounts, &mut self.voice, slash::Offer { choices: &choices, rest, open: calls || list.is_some() || named.is_some() });
        if let Some(list) = &list {
            slash::show(&mut dock, tab, list, place);
        }
        if let Some(named) = &named {
            names::show(&mut dock, tab, named, place);
        }
        let h = dock.min_rect().height();
        if (height - h).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(height_id, h));
            ui.ctx().request_repaint();
        }
        self.find_bar(ui, area, top);
    }
}

impl eframe::App for VrikshApp {
    /// Also runs while the window is minimised, so agents that ask each other need not wait for it.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_news(ctx);
        self.look_for_update();
        // Without the window nothing else would ask for the next look.
        ctx.request_repaint_after(Duration::from_secs(60));
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        // The window is there when it has been drawn more than once.
        if ui.ctx().cumulative_frame_nr() > 2 {
            if let Some(file) = self.started.take() {
                let _ = std::fs::write(file, "");
            }
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if self.started.is_some() { 20 } else { 60_000 }));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Whoever starts Vriksh from now on gets a new one, which waits until this one has ended.
        self.outside = None;
        self.voice = Default::default();
        self.tabs.iter_mut().chain(self.sides.values_mut()).for_each(|tab| tab.end(&self.store));
        if let Some(snapshots) = &self.snapshots {
            // What the last turn changed is known at the next start.
            snapshots.wait(Duration::from_secs(3));
        }
        self.added.runner.end();
        self.browsing.end();
        for tab in self.tabs.iter().chain(self.sides.values()).filter(|t| !t.started()) {
            let _ = self.store.delete_if_empty(tab.chat.id);
        }
        if let Some(own) = self.own.as_deref().filter(|_| self.restart) {
            // The next start takes the new version only when no window holds this.
            self.held = None;
            if let Err(error) = std::process::Command::new(own).spawn() {
                let text = format!("Vriksh could not start again. Please open it yourself.\n\n{error}");
                rfd::MessageDialog::new().set_title("Vriksh").set_level(rfd::MessageLevel::Error).set_description(text).show();
            }
        }
    }
}

/// Whether agents work in the short style. Who used Vriksh before there was a choice had it, and new users do not.
fn short_style(store: &Store) -> bool {
    if let Ok(Some(style)) = store.setting(STYLE) {
        return style == SHORT_STYLE;
    }
    let short = !store.accounts.is_empty() || store.chats().is_ok_and(|chats| !chats.is_empty());
    // If it cannot be saved now, it is found out again at the next start.
    let _ = store.set_setting(STYLE, if short { SHORT_STYLE } else { OWN_STYLE });
    short
}

fn ask_versions(programs: &Programs, sender: &Sender<News>, ctx: &egui::Context) {
    for kind in AgentKind::ALL {
        let Some(program) = programs.get(kind).map(Path::to_owned) else { continue };
        ask_version(kind, program, sender, ctx);
    }
}

fn ask_version(kind: AgentKind, program: PathBuf, sender: &Sender<News>, ctx: &egui::Context) {
    let (sender, ctx) = (sender.clone(), ctx.clone());
    std::thread::spawn(move || {
        let _ = sender.send(News::Version(kind, programs::version(&program)));
        if kind == AgentKind::Codex {
            let _ = sender.send(News::CodexSandbox(programs::codex_sandbox_works(&program)));
        }
        ctx.request_repaint();
    });
}

/// A readable column in the middle of a wide window, with at least this margin.
fn centred<R>(ui: &mut Ui, margin: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut column = ui.available_rect_before_wrap();
    let side = ((column.width() - COLUMN + 24.) / 2.0).max(margin);
    column.min.x += side;
    column.max.x -= side;
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), add).inner
}

const SIGN_IN_HINT: &str = "Opens the agent's own sign-in. Vriksh never sees your password.";
/// The warning about two accounts that are one.
const SAME: &str = "same account";
