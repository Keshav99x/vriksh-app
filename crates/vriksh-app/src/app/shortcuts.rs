//! The keys that do something anywhere in the window. Each of them can be changed in the settings, under Keyboard.

use super::*;
use std::collections::BTreeMap;

/// Something that can be done with keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Doing {
    Menu,
    New,
    Close,
    Reopen,
    Next,
    Before,
    Search,
    Find,
    Write,
    Aside,
    Stop,
    Dictate,
    Read,
    Chats,
    Side,
    Terminal,
    Settings,
    Keys,
}

/// All of them: the name that is saved, what it does, and its usual keys.
const ALL: [(Doing, &str, &str, &str); 18] = [
    (Doing::Menu, "menu", "Find anything and do anything", "Ctrl+K"),
    (Doing::New, "new", "New chat", "Ctrl+N"),
    (Doing::Close, "close", "Close this chat", "Ctrl+W"),
    (Doing::Reopen, "reopen", "Open the chat that was closed last", "Ctrl+Shift+T"),
    (Doing::Next, "next", "Next tab", "Ctrl+Tab"),
    (Doing::Before, "before", "The tab before", "Ctrl+Shift+Tab"),
    (Doing::Search, "search", "Search in all chats", "Ctrl+Shift+F"),
    (Doing::Find, "find", "Find in this chat", "Ctrl+F"),
    (Doing::Write, "write", "Go to the message box", "Ctrl+L"),
    (Doing::Aside, "aside", "Put the message aside, or take it back", "Ctrl+S"),
    (Doing::Stop, "stop", "Stop the agent", "Ctrl+Period"),
    (Doing::Dictate, "dictate", "Dictate: press twice, or hold it while you speak", "Ctrl+D"),
    (Doing::Read, "read", "Read the last reply aloud, or stop", "Ctrl+Shift+R"),
    (Doing::Chats, "chats", "Show or hide the list of chats", "Ctrl+B"),
    (Doing::Side, "side", "Open or close the side chat", "Ctrl+J"),
    (Doing::Terminal, "terminal", "Open or close the terminal", "Ctrl+Backtick"),
    (Doing::Settings, "settings", "Settings", "Ctrl+Comma"),
    (Doing::Keys, "keys", "All shortcuts", "Ctrl+Slash"),
];

/// Keys that stay as they are, for the list.
pub(super) const FIXED: [(&str, &str); 10] = [
    ("Enter", "Send, or put in line while the agent works"),
    ("Ctrl+Enter", "Send now, while the agent works"),
    ("Shift+Enter", "A new line"),
    ("Up", "In an empty message box: your earlier messages"),
    ("@", "Ask another agent, or name a file or a chat"),
    ("/", "Skills and commands, at the beginning of a message"),
    ("Ctrl+1 to Ctrl+9", "Go to that tab"),
    ("Ctrl+Shift+V", "Paste a long text as it is, not as a file"),
    ("Ctrl and + - 0", "Larger, smaller, and 100 %"),
    ("Esc", "Close what is in front"),
];

impl Doing {
    pub fn all() -> impl Iterator<Item = Self> {
        ALL.iter().map(|one| one.0)
    }
    fn line(self) -> &'static (Self, &'static str, &'static str, &'static str) {
        ALL.iter().find(|one| one.0 == self).unwrap_or(&ALL[0])
    }
    fn saved_as(self) -> &'static str {
        self.line().1
    }
    pub fn words(self) -> &'static str {
        self.line().2
    }
}

/// Keys that are pressed together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: Key,
}

impl Keys {
    pub fn read(text: &str) -> Option<Self> {
        let mut keys = Self { ctrl: false, alt: false, shift: false, key: Key::Escape };
        let mut parts: Vec<&str> = text.split('+').collect();
        keys.key = Key::from_name(parts.pop()?)?;
        for part in parts {
            *(match part {
                "Ctrl" => &mut keys.ctrl,
                "Alt" => &mut keys.alt,
                "Shift" => &mut keys.shift,
                _ => return None,
            }) = true;
        }
        Some(keys)
    }

    fn with(self, key: &str) -> String {
        let held = [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        held.iter().filter(|one| one.0).map(|one| one.1).chain([key]).collect()
    }

    fn save(self) -> String {
        self.with(self.key.name())
    }

    /// As it stands on the keyboard.
    pub fn show(self) -> String {
        self.with(match self.key {
            Key::Period => ".",
            Key::Comma => ",",
            Key::Slash => "/",
            Key::Backslash => "\\",
            Key::Backtick => "`",
            Key::Semicolon => ";",
            Key::Quote => "'",
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            key => key.name(),
        })
    }

    pub fn has(self, key: Key) -> bool {
        self.key == key
    }

    fn is(self, key: Key, held: Modifiers) -> bool {
        self.key == key && self.ctrl == (held.ctrl || held.command) && self.alt == held.alt && self.shift == held.shift
    }

    /// Whether they were pressed, and nothing beside them. Nothing else gets them then. `again` counts also while they are held.
    pub fn take(self, ctx: &egui::Context, again: bool) -> bool {
        let mut found = false;
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = event else { return true };
                let hit = self.is(*key, *modifiers);
                found |= hit && (again || !repeat);
                !hit
            });
        });
        found
    }

    /// Why these cannot be chosen, if they mean something already or would get in the way of writing.
    fn refused(self) -> Option<&'static str> {
        let function = self.key.name().strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
        if !self.ctrl && !self.alt && !function {
            return Some("Hold Ctrl or Alt with it, or take one of the keys F1 to F35. All others are for writing.");
        }
        let alone = self.ctrl && !self.alt && !self.shift;
        let shifted = self.ctrl && !self.alt && self.shift;
        let writes = matches!(self.key, Key::A | Key::C | Key::V | Key::X | Key::Y | Key::Z | Key::Enter | Key::Backspace | Key::Delete | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End);
        if (alone && writes) || (shifted && matches!(self.key, Key::Z | Key::V | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End)) || (self.alt && !self.ctrl && self.key == Key::F4) {
            return Some("These keys are for writing, or belong to Windows.");
        }
        if self.ctrl && !self.alt && matches!(self.key, Key::Plus | Key::Minus | Key::Equals | Key::Num0) {
            return Some("These keys make everything larger or smaller.");
        }
        if alone && matches!(self.key, Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9) {
            return Some("These keys go to a tab.");
        }
        None
    }
}

/// What the user has changed: the saved name, and the keys, or nothing for none.
pub type Changed = BTreeMap<String, String>;

/// The keys of something, if it has any.
pub(super) fn keys_of(changed: &Changed, doing: Doing) -> Option<Keys> {
    let (_, name, _, usual) = doing.line();
    Keys::read(changed.get(*name).map_or(*usual, String::as_str))
}

/// What the page with the list needs while it is open.
#[derive(Default)]
pub(super) struct Page {
    /// The next keys are for this.
    waits: Option<Doing>,
    problem: Option<(Doing, String)>,
}

impl VrikshApp {
    /// The keys for something, for a hint or a menu.
    pub(super) fn keys_for(&self, doing: Doing) -> Option<String> {
        keys_of(self.layout.keys(), doing).map(Keys::show)
    }

    /// Whether the keys for this were pressed. Nothing else gets them then.
    pub(super) fn pressed(&self, ctx: &egui::Context, doing: Doing, again: bool) -> bool {
        keys_of(self.layout.keys(), doing).is_some_and(|keys| keys.take(ctx, again))
    }

    /// Something stands in front of the chats and has the keyboard.
    pub(super) fn in_front(&self) -> bool {
        self.modal.is_some() || self.points.is_some() || self.adding.is_some() || self.renaming.is_some() || self.saving.is_some() || self.menu.is_some()
    }

    /// The terminal and a web page beside the chat have a use of their own for most keys.
    pub(super) fn others_keys(&self, ctx: &egui::Context) -> bool {
        self.layout.beside() && self.beside.part != beside::Part::Side && ctx.memory(|m| m.focused()).is_some_and(|id| ctx.data(|d| d.get_temp::<egui::Id>(searching::own_keys())) == Some(id))
    }

    /// Looks for all shortcuts that have no better place, before anything is drawn.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.keyboard.waits.is_some() && self.settings == Some(settings::Section::Keyboard) {
            return self.take_keys(ctx);
        }
        self.hold_to_talk(ctx);
        if self.in_front() || !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) {
            return;
        }
        let theirs = self.others_keys(ctx);
        if self.settings.is_none() && self.pressed(ctx, Doing::Terminal, false) {
            self.do_it(Doing::Terminal, ctx);
        }
        if theirs {
            return;
        }
        for doing in [Doing::Menu, Doing::New, Doing::Settings, Doing::Keys] {
            if self.pressed(ctx, doing, false) {
                self.do_it(doing, ctx);
            }
        }
        if self.settings.is_some() {
            return;
        }
        for doing in [Doing::Close, Doing::Reopen, Doing::Search, Doing::Write, Doing::Aside, Doing::Stop, Doing::Dictate, Doing::Read, Doing::Chats, Doing::Side] {
            if self.pressed(ctx, doing, false) {
                self.do_it(doing, ctx);
            }
        }
        for (at, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
            if (Keys { ctrl: true, alt: false, shift: false, key }).take(ctx, false) && at < self.tabs.len() {
                self.acts.push(Act::Show(at));
                self.writes_next = true;
            }
        }
    }

    /// Does what the keys, or a line of the menu, stand for.
    pub(super) fn do_it(&mut self, doing: Doing, ctx: &egui::Context) {
        let chat = self.tabs.get(self.active).map(|t| t.chat.id);
        // These need the chats in view.
        if self.settings.is_some() && !matches!(doing, Doing::Menu | Doing::New | Doing::Settings | Doing::Keys) {
            self.close_settings();
        }
        match doing {
            Doing::Menu => self.open_menu(),
            Doing::New => {
                self.acts.push(Act::New);
                self.writes_next = true;
            }
            Doing::Close => self.acts.extend(chat.map(Act::CloseTab)),
            Doing::Reopen => {
                let back = self.closed.iter().rposition(|id| self.saved.iter().any(|c| c.id == *id) && self.tabs.iter().all(|t| t.chat.id != *id));
                if let Some(at) = back {
                    self.acts.push(Act::Reopen(self.closed[at]));
                    self.closed.truncate(at);
                    self.writes_next = true;
                }
            }
            Doing::Next | Doing::Before => self.turn(doing == Doing::Before),
            Doing::Search => {
                self.layout.search();
                self.persist();
            }
            Doing::Find => self.open_find(),
            Doing::Write => self.beside.focus = chat,
            Doing::Aside => self.aside(),
            Doing::Stop => {
                if self.tabs.get(self.active).is_some_and(|t| t.busy) {
                    self.acts.push(Act::Stop);
                }
            }
            Doing::Dictate => self.dictate(ctx),
            Doing::Read => self.read_last(),
            Doing::Chats => {
                self.layout.turn_list();
                self.persist();
            }
            Doing::Side => {
                let shown = self.layout.beside() && self.beside.part == beside::Part::Side;
                self.acts.push(if shown { Act::ShowSide(false) } else { Act::ShowPart(beside::Part::Side) });
            }
            Doing::Terminal => {
                let shown = self.layout.beside() && self.beside.part == beside::Part::Terminal && self.browsing.big.is_none();
                self.acts.push(if shown { Act::ShowSide(false) } else { Act::ShowPart(beside::Part::Terminal) });
            }
            Doing::Settings if self.settings.is_some() => self.close_settings(),
            Doing::Settings => self.acts.push(Act::Settings(settings::Section::Look)),
            Doing::Keys => self.acts.push(Act::Settings(settings::Section::Keyboard)),
        }
    }

    /// The next keys are the new ones for a line of the list.
    fn take_keys(&mut self, ctx: &egui::Context) {
        let Some(doing) = self.keyboard.waits else { return };
        let mut taken = None;
        ctx.input_mut(|i| {
            i.events.retain(|event| match event {
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    taken = Some(Keys { ctrl: modifiers.ctrl || modifiers.command, alt: modifiers.alt, shift: modifiers.shift, key: *key });
                    false
                }
                // These come in place of the keys that they stand for.
                egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) | egui::Event::Text(_) => false,
                _ => true,
            });
        });
        let Some(keys) = taken else { return };
        if keys.key == Key::Escape {
            self.keyboard.waits = None;
            return;
        }
        let changed = self.layout.keys();
        let other = Doing::all().find(|other| *other != doing && keys_of(changed, *other) == Some(keys));
        let why = keys.refused().map(str::to_owned).or(other.map(|other| format!("{} are taken: \u{201c}{}\u{201d}. Change or remove those first.", keys.show(), other.words())));
        self.keyboard.problem = why.map(|why| (doing, why));
        if self.keyboard.problem.is_none() {
            self.keyboard.waits = None;
            self.set_keys(doing, Some(keys));
        }
    }

    fn set_keys(&mut self, doing: Doing, keys: Option<Keys>) {
        let mut changed = self.layout.keys().clone();
        let usual = doing.line().3;
        if keys.is_some() && keys == Keys::read(usual) {
            changed.remove(doing.saved_as());
        } else {
            changed.insert(doing.saved_as().to_owned(), keys.map(Keys::save).unwrap_or_default());
        }
        self.layout.set_keys(changed);
        self.persist();
    }

    /// The page in the settings.
    pub(super) fn keyboard_part(&mut self, ui: &mut Ui) {
        let changed = self.layout.keys().clone();
        settings::group(ui, "Shortcuts", "Click the keys at the right to change them.", |ui| {
            for doing in Doing::all() {
                let own = changed.contains_key(doing.saved_as());
                let keys = keys_of(&changed, doing);
                let waits = self.keyboard.waits == Some(doing);
                ui.push_id(doing.saved_as(), |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let words = if waits { "Press the new keys".into() } else { keys.map_or("None".into(), Keys::show) };
                            let button = if waits { look::primary(&words) } else { Button::new(&words) };
                            let r = ui.add(button);
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {words}", doing.words())));
                            if r.clicked() {
                                self.keyboard.waits = (!waits).then_some(doing);
                                self.keyboard.problem = None;
                            }
                            if waits && keys.is_some() && ui.add(controls::quiet("Remove")).clicked() {
                                self.keyboard.waits = None;
                                self.set_keys(doing, None);
                            }
                            if own && !waits && hint(ui.add(controls::quiet("Reset")), "Back to the usual keys").clicked() {
                                // Something else may have them by now.
                                let usual = Keys::read(doing.line().3);
                                let taken = Doing::all().find(|other| *other != doing && usual.is_some() && keys_of(&changed, *other) == usual);
                                self.keyboard.problem = taken.map(|other| (doing, format!("The usual keys are taken: \u{201c}{}\u{201d}.", other.words())));
                                if taken.is_none() {
                                    self.set_keys(doing, usual);
                                }
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                controls::cut(ui, RichText::new(doing.words()));
                            });
                        });
                    });
                    if let Some((_, why)) = self.keyboard.problem.as_ref().filter(|(at, _)| *at == doing) {
                        ui.add(Label::new(RichText::new(why).color(amber())).wrap());
                    }
                });
            }
            if !changed.is_empty() {
                ui.add_space(4.);
                if ui.button("Bring all usual keys back").clicked() {
                    self.keyboard = Page::default();
                    self.layout.set_keys(Changed::new());
                    self.persist();
                }
            }
            if !self.layout.tab_key() {
                settings::quiet(ui, "The two for tabs do nothing now, because they are switched off under Look.");
            }
        });
        settings::group(ui, "Always the same", "While you are in the terminal or in a web page beside the chat, that one gets the keys.", |ui| {
            for (keys, words) in FIXED {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(keys).color(dim())));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(words)));
                    });
                });
            }
        });
        settings::group(ui, "Long texts", "", |ui| {
            let mut on = self.layout.pastes_files();
            if look::switch(ui, &mut on, "A very long paste becomes a file").clicked() {
                self.layout.set_pastes_files(on);
                self.persist();
            }
            settings::quiet(ui, "From 10,000 characters on. Your message then names the file, and the agent reads what it needs of it.");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_usual_keys_can_be_read_and_none_is_there_twice() {
        let mut seen: Vec<Keys> = Vec::new();
        for (doing, _, _, usual) in ALL {
            let keys = Keys::read(usual).unwrap_or_else(|| panic!("{usual}"));
            assert!(!seen.contains(&keys), "{usual}");
            assert_eq!(keys.refused(), None, "{doing:?}");
            assert_eq!(Keys::read(&keys.save()), Some(keys));
            seen.push(keys);
        }
    }

    #[test]
    fn keys_for_writing_are_refused() {
        for bad in ["A", "Shift+B", "Ctrl+C", "Ctrl+V", "Ctrl+Z", "Ctrl+Enter", "Ctrl+0", "Ctrl+3", "Alt+F4", "Enter"] {
            assert!(Keys::read(bad).unwrap().refused().is_some(), "{bad}");
        }
        for good in ["F5", "Ctrl+Shift+C", "Alt+N", "Ctrl+Alt+M"] {
            assert_eq!(Keys::read(good).unwrap().refused(), None, "{good}");
        }
    }

    #[test]
    fn what_was_changed_counts() {
        let mut changed = Changed::new();
        assert_eq!(keys_of(&changed, Doing::Menu).unwrap().show(), "Ctrl+K");
        assert_eq!(keys_of(&changed, Doing::Stop).unwrap().show(), "Ctrl+.");
        changed.insert("menu".into(), "Ctrl+Shift+P".into());
        changed.insert("new".into(), String::new());
        assert_eq!(keys_of(&changed, Doing::Menu).unwrap().show(), "Ctrl+Shift+P");
        assert_eq!(keys_of(&changed, Doing::New), None);
    }
}
