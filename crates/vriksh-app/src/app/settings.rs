//! The settings page. It takes the place of the whole window below the title bar: the sections at the left, and one of
//! them at the right. A new kind of setting is one more [`Section`], and a part of a page is a [`group`].

use super::*;
use crate::controls::{icon, Row};
use egui::{pos2, Popup, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Look,
    Keyboard,
    Background,
    Agents,
    Usage,
    Free,
    Memory,
    Files,
    Tools,
    Extras,
    Dictation,
    Browser,
    About,
}

impl Section {
    pub const ALL: [Self; 13] = [Self::Look, Self::Keyboard, Self::Background, Self::Agents, Self::Usage, Self::Free, Self::Memory, Self::Files, Self::Tools, Self::Extras, Self::Dictation, Self::Browser, Self::About];

    /// Its name in the list, the title of its page, and what the page is for.
    pub fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Look => ("Look", "Look of the window", "How Vriksh looks on your screen."),
            Self::Keyboard => ("Keyboard", "Keyboard and writing", "All shortcuts, and how you write a message."),
            Self::Background => ("Background", "While you do something else", "What Vriksh does when you are not looking at it."),
            Self::Agents => ("Agents", "Agents and accounts", "Who can work for you, and which account each of them uses."),
            Self::Usage => ("Usage", "What was used", "How much each agent and account has used, and when its limits begin anew."),
            Self::Free => ("Free models", "Models that cost nothing", "Work without a subscription: with free models on the internet, or with a model on your own PC."),
            Self::Memory => ("Memory", "Memory of all projects", "What agents know about you and your other projects."),
            Self::Files => ("Files", "File changes", "See what an agent changed in your project, and undo it."),
            Self::Tools => ("Tools", "Tools for all agents", "Add a tool once, and every agent can use it."),
            Self::Extras => ("Extras", "Extra tools", "What some parts of Vriksh need. Each comes with one click, and nothing is loaded before that."),
            Self::Dictation => ("Dictation", "Voice dictation", "Speak instead of typing. Your voice never leaves this PC."),
            Self::Browser => ("Browser", "Browser of the agents", "The one browser that all agents share."),
            Self::About => ("About", "About Vriksh", "Versatile Runtime Integrating Knowledge, Skills & History."),
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Look => Icon::Contrast,
            Self::Keyboard => Icon::Keyboard,
            Self::Background => Icon::Bell,
            Self::Agents => Icon::Person,
            Self::Usage => Icon::Chart,
            Self::Free => Icon::Leaf,
            Self::Memory => Icon::Book,
            Self::Files => Icon::Folder,
            Self::Tools => Icon::Blocks,
            Self::Extras => Icon::Load,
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

pub(super) fn quiet(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).color(dim())).wrap());
}

/// One of a few choices side by side. Returns the new one after a click.
pub(super) fn pick<T: Copy + PartialEq>(ui: &mut Ui, now: T, all: &[(T, &str)]) -> Option<T> {
    ui.horizontal_wrapped(|ui| {
        let button = |on: bool, name: &str| if on { look::primary(name).selected(true) } else { Button::new(name.to_owned()).selected(false) };
        all.iter().filter(|(one, name)| ui.add(button(*one == now, name)).clicked() && *one != now).map(|(one, _)| *one).last()
    })
    .inner
}

fn way(choice: &whisper::Choice) -> whisper::Way {
    if choice.exact { whisper::Way::Exact } else { whisper::Way::Quick }
}

impl VrikshApp {
    pub(super) fn open_settings(&mut self, section: Section) {
        match section {
            Section::Agents => self.look_up_accounts(),
            Section::Free => self.open_free(),
            Section::Usage => self.open_usage(),
            Section::Memory => self.open_memory(),
            Section::Tools => self.open_tools(),
            _ => {}
        }
        self.settings = Some(section);
    }

    /// What was typed and not saved stays, and is there when the page opens again.
    pub(super) fn close_settings(&mut self) {
        self.settings = None;
        self.keyboard = Default::default();
        self.stop_test();
        self.leave_shop();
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
        let in_front = self.in_front() || Popup::is_any_open(ui.ctx());
        if !in_front && ui.input(|i| i.key_pressed(Key::Escape)) {
            return self.close_settings();
        }
        let wide = list_width(all.width());
        let narrow = wide == NARROW;
        let (mut list, mut page) = (all, all);
        list.max.x = all.left() + wide;
        page.min = pos2(list.right(), all.top() + TITLE);
        ui.painter().rect_filled(list, 0., look::veil(8));
        ui.painter().vline(list.right(), list.y_range(), Stroke::new(1., look::veil(21)));
        workspace::region(ui, "settings list", list.shrink(8.), |ui| self.settings_list(ui, section, narrow));
        workspace::region(ui, "settings page", page, |ui| {
            // Each page, and each step inside one, begins at its top.
            let step = self.added.page.as_ref().filter(|_| section == Section::Tools).map(|p| (p.part as u8, p.open, p.form.is_some(), p.shop.as_ref().map(|s| s.open)));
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
        // A small window has no room for all of them.
        ScrollArea::vertical().id_salt("sections").auto_shrink([false, false]).overlay(ui, |ui| self.sections(ui, now, narrow));
    }

    fn sections(&mut self, ui: &mut Ui, now: Section, narrow: bool) {
        for section in Section::ALL {
            if section == Section::Memory && self.memory.is_none() || section == Section::Files && self.snapshots.is_none() {
                continue;
            }
            let row = Row::new(section.words().0).icon(section.icon()).chosen(section == now).fill().only_icon(narrow);
            let row = if self.unsaved_in(section) && !narrow { row.note("Not saved") } else { row };
            let row = row.show(ui);
            // It may be opened from elsewhere, or with the keyboard.
            let opened = egui::Id::unique("section in view");
            if section == now && ui.data(|d| d.get_temp(opened)) != Some(section.words().0) {
                row.scroll_to_me(None);
                ui.data_mut(|d| d.insert_temp(opened, section.words().0));
            }
            if row.has_focus() && row.gained_focus() {
                row.scroll_to_me(None);
            }
            if row.clicked() && section != now {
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
            Section::Keyboard => self.keyboard_part(ui),
            Section::Background => self.background_part(ui),
            Section::Agents => self.agents_part(ui),
            Section::Usage => self.usage_part(ui),
            Section::Free => self.free_part(ui),
            Section::Memory => self.memory_part(ui),
            Section::Files => self.files_part(ui),
            Section::Tools => self.tools_part(ui),
            Section::Extras => self.extras_part(ui),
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
        group(ui, "Light or dark", "", |ui| {
            if let Some(theme) = pick(ui, self.layout.theme(), &[(Theme::Dark, "Dark"), (Theme::Light, "Light"), (Theme::Windows, "Like Windows")]) {
                self.set_theme(theme);
            }
        });
        group(ui, "Size", "How large everything is. Ctrl and + or - change it anywhere, and Ctrl and 0 bring back 100 %.", |ui| {
            let now = self.layout.zoom();
            let steps = [(80, "80 %"), (90, "90 %"), (100, "100 %"), (110, "110 %"), (125, "125 %"), (140, "140 %"), (160, "160 %")];
            if let Some(zoom) = pick(ui, now, &steps) {
                self.set_zoom(zoom);
            }
            if !steps.iter().any(|(step, _)| *step == now) {
                quiet(ui, format!("Now it is {now} %."));
            }
        });
        group(ui, "Glass strength", "How much of your wallpaper shines through the window. Clear shows the most, and Solid shows nothing.", |ui| {
            if let Some(strength) = pick(ui, self.glass.strength, &Strength::ALL) {
                self.acts.push(Act::Strength(strength));
            }
        });
        self.letters_part(ui);
        group(ui, "Tabs", "Where your open chats stand: in the title bar, or in a column at the right that says more about each of them.", |ui| {
            if let Some(side) = pick(ui, self.layout.side_tabs(), &[(false, "At the top"), (true, "At the side")]) {
                self.set_side_tabs(side);
            }
            ui.add_space(6.);
            let mut on = self.layout.tab_key();
            let keys = |doing| self.keys_for(doing).unwrap_or("No key".into());
            let (next, before) = (keys(shortcuts::Doing::Next), keys(shortcuts::Doing::Before));
            if look::switch(ui, &mut on, &format!("{next} goes to the next tab")).clicked() {
                self.set_tab_key(on);
            }
            quiet(ui, format!("{before} goes back. Neither does anything while you are typing or speaking."));
        });
        group(ui, "Colour", "The usual window has no colour of its own. Strong contrast makes letters and lines as clear as they can be.", |ui| {
            if let Some(tint) = pick(ui, self.layout.tint(), &look::Tint::ALL) {
                self.set_tint(tint);
            }
        });
        group(ui, "Animations", "With less, panels, menus and arrows change at once, and the signs of a working agent stand still.", |ui| {
            let mut less = self.layout.less_animations();
            if look::switch(ui, &mut less, "Less animations").clicked() {
                self.set_less_animations(less);
            }
        });
    }

    fn letters_part(&mut self, ui: &mut Ui) {
        // Looked up once: the files are on the disk.
        let (texts, codes) = self.letters.get_or_insert_with(look::letters).clone();
        let (text, code) = self.layout.letters();
        let (mut text, mut code) = (text.map(str::to_owned), code.map(str::to_owned));
        let before = (text.clone(), code.clone());
        group(ui, "Letters", "Vriksh shows the fonts here that this PC has.", |ui| {
            for (about, usual, all, chosen) in [("Text", "Segoe UI, the usual one", texts, &mut text), ("Code", "Cascadia Mono, the usual one", codes, &mut code)] {
                ui.horizontal(|ui| {
                    ui.add_sized(vec2(48., controls::HEIGHT), Label::new(about).halign(Align::Min));
                    egui::ComboBox::from_id_salt(about).width(260.).height(320.).selected_text(chosen.as_deref().unwrap_or(usual)).show_ui(ui, |ui| {
                        ui.selectable_value(chosen, None, usual);
                        for name in all {
                            ui.selectable_value(chosen, Some(name.to_owned()), name);
                        }
                    });
                });
            }
        });
        if (&text, &code) != (&before.0, &before.1) {
            self.set_letters(text, code);
        }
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
        group(ui, "Long, quiet chats", "Claude Code on a plan keeps a chat ready for one hour. After that, your next message pays for reading all of it again.", |ui| {
            let mut on = self.shortens_from.is_some();
            if look::switch(ui, &mut on, "Shorten a long chat before that hour is over").clicked() {
                self.acts.push(Act::ShortenQuiet(on));
            }
            quiet(ui, "Only chats of more than 200,000 tokens. The agent goes on with a summary. The chat itself stays as it is, and a line in it says how many tokens this saves.");
        });
        if !self.versions.is_empty() {
            group(ui, "Their programs", "", |ui| {
                self.programs_part(ui);
            });
        }
    }

    fn dictation_part(&mut self, ui: &mut Ui) {
        let mut choice = self.voice.choice.clone();
        let card = whisper::has_card(self.programs.data.as_deref());
        if card {
            group(ui, "Model", "Whisper turns your words into text. Turbo is more exact. Small is quicker and needs less of your graphics card.", |ui| {
                if let Some(small) = pick(ui, choice.small, &[(false, "Whisper Turbo"), (true, "Whisper Small")]) {
                    choice.small = small;
                }
                self.dictation_ready(ui, &choice);
                if let Some(data) = self.programs.data.clone().filter(|data| whisper::got_card(data)) {
                    if hint(ui.button("Use the processor instead"), "Deletes the program for the NVIDIA card. The models stay.").clicked() {
                        if let Err(error) = whisper::leave_card(&data) {
                            self.tell_problem(format!("It could not be deleted: {error}"));
                        }
                    }
                }
            });
        } else {
            let about = "Whisper turns your words into text. Quick is right for most PCs. Exact makes fewer mistakes, above all in languages other than English, and takes about four times as long.";
            group(ui, "Model", about, |ui| {
                if self.voice.setup.is_none() {
                    if let Some(exact) = pick(ui, choice.exact, &[(false, "Quick"), (true, "Exact")]) {
                        choice.exact = exact;
                    }
                }
                self.set_up_dictation(ui, &choice);
            });
            self.set_up_card(ui);
        }
        group(ui, "Language", "Whisper finds out by itself which language you speak. If it is often wrong, choose yours.", |ui| {
            let name = |id: &Option<String>| whisper::LANGUAGES.iter().find(|(short, _)| Some(*short) == id.as_deref()).map_or("Found out by itself", |(_, name)| name);
            egui::ComboBox::from_id_salt("language").width(220.).height(320.).selected_text(name(&choice.language)).show_ui(ui, |ui| {
                ui.selectable_value(&mut choice.language, None, name(&None));
                for (short, name) in whisper::LANGUAGES {
                    ui.selectable_value(&mut choice.language, Some(short.to_owned()), name);
                }
            });
        });
        group(ui, "While you speak", "", |ui| {
            let mut live = !choice.no_live;
            if look::switch(ui, &mut live, "Show the words while I speak").clicked() {
                choice.no_live = !live;
            }
            quiet(ui, "These first words can be wrong. When you are done, the text is read more exactly.");
            if let Some(keys) = self.keys_for(shortcuts::Doing::Dictate) {
                quiet(ui, format!("{keys} begins and ends it. Or hold these keys while you speak, and let go when you are done."));
            }
        });
        group(ui, "Your own words", "Names and words that come out wrong. Write them here, with a comma between them.", |ui| {
            ui.add(controls::field(&mut choice.words, "Vriksh, Codex, Hyderabad").desired_width(f32::INFINITY));
        });
        self.aloud_part(ui);
        if choice != self.voice.choice {
            self.choose_dictation(choice);
        }
    }

    fn dictation_ready(&mut self, ui: &mut Ui, choice: &whisper::Choice) -> bool {
        let ready = whisper::engine(choice, self.programs.data.as_deref());
        match &ready {
            Ok(_) => quiet(ui, "Ready. Press the microphone in the message box to speak."),
            Err(why) => _ = ui.add(Label::new(RichText::new(why).color(amber())).wrap()),
        }
        ready.is_ok()
    }

    /// A PC without an NVIDIA card: what it needs, how far that is, and how quick it was.
    fn set_up_dictation(&mut self, ui: &mut Ui, choice: &whisper::Choice) {
        let Some(data) = self.programs.data.clone() else { return };
        let mb = extras::megabytes;
        if let Some((setup, _)) = &self.voice.setup {
            let (all, loaded) = (self.voice.setup_size.max(1), setup.loaded());
            look::bar(ui, loaded as f32 / all as f32, accent());
            quiet(ui, format!("{} of {} MB", mb(loaded), mb(all)));
            if ui.button("Stop").clicked() {
                setup.progress.stop.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return;
        }
        let missing = whisper::missing(way(choice), &data);
        if missing == 0 {
            if self.dictation_ready(ui, choice) {
                if let Some((spoken, took)) = self.voice.took {
                    quiet(ui, format!("Last time you spoke for {spoken:.0} seconds, and the text was there {took:.1} seconds after you were done."));
                }
            }
            return;
        }
        quiet(ui, "It runs on this PC and sends nothing out. How quick it is depends on your processor. After your first dictation you see it here.");
        if let Some(why) = &self.voice.setup_problem {
            ui.add(Label::new(RichText::new(why).color(amber())).wrap());
        }
        if ui.add(look::primary(&format!("Get it ({} MB)", mb(missing)))).clicked() {
            self.voice.choice = choice.clone();
            self.voice.setup_size = missing;
            self.voice.set_up(way(choice), ui.ctx());
        }
        quiet(ui, "It is Whisper from ggml-org, a free program with the MIT license, and comes from github.com and huggingface.co.");
    }

    /// This PC has an NVIDIA card, and what makes use of it is not here.
    fn set_up_card(&mut self, ui: &mut Ui) {
        let Some(data) = self.programs.data.clone().filter(|_| self.voice.setup.is_none() && whisper::card_here()) else { return };
        let size = whisper::missing(whisper::Way::Card, &data);
        group(ui, "Your NVIDIA card", "With it, the text is there at once and has fewer mistakes, also after a long recording.", |ui| {
            if ui.button(format!("Get it for the card ({:.1} GB)", size as f64 / 1e9)).clicked() {
                self.voice.setup_size = size;
                self.voice.set_up(whisper::Way::Card, ui.ctx());
            }
            quiet(ui, "It is the same Whisper, made for these cards, with its largest models. You can go back to the processor at any time.");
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
            if browsers.program.is_some() && (browsers.playwright.is_none() || browsers.node.is_none()) {
                quiet(ui, "It also needs a free tool. Vriksh asks you before it gets that.");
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
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(data.display().to_string()).color(dim())));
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
