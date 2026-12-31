//! The files that a turn changed, below its last message: closed one line, and open each file with its lines.
use super::*;
use crate::tab::files::{count, Files};
use vriksh_core::snapshots::{Change, Line, Sign};

/// More files than this are only counted.
const MOST: usize = 100;

/// What the user wants with the files of a message. Without a number it is about all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Open,
    Look(i64),
    Undo(Option<i64>),
    Redo(Option<i64>),
}

fn link(ui: &mut Ui, words: &str, label: &str, about: &str) -> bool {
    let r = ui.add(controls::quiet(RichText::new(words).color(dim()).underline()));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    hint(r, about).clicked()
}

pub(super) fn show(ui: &mut Ui, files: &Files, at: usize, acts: &mut Vec<Act>) {
    let (mut wish, mut comment) = (None, None);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (words, count) = (files.words(), files.count());
        if fold::line(ui, &words, &[(&words, dim()), (&count, dim())], files.open, false).clicked() {
            wish = Some(Wish::Open);
        }
        if files.changes.shared {
            // Nobody can say which of them are from this chat.
        } else if files.left(false) > 0 {
            if link(ui, "Undo", "Undo all", "Makes these files what they were before this reply. You can put the changes back.") {
                wish = Some(Wish::Undo(None));
            }
        } else if files.left(true) > 0 && link(ui, "Put back", "Put all back", "Brings the changes of this reply back.") {
            wish = Some(Wish::Redo(None));
        }
    });
    if files.open {
        Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::same(4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for change in files.changes.all.iter().take(MOST) {
                ui.push_id(change.id, |ui| wish = file(ui, files, change, &mut comment).or(wish));
            }
            let more = files.changes.all.len().saturating_sub(MOST);
            let more = if more > 0 { format!("{more} more files are not listed here. ") } else { String::new() };
            let shared = if files.changes.shared { "Another chat worked in this folder at the same time, so some of these may be from there. That is why you can only undo single files. " } else { "" };
            let about = format!("{more}{shared}What you changed yourself while the agent worked is in the list too. Files that Git ignores and folders such as node_modules are not. Undo does not take back Git commits.");
            Frame::new().inner_margin(Margin { left: 12, right: 12, top: 6, bottom: 8 }).show(ui, |ui| ui.add(Label::new(RichText::new(about).small().color(dim())).wrap()));
        });
    }
    acts.extend(wish.map(|wish| Act::Files(at, wish)));
    acts.extend(comment.map(Act::DraftComment));
}

/// Review the changed lines and put a line reference into the chat draft.
pub(super) fn lines(ui: &mut Ui, lines: &crate::tab::files::Lines, path: &str, version: Option<&str>, comment: &mut Option<String>) {
    let (lines, more) = match lines.as_ref() {
        Ok(result) => result,
        Err(why) => {
            ui.add(Label::new(RichText::new(why).color(dim())).wrap());
            return;
        }
    };
    let id = ui.scope_id().with(("side by side diff", path, version));
    let mut split = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(!split, "Unified").clicked() { split = false; }
        if ui.selectable_label(split, "Side by side").clicked() { split = true; }
    });
    ui.data_mut(|d| d.insert_temp(id, split));
    if split {
        ui.columns(2, |cols| {
            cols[0].label(RichText::new("Before").small().color(dim()));
            cols[1].label(RichText::new("After").small().color(dim()));
        });
    }
    let mut at = 0;
    while at < lines.len() {
        let line = &lines[at];
        if line.sign == Sign::Gap {
            ui.label(RichText::new("…").color(dim()));
            at += 1;
        } else if !split {
            let (number, side) = if line.after.is_some() { (line.after, "after") } else { (line.before, "before") };
            diff_line(ui, Some((line, number, side)), path, version, comment);
            at += 1;
        } else if line.sign == Sign::Same {
            pair(ui, Some(line), Some(line), path, version, comment);
            at += 1;
        } else {
            let end = at + lines[at..].iter().take_while(|line| matches!(line.sign, Sign::Added | Sign::Removed)).count();
            let mut old = lines[at..end].iter().filter(|line| line.sign == Sign::Removed);
            let mut new = lines[at..end].iter().filter(|line| line.sign == Sign::Added);
            loop {
                let (old, new) = (old.next(), new.next());
                if old.is_none() && new.is_none() { break; }
                pair(ui, old, new, path, version, comment);
            }
            at = end;
        }
    }
    if *more > 0 {
        ui.label(RichText::new(format!("{more} more lines")).small().color(dim()));
    }
}

fn pair(ui: &mut Ui, old: Option<&Line>, new: Option<&Line>, path: &str, version: Option<&str>, comment: &mut Option<String>) {
    ui.columns(2, |cols| {
        diff_line(&mut cols[0], old.map(|line| (line, line.before, "before")), path, version, comment);
        diff_line(&mut cols[1], new.map(|line| (line, line.after, "after")), path, version, comment);
    });
}

fn diff_line(ui: &mut Ui, row: Option<(&Line, Option<usize>, &str)>, path: &str, version: Option<&str>, comment: &mut Option<String>) {
    let Some((line, number, side)) = row else { return };
    let (sign, colour) = diff_style(line.sign);
    let fill = if matches!(line.sign, Sign::Added | Sign::Removed) { colour.gamma_multiply(0.12) } else { Color32::TRANSPARENT };
    Frame::new().fill(fill).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 20.;
            if let (Some(number), Some(version)) = (number, version) {
                let r = ui.add(controls::quiet(RichText::new(number.to_string()).monospace().color(colour)));
                let label = format!("Comment on {side} line {number}");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
                if hint(r, &label).clicked() {
                    *comment = Some(format!("Comment on {path}:{number} ({side} · {version})\n"));
                }
            }
            if let (Some(number), None) = (number, version) { ui.label(RichText::new(number.to_string()).monospace().color(colour)); }
            ui.add(Label::new(RichText::new(format!("{sign} {}", line.text)).monospace().color(colour)).wrap().selectable(true));
        });
    });
}

pub(super) fn diff_style(sign: Sign) -> (&'static str, Color32) {
    match (look::is_light(), sign) {
        (true, Sign::Added) => ("+", Color32::from_rgb(20, 103, 56)),
        (true, Sign::Removed) => ("−", Color32::from_rgb(166, 43, 51)),
        (false, Sign::Added) => ("+", Color32::from_rgb(135, 217, 163)),
        (false, Sign::Removed) => ("−", Color32::from_rgb(255, 159, 162)),
        _ => (" ", dim()),
    }
}

fn file(ui: &mut Ui, files: &Files, change: &Change, comment: &mut Option<String>) -> Option<Wish> {
    let mut wish = None;
    let lines = files.shown.get(&change.id);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if change.can_undo() {
            let (words, does) = if change.undone { ("Put back", Wish::Redo(Some(change.id))) } else { ("Undo", Wish::Undo(Some(change.id))) };
            if link(ui, words, &format!("{words} {}", change.path), if change.undone { "Brings this change back." } else { "Makes this file what it was before this reply." }) {
                wish = Some(does);
            }
        } else {
            hint(ui.add(controls::quiet(RichText::new("No copy").color(dim()))), "The file is large, holds keys, or was changed before Vriksh could read it. It cannot be undone here.");
        }
        let kind = match () {
            () if change.undone => "undone",
            () if change.is_new() => "new",
            () if change.is_deleted() => "deleted",
            () => "",
        };
        let counted = change.lines.map_or(String::new(), |(added, removed)| count(added, removed));
        if fold::line(ui, &change.path, &[(&change.path, if change.undone { dim() } else { ink() }), (kind, dim()), (&counted, dim())], lines.is_some(), true).clicked() {
            wish = Some(Wish::Look(change.id));
        }
    });
    if let Some(lines) = lines {
        self::lines(ui, lines, &change.path, Some("chat change"), comment);
    }
    wish
}

impl VrikshApp {
    /// How the user has chosen, or on.
    pub(super) fn open_snapshots(&mut self, data: Option<&Path>) {
        let Some(data) = data else { return };
        let on = !matches!(self.store.setting(UNDO), Ok(Some(choice)) if choice == "off");
        let (news, ctx) = (self.sender.clone(), self.ctx.clone());
        let opened = vriksh_core::snapshots::Snapshots::open(&data.join(vriksh_core::snapshots::FILE), on, move |told| {
            // Fails only while the app is closing.
            let _ = news.send(News::Files(told));
            ctx.request_repaint();
        });
        match opened {
            Ok(snapshots) => self.snapshots = Some(snapshots),
            Err(error) => self.start_problem = Some(format!("Vriksh cannot keep copies for undoing file changes: {error}")),
        }
    }

    pub(super) fn told_files(&mut self, told: vriksh_core::snapshots::Told) {
        use vriksh_core::snapshots::Told;
        let chat = match &told {
            Told::Changes(changes) => changes.chat,
            Told::TooMany(chat) | Told::Failed(chat, _) => *chat,
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) {
            tab.told_files(told);
        }
    }

    pub(super) fn files_wish(&mut self, at: usize, wish: Wish) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        match wish {
            Wish::Open => {
                if let Some(files) = tab.messages.get_mut(at).and_then(|m| m.files.as_mut()) {
                    files.open = !files.open;
                    tab.redraw(at);
                }
            }
            Wish::Look(change) => {
                tab.look_into(at, change);
                tab.redraw(at);
            }
            Wish::Redo(which) => tab.turn_back(&self.store, at, which, false),
            Wish::Undo(which) => {
                let again = tab.changed_since(at, which);
                if again.is_empty() {
                    tab.turn_back(&self.store, at, which, true);
                } else {
                    self.modal = Some(Modal::UndoFiles(at, which, again));
                }
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.steady = 4;
        }
    }

    pub(super) fn files_part(&mut self, ui: &mut Ui) {
        let Some(snapshots) = self.snapshots.clone() else { return };
        settings::group(ui, "Undo", &crate::tab::files::about_copies(), |ui| {
            let mut on = snapshots.is_on();
            if look::switch(ui, &mut on, "Show and undo what agents change").clicked() {
                match self.store.set_setting(UNDO, if on { "on" } else { "off" }) {
                    Ok(()) => snapshots.set_on(on),
                    Err(error) => self.tell_problem(format!("This choice could not be saved: {error}")),
                }
            }
        });
        settings::group(ui, "Copies", "", |ui| {
            let size = snapshots.size().unwrap_or(0) as f64 / f64::from(1 << 20);
            ui.add(Label::new(RichText::new(if size < 1.0 { "They take less than 1 MB on this PC.".to_owned() } else { format!("They take {size:.0} MB on this PC.") }).color(dim())).wrap());
            let r = ui.add_enabled(self.working() == 0, Button::new("Delete all copies"));
            if r.on_disabled_hover_text("Wait until no agent is working.").clicked() {
                self.modal = Some(Modal::ClearCopies);
            }
        });
    }

    pub(super) fn clear_copies(&mut self) {
        let Some(snapshots) = &self.snapshots else { return };
        if self.working() > 0 {
            return self.tell_problem("The copies were not deleted, because an agent is working.".into());
        }
        if let Err(error) = snapshots.clear() {
            return self.tell_problem(format!("The copies could not be deleted: {error}"));
        }
        for tab in &mut self.tabs {
            for shown in tab.messages.iter_mut().filter(|m| m.files.is_some()) {
                (shown.files, shown.drawn) = (None, None);
            }
        }
    }
}

const UNDO: &str = "undo files";
