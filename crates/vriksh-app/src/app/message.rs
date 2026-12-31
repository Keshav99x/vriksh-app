//! One message of a chat, and the small buttons that belong to it.
use super::*;
use crate::controls::small_icon;
use egui::{pos2, Rect, Stroke};

/// The side of a small button, and of the bar above the user's own message.
const SMALL: f32 = 26.0;
const BAR: f32 = 30.0;

/// How a message stands in its chat.
pub(super) struct View<'a> {
    pub chat: i64,
    pub project: &'a str,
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
    /// It is in a side chat, where nothing is learned from a like.
    pub beside: bool,
    /// The chat can go back to this message, or branch after it.
    pub forks: bool,
}

/// The place for the messages of a chat.
pub(super) struct Room {
    pub area: Rect,
    /// How much is left free at both ends, because something else lies there.
    pub above: f32,
    pub below: f32,
    /// Where the scroll bar begins.
    pub rail: f32,
    pub margin: f32,
    pub beside: bool,
}

/// All messages of a chat, and what its agent does now. `marks` gets where each one in view is, and `more` comes after the last.
#[allow(clippy::too_many_arguments)]
pub(super) fn all(
    ui: &mut Ui,
    tab: &mut Tab,
    room: Room,
    markdown: &mut CommonMarkCache,
    glide: &mut Option<glide::Glide>,
    acts: &mut Vec<Act>,
    marks: &mut Vec<(usize, Rect)>,
    more: impl FnOnce(&mut Ui, &mut Vec<Act>),
) {
    let id = tab.chat.id;
    let project = tab.place();
    let looks = tab.look_at;
    let mut rail = room.area;
    rail.min.y += room.rail;
    rail.max.y -= 5.;
    let chat = ScrollArea::vertical().id_salt(("chat", id)).stick_to_bottom(!glide::is_on(glide, id) && tab.steady == 0).auto_shrink([false, false]);
    if tab.steady > 0 {
        tab.steady -= 1;
        ui.ctx().request_repaint();
    }
    chat.scroll_bar_rect(rail).overlay_viewport(ui, |ui, view| {
        glide::go_on(glide, ui, id);
        let origin = ui.max_rect().top();
        // What neither the title bar nor the box below covers.
        let free = Rect::from_min_max(room.area.min + vec2(0., room.above + 8.), room.area.max - vec2(0., room.below));
        ui.add_space(room.above);
        centred(ui, room.margin, |ui| {
            let width = ui.available_width();
            let (busy, from) = (tab.busy, tab.turn_from());
            let mut below_buttons = false;
            let count = tab.messages.len();
            let mut next = 0;
            while next < count {
                let at = next;
                let run = tab.messages[at].is_step();
                next = if run { crate::steps::run_end(&tab.messages, at) } else { at + 1 };
                let forks = if tab.messages[at].is_request() { tab.may_fork() } else { tab.may_branch(at) };
                let shown = &mut tab.messages[at];
                let buttons = std::mem::replace(&mut below_buttons, shown.role == Role::Agent && !shown.visible().trim().is_empty());
                let top = ui.cursor().top() - origin;
                if looks.is_some_and(|(id, seen)| seen.is_none() && shown.id == Some(id)) {
                    let place = Rect::from_min_size(pos2(ui.cursor().left(), ui.cursor().top() - room.above - 12.), vec2(1., 1.));
                    ui.scroll_to_rect_animation(place, Some(Align::TOP), egui::style::ScrollAnimation::none());
                    tab.look_at = looks.map(|(id, _)| (id, Some(ui.input(|i| i.time))));
                    tab.steady = 4;
                }
                if let Some((w, h)) = shown.drawn {
                    if w == width && (top + h < view.top() - 600.0 || top > view.bottom() + 600.0) {
                        ui.allocate_space(vec2(width, h));
                        continue;
                    }
                }
                if run {
                    let working = busy && next == count && at >= from;
                    if tab.messages[at].steps_open {
                        // Only what is on screen is made ready, however much a command says.
                        tab.messages[at..next].iter_mut().filter(|m| m.status == Some(ToolStatus::Running)).for_each(|m| m.inside.said.refresh());
                    }
                    let steps = &tab.messages[at..next];
                    let before = searching::drawn(ui);
                    let mut sought = steps.iter().position(|m| m.id.is_some() && m.id == tab.sought.now).map(|n| (n, Rect::NOTHING));
                    let mut plain = steps[0].plain;
                    let drawn = ui.push_id(at, |ui| {
                        plain = plain || !works(ui, |ui| fold::section(ui, steps, at, working, acts, &mut sought));
                        if plain {
                            let lines: Vec<String> = steps.iter().map(|m| first_line(&m.text.replace('\n', "  "), 120)).collect();
                            plainly(ui, &lines.join("\n"));
                        }
                        for (n, files) in steps.iter().enumerate().filter_map(|(n, m)| Some((n, m.files.as_ref()?))) {
                            files::show(ui, files, at + n, acts);
                        }
                    });
                    let step = sought.map(|(_, rect)| rect).filter(|rect| rect.is_positive());
                    tab.sought.show(ui, before, step.is_some(), step.unwrap_or(drawn.response.rect), free);
                    marks.push((at, drawn.response.rect));
                    tab.messages[at].plain = plain;
                    tab.messages[at].drawn = Some((width, drawn.response.rect.height()));
                    continue;
                }
                let before = searching::drawn(ui);
                let edit = tab.editing.as_mut().filter(|e| e.at == at);
                let changing = edit.is_some();
                let view = View { chat: id, project: &project, at, writing: busy && at >= from, below_buttons: buttons, busy, edit, beside: room.beside, forks };
                let drawn = ui.push_id(at, |ui| {
                    if !works(ui, |ui| show(ui, shown, markdown, view, acts)) {
                        shown.plain = true;
                        plainly(ui, &shown.visible());
                    }
                    if let Some(files) = &shown.files {
                        files::show(ui, files, at, acts);
                    }
                    if let Some(parts) = &shown.sent_memory {
                        memory_page::sent(ui, parts, &mut shown.open);
                    }
                });
                tab.sought.show(ui, before, shown.id.is_some() && shown.id == tab.sought.now, drawn.response.rect, free);
                if let Some((_, Some(seen))) = looks.filter(|(id, _)| shown.id == Some(*id)) {
                    let mut around = drawn.response.rect;
                    // Above the user's own words is room for buttons.
                    around.min.y += if shown.role == Role::User { if buttons { 14. } else { BAR + 4. } } else { 0. };
                    points::mark(ui, around, seen);
                }
                if !changing {
                    marks.push((at, drawn.response.rect));
                }
                shown.drawn = Some((width, drawn.response.rect.height()));
            }
            if !tab.busy && !room.beside {
                fold::hands_over(ui, tab, acts);
            }
            more(ui, acts);
            todo::show(ui, tab, acts);
            if tab.busy && tab.asks.is_empty() {
                doing(ui, tab);
            }
        });
        ui.add_space(room.below);
        if tab.to_end > 0 {
            // More than once, because what comes into view may be higher than it was thought to be.
            tab.to_end -= 1;
            ui.scroll_to_cursor_animation(Some(Align::BOTTOM), egui::style::ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
    });
}

/// Draws one message by itself. If that fails, the rest of the chat is drawn all the same, and this returns false.
fn works(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) -> bool {
    catch_unwind(AssertUnwindSafe(|| _ = ui.scope(draw))).is_ok()
}

/// The words of a message that cannot be drawn as it should be.
fn plainly(ui: &mut Ui, text: &str) {
    works(ui, |ui| _ = ui.add(Label::new(text).wrap()));
}

/// What the agent does right now, and for how long already.
fn doing(ui: &mut Ui, tab: &Tab) {
    let doing = match tab.helping() {
        _ if tab.stopping.is_some() => "Stopping".to_owned(),
        Some(helper) => format!("{helper} is helping"),
        None if tab.trouble.is_some() => tab.trouble.clone().unwrap_or_default(),
        None if tab.thinking => "Thinking".into(),
        None if tab.may_try_again() => format!("Waiting for {}", tab.agent_name()),
        None => "Working".into(),
    };
    let doing = match tab.since.map(|since| since.elapsed().as_secs()) {
        Some(seconds) if seconds > 0 => format!("{doing}  {}", crate::tab::side::lasted(seconds)),
        _ => doing,
    };
    ui.horizontal(|ui| {
        ui.add(look::Spinner(16.));
        ui.label(RichText::new(doing).color(dim()));
    });
    if tab.may_wait_for_windows() {
        let hint = "This step is taking a while. If Windows is asking for permission, Codex waits for your answer.";
        ui.add(Label::new(RichText::new(hint).small().color(amber())).wrap());
    }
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

pub(crate) fn local(at: i64, format: &[time::format_description::BorrowedFormatItem<'_>]) -> String {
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
            ui.vertical_centered(|ui| ui.label(RichText::new(&shown.text).color(dim()).small()));
        }
        // Earlier versions wrote it with a full stop.
        Role::Note if shown.text.trim_end_matches('.') == STOPPED => _ = ui.label(RichText::new(STOPPED).color(dim()).small()),
        Role::Note if shown.undo.is_some() || shown.page.is_some() => fold::saved(ui, shown, view.at, acts),
        Role::Note => _ = ui.label(RichText::new(&shown.text).color(dim()).italics()),
    }
}

/// The user's message: a box at the right, with its words from the left. Its bar has a place of its own above it,
/// so it covers nothing, and the way from the box to the bar has no gap. Below a reply it shares the line of the
/// reply's buttons, which are at the other side.
fn own(ui: &mut Ui, shown: &mut Shown, view: View, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let shows_pictures = !shown.plain;
    let (above, _) = ui.allocate_exact_size(vec2(ui.available_width(), if view.below_buttons { 14.0 } else { BAR + 4.0 }), Sense::hover());
    let editing = view.edit.is_some();
    let words = shown.text.clone();
    let boxed = ui.with_layout(Layout::top_down(Align::Max), |ui| {
        let frame = Frame::new().fill(look::chosen()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let most = (ui.available_width() * 0.8).min(COLUMN * 0.8);
            let font = egui::TextStyle::Body.resolve(ui.style());
            let (quote, words) = crate::tab::side::quote_of(&shown.text);
            let quoted = quote.map(|quote| quoted(ui, &quote, most - QUOTE_AT, 6));
            let wide = ui.painter().layout(words.to_owned(), font, ink(), most).size().x + 1.0;
            let wide = quoted.as_ref().map_or(wide, |quoted| wide.max(quoted.size().x + QUOTE_AT + 1.0));
            let pictures = shown.images.iter().filter(|_| shows_pictures).map(|path| picture(path).load_and_calc_size(ui, PICTURE).map_or(PICTURE.x, |size| size.x));
            let wide = pictures.fold(if shown.text.is_empty() { 0.0 } else { wide }, f32::max);
            ui.set_max_width(if editing { most } else { wide.min(most) });
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if let Some(edit) = view.edit {
                    field(ui, view.at, edit, acts);
                } else {
                    if let Some(quoted) = quoted {
                        show_quote(ui, quoted);
                    }
                    if !words.is_empty() {
                        ui.add(Label::new(words).wrap());
                    }
                }
                for path in &shown.images {
                    if !shows_pictures {
                        ui.add(Label::new(RichText::new(path).small().color(dim())).wrap());
                        continue;
                    }
                    thumbnail(ui, path);
                }
            });
        })
        .response
        .rect
    });
    let boxed = boxed.inner;
    let small = egui::TextStyle::Small.resolve(ui.style());
    let when = ui.painter().layout_no_wrap(if editing { "Esc cancels".into() } else { ago(shown.at, now_seconds()) }, small, dim());
    let skill = !editing && !view.beside && !shown.text.trim().is_empty();
    let back = !editing && view.forks && shown.is_request();
    let wide = when.size().x + (2.0 + f32::from(u8::from(skill)) + f32::from(u8::from(back))) * SMALL + 18.0;
    let bar = Rect::from_min_size(pos2(boxed.right() - wide, above.bottom() - BAR - 4.0), vec2(wide, BAR));
    let near = ui.rect_contains_pointer(Rect::from_min_max(pos2(bar.left().min(boxed.left()), bar.top()), boxed.max));
    let seen = look::moved(ui.ctx(), ui.scope_id().with("bar"), near || editing, 0.12);
    if seen == 0.0 {
        return;
    }
    let mut over = ui.new_child(egui::UiBuilder::new().id_salt("bar").max_rect(bar));
    over.set_opacity(seen);
    over.painter().rect(bar, look::CORNER, look::field(), Stroke::new(1.0, look::veil(36)), egui::StrokeKind::Inside);
    let words_at = Rect::from_min_size(pos2(bar.left() + 10.0, bar.center().y - when.size().y / 2.0), when.size());
    over.painter().galley(words_at.min, when, dim());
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
    if skill && small_icon(&mut over, place(2.0), Icon::Bookmark, SAVE_SKILL, false, true).clicked() {
        acts.push(Act::SaveSkill(view.at));
    }
    if back && small_icon(&mut over, place(if skill { 3.0 } else { 2.0 }), Icon::Return, GO_BACK, false, true).clicked() {
        acts.push(Act::AskGoBack(view.at));
    }
    if small_icon(&mut over, place(0.0), Icon::Pencil, "Edit", false, !view.busy).clicked() {
        acts.push(Act::Edit(view.at));
    }
}

const SAVE_SKILL: &str = "Save as skill";
pub(super) const GO_BACK: &str = "Go back to here";
pub(super) const BRANCH: &str = "Branch from here";

/// Where the words of a selected part begin, after the line at its left.
pub(super) const QUOTE_AT: f32 = 12.0;

/// A selected part of the chat in quiet letters, with at most this many lines.
pub(super) fn quoted(ui: &Ui, quote: &str, width: f32, lines: usize) -> Arc<egui::Galley> {
    let font = egui::FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::simple(quote.trim().to_owned(), font, dim(), width);
    job.wrap.max_rows = lines;
    ui.painter().layout_job(job)
}

pub(super) fn show_quote(ui: &mut Ui, quoted: Arc<egui::Galley>) {
    let (rect, _) = ui.allocate_exact_size(quoted.size() + vec2(QUOTE_AT, 0.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(2.5, rect.height())), 1.0, look::veil(110));
    ui.painter().galley(rect.min + vec2(QUOTE_AT, 0.0), quoted, dim());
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
        let place = rich::Place { chat: view.chat, at: view.at, project: view.project, writing: view.writing };
        let draw = || {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.visuals_mut().widgets.noninteractive.corner_radius = look::CORNER.into();
                look::underline_links(ui, |ui| rich::Rich::of(ui.ctx()).viewer(&text, place, |text, viewer| viewer.syntax_theme_dark(CODE).syntax_theme_light(CODE_LIGHT).show(ui, markdown, text)))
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
    if view.beside {
        return;
    }
    for (n, icon, label, liked) in [(1.0, Icon::ThumbUp, "Like", true), (2.0, Icon::ThumbDown, "Dislike", false)] {
        let chosen = shown.liked == Some(liked);
        let about = if chosen && !shown.told { "Your agent learns this with your next message. Click to take it back." } else { label };
        let r = small_icon(ui, place(n), icon, label, chosen, true);
        let r = if chosen { hint(r, about) } else { r };
        if r.clicked() {
            acts.push(Act::Like(view.at, liked));
        }
    }
    if small_icon(ui, place(3.0), Icon::Bookmark, SAVE_SKILL, false, true).clicked() {
        acts.push(Act::SaveSkill(view.at));
    }
    if view.forks && small_icon(ui, place(4.0), Icon::Branch, BRANCH, false, true).clicked() {
        acts.push(Act::Branch(view.at));
    }
    let reads = ui.data(|d| d.get_temp(aloud::now())) == Some((view.chat, view.at));
    let (icon, label) = if reads { (Icon::Stop, "Stop reading") } else { (Icon::Speaker, "Read aloud") };
    if small_icon(ui, place(if view.forks { 5.0 } else { 4.0 }), icon, label, reads, true).clicked() {
        acts.push(Act::ReadAloud(view.at));
    }
}

fn tool(ui: &mut Ui, shown: &Shown) {
    let (title, detail) = shown.text.split_once('\n').unwrap_or((&shown.text, ""));
    let (mark, colour) = match shown.status {
        Some(ToolStatus::Running) => ("running", ink()),
        Some(ToolStatus::Failed) => ("failed", amber()),
        _ => ("", dim()),
    };
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = format!("{title}   {}", first_line(detail, 90));
        egui::CollapsingHeader::new(RichText::new(head).color(dim())).id_salt("tool").show(ui, |ui| {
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
