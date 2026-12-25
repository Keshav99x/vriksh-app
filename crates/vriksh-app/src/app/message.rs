//! One message of a chat, and the small buttons that belong to it.
use super::*;
use crate::controls::small_icon;
use egui::{pos2, Rect, Stroke};

/// The side of a small button, and of the bar above the user's own message.
const SMALL: f32 = 26.0;
const BAR: f32 = 30.0;

/// How a message stands in its chat.
pub(super) struct View<'a> {
    /// Its place in the chat.
    pub at: usize,
    /// The agent is still writing it.
    pub writing: bool,
    /// The buttons of a reply are right above it, at the left.
    pub below_buttons: bool,
    /// Something is being worked on, so nothing else can be sent.
    pub busy: bool,
    /// What the user has made of it so far, while it is being changed.
    pub edit: Option<&'a mut Edit>,
}

/// "33m ago", or the day when it is long ago.
pub fn ago(at: i64, now: i64) -> String {
    match (now - at).max(0) / 60 {
        0 => "now".into(),
        minutes @ 1..60 => format!("{minutes}m ago"),
        minutes @ 60..1440 => format!("{}h ago", minutes / 60),
        minutes @ 1440..10080 => format!("{}d ago", minutes / 1440),
        _ => local(at, time::macros::format_description!("[day padding:none] [month repr:short] [year]")),
    }
}

/// Such as "Dec 14", with the year if it is another one.
pub fn day(at: i64, now: i64) -> String {
    use time::macros::format_description as form;
    let year = |at| local(at, form!("[year]"));
    let day = local(at, form!("[month repr:short] [day padding:none]"));
    if year(at) == year(now) { day } else { format!("{day}, {}", year(at)) }
}

pub(super) fn local(at: i64, format: &[time::format_description::BorrowedFormatItem<'_>]) -> String {
    let when = time::OffsetDateTime::from_unix_timestamp(at).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let here = time::UtcOffset::local_offset_at(when).unwrap_or(time::UtcOffset::UTC);
    when.to_offset(here).format(format).unwrap_or_default()
}

/// Copies, and shows for a moment that it did.
fn copy(ui: &mut Ui, at: Rect, text: &str) {
    const SHOWN: f64 = 1.4;
    let id = ui.scope_id().with("copied");
    let now = ui.input(|i| i.time);
    let done = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|then| now - then < SHOWN);
    let (icon, label) = if done { (Icon::Check, "Copied") } else { (Icon::Copy, "Copy") };
    if small_icon(ui, at, icon, label, false, true).clicked() {
        ui.ctx().copy_text(text.to_owned());
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint_after(Duration::from_secs_f64(SHOWN));
    }
}

pub(super) fn show(ui: &mut Ui, shown: &mut Shown, markdown: &mut CommonMarkCache, view: View, acts: &mut Vec<Act>) {
    match shown.role {
        Role::User => own(ui, shown, view, acts),
        Role::Agent => reply(ui, shown, markdown, &view, acts),
        Role::Tool => tool(ui, shown),
        Role::Note if shown.text.starts_with("Switched from ") => {
            ui.separator();
            ui.vertical_centered(|ui| ui.label(RichText::new(&shown.text).color(DIM).small()));
        }
        // Earlier versions wrote it with a full stop.
        Role::Note if shown.text.trim_end_matches('.') == STOPPED => _ = ui.label(RichText::new(STOPPED).color(DIM).small()),
        Role::Note if shown.undo.is_some() || shown.page.is_some() => fold::saved(ui, shown, view.at, acts),
        Role::Note => _ = ui.label(RichText::new(&shown.text).color(DIM).italics()),
    }
}

/// The user's message: a box at the right, with its words from the left. Its bar has a place of its own above it,
/// so it covers nothing, and the way from the box to the bar has no gap. Below a reply it shares the line of the
/// reply's buttons, which are at the other side.
fn own(ui: &mut Ui, shown: &mut Shown, view: View, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let (above, _) = ui.allocate_exact_size(vec2(ui.available_width(), if view.below_buttons { 14.0 } else { BAR + 4.0 }), Sense::hover());
    let editing = view.edit.is_some();
    let words = shown.text.clone();
    let boxed = ui.with_layout(Layout::top_down(Align::Max), |ui| {
        let frame = Frame::new().fill(look::chosen()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let most = (ui.available_width() * 0.8).min(COLUMN * 0.8);
            let font = egui::TextStyle::Body.resolve(ui.style());
            let wide = ui.painter().layout(shown.text.clone(), font, TEXT, most).size().x + 1.0;
            let pictures = shown.images.iter().map(|path| picture(path).load_and_calc_size(ui, PICTURE).map_or(PICTURE.x, |size| size.x));
            let wide = pictures.fold(if shown.text.is_empty() { 0.0 } else { wide }, f32::max);
            ui.set_max_width(if editing { most } else { wide.min(most) });
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if let Some(edit) = view.edit {
                    field(ui, view.at, edit, acts);
                } else if !shown.text.is_empty() {
                    ui.add(Label::new(&shown.text).wrap());
                }
                for path in &shown.images {
                    thumbnail(ui, path);
                }
            });
        })
        .response
        .rect
    });
    let boxed = boxed.inner;
    let small = egui::TextStyle::Small.resolve(ui.style());
    let when = ui.painter().layout_no_wrap(if editing { "Esc cancels".into() } else { ago(shown.at, now_seconds()) }, small, DIM);
    let wide = when.size().x + 2.0 * SMALL + 18.0;
    let bar = Rect::from_min_size(pos2(boxed.right() - wide, above.bottom() - BAR - 4.0), vec2(wide, BAR));
    let near = ui.rect_contains_pointer(Rect::from_min_max(pos2(bar.left().min(boxed.left()), bar.top()), boxed.max));
    let seen = look::moved(ui.ctx(), ui.scope_id().with("bar"), near || editing, 0.12);
    if seen == 0.0 {
        return;
    }
    let mut over = ui.new_child(egui::UiBuilder::new().id_salt("bar").max_rect(bar));
    over.set_opacity(seen);
    over.painter().rect(bar, look::CORNER, Color32::from_gray(45), Stroke::new(1.0, Color32::from_white_alpha(36)), egui::StrokeKind::Inside);
    let words_at = Rect::from_min_size(pos2(bar.left() + 10.0, bar.center().y - when.size().y / 2.0), when.size());
    over.painter().galley(words_at.min, when, DIM);
    let place = |n: f32| Rect::from_min_size(pos2(bar.right() - 2.0 - (n + 1.0) * SMALL, bar.top() + 2.0), vec2(SMALL, SMALL));
    if editing {
        if small_icon(&mut over, place(1.0), Icon::Close, "Cancel the change", false, true).clicked() {
            acts.push(Act::CancelEdit);
        }
        if small_icon(&mut over, place(0.0), Icon::Send, "Send the change", false, !view.busy).clicked() {
            acts.push(Act::SendEdit);
        }
        return;
    }
    if shown.at > 0 {
        let r = over.interact(words_at.expand2(vec2(4.0, 6.0)), over.scope_id().with("when"), Sense::hover());
        let full = time::macros::format_description!("[day padding:none] [month repr:short] [year], [hour]:[minute]");
        hint(r, local(shown.at, full));
    }
    copy(&mut over, place(1.0), &words);
    if small_icon(&mut over, place(0.0), Icon::Pencil, "Edit", false, !view.busy).clicked() {
        acts.push(Act::Edit(view.at));
    }
}

/// The user's message while it is changed. Enter sends, Shift+Enter starts a new line, Escape leaves it as it was.
fn field(ui: &mut Ui, at: usize, edit: &mut Edit, acts: &mut Vec<Act>) {
    let id = ui.scope_id().with(("edit", at));
    if composer::enter(ui, id) {
        acts.push(Act::SendEdit);
    }
    // Otherwise it is as high as a button.
    ui.spacing_mut().interact_size.y = 0.0;
    let r = ui.add(
        egui::TextEdit::multiline(&mut edit.text)
            .id(id)
            .desired_rows(1)
            .desired_width(f32::INFINITY)
            .frame(Frame::new())
            .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
    );
    if std::mem::take(&mut edit.new) {
        r.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(edit.text.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        acts.push(Act::CancelEdit);
    }
}

fn reply(ui: &mut Ui, shown: &mut Shown, markdown: &mut CommonMarkCache, view: &View, acts: &mut Vec<Act>) {
    let text = shown.visible();
    if text.trim().is_empty() {
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    if shown.plain {
        ui.add(Label::new(&text).wrap());
    } else {
        let safe = no_remote_pictures(&text);
        let draw = || {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.visuals_mut().widgets.noninteractive.corner_radius = look::CORNER.into();
                look::underline_links(ui, |ui| CommonMarkViewer::new().syntax_theme_dark(CODE).show(ui, markdown, &safe))
            });
        };
        shown.plain = catch_unwind(AssertUnwindSafe(draw)).is_err();
    }
    if view.writing {
        return;
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), SMALL), Sense::hover());
    // The first icon itself, and not the square around it, stands below the first letters.
    let place = |n: f32| Rect::from_min_size(pos2(row.left() - 5.0 + n * (SMALL + 2.0), row.top()), vec2(SMALL, SMALL));
    copy(ui, place(0.0), &text);
    for (n, icon, label, liked) in [(1.0, Icon::ThumbUp, "Like", true), (2.0, Icon::ThumbDown, "Dislike", false)] {
        let chosen = shown.liked == Some(liked);
        let about = if chosen && !shown.told { "Your agent learns this with your next message. Click to take it back." } else { label };
        let r = small_icon(ui, place(n), icon, label, chosen, true);
        let r = if chosen { hint(r, about) } else { r };
        if r.clicked() {
            acts.push(Act::Like(view.at, liked));
        }
    }
}

fn tool(ui: &mut Ui, shown: &Shown) {
    let (title, detail) = shown.text.split_once('\n').unwrap_or((&shown.text, ""));
    let (mark, colour) = match shown.status {
        Some(ToolStatus::Running) => ("running", TEXT),
        Some(ToolStatus::Failed) => ("failed", AMBER),
        _ => ("", DIM),
    };
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = format!("{title}   {}", first_line(detail, 90));
        egui::CollapsingHeader::new(RichText::new(head).color(DIM)).id_salt("tool").show(ui, |ui| {
            ui.add(Label::new(RichText::new(detail).monospace()).wrap());
        });
        if !mark.is_empty() {
            ui.label(RichText::new(mark).small().color(colour));
        }
    });
}

const PICTURE: egui::Vec2 = vec2(220.0, 140.0);

fn picture(path: &str) -> egui::Image<'static> {
    egui::Image::new(picture_uri(path)).max_size(PICTURE).corner_radius(look::CORNER).sense(Sense::click())
}

/// A picture of the project, shown small. Clicking opens it.
fn thumbnail(ui: &mut Ui, path: &str) {
    if hint(ui.add(picture(path)), path).clicked() {
        let _ = programs::open(path);
    }
}
