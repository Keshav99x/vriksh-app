//! Search in all chats and in the memory of the projects, and the bar that searches in one chat.

use super::*;
use crate::controls::{cross_at, field, small_icon};
use crate::steps;
use egui::{pos2, Id, Rect, Stroke};
use std::ops::Range;
use vriksh_core::look_up::{has, place_of, places_of, words_of, Found, Hit, Keeper, Noted};

/// What the bar is for, and its name for a screen reader.
const FIND: &str = "Find in this chat";

#[derive(Default)]
pub(super) struct Searching {
    keeper: Option<Keeper>,
    /// The number of the newest search, and whether its answer about the chats is there.
    asked: u64,
    pub answered: bool,
    pub hits: Vec<Hit>,
    pub notes: Vec<Noted>,
    pub problem: Option<String>,
    bar: Option<Bar>,
}

/// The bar above a chat.
struct Bar {
    chat: i64,
    term: String,
    words: Vec<String>,
    /// The messages that have all of the words, the newest first, and which of them is shown.
    all: Vec<i64>,
    now: usize,
    /// For how many messages, and for how long a last one, that is true.
    of: (usize, usize),
    /// It gets the keyboard.
    fresh: bool,
}

/// What a chat marks while it is searched.
#[derive(Debug, Clone, Default)]
pub struct Sought {
    pub words: Vec<String>,
    /// The message that is shown now.
    pub now: Option<i64>,
    /// Where in it the words begin, from 0 to 1, while the page still moves there.
    part: f32,
    tries: u8,
}

impl Searching {
    pub fn start(chats: &Path, store: &Store, sender: Sender<News>, ctx: &egui::Context) -> Self {
        let ctx = ctx.clone();
        let keeper = Keeper::start(chats.to_owned(), store, move |id, found| {
            let _ = sender.send(News::Found(id, found));
            ctx.request_repaint();
        });
        match keeper {
            Ok(keeper) => Self { keeper: Some(keeper), ..Self::default() },
            Err(error) => Self { problem: Some(format!("The search did not start: {error}")), ..Self::default() },
        }
    }

    pub fn found(&mut self, id: u64, found: Found) {
        if id != self.asked {
            return;
        }
        match found {
            Found::Chats(Ok(hits)) => (self.hits, self.answered, self.problem) = (hits, true, None),
            Found::Chats(Err(error)) => (self.answered, self.problem) = (true, Some(format!("The search failed: {error}"))),
            Found::Notes(notes) => self.notes = notes,
        }
    }
}

/// Where a part of the window that has a use of its own for all keys leaves its name.
pub(super) fn own_keys() -> Id {
    Id::unique("own keys")
}

impl VrikshApp {
    /// Searches again, because the words or the chats are not the same any more.
    pub(super) fn search_chats(&mut self) {
        let term = self.layout.sought().unwrap_or_default().to_owned();
        if term.is_empty() {
            (self.searching.hits, self.searching.notes, self.searching.answered) = Default::default();
            // No answer to an earlier search is wanted.
            self.searching.asked = 0;
            return;
        }
        let Some(keeper) = &self.searching.keeper else { return };
        let mut notes = Vec::new();
        for project in &self.projects {
            let home = memory::home(Path::new(&project.primary));
            notes.extend([memory::FILE, memory::CONTEXT].map(|file| (project.name.clone(), home.join(file))));
        }
        (self.searching.asked, self.searching.answered) = (keeper.find(&term, notes), false);
    }

    /// Opens the chat of a result at its message, with the words marked.
    pub(super) fn go_to_found(&mut self, chat: i64, message: Option<i64>) {
        let term = self.layout.sought().unwrap_or_default().to_owned();
        self.searching.bar = None;
        let Some(message) = message else { return };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) else { return };
        if !tab.reach(&self.store, message) {
            tab.problem = Some("This message is too far back to be shown while the agent works. Try again when it is done.".into());
            return;
        }
        let mut bar = Bar { chat, words: words_of(&term), term, all: Vec::new(), now: 0, of: (0, 0), fresh: false };
        bar.look(tab);
        bar.now = bar.all.iter().position(|id| *id == message).unwrap_or(0);
        bar.go(tab, &self.store);
        self.searching.bar = Some(bar);
    }

    /// Ctrl+F opens the bar, and Escape closes it.
    pub(super) fn find_keys(&mut self, ctx: &egui::Context) {
        let in_front = self.settings.is_none() && !self.in_front();
        let shown = self.tabs.get(self.active).filter(|t| t.started() && in_front).map(|t| t.chat.id);
        if self.searching.bar.as_ref().is_some_and(|bar| !self.tabs.iter().any(|t| t.chat.id == bar.chat)) {
            self.searching.bar = None;
        }
        let Some(chat) = shown else { return };
        // A terminal and a web page have a use of their own for it.
        if !self.others_keys(ctx) && self.pressed(ctx, shortcuts::Doing::Find, false) {
            self.open_find();
        }
        let open = self.searching.bar.as_ref().is_some_and(|bar| bar.chat == chat);
        if open && self.voice.idle() && !egui::Popup::is_any_open(ctx) && self.tabs[self.active].editing.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.searching.bar = None;
            self.beside.focus = Some(chat);
        }
    }

    /// The bar for the chat on screen, with the keyboard in it.
    pub(super) fn open_find(&mut self) {
        let Some(chat) = self.tabs.get(self.active).filter(|t| t.started()).map(|t| t.chat.id) else { return };
        match &mut self.searching.bar {
            Some(bar) if bar.chat == chat => bar.fresh = true,
            bar => *bar = Some(Bar { chat, term: String::new(), words: Vec::new(), all: Vec::new(), now: 0, of: (0, 0), fresh: true }),
        }
    }

    /// Before the messages are drawn: which words they mark.
    pub(super) fn mark_words(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        match self.searching.bar.as_mut().filter(|bar| bar.chat == tab.chat.id) {
            Some(bar) => {
                if bar.of != measure(tab) {
                    let shown = bar.all.get(bar.now).copied();
                    bar.look(tab);
                    bar.now = bar.all.iter().position(|id| Some(*id) == shown).unwrap_or(0);
                    tab.sought.words.clone_from(&bar.words);
                }
            }
            None if tab.sought.words.is_empty() => {}
            None => tab.sought = Sought::default(),
        }
    }

    /// The bar, at the top right of the chat.
    pub(super) fn find_bar(&mut self, ui: &mut Ui, area: Rect, top: f32) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(bar) = self.searching.bar.as_mut().filter(|bar| bar.chat == tab.chat.id) else { return };
        let wide = 330.0_f32.min(area.width() - 28.0);
        let place = Rect::from_min_size(pos2(area.right() - wide - 14.0, area.top() + top), vec2(wide, 40.0));
        let (mut step, mut close) = (0_i32, false);
        let layer = egui::Area::new(Id::unique(("find in chat", bar.chat))).order(egui::Order::Middle).fixed_pos(place.min).constrain(false);
        layer.show(ui.ctx(), |ui| {
            ui.set_clip_rect(area.intersect(ui.ctx().content_rect()));
            let (rect, _) = ui.allocate_exact_size(place.size(), Sense::click());
            ui.painter().rect(rect, look::CORNER, look::raised(), look::edge(), egui::StrokeKind::Inside);
            let count = match (bar.words.is_empty(), bar.all.len()) {
                (true, _) => String::new(),
                (false, 0) => "None".into(),
                (false, all) => format!("{} of {all}", bar.now + 1),
            };
            let button = |n: f32| Rect::from_center_size(pos2(rect.right() - 20.0 - n * 28.0, rect.center().y), vec2(26.0, 26.0));
            let place = Rect::from_min_max(pos2(button(2.0).left() - 62.0, rect.top()), pos2(button(2.0).left() - 2.0, rect.bottom()));
            let mut said = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
            said.add(Label::new(RichText::new(count).small().color(dim())).selectable(false).extend());
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(rect.min + vec2(6.0, 5.0), pos2(button(2.0).left() - 64.0, rect.bottom() - 5.0))));
            let id = Id::unique(("find in chat words", bar.chat));
            // Before the field, which has no use for them.
            if ui.memory(|m| m.has_focus(id)) {
                step += i32::from(ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::ArrowUp)));
                step -= i32::from(ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter) || i.consume_key(Modifiers::NONE, Key::ArrowDown)));
            }
            let r = line.add(field(&mut bar.term, FIND).id(id));
            if std::mem::take(&mut bar.fresh) {
                r.request_focus();
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(bar.term.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), id);
            }
            if r.changed() {
                bar.words = words_of(&bar.term);
                bar.look(tab);
                bar.now = 0;
                bar.go(tab, &self.store);
            }
            let some = !bar.all.is_empty();
            step += i32::from(small_icon(ui, button(2.0), Icon::Up, "Earlier one", false, some).clicked());
            step -= i32::from(small_icon(ui, button(1.0), Icon::Down, "Later one", false, some).clicked());
            close = cross_at(ui, button(0.0), "Close the search");
        });
        if step != 0 && !bar.all.is_empty() {
            let all = i32::try_from(bar.all.len()).unwrap_or(i32::MAX);
            bar.now = usize::try_from((i32::try_from(bar.now).unwrap_or_default() + step).rem_euclid(all)).unwrap_or_default();
            bar.go(tab, &self.store);
        }
        if close {
            self.searching.bar = None;
        }
    }

    /// What was found in the notes of the projects.
    pub(super) fn found_notes(&mut self, ui: &mut Ui) {
        for (at, note) in self.searching.notes.iter().enumerate() {
            let r = ui.push_id(("note", at), |ui| line(ui, &note.project, &note.line, &note.words, false, false)).inner;
            let file = note.file.file_name().unwrap_or_default().to_string_lossy();
            if hint(r, format!("Opens {file} of {}.\n\n{}", note.project, note.line)).clicked() {
                self.acts.push(Act::OpenNotes(note.file.clone()));
            }
        }
    }
}

/// Changes when the messages of a chat do. A reply that still grows is looked at when it is done.
fn measure(tab: &Tab) -> (usize, usize) {
    (tab.messages.len(), tab.messages.last().filter(|_| !tab.busy).map_or(0, |m| m.text.len()))
}

impl Bar {
    /// Finds the messages with the words.
    fn look(&mut self, tab: &Tab) {
        self.of = measure(tab);
        self.all.clear();
        if self.words.is_empty() {
            return;
        }
        let shown = tab.messages.iter().rev().filter(|m| has(&m.visible(), &self.words));
        self.all.extend(shown.filter_map(|m| m.id));
    }

    /// Shows the message that is chosen.
    fn go(&self, tab: &mut Tab, store: &Store) {
        tab.sought = Sought { words: self.words.clone(), ..Sought::default() };
        let Some(id) = self.all.get(self.now).copied() else { return };
        let Some(at) = tab.messages.iter().position(|m| m.id == Some(id)) else { return };
        let text = tab.messages[at].visible();
        let part = place_of(&text, &self.words).map_or(0.0, |place| place.start as f32 / text.len().max(1) as f32);
        let mut first = Some(id);
        if tab.messages[at].is_step() {
            let head = steps::run_start(&tab.messages, at);
            tab.messages[head].steps_open = true;
            tab.messages[at].open = true;
            tab.look_inside(store, at);
            tab.messages[at].drawn = None;
            tab.steps_changed(at);
            first = tab.messages[head].id;
        }
        tab.look_at = first.map(|id| (id, None));
        (tab.sought.now, tab.sought.part, tab.sought.tries) = (Some(id), part, 6);
        tab.to_end = 0;
    }
}

impl Sought {
    /// Marks the words in what was drawn since `from`, which stands in `around`, and moves the page to them if this is the
    /// message that the user wants to see. `free` is the part of the page that nothing covers.
    pub(super) fn show(&mut self, ui: &Ui, from: usize, now: bool, around: Rect, free: Rect) {
        if self.words.is_empty() {
            return;
        }
        let mut places = Vec::new();
        ui.ctx().graphics(|all| {
            for drawn in all.get(ui.layer_id()).into_iter().flat_map(|list| list.all_entries().skip(from)) {
                in_shape(&drawn.shape, &self.words, drawn.clip_rect, &mut places);
            }
        });
        for (rect, clip) in &places {
            ui.painter().with_clip_rect(*clip).rect_filled(rect.expand2(vec2(1.0, 0.0)), 2.0, accent().gamma_multiply(if now { 0.38 } else { 0.2 }));
        }
        if !now || self.tries == 0 {
            return;
        }
        self.tries -= 1;
        ui.ctx().request_repaint();
        let first = places.iter().map(|(rect, _)| *rect).min_by(|a, b| a.top().total_cmp(&b.top()));
        match first {
            Some(place) if place.top() >= free.top() && place.bottom() <= free.bottom() => {}
            Some(place) => ui.scroll_to_rect_animation(place, Some(Align::Center), egui::style::ScrollAnimation::none()),
            // It is out of view, and so not drawn. It should be about here.
            None => {
                let y = egui::lerp(around.y_range(), self.part);
                ui.scroll_to_rect_animation(Rect::from_center_size(pos2(around.left(), y), vec2(1.0, 1.0)), Some(Align::Center), egui::style::ScrollAnimation::none());
            }
        }
    }
}

/// Where the words stand in a drawn text, line by line.
fn in_shape(shape: &egui::Shape, words: &[String], clip: Rect, places: &mut Vec<(Rect, Rect)>) {
    match shape {
        egui::Shape::Vec(all) => all.iter().for_each(|shape| in_shape(shape, words, clip, places)),
        egui::Shape::Text(text) => {
            let said = text.galley.text();
            for place in places_of(said, words) {
                let first = said[..place.start].chars().count();
                let long = said[place].chars().count();
                let mut line: Option<Rect> = None;
                for n in first..first + long {
                    let at = |n: usize, next| text.galley.pos_from_cursor(egui::text::CCursor { index: n.into(), prefer_next_row: next }).translate(text.pos.to_vec2());
                    let letter = at(n, true).union(at(n + 1, false));
                    // A letter at the end of a line and the next one are not beside each other.
                    match &mut line {
                        Some(line) if (line.top() - letter.top()).abs() < 1.0 => *line = line.union(letter),
                        _ => places.extend(line.replace(letter).map(|line| (line, clip))),
                    }
                }
                places.extend(line.map(|line| (line, clip)));
            }
        }
        _ => {}
    }
}

/// How much a page has drawn so far.
pub(super) fn drawn(ui: &Ui) -> usize {
    ui.ctx().graphics(|all| all.get(ui.layer_id()).map_or(0, |list| list.next_idx().0))
}

/// A result: a name, and below it the line that has the words.
pub(super) fn line(ui: &mut Ui, name: &str, said: &str, words: &Range<usize>, chosen: bool, unread: bool) -> egui::Response {
    const HIGH: f32 = 46.0;
    let r = ui.allocate_response(vec2(ui.available_width(), HIGH), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    controls::plate(ui, &r, true, chosen);
    let (rect, wide) = (r.rect, r.rect.width() - 2.0 * controls::PAD);
    let mut font = egui::TextStyle::Button.resolve(ui.style());
    if unread {
        font.family = look::bold();
    }
    let mut above = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, ink());
    above.wrap = egui::text::TextWrapping::truncate_at_width(wide);
    let small = egui::TextStyle::Small.resolve(ui.style());
    let mut below = egui::text::LayoutJob::default();
    let form = |colour, line| egui::TextFormat { font_id: small.clone(), color: colour, underline: line, ..Default::default() };
    below.append(&said[..words.start], 0.0, form(dim(), Stroke::NONE));
    below.append(&said[words.clone()], 0.0, form(ink(), Stroke::new(1.0, accent())));
    below.append(&said[words.end..], 0.0, form(dim(), Stroke::NONE));
    below.break_on_newline = false;
    below.wrap = egui::text::TextWrapping::truncate_at_width(wide);
    for (job, up) in [(above, -9.0), (below, 10.0)] {
        let words = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left() + controls::PAD, rect.center().y + up - words.size().y / 2.0), words, ink());
    }
    r
}
