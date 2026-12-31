//! The tools and skills that the user adds for all agents: which chat has them, the questions, and what the page does.

use super::*;
use super::browsing::{level, OwnAsk};
use crate::keys::Keys;
use crate::tab::Kit;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;
use vriksh_core::chosen::{server_item, skill_item};
use vriksh_core::link::Use;
use vriksh_core::servers::{self, How, Runner, Secrets, Server, Tool};
use vriksh_core::session::Jobs;
use vriksh_core::signin::{self, Pass};
use vriksh_core::skills::{self, Kept, Theirs};

/// The question that belongs to an added tool, among those of a chat.
pub(crate) const TOOLS: &str = "vriksh:tools";

/// The skill that is named above the message box.
#[derive(Default)]
pub struct Fitting {
    /// For which draft it was looked up.
    draft: String,
    name: Option<String>,
    /// How many sentences were over when each skill first fitted this draft.
    since: BTreeMap<String, usize>,
}

impl Fitting {
    /// A skill is named until the sentence is over in which it came up. Who has not taken it by then does not need it.
    fn look(&mut self, skills: &[Kept], draft: &str) {
        if self.draft == draft {
            return;
        }
        if draft.trim().is_empty() {
            self.since.clear();
        }
        let over = vriksh_core::relevant::sentences_over(draft);
        let fit = skills.iter().filter_map(|s| Some((vriksh_core::relevant::fits(&s.name, &s.description, draft)?, s)));
        // Those that lost to a better one count too, or they would come up one after the other.
        let still = fit.filter(|(_, s)| over <= *self.since.entry(s.name.clone()).or_insert(over));
        self.name = still.max_by_key(|(fit, _)| *fit).map(|(_, s)| s.name.clone());
        self.draft = draft.to_owned();
    }
}

pub struct Added {
    pub runner: Arc<Runner>,
    pub servers: Vec<Server>,
    pub skills: Vec<Kept>,
    /// What each connected agent has of its own.
    pub theirs: Vec<(String, AgentKind, Theirs)>,
    /// Servers that the agents have by themselves, without the values of their keys.
    pub their_servers: Vec<TheirServer>,
    pub testing: Option<Testing>,
    /// Something went wrong with a server the last time.
    pub trouble: HashMap<i64, String>,
    /// The servers at which the user is signed in.
    pub signed: HashSet<i64>,
    pub signing: Option<Signing>,
    pub page: Option<Page>,
}

pub struct Testing {
    pub server: i64,
    pub since: Instant,
    stop: Arc<AtomicBool>,
}

/// The user signs in at a server, in their browser.
pub struct Signing {
    pub server: i64,
    /// The page, once it is known.
    pub page: Option<String>,
    stop: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Part {
    #[default]
    Servers,
    Skills,
    Plugins,
}

#[derive(Default)]
pub struct Page {
    pub part: Part,
    /// The server that is looked at.
    pub open: Option<i64>,
    pub form: Option<Form>,
    /// Looking for servers or skills of others.
    pub shop: Option<finding::Shop>,
    pub problem: Option<String>,
}

pub struct TheirServer {
    /// The agents that have it.
    pub from: Vec<String>,
    pub name: String,
    pub way: vriksh_core::registry::Way,
}

#[derive(Default)]
pub struct Form {
    /// 0 for a new one.
    pub id: i64,
    pub name: String,
    pub command: String,
    pub keys: Vec<Line>,
    /// Values that are no secret.
    pub plain: Vec<(String, String)>,
    /// What the maker says about it, if it was found and not typed.
    pub about: Vec<vriksh_core::registry::Need>,
}

#[derive(Default)]
pub struct Line {
    pub name: String,
    pub value: String,
    /// A value under this name is kept already.
    pub kept: Option<String>,
}

pub enum Wish {
    Show(Part),
    Open(Option<i64>),
    /// A form for a new server, or for this one.
    Form(Option<i64>),
    NoForm,
    Save,
    AddBlender,
    /// A server that an agent has by itself, by its place in the list.
    TakeOver(usize),
    Test(i64),
    StopTest,
    Tick(i64, String, bool),
    Remove(i64),
    PickSkill,
    RemoveSkill(String),
    ChangeSkill(String),
    OpenFolder(PathBuf),
    SignIn(i64),
    StopSignIn,
    SignOut(i64),
    Shop(finding::Wish),
}

impl Added {
    pub fn load(store: &Store, programs: &Programs) -> Self {
        let folder = programs.data.as_ref().map(|data| data.join("tools").join("run")).unwrap_or_default();
        let servers = store.servers().unwrap_or_default();
        Self {
            signed: servers.iter().filter(|s| matches!(s.how, How::Address(_)) && pass(&programs.keys, s).is_some()).map(|s| s.id).collect(),
            signing: None,
            runner: Arc::new(Runner::new(folder, Jobs)),
            servers,
            skills: programs.skills().map(|f| skills::own(&f)).unwrap_or_default(),
            theirs: Vec::new(),
            their_servers: Vec::new(),
            testing: None,
            trouble: HashMap::new(),
            page: None,
        }
    }

    pub fn server(&self, id: i64) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// A skill that is off in this chat and fits what is being written.
    pub fn fitting(&self, tab: &mut Tab) -> Option<String> {
        tab.fitting.look(&self.skills, &tab.draft);
        let usable = !tab.chat.project.is_empty() && !tab.only_talks;
        tab.fitting.name.clone().filter(|name| usable && !tab.unwanted.contains(name) && !tab.on.contains(&skill_item(name)))
    }

    /// What has a switch: its item, its name, and what it is.
    pub fn switches(&self) -> Vec<(String, String, String)> {
        let servers = self.servers.iter().filter(|s| s.is_ready()).map(|s| (server_item(s.id), s.name.clone(), format!("Tools, about {} tokens in each message", s.total())));
        servers.chain(self.skills.iter().map(|s| (skill_item(&s.name), s.name.clone(), format!("Skill. {}", s.description)))).collect()
    }
}

/// The sign-in at this server, if there is one for exactly this address.
fn pass(keys: &Keys, server: &Server) -> Option<Pass> {
    let How::Address(url) = &server.how else { return None };
    let kept = keys.pass(server.id).ok()??;
    serde_json::from_str::<Pass>(&kept).ok().filter(|pass| pass.url == *url)
}

/// What a server gets. `again` means that it did not take the last sign-in.
fn secrets(keys: &Keys, server: &Server, again: bool) -> Result<Secrets, String> {
    // Two chats must not renew the same sign-in at once, because it can be used only once for that.
    static ONE: Mutex<()> = Mutex::new(());
    let mut all = own_keys(keys, server)?;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut pass) = pass(keys, server) else {
        return if again { Err("There is no sign-in to renew.".into()) } else { Ok(all) };
    };
    if again || pass.ends_soon() {
        pass = signin::renew(&pass)?;
        let kept = serde_json::to_string(&pass).map_err(|error| error.to_string())?;
        keys.set_pass(server.id, &kept).map_err(|error| format!("Windows did not keep the sign-in at {}: {error}", server.name))?;
    }
    all.0.push(("Authorization".into(), pass.header()));
    Ok(all)
}

fn own_keys(keys: &Keys, server: &Server) -> Result<Secrets, String> {
    let one = |name: &String| match keys.get(server.id, name) {
        Ok(Some(value)) => Ok((name.clone(), value)),
        Ok(None) => Err(format!("The key {name} of {} is missing. Type it in Tools.", server.name)),
        Err(error) => Err(format!("Windows did not give the key {name} of {}: {error}", server.name)),
    };
    server.keys.iter().map(one).collect::<Result<_, _>>().map(Secrets)
}

impl VrikshApp {
    /// Tells each tab what its agent gets, and ends servers that were switched off there.
    pub(super) fn mark_tools(&mut self) {
        for tab in &mut self.tabs {
            let mut on = self.store.chat_items(tab.chat.id, &tab.chat.project).unwrap_or_default();
            if tab.chat.project.is_empty() {
                // Servers need a project, and skills do not.
                on.retain(|item| item.starts_with("skill "));
            }
            let servers: Vec<Server> = self.added.servers.iter().filter(|s| on.contains(&server_item(s.id))).cloned().collect();
            for old in self.added.servers.iter().filter(|s| tab.on.contains(&server_item(s.id)) && !on.contains(&server_item(s.id))) {
                self.added.runner.end_in(tab.chat.id, old.id);
            }
            let blender = servers.iter().any(|s| s.is_ready() && servers::is_blender(s));
            // While it only plans, an agent has no use for tools that do things.
            let tools = servers::together(servers.into_iter().map(|s| if tab.may_write() { s } else { s.only_reading() }));
            let skills = self.added.skills.iter().filter(|s| on.contains(&skill_item(&s.name))).cloned().collect();
            tab.kit = Kit { tools, skills, blender };
            tab.on = on;
        }
    }

    pub(super) fn set_item(&mut self, item: &str, on: bool, whole_project: bool) {
        let alone = item.starts_with("skill ") && !whole_project;
        let Some(tab) = self.tabs.get(self.active).filter(|t| alone || !t.chat.project.is_empty()) else { return };
        let (chat, project) = (tab.chat.id, tab.chat.project.clone());
        let saved = if whole_project { self.store.set_project_item(&project, item, on) } else { self.store.set_chat_item(chat, item, on) };
        if let Err(error) = saved {
            self.tell_problem(format!("This choice could not be saved: {error}"));
        }
        self.mark_tools();
    }

    /// An agent wants to use an added tool. It can take long, so it runs beside the window.
    pub(super) fn use_tool(&mut self, wish: Use) {
        let Some(tab) = self.tabs.iter().find(|t| t.chat.id == wish.chat) else { return };
        if wish.server == 0 {
            return wish.reply.send(self.added.runner.read_more(wish.chat, &wish.given));
        }
        let server = self.added.server(wish.server).filter(|s| tab.on.contains(&server_item(s.id)));
        let Some(server) = server.cloned() else {
            return wish.reply.send(Err("The user has turned this tool off for this chat.".into()));
        };
        let (agent, level) = (tab.agent_name(), level(tab));
        let warning = self.other_blender(wish.chat, &server).unwrap_or_default();
        let titles: HashMap<i64, String> = self.tabs.iter().map(|t| (t.chat.id, t.chat.title.clone())).collect();
        let (runner, keys) = (self.added.runner.clone(), self.programs.keys.clone());
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let Use { chat, tool, given, reply, .. } = wish;
            let gone = || reply.gone();
            let ask = |ask: Ask| {
                let (answer, wait) = channel();
                let given_up = Arc::new(AtomicBool::new(false));
                let _ = sender.send(News::OwnAsk(OwnAsk { id: TOOLS, chat, ask, answer, gone: given_up.clone() }));
                ctx.request_repaint();
                loop {
                    match wait.recv_timeout(Duration::from_millis(300)) {
                        Ok(answer) => return answer,
                        Err(RecvTimeoutError::Timeout) if !gone() => {}
                        // The chat was closed or stopped, or nobody waits any more.
                        Err(_) => {
                            given_up.store(true, Ordering::Relaxed);
                            ctx.request_repaint();
                            return Answer::Deny;
                        }
                    }
                }
            };
            let changed = |tools| {
                let _ = sender.send(News::OtherTools(server.id, tools));
                ctx.request_repaint();
            };
            let title = |chat: i64| titles.get(&chat).cloned().unwrap_or_else(|| "another chat".into());
            let secrets = |again| secrets(&keys, &server, again);
            let user = servers::User { agent: &agent, level, secrets: &secrets, ask: &ask, gone: &gone, chat: &title, changed: &changed, warning: &warning };
            // A server that does something strange must not leave the agent waiting.
            let done = catch_unwind(AssertUnwindSafe(|| runner.call(chat, &server, &tool, &given, &user)));
            reply.send(done.unwrap_or_else(|_| Err("The tool failed.".into())));
        });
    }

    /// Codex may have a server for Blender in its own settings, which another chat may be running now.
    fn other_blender(&self, chat: i64, server: &Server) -> Option<String> {
        if !servers::is_blender(server) {
            return None;
        }
        let may_run = |tab: &&Tab| {
            let own = || self.store.accounts.get(&tab.chat.account).is_some_and(|a| !self.programs.own_blenders(&a).is_empty());
            tab.chat.id != chat && tab.chat.agent == AgentKind::Codex && tab.connected() && !tab.kit.blender && own()
        };
        let tab = self.tabs.iter().find(may_run)?;
        Some(format!(
            "The chat “{}” may be running the Blender server from {}'s own settings. Two at once can get in each other's way: close that chat first, or go on only if it is not using Blender.",
            tab.chat.title,
            tab.agent_name()
        ))
    }

    /// The server offers other tools than the user has seen. Those lose their tick until the user looks.
    pub(super) fn other_tools(&mut self, id: i64, tools: Vec<Tool>) {
        let Some(server) = self.added.servers.iter_mut().find(|s| s.id == id) else { return };
        let before = server.clone();
        server.look_again(tools);
        if *server == before {
            return;
        }
        let saved = self.store.save_server(server);
        self.added.trouble.insert(id, "Some of its tools have changed since you last looked. They are not ticked any more.".into());
        self.page_problem(saved.err().map(|error| format!("This could not be saved: {error}")));
        self.mark_tools();
    }

    /// What was typed the last time and not saved is still there.
    pub(super) fn open_tools(&mut self) {
        if self.added.page.as_ref().is_none_or(|p| p.form.is_none()) {
            self.added.page = Some(Page::default());
        }
        self.added.skills = self.programs.skills().map(|f| skills::own(&f)).unwrap_or_default();
        let accounts = self.store.accounts.all();
        self.added.theirs = accounts.iter().map(|a| (a.name.clone(), a.kind, self.programs.theirs(a))).collect();
        self.added.their_servers.clear();
        for account in &accounts {
            for (name, way) in self.programs.servers_of(account) {
                // Two agents often have the same one.
                match self.added.their_servers.iter_mut().find(|known| known.way.command == way.command) {
                    Some(known) if known.from.contains(&account.name) => {}
                    Some(known) => known.from.push(account.name.clone()),
                    None => self.added.their_servers.push(TheirServer { from: vec![account.name.clone()], name, way }),
                }
            }
        }
        self.mark_tools();
    }

    fn page_problem(&mut self, problem: Option<String>) {
        if let (Some(page), Some(problem)) = (&mut self.added.page, problem) {
            page.problem = Some(problem);
        }
    }

    pub(super) fn tools_wish(&mut self, wish: Wish) {
        let Some(page) = &mut self.added.page else { return };
        page.problem = None;
        match wish {
            Wish::Show(part) => {
                *page = Page { part, ..Page::default() };
                self.leave_shop();
            }
            Wish::Open(id) => page.open = id,
            Wish::NoForm => {
                page.form = None;
                // Back to where it was found.
                page.part = page.shop.as_ref().map_or(page.part, |shop| shop.part);
            }
            Wish::Form(id) => {
                let server = id.and_then(|id| self.added.servers.iter().find(|s| s.id == id));
                page.form = Some(server.map_or_else(Form::default, |s| Form {
                    id: s.id,
                    name: s.name.clone(),
                    command: s.command(),
                    keys: s.keys.iter().map(|k| Line { name: k.clone(), value: String::new(), kept: Some(k.clone()) }).collect(),
                    plain: s.plain.clone(),
                    about: Vec::new(),
                }));
            }
            Wish::TakeOver(at) => {
                if let Some(theirs) = self.added.their_servers.get(at) {
                    let taken: Vec<&str> = self.added.servers.iter().map(|s| s.name.as_str()).collect();
                    page.form = Some(finding::form(vriksh_core::registry::short(&theirs.name, &taken), &theirs.way));
                }
            }
            Wish::Save => self.save_form(),
            Wish::AddBlender => {
                let mut server = servers::blender();
                match self.store.save_server(&mut server) {
                    Ok(()) => {
                        page.open = Some(server.id);
                        self.added.servers.push(server);
                        self.added.servers.sort_by(|a, b| a.name.cmp(&b.name));
                    }
                    Err(error) => page.problem = Some(format!("It could not be saved: {error}")),
                }
            }
            Wish::Test(id) => match self.added.server(id).map(Server::is_agreed) {
                Some(true) => self.test_server(id),
                Some(false) => self.modal = Some(Modal::RunServer(id)),
                None => {}
            },
            Wish::StopTest => self.stop_test(),
            Wish::Tick(id, tool, on) => {
                let Some(server) = self.added.servers.iter_mut().find(|s| s.id == id) else { return };
                if on {
                    server.off.remove(&tool);
                } else {
                    server.off.insert(tool);
                }
                if let Err(error) = self.store.save_server(server) {
                    page.problem = Some(format!("This choice could not be saved: {error}"));
                }
                self.mark_tools();
            }
            Wish::Remove(id) => self.modal = Some(Modal::RemoveServer(id)),
            Wish::PickSkill => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Choose the folder of a skill, with SKILL.md in it").pick_folder() {
                    self.add_skill(&folder);
                }
            }
            Wish::RemoveSkill(name) => self.modal = Some(Modal::RemoveSkill(name)),
            Wish::SignIn(id) => self.sign_in(id),
            Wish::StopSignIn => self.stop_sign_in(),
            Wish::SignOut(id) => self.forget_pass(id),
            Wish::Shop(wish) => self.shop_wish(wish),
            Wish::ChangeSkill(name) => {
                page.problem = None;
                let problem = self.change_skill(&name).err();
                self.page_problem(problem);
            }
            Wish::OpenFolder(folder) => {
                if let Err(error) = programs::open(&folder) {
                    page.problem = Some(format!("The folder could not be opened: {error}"));
                }
            }
        }
    }

    pub fn add_skill(&mut self, folder: &Path) {
        let Some(library) = self.programs.skills() else { return };
        let problem = skills::add(folder, &library).err();
        self.added.skills = skills::own(&library);
        self.page_problem(problem);
        self.mark_tools();
    }

    pub(super) fn remove_skill(&mut self, name: &str) {
        let Some(library) = self.programs.skills() else { return };
        let done = skills::remove(&library, name, &library.with_file_name("removed-skills")).map_err(|error| error.to_string());
        let done = done.and_then(|()| self.store.forget_item(&skill_item(name)).map_err(|error| error.to_string()));
        self.added.skills = skills::own(&library);
        self.page_problem(done.err().map(|error| format!("The skill could not be removed: {error}")));
        self.mark_tools();
    }

    fn save_form(&mut self) {
        let Some(mut form) = self.added.page.as_mut().and_then(|p| p.form.take()) else { return };
        match self.keep_form(&mut form) {
            Ok(id) => {
                self.leave_shop();
                self.tools_wish(Wish::Open(Some(id)));
            }
            Err(problem) => {
                if let Some(page) = &mut self.added.page {
                    (page.form, page.problem) = (Some(form), Some(problem));
                }
            }
        }
    }

    fn keep_form(&mut self, form: &mut Form) -> Result<i64, String> {
        let name = form.name.trim();
        if let Some(problem) = servers::name_problem(name) {
            return Err(problem.into());
        }
        if self.added.servers.iter().any(|s| s.name == name && s.id != form.id) {
            return Err(format!("There is a server called {name} already."));
        }
        if let Some(gap) = vriksh_core::registry::missing(&form.command).filter(|_| !form.about.is_empty()) {
            return Err(format!("Put your own value in the place of {gap}."));
        }
        let how = servers::read_how(&form.command)?;
        let lines: Vec<(&str, &Line)> = form.keys.iter().map(|l| (l.name.trim(), l)).filter(|(n, l)| !n.is_empty() || !l.value.is_empty()).collect();
        let mut keys = Vec::new();
        for (key, line) in &lines {
            if !servers::is_key_name(key, &how) {
                return Err(format!("“{key}” cannot be the name of a key. Use letters, digits and _, such as API_KEY."));
            }
            if keys.iter().any(|k: &String| k.eq_ignore_ascii_case(key)) {
                return Err(format!("The key {key} is there twice."));
            }
            if line.value.trim().is_empty() && line.kept.as_deref() != Some(*key) {
                return Err(format!("Type the value of {key}."));
            }
            if line.value.trim().len() > crate::keys::LONGEST || line.value.trim().contains(['\r', '\n', '\0']) {
                return Err(format!("The value of {key} is too long, or has more than one line."));
            }
            keys.push((*key).to_owned());
        }
        let old = self.added.server(form.id).cloned();
        let mut server = old.clone().unwrap_or_else(|| Server::new(name, how.clone()));
        let moved = server.how != how;
        let other = moved || server.keys != keys || server.plain != form.plain;
        (server.name, server.how, server.keys, server.plain) = (name.to_owned(), how, keys, form.plain.clone());
        if other {
            // Another command is another program: nothing that was said about the old one counts for it.
            (server.tools, server.off, server.agreed) = (Vec::new(), BTreeSet::new(), None);
        }
        self.stop_test();
        if server.id != 0 && moved {
            // A sign-in is for one address only.
            self.stop_sign_in();
            self.programs.keys.remove_pass(server.id).map_err(|error| format!("Windows did not delete the sign-in: {error}"))?;
            self.added.signed.remove(&server.id);
        }
        if server.id != 0 {
            self.added.runner.end_server(server.id);
        }
        self.store.save_server(&mut server).map_err(|error| format!("The server could not be saved: {error}"))?;
        self.added.trouble.remove(&server.id);
        let id = server.id;
        // If Windows refuses a key below, Save again means this server and not a second one.
        form.id = id;
        self.added.servers.retain(|s| s.id != id);
        self.added.servers.push(server.clone());
        self.added.servers.sort_by(|a, b| a.name.cmp(&b.name));
        self.mark_tools();
        for (key, line) in lines.iter().filter(|(_, l)| !l.value.trim().is_empty()) {
            self.programs.keys.set(id, key, line.value.trim()).map_err(|error| format!("Windows did not keep the key {key}: {error}"))?;
        }
        for gone in old.iter().flat_map(|s| &s.keys).filter(|k| !server.keys.contains(k)) {
            self.programs.keys.remove(id, gone).map_err(|error| format!("Windows did not delete the key {gone}: {error}"))?;
        }
        Ok(id)
    }

    /// What the user has to agree to before a server runs for the first time.
    pub(super) fn run_question(&self, id: i64) -> String {
        let Some(server) = self.added.server(id) else { return String::new() };
        let mut text = server.command();
        text.push_str(match server.how {
            How::Program { .. } => "\n\nThis runs a program on this PC with your own rights, outside the sandbox of the agents. It can read and change all your files and go online. Run it only if you trust who made it.",
            How::Address(_) => "\n\nVriksh connects to this address. Whatever agents give to its tools goes there. Use it only if you trust who runs it.",
        });
        if let Some(from) = servers::loads_from(&server.how) {
            text.push_str(&format!("\n\nThis first start loads the package and what it needs from {from}, if they are not on this PC yet. Later starts load nothing."));
        }
        if !server.keys.is_empty() {
            text.push_str(&format!("\n\nIt gets your keys: {}.", server.keys.join(", ")));
        }
        if !server.plain.is_empty() {
            text.push_str(&format!("\n\nIt is started with {}.", server.plain.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(" and ")));
        }
        text.push_str("\n\nVriksh asks again if the command changes.");
        text
    }

    /// The user has said yes to the question above.
    pub(super) fn agree_to_server(&mut self, id: i64) {
        let Some(server) = self.added.servers.iter_mut().find(|s| s.id == id) else { return };
        server.agree();
        if let Err(error) = self.store.save_server(server) {
            server.agreed = None;
            return self.page_problem(Some(format!("This could not be saved: {error}")));
        }
        self.test_server(id);
    }

    fn test_server(&mut self, id: i64) {
        self.stop_test();
        let Some(server) = self.added.server(id).cloned() else { return };
        if self.programs.data.is_none() {
            return self.page_problem(Some("Vriksh has no data folder.".into()));
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.added.trouble.remove(&id);
        self.added.testing = Some(Testing { server: id, since: Instant::now(), stop: stop.clone() });
        let (runner, keys) = (self.added.runner.clone(), self.programs.keys.clone());
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = secrets(&keys, &server, false).and_then(|secrets| runner.test(&server, secrets, &|| stop.load(Ordering::Relaxed)));
            if !stop.load(Ordering::Relaxed) {
                let _ = sender.send(News::Tested(Box::new(server), found));
                ctx.request_repaint();
            }
        });
    }

    /// Looks where one signs in, and opens that page in the user's own browser.
    fn sign_in(&mut self, id: i64) {
        self.stop_sign_in();
        self.stop_test();
        let Some(How::Address(url)) = self.added.server(id).map(|s| s.how.clone()) else { return };
        let stop = Arc::new(AtomicBool::new(false));
        self.added.trouble.remove(&id);
        self.added.signing = Some(Signing { server: id, page: None, stop: stop.clone() });
        let (keys, sender, ctx) = (self.programs.keys.clone(), self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let open = |page: &str| {
                let _ = sender.send(News::SignInAt(id, page.to_owned()));
                ctx.request_repaint();
                Ok(())
            };
            let gone = || stop.load(Ordering::Relaxed);
            let done = signin::find(&url).and_then(|place| signin::sign_in(&url, place, &open, &gone)).and_then(|pass| {
                if gone() {
                    return Err(String::new());
                }
                let kept = serde_json::to_string(&pass).map_err(|error| error.to_string())?;
                keys.set_pass(id, &kept).map_err(|error| format!("Windows did not keep the sign-in: {error}"))
            });
            if !gone() {
                let _ = sender.send(News::SignedIn(id, url, done));
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn stop_sign_in(&mut self) {
        if let Some(signing) = self.added.signing.take() {
            signing.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn sign_in_at(&mut self, id: i64, page: String, ctx: &egui::Context) {
        if let Some(signing) = self.added.signing.as_mut().filter(|s| s.server == id) {
            ctx.open_url(egui::OpenUrl::new_tab(&page));
            signing.page = Some(page);
        }
    }

    pub(super) fn signed_in(&mut self, id: i64, url: &str, done: Result<(), String>) {
        if self.added.signing.as_ref().is_some_and(|s| s.server == id) {
            self.added.signing = None;
        }
        if !self.added.server(id).is_some_and(|s| s.how == How::Address(url.to_owned())) {
            return;
        }
        match done {
            Ok(()) => {
                self.added.signed.insert(id);
                // Its tools are often known only now.
                self.test_server(id);
            }
            Err(error) => _ = self.added.trouble.insert(id, error),
        }
    }

    fn forget_pass(&mut self, id: i64) {
        self.added.runner.end_server(id);
        match self.programs.keys.remove_pass(id) {
            Ok(()) => _ = self.added.signed.remove(&id),
            Err(error) => self.page_problem(Some(format!("Windows did not delete the sign-in: {error}"))),
        }
    }

    pub(super) fn stop_test(&mut self) {
        if let Some(testing) = self.added.testing.take() {
            testing.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn tested(&mut self, tested: &Server, found: Result<Vec<Tool>, String>) {
        if self.added.testing.as_ref().is_some_and(|t| t.server == tested.id) {
            self.added.testing = None;
        }
        // It may have been changed meanwhile.
        let Some(server) = self.added.servers.iter_mut().find(|s| s.id == tested.id && s.agreed == tested.agreed) else { return };
        match found {
            Err(error) => _ = self.added.trouble.insert(tested.id, error),
            Ok(tools) => {
                let first = server.tools.is_empty();
                let before = server.off.clone();
                server.look_again(tools);
                if first {
                    servers::first_ticks(server);
                } else if server.off.difference(&before).next().is_some() {
                    self.added.trouble.insert(tested.id, "Tools that are new or have changed are not ticked. Look at them first.".into());
                }
                let saved = self.store.save_server(server);
                self.page_problem(saved.err().map(|error| format!("This could not be saved: {error}")));
            }
        }
        self.mark_tools();
    }

    pub(super) fn remove_server(&mut self, id: i64) {
        self.stop_test();
        self.added.runner.end_server(id);
        let Some(server) = self.added.server(id).cloned() else { return };
        // The keys go first: nobody could find them without the server.
        for key in &server.keys {
            if let Err(error) = self.programs.keys.remove(id, key) {
                return self.page_problem(Some(format!("Windows did not delete the key {key}, so {} was not removed: {error}", server.name)));
            }
        }
        self.stop_sign_in();
        if let Err(error) = self.programs.keys.remove_pass(id) {
            return self.page_problem(Some(format!("Windows did not delete the sign-in, so {} was not removed: {error}", server.name)));
        }
        self.added.signed.remove(&id);
        match self.store.remove_server(id) {
            Ok(()) => {
                self.added.servers.retain(|s| s.id != id);
                self.added.trouble.remove(&id);
                if let Some(page) = &mut self.added.page {
                    page.open = None;
                }
            }
            Err(error) => self.page_problem(Some(format!("It could not be removed: {error}"))),
        }
        self.mark_tools();
    }
}
