//! Models that cost nothing: the page in the settings, the marks in the list of models, and the models on this PC.

use super::settings::{group, pick, quiet};
use super::*;
use crate::ollama::{self, Pull};
use vriksh_core::free::{self, Had, Learns, Listed, Local, Source, PICKS, ROOMS, SOURCES};

/// The saved list of the models of this PC that OpenCode gets.
const LOCAL: &str = "models of this pc";

pub enum Said {
    /// What the OpenCode of an account offers.
    Listed(String, Option<Vec<Listed>>),
    /// The models of Ollama, or that it does not run.
    Had(Option<Vec<Had>>),
    Pulled(String, Result<(), String>),
    /// A copy of this model was made, or deleted (`false`).
    Copied(Local, bool, Result<(), String>),
}

#[derive(Default)]
pub struct Free {
    /// What each OpenCode offers.
    offers: HashMap<String, Vec<Listed>>,
    /// The names of those that are free, for the lists in the chats.
    marks: HashMap<String, Arc<HashSet<String>>>,
    asked: HashSet<String>,
    /// The OpenCode that the page is about, if there is more than one.
    account: Option<String>,
    /// Those that ask for a key in a window at the moment.
    keys: HashSet<String>,
    /// `Some(None)` means that Ollama does not run.
    had: Option<Option<Vec<Had>>>,
    looking: bool,
    /// The memory of the graphics card, once it was looked up.
    card: Option<Option<u64>>,
    pull: Option<(String, Arc<Pull>)>,
    /// The model that is being given to OpenCode or taken away.
    copying: Option<String>,
    room: Option<u64>,
    typed: String,
    problem: Option<String>,
}

/// What was saved before. A list that cannot be read is empty.
pub(super) fn saved(store: &Store) -> Vec<Local> {
    store.setting(LOCAL).ok().flatten().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

impl VrikshApp {
    fn later(&self, ask: impl FnOnce() -> Said + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::Free(ask()));
            ctx.request_repaint();
        });
    }

    /// Asks an OpenCode which models it has and what they cost. No model is asked.
    fn ask_offers(&mut self, account: &str) {
        let Some(account) = self.store.accounts.get(account) else { return };
        self.free.asked.insert(account.id.clone());
        let Ok(cli) = self.programs.of(&account) else { return };
        self.later(move || Said::Listed(account.id, cli.models()));
    }

    /// Once an open chat with OpenCode knows its models, the free ones get their marks.
    pub(super) fn mark_free(&mut self) {
        let marks = &self.free.marks;
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()).filter(|t| t.chat.agent == AgentKind::OpenCode) {
            if let Some(marks) = marks.get(&tab.chat.account) {
                tab.free = marks.clone();
            }
        }
        let shown = self.tabs.get(self.active).filter(|t| t.chat.agent == AgentKind::OpenCode && t.choices().next().is_some());
        if let Some(account) = shown.map(|t| t.chat.account.clone()).filter(|account| !self.free.asked.contains(account)) {
            self.ask_offers(&account);
        }
    }

    fn ask_ollama(&mut self) {
        if self.programs.ollama.is_empty() || std::mem::replace(&mut self.free.looking, true) {
            return;
        }
        let address = self.programs.ollama.clone();
        self.later(move || Said::Had(ollama::had(&address)));
    }

    pub(super) fn open_free(&mut self) {
        self.free.problem = None;
        self.free.card.get_or_insert_with(ollama::card);
        self.ask_ollama();
        if let Some(account) = self.free_account() {
            self.ask_offers(&account.id);
        }
    }

    /// The OpenCode that the page is about.
    fn free_account(&self) -> Option<Account> {
        let mut all = self.store.accounts.all();
        all.retain(|a| a.kind == AgentKind::OpenCode);
        let at = all.iter().position(|a| Some(&a.id) == self.free.account.as_ref()).unwrap_or(0);
        (at < all.len()).then(|| all.swap_remove(at))
    }

    /// OpenCode only looks when it starts which models there are.
    fn opencode_again(&mut self) {
        self.everyone().filter(|t| t.chat.agent == AgentKind::OpenCode && !t.busy && !t.signing_in).for_each(Tab::disconnect);
        self.connect();
    }

    pub(super) fn free_said(&mut self, said: Said) {
        match said {
            Said::Listed(account, Some(offers)) => {
                self.free.marks.insert(account.clone(), Arc::new(offers.iter().filter(|m| m.free).map(|m| m.id.clone()).collect()));
                self.free.offers.insert(account, offers);
            }
            Said::Listed(_, None) => {}
            Said::Had(had) => (self.free.had, self.free.looking) = (Some(had), false),
            Said::Pulled(name, how) => {
                self.free.pull = None;
                // Nothing is said when the user has stopped it.
                self.free.problem = how.as_ref().err().filter(|error| !error.is_empty()).cloned();
                self.ask_ollama();
                if how.is_ok() && !self.programs.local.iter().any(|m| m.name == name) {
                    self.give(&name);
                }
            }
            Said::Copied(model, given, how) => {
                self.free.copying = None;
                if let Err(error) = how {
                    self.free.problem = Some(error);
                    return;
                }
                let mut all = self.programs.local.clone();
                all.retain(|m| m.name != model.name);
                all.extend(given.then_some(model));
                self.keep_local(all);
            }
        }
    }

    fn keep_local(&mut self, all: Vec<Local>) {
        match self.store.set_setting(LOCAL, &serde_json::to_string(&all).unwrap_or_default()) {
            Ok(()) => {
                self.programs.local = all;
                self.opencode_again();
            }
            Err(error) => self.free.problem = Some(format!("This choice could not be saved: {error}")),
        }
    }

    /// How much this model may keep in mind: what the user chose, or as much as it can.
    fn room(&self, name: &str) -> u64 {
        let most = self.free.had.iter().flatten().flatten().find(|m| m.name == name).and_then(|m| m.most);
        self.free.room.unwrap_or(ROOMS[1].0).min(most.unwrap_or(u64::MAX))
    }

    /// Gives a model of this PC to OpenCode, or changes its room.
    fn give(&mut self, name: &str) {
        let (address, model) = (self.programs.ollama.clone(), Local { name: name.to_owned(), room: self.room(name) });
        (self.free.copying, self.free.problem) = (Some(name.to_owned()), None);
        self.later(move || {
            let how = ollama::copy(&address, &model);
            Said::Copied(model, true, how)
        });
    }

    fn take_away(&mut self, model: Local) {
        let address = self.programs.ollama.clone();
        (self.free.copying, self.free.problem) = (Some(model.name.clone()), None);
        self.later(move || {
            // The user may have deleted the copy, or Ollama itself. Either way OpenCode no longer gets it.
            let _ = ollama::leave(&address, &model);
            Said::Copied(model, false, Ok(()))
        });
    }

    fn pull(&mut self, name: String) {
        let (address, pull) = (self.programs.ollama.clone(), Arc::new(Pull::default()));
        (self.free.pull, self.free.problem) = (Some((name.clone(), pull.clone())), None);
        self.later(move || {
            let how = ollama::pull(&address, &name, &pull);
            Said::Pulled(name, how)
        });
    }

    /// OpenCode asks for the key in its own window.
    fn add_key(&mut self, service: &str) {
        let Some(account) = self.free_account() else { return };
        match self.programs.of(&account).map(|cli| cli.add_key(service)) {
            Ok(Ok(mut window)) => {
                self.windows_open.insert(account.id.clone());
                self.free.keys.insert(account.id.clone());
                let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let _ = window.wait();
                    let _ = sender.send(News::WindowClosed(account.id));
                    ctx.request_repaint();
                });
            }
            Ok(Err(error)) => self.free.problem = Some(format!("The window for the key could not be opened: {error}")),
            Err(error) => self.free.problem = Some(error),
        }
    }

    /// After that window: there may be other models now.
    pub(super) fn key_window_closed(&mut self, id: &str) {
        if self.free.asked.contains(id) {
            self.ask_offers(id);
        }
        if self.free.keys.remove(id) {
            self.opencode_again();
        }
    }

    pub(super) fn free_part(&mut self, ui: &mut Ui) {
        if let Some(problem) = self.free.problem.clone() {
            if notices::card(ui, look::card(), true, true, |ui| _ = ui.add(Label::new(problem).wrap())) {
                self.free.problem = None;
            }
            ui.add_space(8.);
        }
        let account = self.free_account();
        let ready = account.as_ref().is_some_and(|a| self.programs.of(a).is_ok());
        if !ready {
            group(ui, "First you need OpenCode", "Free models work through OpenCode, which is free itself. Claude Code, Codex and Grok Build only use the models of their makers.", |ui| {
                if ui.add(look::primary("Add OpenCode")).clicked() {
                    self.acts.push(Act::Add(None));
                }
            });
        }
        group(ui, "How to use them", "", |ui| {
            quiet(ui, "Pick OpenCode in the message box of a chat, and then a model. Free ones have the word “Free” beside them. They make more mistakes than the models you pay for, so begin with small tasks.");
        });
        let same: Vec<Account> = self.store.accounts.all().into_iter().filter(|a| a.kind == AgentKind::OpenCode).collect();
        if let (Some(now), 2..) = (&account, same.len()) {
            group(ui, "Which OpenCode", "Each one has keys of its own.", |ui| {
                let names: Vec<(usize, &str)> = same.iter().map(|a| a.name.as_str()).enumerate().collect();
                let at = same.iter().position(|a| a.id == now.id).unwrap_or(0);
                if let Some(other) = pick(ui, at, &names) {
                    self.free.account = Some(same[other].id.clone());
                    self.ask_offers(&same[other].id);
                }
            });
        }
        self.here(ui, ready);
        let offers = account.as_ref().and_then(|a| self.free.offers.get(&a.id)).cloned();
        let waits = account.is_some_and(|a| self.windows_open.contains(&a.id));
        for source in SOURCES {
            self.source(ui, &source, offers.as_deref(), ready, waits);
        }
        quiet(ui, format!("The words about each service were checked on {}. Services change their rules, so look at theirs before you rely on it.", free::CHECKED));
        quiet(ui, "Groq has free models too, but only allows about 8,000 tokens a minute, and an agent needs that for a single message.");
    }

    fn source(&mut self, ui: &mut Ui, source: &Source, offers: Option<&[Listed]>, ready: bool, waits: bool) {
        group(ui, source.name, source.limits, |ui| {
            let (word, colour) = match source.learns {
                Learns::No => ("Does not learn from you. ", ink()),
                Learns::Some => ("Some models learn from you. ", amber()),
                Learns::Yes => ("Learns from what you send. ", amber()),
            };
            ui.add(Label::new(RichText::new(word).color(colour)).wrap());
            quiet(ui, source.sent);
            let own = || offers.unwrap_or_default().iter().filter(|m| m.source() == source.id);
            let (all, free) = (own().count(), own().filter(|m| m.free).count());
            if all > 0 {
                let words = match (source.told, free) {
                    (false, _) => format!("Ready: {all} models."),
                    (true, 1) => "Ready: 1 free model.".into(),
                    (true, _) => format!("Ready: {free} free models."),
                };
                ui.label(words);
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(page) = source.key {
                    if hint(ui.button("Get a key"), format!("Opens {page} in your browser")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                    }
                    let words = if all > 0 { "Change the key" } else { "Add the key" };
                    let button = ui.add_enabled(ready && !waits, Button::new(words));
                    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready && !waits, format!("{words} of {}", source.name)));
                    if hint(button, "OpenCode asks for it in a window of its own. Vriksh never sees it.").clicked() {
                        self.add_key(source.id);
                    }
                }
                ui.hyperlink_to("More about it", source.rules);
            });
        });
    }

    /// The models on this PC.
    fn here(&mut self, ui: &mut Ui, ready: bool) {
        let about = "Ollama is a free program that runs models on your own PC. They have no limits, and your chat stays on this PC, unless the agent looks something up on the internet. A model needs a graphics card with much memory to be quick.";
        group(ui, "On this PC, with Ollama", about, |ui| {
            let had = match self.free.had.clone() {
                None => return quiet(ui, if self.programs.ollama.is_empty() { "It is not looked for here." } else { "Looking for Ollama" }),
                Some(None) => {
                    quiet(ui, "Ollama does not run on this PC.");
                    ui.horizontal(|ui| {
                        if hint(ui.button("Get Ollama"), "Opens https://ollama.com/download in your browser").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab("https://ollama.com/download"));
                        }
                        if ui.add_enabled(!self.free.looking, Button::new("Look again")).clicked() {
                            self.ask_ollama();
                        }
                    });
                    return;
                }
                Some(Some(had)) => had,
            };
            let busy = self.free.copying.is_some();
            for model in &had {
                let given = self.programs.local.iter().find(|m| m.name == model.name).cloned();
                let mut on = given.is_some();
                let can = model.tools && model.most.is_none_or(|most| most >= free::LEAST);
                ui.add_enabled_ui(ready && !busy && (can || on), |ui| {
                    if look::switch(ui, &mut on, &model.name).clicked() {
                        match given.clone() {
                            Some(model) => self.take_away(model),
                            None => self.give(&model.name),
                        }
                    }
                });
                quiet(ui, match &given {
                    _ if self.free.copying.as_ref() == Some(&model.name) => "One moment".into(),
                    _ if !model.tools => format!("{}. It cannot use tools, so it cannot work as an agent.", gigabytes(model.size)),
                    _ if !can => format!("{}. It keeps too little in mind for an agent.", gigabytes(model.size)),
                    Some(given) => format!("{}. OpenCode can use it, and it keeps {} tokens in mind.", gigabytes(model.size), tokens_of(given.room)),
                    None => gigabytes(model.size),
                });
            }
            // The user may have deleted a model in Ollama.
            for model in self.programs.local.clone().into_iter().filter(|m| !had.iter().any(|h| h.name == m.name)) {
                ui.horizontal(|ui| {
                    quiet(ui, format!("{} is no longer in Ollama.", model.name));
                    if ui.add_enabled(!busy, Button::new("Forget it")).clicked() {
                        self.take_away(model);
                    }
                });
            }
            if !had.is_empty() {
                ui.add_space(6.);
                ui.label("How much it keeps in mind");
                let names = ROOMS.map(|(room, name)| (room, name));
                if let Some(room) = pick(ui, self.free.room.unwrap_or(ROOMS[1].0), &names) {
                    self.free.room = Some(room);
                }
                quiet(ui, "In tokens, for the next model that you switch on. More is better for long tasks, and needs more memory. For this, Ollama makes a second name for the model, which takes no space.");
            }
            ui.add_space(6.);
            self.get_model(ui, &had);
        });
    }

    fn get_model(&mut self, ui: &mut Ui, had: &[Had]) {
        if let Some((name, pull)) = &self.free.pull {
            let (loaded, all) = *pull.far.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let stopping = pull.stop.load(Ordering::Relaxed);
            ui.label(format!("Ollama is loading {name}"));
            look::bar(ui, loaded as f32 / all.max(1) as f32, accent());
            quiet(ui, if stopping { "Stopping".into() } else { format!("{} of {}", gigabytes(loaded), gigabytes(all)) });
            if ui.add_enabled(!stopping, Button::new("Stop")).clicked() {
                pull.stop.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return;
        }
        let card = self.free.card.flatten();
        let best = free::fitting(card);
        ui.label("Get a model");
        quiet(ui, match (card, best) {
            (Some(memory), Some(best)) => format!("Your graphics card has {} GB of memory. {} fits it best.", free::on_the_box(memory), best.name),
            _ => "Vriksh found no graphics card with 8 GB of memory or more. A model still runs, but slowly, and it needs that much free memory.".into(),
        });
        for one in PICKS.into_iter().filter(|one| !had.iter().any(|h| h.name == one.name)) {
            let words = format!("Get {} ({:.1} GB)", one.name, f64::from(one.size) / 10.);
            let button = if best == Some(one) { look::primary(&words) } else { Button::new(words) };
            if ui.add(button).clicked() {
                self.pull(one.name.into());
            }
            quiet(ui, format!("{} For a card with {} GB or more.", one.about, one.card));
        }
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 90.).max(80.);
            ui.add_sized(vec2(wide, controls::HEIGHT), controls::field(&mut self.free.typed, "Another model, by its name at ollama.com"));
            let name = self.free.typed.trim().to_owned();
            if ui.add_enabled(free::is_name(&name), Button::new("Get it")).clicked() {
                self.free.typed.clear();
                self.pull(free::whole_name(&name));
            }
        });
    }
}

/// 32,768 as "32,000".
fn tokens_of(tokens: u64) -> String {
    ROOMS.iter().find(|(room, _)| *room == tokens).map_or_else(|| format!("{},000", tokens / 1000), |(_, name)| (*name).to_owned())
}
