//! The tools and skills that the user adds for all agents: which chat has them, the questions, and what the page does.

use super::*;
use super::browsing::{level, OwnAsk};
use crate::keys::Keys;
use crate::tab::Kit;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;
use vriksh_core::chosen::{server_item, skill_item};
use vriksh_core::link::Use;
use vriksh_core::servers::{self, How, Runner, Secrets, Server, Tool};
use vriksh_core::session::Jobs;
use vriksh_core::skills::{self, Kept, Theirs};

/// The question that belongs to an added tool, among those of a chat.
pub(crate) const TOOLS: &str = "vriksh:tools";

pub struct Added {
    pub runner: Arc<Runner>,
    pub servers: Vec<Server>,
    pub skills: Vec<Kept>,
    /// What each connected agent has of its own.
    pub theirs: Vec<(String, AgentKind, Theirs)>,
    pub testing: Option<Testing>,
    /// Something went wrong with a server the last time.
    pub trouble: HashMap<i64, String>,
    pub page: Option<Page>,
}

pub struct Testing {
    pub server: i64,
    pub since: Instant,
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
    pub problem: Option<String>,
}

#[derive(Default)]
pub struct Form {
    /// 0 for a new one.
    pub id: i64,
    pub name: String,
    pub command: String,
    pub keys: Vec<Line>,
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
    Test(i64),
    StopTest,
    Tick(i64, String, bool),
    Remove(i64),
    PickSkill,
    RemoveSkill(String),
    OpenFolder(PathBuf),
}

impl Added {
    pub fn load(store: &Store, programs: &Programs) -> Self {
        let folder = programs.data.as_ref().map(|data| data.join("tools").join("run")).unwrap_or_default();
        Self {
            runner: Arc::new(Runner::new(folder, Jobs)),
            servers: store.servers().unwrap_or_default(),
            skills: programs.skills().map(|f| skills::own(&f)).unwrap_or_default(),
            theirs: Vec::new(),
            testing: None,
            trouble: HashMap::new(),
            page: None,
        }
    }

    pub fn server(&self, id: i64) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// What has a switch: its item, its name, and what it is.
    pub fn switches(&self) -> Vec<(String, String, String)> {
        let servers = self.servers.iter().filter(|s| s.is_ready()).map(|s| (server_item(s.id), s.name.clone(), format!("Tools, about {} tokens in each message", s.total())));
        servers.chain(self.skills.iter().map(|s| (skill_item(&s.name), s.name.clone(), format!("Skill. {}", s.description)))).collect()
    }
}

fn secrets(keys: &Keys, server: &Server) -> Result<Secrets, String> {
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
            let on = if tab.chat.project.is_empty() { BTreeSet::new() } else { self.store.chat_items(tab.chat.id, &tab.chat.project).unwrap_or_default() };
            let servers: Vec<Server> = self.added.servers.iter().filter(|s| on.contains(&server_item(s.id))).cloned().collect();
            for old in self.added.servers.iter().filter(|s| tab.on.contains(&server_item(s.id)) && !on.contains(&server_item(s.id))) {
                self.added.runner.end_in(tab.chat.id, old.id);
            }
            let blender = servers.iter().any(|s| s.is_ready() && servers::is_blender(s));
            // While it only plans, an agent has no use for tools that do things.
            let tools = if tab.may_write() { servers::together(servers) } else { Vec::new() };
            let skills = self.added.skills.iter().filter(|s| on.contains(&skill_item(&s.name))).cloned().collect();
            tab.kit = Kit { tools, skills, blender };
            tab.on = on;
        }
    }

    pub(super) fn set_item(&mut self, item: &str, on: bool, whole_project: bool) {
        let Some(tab) = self.tabs.get(self.active).filter(|t| !t.chat.project.is_empty()) else { return };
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
            let secrets = || secrets(&keys, &server);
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
            Wish::Show(part) => *page = Page { part, ..Page::default() },
            Wish::Open(id) => page.open = id,
            Wish::NoForm => page.form = None,
            Wish::Form(id) => {
                let server = id.and_then(|id| self.added.servers.iter().find(|s| s.id == id));
                page.form = Some(server.map_or_else(Form::default, |s| Form {
                    id: s.id,
                    name: s.name.clone(),
                    command: s.command(),
                    keys: s.keys.iter().map(|k| Line { name: k.clone(), value: String::new(), kept: Some(k.clone()) }).collect(),
                }));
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
            Ok(id) => self.tools_wish(Wish::Open(Some(id))),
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
        let other = server.how != how || server.keys != keys;
        (server.name, server.how, server.keys) = (name.to_owned(), how, keys);
        if other {
            // Another command is another program: nothing that was said about the old one counts for it.
            (server.tools, server.off, server.agreed) = (Vec::new(), BTreeSet::new(), None);
        }
        self.stop_test();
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
            let found = secrets(&keys, &server).and_then(|secrets| runner.test(&server, secrets, &|| stop.load(Ordering::Relaxed)));
            if !stop.load(Ordering::Relaxed) {
                let _ = sender.send(News::Tested(Box::new(server), found));
                ctx.request_repaint();
            }
        });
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
