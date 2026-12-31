//! What helps while a message is written: earlier messages come back with the arrow up, a message can be put aside for later, and
//! a very long paste becomes a file.

use super::*;
use crate::tab::Quote;
use egui::Rect;
use serde::{Deserialize, Serialize};

/// A paste with more characters becomes a file.
const LONG: usize = 10_000;
/// The name of the saved setting.
const ASIDES: &str = "put aside";
const ROW: f32 = 28.;

/// A message that the user put aside to send it later.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Aside {
    pub id: u64,
    /// The chat that it was written in.
    pub chat: i64,
    text: String,
    #[serde(default)]
    images: Vec<PathBuf>,
    #[serde(default)]
    quote: Option<String>,
}

impl Aside {
    /// What tells it from others, in one line.
    pub fn words(&self) -> String {
        let words = [self.text.trim(), self.quote.as_deref().unwrap_or_default(), "Picture"].into_iter().find(|words| !words.is_empty()).unwrap_or_default();
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

pub(super) fn asides(store: &Store) -> Vec<Aside> {
    store.setting(ASIDES).ok().flatten().and_then(|saved| serde_json::from_str(&saved).ok()).unwrap_or_default()
}

fn has_words(tab: &Tab) -> bool {
    !tab.draft.trim().is_empty() || !tab.images.is_empty() || tab.quote.is_some()
}

impl VrikshApp {
    fn keep_asides(&mut self) {
        let saved = serde_json::to_string(&self.asides).unwrap_or_default();
        if let Err(error) = self.store.set_setting(ASIDES, &saved) {
            self.tell_problem(format!("The message that is put aside could not be saved: {error}"));
        }
    }

    /// Puts the message in the box aside. If the box is empty, the last one of this chat comes back.
    pub(super) fn aside(&mut self) {
        let ctx = self.ctx.clone();
        if self.writes_beside(&ctx).is_some() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else { return };
        if has_words(tab) {
            self.put_aside();
        } else if let Some(id) = self.asides.iter().rfind(|one| one.chat == tab.chat.id).map(|one| one.id) {
            self.take_back(id, &ctx);
        }
        self.beside.focus = self.tabs.get(self.active).map(|t| t.chat.id);
    }

    pub(super) fn put_aside(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active).filter(|t| has_words(t)) else { return };
        let id = self.asides.iter().map(|one| one.id).max().unwrap_or(0) + 1;
        let quote = tab.quote.take().map(|quote| quote.text);
        self.asides.push(Aside { id, chat: tab.chat.id, text: std::mem::take(&mut tab.draft), images: std::mem::take(&mut tab.images), quote });
        // First the copy that is put aside, so that nothing is lost in between.
        self.keep_asides();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.keep_unsent(&self.store, true);
        }
    }

    /// Puts it into the message box of the chat on screen. What is there now is put aside in its place.
    pub(super) fn take_back(&mut self, id: u64, ctx: &egui::Context) {
        if self.tabs.is_empty() || !self.asides.iter().any(|one| one.id == id) {
            return;
        }
        self.put_aside();
        let Some(at) = self.asides.iter().position(|one| one.id == id) else { return };
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let one = self.asides.remove(at);
        tab.draft = one.text;
        tab.images = one.images.into_iter().filter(|path| path.is_file()).collect();
        tab.quote = one.quote.map(|text| Quote { text, at: None });
        tab.keep_unsent(&self.store, true);
        composer::cursor_to_end(ctx, tab);
        self.keep_asides();
    }

    pub(super) fn drop_aside(&mut self, id: u64) {
        self.asides.retain(|one| one.id != id);
        self.keep_asides();
    }

    /// The chat is deleted, and what was written in it goes too.
    pub(super) fn forget_asides(&mut self, chat: i64) {
        if self.asides.iter().any(|one| one.chat == chat) {
            self.asides.retain(|one| one.chat != chat);
            self.keep_asides();
        }
    }

    /// A very long text that is pasted into the message box becomes a file, unless Shift is held or the user does not want that.
    pub(super) fn long_paste(&mut self, ctx: &egui::Context) {
        // Windows itself has no use for these keys, so the text is asked for.
        if shortcuts::Keys::read("Ctrl+Shift+V").is_some_and(|keys| keys.take(ctx, false)) {
            self.pastes_whole = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) || std::mem::take(&mut self.pastes_whole) || !self.layout.pastes_files() {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active).filter(|t| !t.only_talks && ctx.memory(|m| m.has_focus(composer::draft_id(t.chat.id)))) else { return };
        let programs = &self.programs;
        ctx.input_mut(|i| {
            i.events.retain(|event| match event {
                // If it cannot be written, it goes into the message as before.
                egui::Event::Paste(text) if text.chars().nth(LONG).is_some() => tab.add_paste(programs, text).is_err(),
                _ => true,
            });
        });
        composer::cursor_to_end(ctx, tab);
    }
}

/// The arrow up in an empty box brings the user's earlier messages back, one after the other, and the arrow down goes forth again.
pub(super) fn recall(ui: &Ui, tab: &mut Tab) {
    let id = composer::draft_id(tab.chat.id);
    // With Shift they select, and with Ctrl they jump.
    let pressed = |wanted| ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == wanted && modifiers.is_none())));
    if !(pressed(Key::ArrowUp) || pressed(Key::ArrowDown)) || !ui.memory(|m| m.has_focus(id)) || egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    // In a message with several lines the arrows also move the cursor. Only from its end they go on.
    let cursor = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map(|range| (range.primary.index.0, range.is_empty()));
    if !tab.draft.is_empty() && cursor != Some((tab.draft.chars().count(), true)) {
        return;
    }
    for (key, back) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
        if pressed(key) && tab.recall(back) {
            slash::pressed(ui, key);
            composer::cursor_to_end(ui.ctx(), tab);
        }
    }
}

/// What was put aside in this chat, above the message box.
pub(super) fn lines(ui: &mut Ui, all: &[Aside], chat: i64, acts: &mut Vec<Act>) {
    if !all.iter().any(|one| one.chat == chat) {
        return;
    }
    Frame::new().fill(look::raised()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical().id_salt("put aside").max_height(3.5 * ROW).overlay(ui, |ui| {
            for one in all.iter().filter(|one| one.chat == chat) {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("aside", one.id)).max_rect(row).layout(Layout::right_to_left(Align::Center)));
                ui.spacing_mut().item_spacing.x = 2.;
                let (place, _): (Rect, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                if controls::small_icon(&mut ui, place, Icon::Close, "Delete this message", false, true).clicked() {
                    acts.push(Act::DropAside(one.id));
                }
                if hint(ui.add(controls::quiet("Take back")), "Puts it into the message box").clicked() {
                    acts.push(Act::TakeBack(one.id));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.add(Label::new(RichText::new("Put aside").small().color(dim())).selectable(false));
                    let r = ui.add(Label::new(RichText::new(one.words()).color(ink())).truncate().selectable(false).show_tooltip_when_elided(false));
                    hint(r, first_line(&one.text, 400));
                });
            }
        });
    });
}
