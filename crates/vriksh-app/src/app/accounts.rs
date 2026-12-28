//! The Accounts menu: whom every account belongs to, and signing in and out, whichever chat is open.
use super::*;
use crate::controls::{popup, HEIGHT, PAD};
use crate::look::OverlayScroll;
use egui::{Popup, RectAlign};
use std::time::Instant;

/// How long an agent that was only started to look at its account stays, after it was last needed.
const STAY: Duration = Duration::from_secs(15);

/// Codex, started only for an account and without a project. It is no chat and is never saved.
pub(super) struct Desk {
    pub tab: Tab,
    needed: Instant,
}

const WIDTH: f32 = 360.;

impl VrikshApp {
    /// Whether the open chat's own agent can answer for this account.
    fn open_chat_uses(&self, account: &str) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.chat.account == account)
    }

    fn desk(&mut self, account: &str) -> &mut Tab {
        let (store, count) = (&self.store, &mut self.desk_count);
        let desk = self.desks.entry(account.to_owned()).or_insert_with(|| {
            *count += 1;
            let chat = Chat {
                // Below every number that a saved chat can have.
                id: -*count, title: String::new(), project: String::new(), agent: AgentKind::Codex, account: account.into(),
                model: None, effort: None, mode: first_mode(AgentKind::Codex).into(), conversation: None, open: false,
            };
            Desk { tab: Tab::open(store, chat), needed: Instant::now() }
        });
        desk.needed = Instant::now();
        &mut desk.tab
    }

    /// Asks each agent whose account it uses. This uses none of the limits.
    pub(super) fn look_up_accounts(&mut self) {
        for account in self.store.accounts.all() {
            self.look_up(&account);
        }
    }

    pub(super) fn look_up(&mut self, account: &Account) {
        if self.removing.contains(&account.id) {
            return;
        }
        let Ok(cli) = self.programs.of(account) else { return };
        let id = account.id.clone();
        if account.kind == AgentKind::Codex {
            if self.programs.data.is_some() && !self.open_chat_uses(&id) {
                let (programs, tell) = (self.programs.clone(), self.tell.clone());
                self.desk(&id).connect(&programs, &tell);
            }
            return;
        }
        self.ask_cli(id, move || cli.signed_in());
    }

    /// Asks an agent's own program about its account, beside the window. `ask` may do something before.
    fn ask_cli(&self, id: String, ask: impl FnOnce() -> Option<(bool, String)> + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::Account(id, ask()));
            ctx.request_repaint();
        });
    }

    /// Somebody is still looking at this account.
    pub(super) fn keep_desk(&mut self, id: &str) {
        if let Some(desk) = self.desks.get_mut(id) {
            desk.needed = Instant::now();
        }
    }

    /// Ends the agents that were started for the menu, once nobody waits for them.
    pub(super) fn close_desks(&mut self, ctx: &egui::Context) {
        self.desks.retain(|_, desk| desk.tab.signing_in || desk.needed.elapsed() < STAY);
        if !self.desks.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(super) fn sign_in_to(&mut self, id: &str) {
        let (programs, tell) = (self.programs.clone(), self.tell.clone());
        let Some(account) = self.store.accounts.get(id) else { return };
        if account.kind == AgentKind::Codex {
            let tab = if self.open_chat_uses(id) { &mut self.tabs[self.active] } else { self.desk(id) };
            return tab.sign_in(&programs, &tell);
        }
        // Its own window shows the sign-in. When that is closed, the program says who is signed in now.
        match programs.of(&account).map(|cli| (cli.sign_in(), cli)) {
            Ok((Ok(window), cli)) => {
                self.everyone().filter(|t| t.chat.account == id && !t.busy).for_each(Tab::disconnect);
                self.wait_for_window(account.id, cli, window);
            }
            Ok((Err(error), _)) => self.tell_problem(format!("The sign-in could not be opened: {error}")),
            Err(error) => self.tell_problem(error),
        }
    }

    /// When a window for signing in is closed, the program says who is signed in now.
    pub(super) fn wait_for_window(&mut self, id: String, cli: programs::Cli, mut window: std::process::Child) {
        self.windows_open.insert(id.clone());
        let (sender, own) = (self.sender.clone(), id.clone());
        self.ask_cli(id, move || {
            let _ = window.wait();
            let account = cli.signed_in();
            let _ = sender.send(News::WindowClosed(own));
            account
        });
    }

    /// After the user said yes.
    pub(super) fn sign_out_of(&mut self, id: &str) {
        let Some(account) = self.store.accounts.get(id) else { return };
        // Something may have started while the question was open.
        if self.account_works(id) {
            return self.tell_working(&account.name, "sign out");
        }
        let (programs, tell) = (self.programs.clone(), self.tell.clone());
        if account.kind == AgentKind::Codex {
            let tab = if self.open_chat_uses(id) { &mut self.tabs[self.active] } else { self.desk(id) };
            return tab.sign_out(&programs, &tell);
        }
        let Ok(cli) = programs.of(&account) else { return };
        // They start again with the next message, and then see that nobody is signed in.
        self.everyone().filter(|t| t.chat.account == id).for_each(Tab::disconnect);
        self.known.remove(id);
        let (sender, own) = (self.sender.clone(), account.id.clone());
        self.ask_cli(account.id, move || {
            cli.sign_out();
            let account = cli.signed_in();
            // One of them may have been started again while OpenCode still asked which provider is meant.
            let _ = sender.send(News::WindowClosed(own));
            account
        });
    }

    pub(super) fn account_works(&self, id: &str) -> bool {
        self.tabs.iter().chain(self.sides.values()).any(|t| t.uses(id))
    }

    pub(super) fn tell_problem(&mut self, problem: String) {
        if let Some(adding) = &mut self.adding {
            adding.problem = Some(problem);
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.problem = Some(problem);
        } else {
            self.start_problem = Some(problem);
        }
    }

    pub(super) fn tell_working(&mut self, name: &str, before: &str) {
        self.tell_problem(format!("{name} is still working. Stop it or let it finish before you {before}."));
    }

    pub(super) fn ask_sign_out(&mut self, id: &str) {
        if self.account_works(id) {
            self.tell_working(&self.store.accounts.name(id), "sign out");
        } else {
            self.modal = Some(Modal::SignOut(id.into()));
        }
    }

    /// What a sign-out does, before it happens. A usual sign-in is shared with the whole PC.
    pub(super) fn sign_out_question(&self, id: &str) -> String {
        let Some(account) = self.store.accounts.get(id) else { return String::new() };
        let (kind, name) = (account.kind.name(), &account.name);
        let who = self.known.get(id).filter(|a| a.0 && a.1.contains('@')).map(|a| format!(" ({})", a.1)).unwrap_or_default();
        let effect = match (account.kind, account.folder.is_some()) {
            (AgentKind::OpenCode, own) => {
                let whom = if own { "Only this account in Vriksh is affected." } else { "OpenCode in your terminal uses the same sign-ins, so that provider is gone there too." };
                format!("OpenCode opens a window of its own and asks which provider to sign out of. {whom}")
            }
            (_, true) => format!("{kind} signs {name} out{who}. Only this account in Vriksh is affected."),
            (_, false) => format!("{kind} signs {name} out{who}. This is the usual {kind} sign-in of this PC. {kind} in your terminal and in every other program on this PC that uses it is signed out too."),
        };
        format!("{effect} Your chats stay.")
    }

    pub(super) fn accounts_menu(&mut self, ui: &mut Ui, compact: bool) {
        let r = Row::new("Accounts").icon(Icon::Person).fill().only_icon(compact).show(ui);
        let menu = Popup::default_response_id(&r);
        if std::mem::take(&mut self.layout.open_accounts) {
            Popup::open_id(ui.ctx(), menu);
        }
        let open = Popup::is_id_open(ui.ctx(), menu);
        let was = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(menu.with("was open")), open));
        if open && !was {
            self.look_up_accounts();
        }
        popup(&r, RectAlign::TOP_START, WIDTH, true, |ui| {
            ui.set_max_width(WIDTH);
            // However many there are, Add agent stays below them.
            let high = (ui.ctx().content_rect().height() - 200.).max(120.);
            egui::ScrollArea::vertical().max_height(high).overlay(ui, |ui| {
                for account in self.store.accounts.all() {
                    self.account_line(ui, &account, WIDTH, true);
                }
            });
            if !self.store.accounts.is_empty() {
                ui.separator();
            }
            if Row::new("Add agent").icon(Icon::Plus).fill().show(ui).clicked() {
                self.acts.push(Act::Add(None));
                ui.close();
            }
        });
    }

    /// `menu`: it stands in the Accounts menu, which closes when it has done its work.
    pub(super) fn account_line(&mut self, ui: &mut Ui, account: &Account, wide: f32, menu: bool) {
        let (id, kind, label) = (account.id.as_str(), account.kind, account.name.as_str());
        if let Some(desk) = self.desks.get_mut(id) {
            desk.needed = Instant::now();
        }
        let waits = self.desks.get(id).map(|d| &d.tab);
        let signing_in = waits.is_some_and(|t| t.signing_in);
        let found = account.program.is_some() || self.programs.get(kind).is_some();
        let twin = self.twin(id);
        let going = self.removing.contains(id);
        let (about, colour) = match self.known.get(id).cloned() {
            _ if going => ("Removing".to_owned(), dim()),
            Some((true, who)) if who.is_empty() => ("Signed in".into(), dim()),
            Some((true, who)) => (who, dim()),
            Some((false, _)) => ("Not signed in".into(), amber()),
            None if self.unclear.contains(id) || waits.is_some_and(|t| t.problem.is_some()) => ("This could not be found out".into(), amber()),
            None if found => ("Checking".into(), dim()),
            None => ("Not found on this PC".into(), dim()),
        };
        let signed_in = self.known.get(id).is_some_and(|a| a.0);
        let act = if signed_in { "Sign out" } else { "Sign in" };
        let mut clicked = false;
        ui.allocate_ui_with_layout(vec2(wide, 48.), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(vec2(wide, 48.));
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(PAD);
            ui.add(workspace::logo(kind).fit_to_exact_size(vec2(18., 18.)));
            ui.add_space(10.);
            let end = ui.painter().layout_no_wrap("Sign out".into(), egui::TextStyle::Button.resolve(ui.style()), ink()).size().x + 2. * PAD + 3.;
            let room = ui.available_width() - end - HEIGHT - 16.;
            ui.allocate_ui_with_layout(vec2(room, 40.), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_min_size(vec2(room, 40.));
                ui.add_space(1.);
                controls::cut(ui, RichText::new(label));
                controls::cut(ui, RichText::new(about).small().color(colour));
            });
            ui.add_space(8.);
            let r = ui.add_enabled(found && !signing_in && !going, Button::new(act).min_size(vec2(end, HEIGHT)));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, found, format!("{act} {} {label}", if signed_in { "of" } else { "to" })));
            clicked = r.clicked();
            ui.add_space(2.);
            let more = ui.add_enabled_ui(!going, |ui| controls::icon(ui, Icon::Dots, &format!("Options for {label}"))).inner;
            if menu {
                controls::options(ui, &more, |ui| self.account_options(ui, account));
            } else {
                popup(&more, RectAlign::BOTTOM_END, 210., false, |ui| self.account_options(ui, account));
            }
        });
        let waits = self.desks.get(id).map(|d| &d.tab);
        if let Some(twin) = twin {
            controls::under(ui, controls::TEXT_AT - PAD, RichText::new(format!("Same account as {twin}, so they share its limits")).small().color(amber()));
        }
        if let Some(page) = waits.filter(|t| t.signing_in).map(|t| t.sign_in_page.clone()) {
            let indent = controls::TEXT_AT - PAD;
            let text = if page.is_some() { "Finish signing in in your browser" } else { "Getting the sign-in page" };
            controls::under(ui, indent, RichText::new(text).small().color(dim()));
            ui.horizontal(|ui| {
                ui.add_space(indent + PAD - 4.);
                if let Some(page) = page {
                    if ui.button("Copy link").clicked() {
                        ui.copy_text(page);
                    }
                }
                if ui.button("Cancel sign-in").clicked() {
                    if let Some(desk) = self.desks.get_mut(id) {
                        desk.tab.cancel_sign_in();
                    }
                }
            });
            ui.add_space(6.);
        } else if let Some(problem) = waits.and_then(|t| t.problem.as_ref()) {
            controls::under(ui, controls::TEXT_AT - PAD, RichText::new(problem).small().color(amber()));
        }
        // It is there from the start: a line that came with the answer of OpenCode would move the others under the mouse.
        if found && kind == AgentKind::OpenCode {
            let free = !going && !self.windows_open.contains(id);
            ui.horizontal(|ui| {
                ui.add_space(controls::TEXT_AT);
                let r = ui.add_enabled(free, Button::new("Add a provider"));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free, format!("Add a provider to {label}")));
                if hint(r, "Z.ai, NVIDIA, Google, OpenRouter and many more. OpenCode asks which one, and for its key, in a window of its own.").clicked() {
                    self.acts.push(Act::SignInTo(id.into()));
                    if menu {
                        ui.close();
                    }
                }
            });
            ui.add_space(6.);
        }
        if clicked {
            if signed_in {
                self.acts.push(Act::SignOut(id.into()));
                if menu {
                    ui.close();
                }
            } else {
                self.acts.push(Act::SignInTo(id.into()));
                if menu && (self.open_chat_uses(id) || kind != AgentKind::Codex) {
                    ui.close();
                }
            }
        }
    }
}
