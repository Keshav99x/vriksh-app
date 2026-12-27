//! The settings page. It takes the place of the whole window below the title bar: the sections at the left, and one of
//! them at the right. A new kind of setting is one more [`Section`], and a part of a page is a [`group`].

use super::*;
use crate::controls::{icon, Row};
use egui::{pos2, Popup, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Look,
    Agents,
    Memory,
    Files,
    Tools,
    Dictation,
    Browser,
    About,
}

impl Section {
    pub const ALL: [Self; 8] = [Self::Look, Self::Agents, Self::Memory, Self::Files, Self::Tools, Self::Dictation, Self::Browser, Self::About];

    /// Its name in the list, the title of its page, and what the page is for.
    pub fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Look => ("Look", "Look of the window", "How Vriksh looks on your screen."),
            Self::Agents => ("Agents", "Agents and accounts", "Who can work for you, and which account each of them uses."),
            Self::Memory => ("Memory", "Memory of all projects", "What agents know about you and your other projects."),
            Self::Files => ("Files", "File changes", "See what an agent changed in your project, and undo it."),
            Self::Tools => ("Tools", "Tools for all agents", "Add a tool once, and every agent can use it."),
            Self::Dictation => ("Dictation", "Voice dictation", "Speak instead of typing. Your voice never leaves this PC."),
            Self::Browser => ("Browser", "Browser of the agents", "The one browser that all agents share."),
            Self::About => ("About", "About Vriksh", "Versatile Runtime Integrating Knowledge, Skills & History."),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Look => Icon::Contrast,
            Self::Agents => Icon::Person,
            Self::Memory => Icon::Book,
            Self::Files => Icon::Folder,
            Self::Tools => Icon::Blocks,
            Self::Dictation => Icon::Microphone,
            Self::Browser => Icon::Globe,
            Self::About => Icon::About,
        }
    }
}

/// The list of sections, wide and narrow.
const LIST: f32 = 226.;
const NARROW: f32 = 58.;
/// Settings are easier to read in a column than across a wide window.
const PAGE: f32 = 720.;
const TITLE: f32 = 46.;

/// In a small window only the icons of the sections stay.
pub(super) fn list_width(window: f32) -> f32 {
    if window < 700. { NARROW } else { LIST }
}

/// Settings that belong together, in a frame with a title.
pub(super) fn group(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(look::card()).stroke(look::edge()).corner_radius(look::CARD_CORNER).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.;
        ui.label(RichText::new(title).strong());
        if !about.is_empty() {
            quiet(ui, about);
        }
        ui.add_space(2.);
        add(ui);
    });
    ui.add_space(8.);
}

fn quiet(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).color(DIM)).wrap());
}

/// One of a few choices side by side. Returns the new one after a click.
pub(super) fn pick<T: Copy + PartialEq>(ui: &mut Ui, now: T, all: &[(T, &str)]) -> Option<T> {
    ui.horizontal_wrapped(|ui| {
        let button = |on: bool, name: &str| if on { look::primary(name).selected(true) } else { Button::new(name.to_owned()).selected(false) };
        all.iter().filter(|(one, name)| ui.add(button(*one == now, name)).clicked() && *one != now).map(|(one, _)| *one).last()
    })
    .inner
}

impl VrikshApp {
    pub(super) fn open_settings(&mut self, section: Section) {
        match section {
            Section::Agents => self.look_up_accounts(),
            Section::Memory => self.open_memory(),
            Section::Tools => self.open_tools(),
            _ => {}
        }
        self.settings = Some(section);
    }

    /// What was typed and not saved stays, and is there when the page opens again.
    pub(super) fn close_settings(&mut self) {
        self.settings = None;
        self.stop_test();
    }

    /// Whether something that was typed in this section is not saved.
    fn unsaved_in(&self, section: Section) -> bool {
        match section {
            Section::Memory => self.page.as_ref().is_some_and(memory_page::Page::changed),
            Section::Tools => self.added.page.as_ref().is_some_and(|p| p.form.is_some()),
            _ => false,
        }
    }

    pub(super) fn unsaved_settings(&self) -> bool {
        Section::ALL.iter().any(|section| self.unsaved_in(*section))
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, section: Section) {
        let all = ui.ctx().content_rect();
        // A question or a menu in front of the page closes first.
        let in_front = self.modal.is_some() || self.adding.is_some() || self.renaming.is_some() || Popup::is_any_open(ui.ctx());
        if !in_front && ui.input(|i| i.key_pressed(Key::Escape)) {
            return self.close_settings();
        }
        let wide = list_width(all.width());
        let narrow = wide == NARROW;
        let (mut list, mut page) = (all, all);
        list.max.x = all.left() + wide;
        page.min = pos2(list.right(), all.top() + TITLE);
        ui.painter().rect_filled(list, 0., Color32::from_white_alpha(8));
        ui.painter().vline(list.right(), list.y_range(), Stroke::new(1., Color32::from_white_alpha(21)));
        workspace::region(ui, "settings list", list.shrink(8.), |ui| self.settings_list(ui, section, narrow));
        workspace::region(ui, "settings page", page, |ui| {
            // Each page, and each step inside one, begins at its top.
            let step = self.added.page.as_ref().filter(|_| section == Section::Tools).map(|p| (p.part as u8, p.open, p.form.is_some()));
            ScrollArea::vertical().id_salt(("settings", section.words().0, step)).auto_shrink([false, false]).overlay(ui, |ui| {
                let side = ((ui.available_width() - PAGE) / 2.).max(if narrow { 20. } else { 32. });
                let mut column = ui.available_rect_before_wrap();
                column.min.x += side;
                column.max.x -= side;
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| self.settings_part(ui, section));
            });
        });
    }

    fn settings_list(&mut self, ui: &mut Ui, now: Section, narrow: bool) {
        ui.spacing_mut().item_spacing = vec2(4., 2.);
        if Row::new("Back to chats").icon(Icon::Back).fill().only_icon(narrow).show(ui).clicked() {
            self.close_settings();
        }
        ui.add_space(10.);
        if !narrow {
            controls::caption(ui, "Settings");
        }
        for section in Section::ALL {
            if section == Section::Memory && self.memory.is_none() || section == Section::Files && self.snapshots.is_none() {
                continue;
            }
            let row = Row::new(section.words().0).icon(section.icon()).chosen(section == now).fill().only_icon(narrow);
            let row = if self.unsaved_in(section) && !narrow { row.note("Not saved") } else { row };
            if row.show(ui).clicked() && section != now {
                self.open_settings(section);
            }
        }
        // The chats cannot be seen from here.
        if let Some(at) = self.tabs.iter().position(|t| !t.asks.is_empty()) {
            ui.add_space(10.);
            let words = format!("{} has a question", self.tabs[at].agent_name());
            if Row::new(&words).icon(Icon::Alert).fill().only_icon(narrow).show(ui).clicked() {
                self.acts.push(Act::Show(at));
            }
        }
    }

    fn settings_part(&mut self, ui: &mut Ui, section: Section) {
        let (_, title, about) = section.words();
        ui.spacing_mut().item_spacing.y = 6.;
        ui.add_space(20.);
        ui.label(RichText::new(title).font(egui::FontId::new(23., look::bold())));
        quiet(ui, about);
        ui.add_space(12.);
        self.settings_problem(ui);
        match section {
            Section::Look => self.look_part(ui),
            Section::Agents => self.agents_part(ui),
            Section::Memory => self.memory_part(ui),
            Section::Files => self.files_part(ui),
            Section::Tools => self.tools_part(ui),
            Section::Dictation => self.dictation_part(ui),
            Section::Browser => self.browser_part(ui),
            Section::About => self.about_part(ui),
        }
        ui.add_space(24.);
    }

    /// The chat says it too, but it is behind this page.
    fn settings_problem(&mut self, ui: &mut Ui) {
        let place = match self.tabs.get_mut(self.active) {
            Some(tab) => &mut tab.problem,
            None => &mut self.start_problem,
        };
        let Some(problem) = place.clone() else { return };
        if notices::card(ui, look::card(), true, true, |ui| _ = ui.add(Label::new(problem).wrap())) {
            *place = None;
        }
        ui.add_space(8.);
    }

    fn look_part(&mut self, ui: &mut Ui) {
        group(ui, "Glass strength", "How much of your wallpaper shines through the window. Clear shows the most, and Solid shows nothing.", |ui| {
            if let Some(strength) = pick(ui, self.glass.strength, &Strength::ALL) {
                self.acts.push(Act::Strength(strength));
            }
        });
        group(ui, "Tabs", "Where your open chats stand: in the title bar, or in a column at the right that says more about each of them.", |ui| {
            if let Some(side) = pick(ui, self.layout.side_tabs(), &[(false, "At the top"), (true, "At the side")]) {
                self.set_side_tabs(side);
            }
            ui.add_space(6.);
            let mut on = self.layout.tab_key();
            if look::switch(ui, &mut on, "Ctrl+Tab goes to the next tab").clicked() {
                self.set_tab_key(on);
            }
            quiet(ui, "Ctrl+Shift+Tab goes back. Neither does anything while you are typing or speaking.");
        });
    }

    fn agents_part(&mut self, ui: &mut Ui) {
        group(ui, "Your agents", "Vriksh never sees a password: each agent has its own sign-in.", |ui| {
            for account in self.store.accounts.all() {
                self.account_line(ui, &account, ui.available_width(), false);
            }
            ui.add_space(4.);
            if ui.add(look::primary("Add agent")).clicked() {
                self.acts.push(Act::Add(None));
            }
        });
        group(ui, "Working style", "How all agents work for you. A chat that is open takes it with your next message. OpenCode and Grok Build take it in new chats.", |ui| {
            let short = self.programs.short_style;
            if let Some(short) = pick(ui, short, &[(false, "The agent's own way"), (true, "Short and small")]) {
                self.acts.push(Act::ShortStyle(short));
            }
            quiet(ui, if short { "Short answers in plain words, and the smallest change that does the job. It adds about 900 tokens to a chat." } else { "Vriksh does not tell agents how long to answer or how to write code." });
        });
        if !self.versions.is_empty() {
            group(ui, "Their programs", "", |ui| {
                for (kind, version) in &self.versions {
                    let tested = programs::tested(*kind);
                    let (words, colour) = if version == tested { ("tested with Vriksh".to_owned(), DIM) } else { (format!("not tested, Vriksh was tested with {tested}"), AMBER) };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{} {version}", kind.name()));
                        ui.label(RichText::new(words).color(colour));
                    });
                }
            });
        }
    }

    fn dictation_part(&mut self, ui: &mut Ui) {
        group(ui, "Model", "Whisper turns your words into text. Turbo is more exact. Small is quicker and needs less of your graphics card.", |ui| {
            let small = self.layout.small();
            if let Some(small) = pick(ui, small, &[(false, "Whisper Turbo"), (true, "Whisper Small")]) {
                self.choose_dictation(small);
            }
            match voice::ready(small) {
                Ok(()) => quiet(ui, "Ready. Press the microphone in the message box to speak."),
                Err(why) => _ = ui.add(Label::new(RichText::new(why).color(AMBER)).wrap()),
            }
        });
    }

    fn browser_part(&mut self, ui: &mut Ui) {
        group(ui, "Browser", "Agents open it by themselves when a task needs a website. You see it live in the chat and can take over at any time.", |ui| {
            let browsers = &self.programs.browsers;
            let words = match &browsers.program {
                Some(program) if program.ends_with("msedge.exe") => "It is the Microsoft Edge of this PC, with a profile of its own.",
                Some(_) => "It is the Google Chrome of this PC, with a profile of its own.",
                None => "No Edge or Chrome was found on this PC, and it needs one of them.",
            };
            quiet(ui, words);
            if browsers.program.is_some() && browsers.playwright.is_none() {
                quiet(ui, "It also needs a small free tool. Vriksh asks you before it gets that.");
            }
            if !self.tabs.is_empty() && ui.add_enabled(browsers.program.is_some(), Button::new("Open the browser")).clicked() {
                self.acts.push(Act::ShowBrowser(true));
            }
        });
        group(ui, "Sign-ins", "It stays signed in to websites until you forget them here. Your own browser is not touched.", |ui| {
            if ui.button("Forget its sign-ins").clicked() {
                self.acts.push(Act::AskClearBrowser);
            }
        });
    }

    fn about_part(&mut self, ui: &mut Ui) {
        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        group(ui, &version, "", |ui| {
            if self.own.as_deref().is_some_and(crate::update::waits) {
                quiet(ui, "A newer version is ready. It is taken at the next start.");
                if ui.add(look::primary("Restart")).clicked() {
                    self.acts.push(Act::Restart);
                }
            } else if self.may_update() {
                self.updates.part(ui, &mut self.acts);
            } else {
                quiet(ui, "No newer version waits on this PC.");
            }
        });
        group(ui, "License and privacy", "Vriksh is free and open source, under the MIT license. It has no server of its own and collects nothing.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, page) in [("Privacy", "blob/main/PRIVACY.md"), ("License", "blob/main/LICENSE"), ("Parts made by others", "blob/main/THIRD-PARTY.md"), ("Code on GitHub", "")] {
                    if ui.button(name).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{}/{page}", crate::release::HOME)));
                    }
                }
            });
        });
        if let Some(data) = self.programs.data.clone() {
            group(ui, "Your data", "Where Vriksh keeps your chats, your settings and the agents' own folders.", |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Open folder").clicked() {
                            if let Err(error) = programs::open(&data) {
                                self.tell_problem(format!("The folder could not be opened: {error}"));
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(data.display().to_string()).color(DIM)));
                    });
                });
            });
        }
    }

    pub(super) fn window_buttons(ui: &mut Ui, max: bool) {
        if icon(ui, Icon::Close, "Close window").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close)
        }
        let (size, label) = if max { (Icon::Restore, "Restore") } else { (Icon::Maximise, "Maximise") };
        if icon(ui, size, label).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max))
        }
        if icon(ui, Icon::Minimise, "Minimise").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true))
        }
    }
}
