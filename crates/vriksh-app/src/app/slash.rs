//! The list of skills and commands that opens when a message begins with a slash.
use super::*;
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, Rect};
use vriksh_core::skills::Kept;

/// So many lines are in view at once.
const MOST: f32 = 8.5;
const ROW: f32 = 30.;
/// Between the list and the message box.
const GAP: f32 = 6.;

/// Something that can stand after the slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choice {
    pub name: String,
    pub about: String,
    /// It is in Vriksh and off in this chat. Sending a message that begins with it switches it on.
    pub off: bool,
}

/// All that this chat can call, by the same names whichever agent it has. The user's own from Vriksh come first.
pub(super) fn all(tab: &Tab, library: &[Kept]) -> Vec<Choice> {
    if tab.side.is_some() {
        return Vec::new();
    }
    let (on, off): (Vec<&Kept>, Vec<&Kept>) = library.iter().partition(|kept| tab.kit.skills.iter().any(|s| s.name == kept.name));
    let own = |kept: &Kept, off| Choice { name: kept.name.clone(), about: kept.description.clone(), off };
    let mut choices: Vec<Choice> = on.into_iter().map(|kept| own(kept, false)).collect();
    // Off ones come last. But one of theirs with the same name is no other skill.
    let theirs = tab.skills.iter().map(|skill| {
        // Claude Code takes each skill of Vriksh for a plugin of the same name.
        let name = skill.name.split_once(':').filter(|(plugin, name)| plugin == name).map_or(skill.name.as_str(), |(_, name)| name);
        Choice { name: name.to_owned(), about: skill.description.clone(), off: false }
    });
    let off = off.into_iter().filter(|_| !tab.only_talks).map(|kept| own(kept, true));
    for choice in theirs.chain(off) {
        if !choice.name.is_empty() && choices.iter().all(|c| c.name != choice.name) {
            choices.push(choice);
        }
    }
    choices
}

/// Those that fit what is typed, the best first: the name itself, names that begin with it, then names with a word that
/// begins with it, then names that have it anywhere.
fn fitting(choices: &[Choice], typed: &str) -> Vec<Choice> {
    let typed = typed.to_lowercase();
    let rank = |choice: &Choice| {
        let name = choice.name.to_lowercase();
        if name == typed {
            Some(0)
        } else if name.starts_with(&typed) {
            Some(1)
        } else if name.split(['-', '_', ':', '.']).any(|word| word.starts_with(&typed)) {
            Some(2)
        } else {
            name.contains(&typed).then_some(3)
        }
    };
    let mut fit: Vec<(i32, &Choice)> = choices.iter().filter_map(|choice| Some((rank(choice)?, choice))).collect();
    fit.sort_by_key(|(rank, _)| *rank);
    fit.into_iter().map(|(_, choice)| choice.clone()).collect()
}

/// What stands between the slash at the beginning and the place where the user writes. `None` when they write elsewhere.
fn typed<'a>(draft: &'a str, cursor: Option<usize>, choices: &[Choice]) -> Option<&'a str> {
    let word = draft.strip_prefix('/')?;
    let end = cursor.and_then(|at| draft.char_indices().nth(at)).map_or(draft.len(), |(at, _)| at);
    let typed = draft.get(1..end).filter(|typed| !typed.contains(char::is_whitespace))?;
    // Within a name that is complete there is nothing to choose.
    let whole = word.split_whitespace().next().unwrap_or_default();
    (whole == typed || word.starts_with(char::is_whitespace) || choices.iter().all(|c| c.name != whole)).then_some(typed)
}

/// What the message box needs to know of the lists above it.
#[derive(Default)]
pub(super) struct Offer<'a> {
    pub choices: &'a [Choice],
    /// What Tab would add to the name that is typed.
    pub rest: &'a str,
    /// A list is open that Tab picks from.
    pub open: bool,
}

/// What was chosen with the arrows, and for which letters. After Escape the list stays closed until the slash is gone.
#[derive(Debug, Clone, Default)]
struct State {
    typed: String,
    at: usize,
    shut: bool,
    /// When it was in view last.
    seen: u64,
    moved: bool,
}

pub(super) struct List {
    fit: Vec<Choice>,
    at: usize,
    moved: bool,
    /// The rest of the chosen name, for right after what is typed.
    pub rest: String,
}

fn key(tab: &Tab) -> egui::Id {
    composer::draft_id(tab.chat.id).with("skills")
}

/// Whether this key was pressed, alone. Nothing else gets it then.
pub(super) fn pressed(ui: &Ui, wanted: Key) -> bool {
    let mut found = false;
    ui.input_mut(|i| {
        i.events.retain(|event| {
            let hit = matches!(event, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == wanted && modifiers.is_none());
            found |= hit;
            !hit
        });
    });
    found
}

/// Puts a name in the place of what is typed, and the cursor behind it.
fn complete(ui: &Ui, tab: &mut Tab, name: &str) {
    let id = composer::draft_id(tab.chat.id);
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let cursor = state.cursor.char_range().map(|range| range.primary.index.0);
    let end = cursor.and_then(|at| tab.draft.char_indices().nth(at)).map_or(tab.draft.len(), |(at, _)| at);
    let rest = tab.draft[end..].trim_start().to_owned();
    let first = format!("/{name} ");
    tab.draft = format!("{first}{rest}");
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(first.chars().count()))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}

/// Looks at the draft and at the keys before the message box does. Returns what the list shows.
pub(super) fn look(ui: &mut Ui, tab: &mut Tab, choices: &[Choice]) -> Option<List> {
    let id = composer::draft_id(tab.chat.id);
    let now = ui.ctx().cumulative_pass_nr();
    let mut state: State = ui.data(|d| d.get_temp(key(tab))).unwrap_or_default();
    if !tab.draft.starts_with('/') || choices.is_empty() {
        if state.seen > 0 || state.shut {
            ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
        }
        return None;
    }
    // Escape takes the keyboard from the message box, which should only lose the list.
    if state.seen + 1 >= now && !state.shut && pressed(ui, Key::Escape) {
        state.shut = true;
        ui.memory_mut(|m| m.request_focus(id));
    }
    let cursor = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map(|range| range.primary.index.0);
    let typed = typed(&tab.draft, cursor, choices).map(str::to_owned);
    let fit = typed.as_ref().map(|typed| fitting(choices, typed)).unwrap_or_default();
    let open = !state.shut && !fit.is_empty() && ui.memory(|m| m.has_focus(id));
    let (Some(typed), true) = (typed, open) else {
        ui.data_mut(|d| d.insert_temp(key(tab), state));
        return None;
    };
    if state.typed != typed {
        (state.typed, state.at) = (typed.clone(), 0);
    }
    state.at = state.at.min(fit.len() - 1);
    state.moved = false;
    for (key, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, fit.len() - 1)] {
        if pressed(ui, key) {
            (state.at, state.moved) = ((state.at + step) % fit.len(), true);
        }
    }
    let chosen = &fit[state.at];
    // A name that is complete is sent with Enter, as any other message.
    if pressed(ui, Key::Tab) || chosen.name.to_lowercase() != typed.to_lowercase() && pressed(ui, Key::Enter) {
        complete(ui, tab, &chosen.name);
        ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
        return None;
    }
    state.seen = now;
    let alone = tab.draft.len() == typed.len() + 1;
    let begins = chosen.name.to_lowercase().starts_with(&typed.to_lowercase());
    let rest = if alone && begins { chosen.name.chars().skip(typed.chars().count()).collect() } else { String::new() };
    let list = List { at: state.at, moved: state.moved, rest, fit };
    ui.data_mut(|d| d.insert_temp(key(tab), state));
    Some(list)
}

/// The list itself.
pub(super) fn show(ui: &mut Ui, tab: &mut Tab, list: &List, composer: Rect) {
    let mut picked = None;
    over(ui, key(tab), composer, list.fit.len(), "Tab or Enter picks one. Esc closes the list.", |ui| {
        for (at, choice) in list.fit.iter().enumerate() {
            let r = line(ui, choice, at == list.at);
            if at == list.at && list.moved {
                r.scroll_to_me(None);
            }
            if r.clicked() {
                picked = Some(choice.name.clone());
            }
        }
    });
    if let Some(name) = picked {
        complete(ui, tab, &name);
        ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
    }
}

/// A list over the message box, or under it where there is more room.
pub(super) fn over(ui: &mut Ui, id: egui::Id, composer: Rect, count: usize, caption: &str, add: impl FnOnce(&mut Ui)) {
    let window = ui.ctx().content_rect().shrink(8.);
    let wanted = (count as f32).min(MOST) * ROW + 40.;
    let (above, below) = (composer.top() - window.top() - 40. - GAP, window.bottom() - composer.bottom() - GAP);
    let under = below >= wanted || below > above;
    let most = if under { below } else { above } - 40.;
    let (place, pivot) = if under { (composer.left_bottom() + vec2(0., GAP), egui::Align2::LEFT_TOP) } else { (composer.left_top() - vec2(0., GAP), egui::Align2::LEFT_BOTTOM) };
    let area = egui::Area::new(id.with("list")).order(egui::Order::Foreground).fixed_pos(place).pivot(pivot).constrain_to(window);
    area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(composer.width() - 2. * f32::from(ui.style().spacing.menu_margin.left) - 2.);
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical().id_salt("skills").max_height((MOST * ROW).min(most.max(2. * ROW))).overlay(ui, add);
            controls::caption(ui, caption);
        });
    });
}

/// The name, what it is for in quiet letters, and whether it is off here.
fn line(ui: &mut Ui, choice: &Choice, chosen: bool) -> egui::Response {
    let about = choice.about.split_whitespace().collect::<Vec<_>>().join(" ");
    let r = entry(ui, &format!("/{}", choice.name), &about, if choice.off { "Off here" } else { "" }, chosen);
    let about = match (choice.about.is_empty(), choice.off) {
        (true, false) => return r,
        (true, true) => OFF.to_owned(),
        (false, false) => choice.about.clone(),
        (false, true) => format!("{}\n\n{OFF}", choice.about),
    };
    hint(r, about)
}

/// One line of such a list: a name, quiet words after it, and a few more at the end.
pub(super) fn entry(ui: &mut Ui, name: &str, about: &str, end: &str, chosen: bool) -> egui::Response {
    // It does not take the keyboard, so that one can write on.
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::CLICK);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    controls::plate(ui, &r, true, chosen);
    let pad = controls::PAD;
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mut right = rect.right() - pad;
    if !end.is_empty() {
        let note = ui.painter().layout_no_wrap(end.into(), egui::TextStyle::Small.resolve(ui.style()), dim());
        right -= note.size().x;
        ui.painter().galley(pos2(right, rect.center().y - note.size().y / 2.), note, dim());
        right -= 12.;
    }
    let cut = |ui: &Ui, text: String, colour: Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, body.clone(), colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(8.));
        ui.painter().layout_job(job)
    };
    let left = rect.left() + pad;
    let name = cut(ui, name.to_owned(), ink(), right - left);
    let next = left + name.size().x + 14.;
    ui.painter().galley(pos2(left, rect.center().y - name.size().y / 2.), name, ink());
    if right - next > 60. {
        let about = cut(ui, about.to_owned(), dim(), right - next);
        ui.painter().galley(pos2(next, rect.center().y - about.size().y / 2.), about, dim());
    }
    r
}

const OFF: &str = "It is off in this chat. When you send a message that begins with it, Vriksh switches it on here.";

impl VrikshApp {
    /// A skill of Vriksh that is off here is switched on when a message calls it.
    pub(super) fn switch_on_called(&mut self, text: &str) {
        let Some(tab) = self.tabs.get(self.active).filter(|t| !t.only_talks) else { return };
        let Some((name, _)) = crate::tab::called(text) else { return };
        let item = vriksh_core::chosen::skill_item(name);
        let theirs = tab.skills.iter().any(|s| s.name == name);
        if !theirs && !tab.on.contains(&item) && self.added.skills.iter().any(|s| s.name == name) {
            self.set_item(&item, true, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(names: &[&str]) -> Vec<Choice> {
        names.iter().map(|name| Choice { name: (*name).into(), about: String::new(), off: false }).collect()
    }

    #[test]
    fn the_best_name_comes_first() {
        let all = choices(&["pre-review", "preview", "review-code", "review", "docx"]);
        let names = |typed: &str| fitting(&all, typed).into_iter().map(|c| c.name).collect::<Vec<_>>();
        assert_eq!(names("review"), ["review", "review-code", "pre-review", "preview"]);
        assert_eq!(names("VIEW"), ["pre-review", "preview", "review-code", "review"]);
        assert_eq!((names("").len(), names("src/a").len()), (5, 0));
    }

    #[test]
    fn only_the_word_after_the_first_slash_opens_the_list() {
        let all = choices(&["tidy"]);
        for (draft, cursor, wanted) in [
            ("/", None, Some("")),
            ("/ti", None, Some("ti")),
            ("/tidy", Some(5), Some("tidy")),
            // A slash that is put before words that are there already.
            ("/fix it", Some(1), Some("")),
            ("/ fix it", Some(1), Some("")),
            // The name is complete, and the user goes back into it.
            ("/tidy now", Some(3), None),
            ("/tidy now", None, None),
            ("look at /ti", None, None),
            ("", None, None),
        ] {
            assert_eq!(typed(draft, cursor, &all), wanted, "{draft} {cursor:?}");
        }
    }
}
