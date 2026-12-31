//! Connecting an agent: which one, its program, its sign-in and its name. Also the first start, with none yet.
use super::*;
use crate::install::{self, Progress, Source};
use vriksh_core::session::{Jobs, Session};

const WIDTH: f32 = 440.;
/// The least room for the content of a step, so that the window does not jump from one to the next.
const ROOM: f32 = 190.;
/// The longest name. A longer one would be cut off nearly everywhere.
pub(super) const LONGEST: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Kind,
    Program,
    Account,
    SignIn,
    Name,
    Ready,
}

/// A real message, sent only when the user asks for it.
enum Trial {
    Running { _session: Session<crate::tab::Agent>, said: String },
    Ended(Result<(), String>),
}

pub(super) struct Adding {
    step: Step,
    kind: AgentKind,
    /// A sign-in folder of its own.
    own: bool,
    /// Whether it does not get the PC's variables that point elsewhere.
    leaves_out: bool,
    getting: Option<Arc<Progress>>,
    /// Its id, once it is on the list.
    id: String,
    name: String,
    pub problem: Option<String>,
    trial: Option<Trial>,
}

/// Whether an address is on this PC and nothing answers there.
pub fn dead_here(address: &str) -> bool {
    let rest = address.split_once("://").map_or(address, |a| a.1);
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    let port = host.rsplit_once(':').and_then(|(_, port)| port.parse().ok()).unwrap_or(if address.starts_with("https") { 443 } else { 80 });
    let ip: std::net::IpAddr = match host.rsplit_once(':').map_or(host, |(name, _)| name) {
        "localhost" | "127.0.0.1" => std::net::Ipv4Addr::LOCALHOST.into(),
        "[::1]" => std::net::Ipv6Addr::LOCALHOST.into(),
        _ => return false,
    };
    std::net::TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(300)).is_err()
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).color(dim())).wrap());
}

fn warn(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).color(amber())).wrap());
}

/// A line of facts: what it is, then what it says.
fn fact(ui: &mut Ui, what: &str, says: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.allocate_ui_with_layout(vec2(84., 20.), Layout::left_to_right(Align::Min), |ui| {
            ui.set_min_width(84.);
            ui.label(RichText::new(what).color(dim()));
        });
        ui.add(Label::new(says).wrap());
    });
}

/// A choice with a line about it. Returns whether it was clicked.
/// With the former name, for those who look for that.
fn known_as(kind: AgentKind) -> String {
    match kind.former_name() {
        Some(former) => format!("{} (formerly {former})", kind.name()),
        None => kind.name().to_owned(),
    }
}

fn option(ui: &mut Ui, logo: Option<egui::Image<'_>>, title: &str, about: &str, chosen: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, title));
    let fill = if r.hovered() || r.has_focus() { look::chosen() } else { look::card() };
    ui.painter().rect_filled(rect, look::CORNER, fill);
    if chosen {
        ui.painter().rect_stroke(rect, look::CORNER, egui::Stroke::new(1., accent()), egui::StrokeKind::Inside);
    }
    let mut left = rect.left() + 12.;
    if let Some(logo) = logo {
        logo.paint_at(ui, egui::Rect::from_center_size(egui::pos2(left + 10., rect.center().y), vec2(20., 20.)));
        left += 32.;
    }
    let room = rect.right() - 12. - left;
    for (words, size, colour, up) in [(title, 14.5, ink(), -9.), (about, 12., dim(), 10.)] {
        let mut job = egui::text::LayoutJob::simple_singleline(words.into(), egui::FontId::proportional(size), colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let words = ui.painter().layout_job(job);
        ui.painter().galley(egui::pos2(left, rect.center().y + up - words.size().y / 2.), words, colour);
    }
    r.clicked()
}

impl VrikshApp {
    /// Opens the window that connects an agent. With a kind that is already here, it goes straight to its sign-in.
    pub(super) fn start_adding(&mut self, kind: Option<AgentKind>) {
        self.start_problem = None;
        self.adding = Some(Adding {
            step: Step::Kind,
            kind: kind.unwrap_or(AgentKind::Claude),
            own: false,
            leaves_out: true,
            getting: None,
            id: String::new(),
            name: String::new(),
            problem: None,
            trial: None,
        });
        if let Some(kind) = kind {
            self.choose_kind(kind);
        }
    }

    fn choose_kind(&mut self, kind: AgentKind) {
        let same = self.store.accounts.of(kind);
        let found = self.programs.get(kind).is_some();
        let Some(adding) = &mut self.adding else { return };
        adding.kind = kind;
        adding.problem = None;
        // The usual sign-in can only be there once.
        adding.own = same.iter().any(|a| a.folder.is_none());
        // Like the others of its kind. For the first one, only an address where nothing answers is a reason.
        adding.leaves_out = match same.first() {
            Some(other) => other.leaves_out,
            None => left_out(kind).is_empty() || left_out(kind).iter().filter(|n| n.ends_with("BASE_URL")).any(|n| std::env::var(n).is_ok_and(|a| dead_here(&a))),
        };
        adding.step = if found { Step::Account } else { Step::Program };
    }

    fn get_program(&mut self, source: Source) {
        let Some(data) = self.programs.data.clone() else { return };
        let progress = Arc::new(Progress::default());
        let Some(adding) = &mut self.adding else { return };
        (adding.getting, adding.problem) = (Some(progress.clone()), None);
        let kind = adding.kind;
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::Got(kind, install::get(&source, &data, &progress)));
            ctx.request_repaint();
        });
    }

    /// For pictures only: a download that stands still.
    #[doc(hidden)]
    pub fn pretend_loading(&mut self, loaded: u64) {
        if let Some(adding) = &mut self.adding {
            adding.getting = Some(Arc::new(Progress { loaded: loaded.into(), ..Progress::default() }));
        }
    }

    pub(super) fn got_program(&mut self, kind: AgentKind, got: Result<PathBuf, String>) {
        if let Ok(program) = &got {
            self.programs.set(kind, program.clone());
            self.versions.retain(|v| v.0 != kind);
            ask_version(kind, program.clone(), &self.sender, &self.ctx);
        }
        let Some(adding) = self.adding.as_mut().filter(|a| a.kind == kind && a.getting.is_some()) else { return };
        adding.getting = None;
        match got {
            Ok(_) => adding.step = Step::Account,
            // Without words it was the user who stopped it.
            Err(error) => adding.problem = Some(error).filter(|e| !e.is_empty()),
        }
    }

    /// Puts it on the list, and looks whether somebody is signed in there already.
    fn add_it(&mut self) {
        let Some(adding) = &mut self.adding else { return };
        match self.store.add_account(adding.kind, adding.own, None, adding.leaves_out) {
            Ok(account) => {
                (adding.id, adding.name) = (account.id.clone(), account.name.clone());
                (adding.step, adding.problem) = (Step::SignIn, None);
                self.tell_agents();
                self.look_up(&account);
            }
            Err(error) => adding.problem = Some(format!("It could not be saved: {error}")),
        }
    }

    /// Why a name cannot be used. `id` is the one that gets it.
    pub(super) fn name_problem(&self, id: &str, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return Some("Type a name.".into());
        }
        if name.chars().count() > LONGEST {
            return Some(format!("Use {LONGEST} characters or fewer."));
        }
        let taken = self.store.accounts.all().iter().any(|a| a.id != id && a.name.to_lowercase() == name.to_lowercase());
        taken.then(|| "Another agent has this name.".into())
    }

    /// Another connected agent of the same kind with the same account.
    pub(super) fn twin(&self, id: &str) -> Option<String> {
        let account = self.store.accounts.get(id)?;
        let who = self.known.get(id).filter(|a| a.0 && a.1.contains('@'))?;
        self.store.accounts.of(account.kind).into_iter().find(|a| a.id != id && self.known.get(&a.id) == Some(who)).map(|a| a.name)
    }

    fn try_it(&mut self) {
        let Some((id, kind)) = self.adding.as_ref().map(|a| (a.id.clone(), a.kind)) else { return };
        self.desk_count += 1;
        // An empty folder of the app, as an agent always works in one.
        let project = self.programs.data.as_ref().map(|data| data.join("sign-in")).unwrap_or_default();
        let made = std::fs::create_dir_all(&project).map_err(|error| format!("The folder for it could not be made: {error}"));
        let project = project.display().to_string();
        let mode = if kind == AgentKind::Codex { "read-only" } else { "plan" };
        let chat = Chat {
            id: -self.desk_count, title: String::new(), project, agent: kind, account: id.clone(), model: None, effort: None,
            mode: mode.into(), conversation: None, open: false,
        };
        let tab = Tab::open(&self.store, chat);
        let model = (kind == AgentKind::Claude).then(|| "haiku".to_owned());
        let settings = Settings { model, effort: None, mode: mode.into() };
        let started = made.and_then(|()| tab.agent(&self.programs, &id, &settings, None, "", None, false)).and_then(|agent| {
            let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
            let tell = move |event| {
                let _ = sender.send(News::Tried(id.clone(), event));
                ctx.request_repaint();
            };
            Session::start(agent, &Jobs, tell).map_err(|error| error.to_string())
        });
        let trial = match started {
            Ok(session) => {
                session.with(|a| a.send(&Prompt { before: String::new(), text: "Reply with the word ready and nothing else.".into(), images: Vec::new() }));
                Trial::Running { _session: session, said: String::new() }
            }
            Err(error) => Trial::Ended(Err(error)),
        };
        if let Some(adding) = &mut self.adding {
            adding.trial = Some(trial);
        }
    }

    /// Something from the agent that was sent a test message.
    pub(super) fn tried(&mut self, id: &str, event: Event) {
        let Some(adding) = self.adding.as_mut().filter(|a| a.id == id) else { return };
        let Some(Trial::Running { said, .. }) = &mut adding.trial else { return };
        let end = match event {
            Event::Text { delta, .. } => {
                said.push_str(&delta);
                return;
            }
            Event::Message { text, .. } => {
                *said = text;
                return;
            }
            Event::TurnEnded { outcome: Outcome::Finished, .. } if !said.trim().is_empty() => Ok(()),
            Event::TurnEnded { message, .. } if message.is_empty() => Err("It ended without an answer.".into()),
            Event::TurnEnded { message, .. } | Event::LimitReached { message, .. } | Event::SignInNeeded { message } => Err(message),
            // It only wants to look at something. A test message needs nothing of that.
            Event::Ask { .. } => Err("It asked for permission instead of answering.".into()),
            Event::Exited { stderr, .. } => Err(if stderr.is_empty() { "It ended without an answer.".into() } else { stderr }),
            _ => return,
        };
        adding.trial = Some(Trial::Ended(end));
    }

    /// The first start: nothing is connected yet.
    pub(super) fn first_start(&mut self, ui: &mut Ui) {
        let found: Vec<AgentKind> = AgentKind::ALL.into_iter().filter(|kind| self.programs.get(*kind).is_some()).collect();
        let area = ui.max_rect();
        let high = 190. + if found.is_empty() { 30. } else { found.len() as f32 * 54. };
        let width = (area.width() - 48.).min(WIDTH);
        let top = (area.center().y - high / 2.).max(area.top() + 60.);
        let rect = egui::Rect::from_min_size(egui::pos2(area.center().x - width / 2., top), vec2(width, high));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("first start").max_rect(rect).layout(Layout::top_down(Align::Center)));
        ui.label(RichText::new("Connect your first agent").font(egui::FontId::new(23., look::bold())));
        ui.add(Label::new(RichText::new("Vriksh runs coding agents side by side. Each keeps its own sign-in, and Vriksh never sees your password.").color(dim())).wrap());
        ui.add_space(12.);
        for kind in &found {
            self.found_line(&mut ui, *kind);
        }
        if found.is_empty() {
            quiet(&mut ui, "No agent was found on this PC. Vriksh can get one for you.");
        }
        ui.add_space(12.);
        if ui.add(look::primary("Add agent")).clicked() {
            self.acts.push(Act::Add(None));
        }
        if let Some(problem) = &self.start_problem {
            ui.add_space(8.);
            warn(&mut ui, problem);
        }
    }

    fn found_line(&mut self, ui: &mut Ui, kind: AgentKind) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
        ui.painter().rect_filled(rect, look::CORNER, look::card());
        let mut line = ui.new_child(egui::UiBuilder::new().id_salt(kind.id()).max_rect(rect.shrink2(vec2(12., 8.))).layout(Layout::left_to_right(Align::Center)));
        line.add(workspace::logo(kind));
        line.label(format!("{} found", known_as(kind)));
        line.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let r = ui.button("Add it");
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Add {}", kind.name())));
            if r.clicked() {
                self.acts.push(Act::Add(Some(kind)));
            }
        });
    }

    pub(super) fn add_dialog(&mut self, ctx: &egui::Context) {
        let Some(step) = self.adding.as_ref().map(|a| a.step) else { return };
        let frame = Frame::popup(&ctx.global_style()).inner_margin(20);
        let shown = egui::Modal::new(egui::Id::unique("add agent")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH.min(ctx.content_rect().width() - 80.));
            ui.spacing_mut().item_spacing.y = 8.;
            let kind = self.adding.as_ref().map_or("", |a| a.kind.name());
            let title = match step {
                Step::Kind => "Add agent".to_owned(),
                Step::Program => format!("Get {kind}"),
                Step::Account => format!("Add {kind}"),
                Step::SignIn => format!("Sign in to {kind}"),
                Step::Name => "Give it a name".into(),
                Step::Ready => self.adding.as_ref().map_or(String::new(), |a| format!("{} is ready", self.store.accounts.name(&a.id))),
            };
            ui.label(RichText::new(title).heading());
            let top = ui.cursor().top();
            match step {
                Step::Kind => self.step_kind(ui),
                Step::Program => self.step_program(ui),
                Step::Account => self.step_account(ui),
                Step::SignIn => self.step_sign_in(ui),
                Step::Name => self.step_name(ui),
                Step::Ready => self.step_ready(ui),
            }
            if let Some(problem) = self.adding.as_ref().and_then(|a| a.problem.clone()) {
                warn(ui, &problem);
            }
            ui.add_space((ROOM - (ui.cursor().top() - top)).max(4.));
            let height = vec2(ui.available_width(), controls::HEIGHT);
            ui.allocate_ui_with_layout(height, Layout::right_to_left(Align::Center), |ui| self.steps_foot(ui));
        });
        // A click beside it does not end a download or a sign-in. Escape and the buttons do.
        if self.adding.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) && shown.is_top_modal && !shown.any_popup_open {
            self.stop_adding();
        }
    }

    /// An agent that is on the list already stays there. It can be signed in or removed in Accounts.
    pub(super) fn stop_adding(&mut self) {
        let Some(adding) = self.adding.take() else { return };
        if let Some(progress) = &adding.getting {
            progress.stop.store(true, Ordering::Relaxed);
        }
        if self.tabs.is_empty() && !self.store.accounts.is_empty() {
            self.acts.push(Act::New);
        }
    }

    fn step_kind(&mut self, ui: &mut Ui) {
        for kind in AgentKind::ALL {
            let version = self.versions.iter().find(|v| v.0 == kind).map(|v| format!(", version {}", v.1)).unwrap_or_default();
            let about = match (self.programs.get(kind), self.programs.source(kind)) {
                (Some(_), _) if self.programs.is_own(kind) => format!("Vriksh has its own copy{version}"),
                (Some(_), _) => format!("Found on this PC{version}"),
                (None, Some(source)) => format!("Not on this PC. Vriksh can get it, {}", megabytes(source.size)),
                (None, None) => "Not on this PC".into(),
            };
            if option(ui, Some(workspace::logo(kind)), &known_as(kind), &about, false) {
                self.choose_kind(kind);
            }
        }
    }

    fn step_program(&mut self, ui: &mut Ui) {
        let Some(adding) = &self.adding else { return };
        let kind = adding.kind;
        let Some(source) = self.programs.source(kind).cloned() else {
            return quiet(ui, &format!("{} was not found on this PC. Install it as its maker says, then open Vriksh again.", kind.name()));
        };
        let from = format!("{}, {}", source.maker, source.place);
        fact(ui, "From", &format!("{}{}", from[..1].to_uppercase(), &from[1..]));
        fact(ui, "Version", &format!("{}, the one Vriksh was tested with", source.version));
        fact(ui, "Size", &format!("{} to download", megabytes(source.size)));
        fact(ui, "Checked", "Only the exact file its maker published is used");
        let there = self.programs.get(kind).is_some();
        let other = if there { format!("The {} that is on this PC stays as it is. ", kind.name()) } else { String::new() };
        fact(ui, "Changes", &format!("It goes into Vriksh's own folder. {other}Your other programs and Windows settings are not changed."));
        if let Some(progress) = &adding.getting {
            ui.add_space(4.);
            let loaded = progress.loaded.load(Ordering::Relaxed);
            let checking = progress.checking.load(Ordering::Relaxed);
            let part = if checking { 1. } else { loaded as f32 / source.size.max(1) as f32 };
            look::bar(ui, part, accent());
            let doing = if checking { "Checking and unpacking".to_owned() } else { format!("{} of {}", megabytes(loaded), megabytes(source.size)) };
            ui.label(RichText::new(doing).small().color(dim()));
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
    }

    fn step_account(&mut self, ui: &mut Ui) {
        let Some((kind, own, leaves_out)) = self.adding.as_ref().map(|a| (a.kind, a.own, a.leaves_out)) else { return };
        let name = kind.name();
        let usual = self.store.accounts.of(kind).into_iter().find(|a| a.folder.is_none());
        let mut chosen = own;
        if let Some(usual) = &usual {
            quiet(ui, &format!("“{}” uses the usual {name} sign-in of this PC, so this one gets a sign-in of its own.", usual.name));
        } else {
            if option(ui, None, "The usual sign-in of this PC", &format!("Shared with {name} in your terminal"), !own) {
                chosen = false;
            }
            if option(ui, None, "A sign-in of its own", "For another account. Only Vriksh uses it", own) {
                chosen = true;
            }
        }
        if chosen {
            match kind {
                AgentKind::Claude => quiet(ui, "Claude Code keeps settings, skills and plugins together with its sign-in. This one starts without those you have now."),
                AgentKind::OpenCode => quiet(ui, "Its providers and history are its own. Your OpenCode settings are shared by all."),
                AgentKind::Grok => quiet(ui, "Grok Build keeps settings, skills and history together with its sign-in. This one starts without those you have now."),
                AgentKind::Codex => quiet(ui, "Codex keeps settings, skills and history together with its sign-in. This one starts without those you have now."),
            }
        }
        if kind == AgentKind::Grok {
            quiet(ui, "It has no sandbox on Windows. What you allow can reach all your files, so a new chat asks before it does something.");
        }
        let mut leave = leaves_out;
        let names = left_out(kind);
        if !names.is_empty() {
            ui.add_space(4.);
            look::switch(ui, &mut leave, "Leave out these Windows settings");
            quiet(ui, &format!("{}. This can send {name} to another server, key or model. Keep it only if you set it on purpose.", names.join(", ")));
        }
        let version = self.versions.iter().find(|v| v.0 == kind).map(|v| v.1.clone());
        let mut get = false;
        if let (Some(version), Some(source), false) = (version, self.programs.source(kind), self.programs.is_own(kind)) {
            if version != source.version {
                ui.add_space(4.);
                quiet(ui, &format!("This PC has {name} {version}. Vriksh was tested with {}.", source.version));
                ui.horizontal(|ui| get = ui.button(format!("Get {} for Vriksh", source.version)).clicked());
            }
        }
        if let Some(adding) = &mut self.adding {
            (adding.own, adding.leaves_out) = (chosen, leave);
            if get {
                adding.step = Step::Program;
            }
        }
    }

    fn step_sign_in(&mut self, ui: &mut Ui) {
        let Some((id, kind)) = self.adding.as_ref().map(|a| (a.id.clone(), a.kind)) else { return };
        let name = kind.name();
        self.keep_desk(&id);
        if self.windows_open.contains(&id) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{name} opened a window of its own"));
            });
            return quiet(ui, "Finish signing in there. For another account, copy the link from that window and open it in the browser or profile you use for it.");
        }
        let desk = self.desks.get(&id).map(|d| (d.tab.signing_in, d.tab.sign_in_page.clone(), d.tab.problem.clone()));
        if let Some((true, page, _)) = desk {
            let Some(page) = page else { return quiet(ui, "Getting the sign-in page") };
            ui.label("Finish signing in in your browser");
            quiet(ui, "If the wrong account is open there, copy the link and open it in the browser or profile you use for this one.");
            ui.horizontal(|ui| {
                if ui.button("Copy link").clicked() {
                    ui.copy_text(page);
                }
                if ui.button("Cancel sign-in").clicked() {
                    if let Some(desk) = self.desks.get_mut(&id) {
                        desk.tab.cancel_sign_in();
                    }
                }
            });
            return;
        }
        let problem = desk.and_then(|d| d.2);
        match self.known.get(&id).cloned() {
            Some((true, who)) => {
                ui.label(if who.is_empty() { "Signed in".to_owned() } else if who.contains('@') { format!("Signed in as {who}") } else { who });
                if let Some(twin) = self.twin(&id) {
                    warn(ui, &format!("“{twin}” is signed in as the same account, so they share its limits."));
                    let own = self.store.accounts.get(&id).is_some_and(|a| a.folder.is_some());
                    ui.horizontal(|ui| {
                        if own && ui.button("Use another account").clicked() {
                            self.sign_out_of(&id);
                        }
                    });
                }
            }
            Some((false, _)) => {
                quiet(ui, &format!("{name} opens its own sign-in. Vriksh never sees your password."));
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    if ui.add(look::primary("Sign in")).clicked() {
                        self.acts.push(Act::SignInTo(id.clone()));
                    }
                });
            }
            None if problem.is_some() || self.unclear.contains(&id) => {
                warn(ui, &problem.unwrap_or_else(|| format!("{name} did not say whether somebody is signed in.")));
                ui.horizontal(|ui| {
                    if ui.button("Look again").clicked() {
                        self.acts.push(Act::LookUp(id.clone()));
                    }
                });
            }
            None => _ = ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Looking whether you are signed in").color(dim()));
            }),
        }
    }

    fn step_name(&mut self, ui: &mut Ui) {
        quiet(ui, "You see it in the agent menu and beside your chats. Agents use it too when they ask each other.");
        let Some(adding) = &mut self.adding else { return };
        let r = ui.add(controls::field(&mut adding.name, "Name").char_limit(LONGEST));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Name"));
        if ui.memory(|m| m.focused().is_none()) {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let (id, name) = (adding.id.clone(), adding.name.clone());
        let problem = self.name_problem(&id, &name);
        if let Some(problem) = &problem {
            warn(ui, problem);
        } else if enter {
            self.name_it();
        }
    }

    fn name_it(&mut self) {
        let Some(adding) = &mut self.adding else { return };
        match self.store.rename_account(&adding.id, adding.name.trim()) {
            Ok(()) => (adding.step, adding.problem) = (Step::Ready, None),
            Err(error) => adding.problem = Some(format!("The name could not be saved: {error}")),
        }
        self.tell_agents();
    }

    fn step_ready(&mut self, ui: &mut Ui) {
        let Some((id, kind)) = self.adding.as_ref().map(|a| (a.id.clone(), a.kind)) else { return };
        self.keep_desk(&id);
        if let Some(version) = self.versions.iter().find(|v| v.0 == kind) {
            fact(ui, "Program", &format!("{} {}", kind.name(), version.1));
        }
        if let Some((true, who)) = self.known.get(&id) {
            fact(ui, "Account", if who.is_empty() { "Signed in" } else { who });
        }
        let models = self.desks.get(&id).map_or(0, |d| d.tab.models.len());
        if models > 0 {
            fact(ui, "Models", &format!("{models} to choose from"));
        }
        if let Some(twin) = self.twin(&id) {
            warn(ui, &format!("“{twin}” is signed in as the same account, so they share its limits."));
        }
        ui.add_space(4.);
        let mut again = false;
        match self.adding.as_ref().and_then(|a| a.trial.as_ref()) {
            None => {
                quiet(ui, "If you like, send it one short test message. This uses a little of the account's limit.");
                ui.horizontal(|ui| again = ui.button("Send a test message").clicked());
            }
            Some(Trial::Running { .. }) => _ = ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Waiting for its answer").color(dim()));
            }),
            Some(Trial::Ended(Ok(()))) => _ = ui.label("It answered. All is well."),
            Some(Trial::Ended(Err(error))) => {
                warn(ui, &format!("The test message did not work. {error}"));
                ui.horizontal(|ui| again = ui.button("Try again").clicked());
            }
        }
        if again {
            self.try_it();
        }
    }

    /// The buttons at the bottom, from the right.
    fn steps_foot(&mut self, ui: &mut Ui) {
        let Some(adding) = &self.adding else { return };
        let (step, kind, id) = (adding.step, adding.kind, adding.id.clone());
        let getting = adding.getting.clone();
        match step {
            Step::Kind => {
                if ui.button("Cancel").clicked() {
                    self.stop_adding();
                }
            }
            Step::Program => {
                if let Some(progress) = getting {
                    let stopping = progress.stop.load(Ordering::Relaxed);
                    if ui.add_enabled(!stopping, Button::new("Stop")).clicked() {
                        progress.stop.store(true, Ordering::Relaxed);
                    }
                    return;
                }
                let source = self.programs.source(kind).cloned().filter(|_| self.programs.data.is_some());
                if let Some(source) = source {
                    if ui.add(look::primary("Download and install")).clicked() {
                        self.get_program(source);
                    }
                }
                if ui.button("Back").clicked() {
                    if let Some(adding) = &mut self.adding {
                        (adding.step, adding.problem) = (if self.programs.get(kind).is_some() { Step::Account } else { Step::Kind }, None);
                    }
                }
            }
            Step::Account => {
                if ui.add(look::primary("Continue")).clicked() {
                    self.add_it();
                }
                if ui.button("Back").clicked() {
                    if let Some(adding) = &mut self.adding {
                        (adding.step, adding.problem) = (Step::Kind, None);
                    }
                }
            }
            Step::SignIn => {
                let signed_in = self.known.get(&id).is_some_and(|a| a.0);
                if signed_in {
                    if ui.add(look::primary("Continue")).clicked() {
                        if let Some(adding) = &mut self.adding {
                            (adding.step, adding.problem) = (Step::Name, None);
                        }
                    }
                } else if hint(ui.button("Finish later"), "It stays in Accounts, where you can sign in or remove it").clicked() {
                    self.stop_adding();
                }
            }
            Step::Name => {
                let fine = self.adding.as_ref().is_some_and(|a| self.name_problem(&a.id, &a.name).is_none());
                if ui.add_enabled(fine, look::primary("Save")).clicked() {
                    self.name_it();
                }
            }
            Step::Ready => {
                if ui.add(look::primary("Start a chat")).clicked() {
                    self.adding = None;
                    self.acts.push(Act::NewWith(id));
                } else if ui.button("Done").clicked() {
                    self.stop_adding();
                }
            }
        }
    }
}
