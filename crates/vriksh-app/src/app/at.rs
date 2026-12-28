//! An agent is called into a message with an @ and its name.
use super::*;

/// The agents that fit what is being written after an @ at the end, and where that begins.
fn fitting(tab: &Tab, all: &[Account]) -> Option<(usize, Vec<Account>)> {
    let at = tab.draft.rfind('@').filter(|at| tab.draft[..*at].chars().next_back().is_none_or(char::is_whitespace))?;
    let typed = tab.draft[at + 1..].to_lowercase();
    let fit: Vec<Account> = all.iter().filter(|a| a.id != tab.chat.account && a.name.to_lowercase().starts_with(&typed)).cloned().collect();
    (!fit.is_empty()).then_some((at, fit))
}

/// The agents to choose from, above the message box. Tab or Enter takes the first one.
pub(super) fn choices(ui: &mut Ui, tab: &mut Tab, all: &[Account]) {
    if tab.side.is_some() || tab.only_talks || tab.chat.project.is_empty() {
        return;
    }
    let id = composer::draft_id(tab.chat.id);
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some((at, fit)) = fitting(tab, all) else { return };
    let mut chosen = None;
    look::pane(ui, look::card(), Margin::symmetric(14, 8), false, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Ask for help").color(dim()));
            for account in &fit {
                // The words keep the focus, so that one can write on.
                let r = ui.add(egui::Button::new(&account.name).sense(Sense::CLICK));
                if hint(r, "It does its part in this chat with its own limit, and gives its answer to the agent here.").clicked() {
                    chosen = Some(account.name.clone());
                }
            }
        });
    });
    let key = |ui: &Ui| ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter));
    if chosen.is_none() && key(ui) {
        chosen = Some(fit[0].name.clone());
    }
    if let Some(name) = chosen {
        tab.draft.replace_range(at.., &format!("@{name} "));
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(tab.draft.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
}
