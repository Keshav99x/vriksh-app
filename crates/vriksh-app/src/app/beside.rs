//! The panel beside a chat: its side chat, the browser, and asking about a selected part.

use super::*;
use crate::controls::{icon, quiet, HEIGHT};
use crate::tab::{side, Quote, Side};
use egui::{pos2, Id, Pos2, Rect};

/// The panel is never narrower, and what it leaves for the chat is not either.
pub(super) const NARROWEST: f32 = 300.;
/// The same while it shows a page of the browser.
pub(super) const NARROWEST_PAGE: f32 = 430.;
pub(super) const CHAT: f32 = 340.;

/// A part of a message that the user selected.
pub(super) struct Picked {
    quote: Quote,
    /// It stands in the side chat.
    beside: bool,
}

/// What egui says about selected text. It has no other way to learn of it.
#[derive(Default)]
struct Selected(Option<String>);

impl egui::Plugin for Selected {
    fn debug_name(&self) -> &'static str {
        "selected text"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        for command in &output.platform_output.commands {
            if let egui::OutputCommand::TextSelectionSettled(text) = command {
                self.0 = Some(text.clone());
                ctx.request_repaint();
            }
        }
    }
}

/// Where the mouse went down: whether in the side chat, in which message, and where that began.
#[derive(Clone, Copy)]
struct Press {
    beside: bool,
    at: usize,
    top: f32,
}

/// What the panel shows when it is not the browser.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Side,
    Git,
    Terminal,
}

pub(super) struct Beside {
    pub part: Part,
    /// Where the messages of the chat and of its side chat are, and which part of the window shows them.
    pub marks: Vec<(usize, Rect)>,
    pub over: Rect,
    side_marks: Vec<(usize, Rect)>,
    side_over: Rect,
    press: Option<Press>,
    /// The buttons for a selected part, as far below the beginning of its message, and in which chat.
    offer: Option<(Picked, Press, Pos2, i64)>,
    /// Chats whose page of the browser the user has seen. The panel opens by itself only for the first one.
    seen_pages: HashSet<i64>,
    /// The next frame puts the cursor into this message box.
    pub(super) focus: Option<i64>,
    /// The side chat in whose message box the cursor is.
    writes: Option<i64>,
}

impl Beside {
    pub fn new(ctx: &egui::Context) -> Self {
        ctx.add_plugin(Selected::default());
        Self {
            part: Part::Side,
            marks: Vec::new(),
            over: Rect::NOTHING,
            side_marks: Vec::new(),
            side_over: Rect::NOTHING,
            press: None,
            offer: None,
            seen_pages: HashSet::new(),
            focus: None,
            writes: None,
        }
    }

    fn marks(&self, beside: bool) -> (&[(usize, Rect)], Rect) {
        if beside { (&self.side_marks, self.side_over) } else { (&self.marks, self.over) }
    }
}

/// With which model an agent begins a side chat, and whether a lighter one is looked for once it has named its models.
fn first_model(store: &Store, account: &str, kind: AgentKind, main: &Chat) -> (Option<String>, Option<String>, bool) {
    // If it cannot be read, a light one is right too.
    let (model, effort) = store.last_model(&side::choice(account)).unwrap_or_default();
    if model.is_some() {
        return (model, effort, false);
    }
    if kind == AgentKind::Claude {
        return (Some("haiku".into()), None, true);
    }
    (main.model.clone().filter(|_| main.account == account), None, true)
}

/// Offers for an empty side chat.
fn questions(main: &Tab) -> [&'static str; 3] {
    if main.busy {
        ["What is it doing right now?", "How far is it, and how long will it still take?", "Sum up this chat"]
    } else {
        ["What did it do last?", "What is still open?", "Sum up this chat"]
    }
}

fn side_excerpt(messages: &[vriksh_core::store::Message]) -> Option<String> {
    const MAX: usize = 16_000;
    let mut included = Vec::new();
    let mut size = 0;
    let mut omitted = messages.len() >= 120;
    for message in messages.iter().rev() {
        let role = match message.role {
            Role::User => "User", Role::Agent => "Side agent", _ => continue,
        };
        let words = message.text.trim();
        if words.is_empty() { continue; }
        let words = vriksh_core::secrets::hide_typed(words);
        if size + words.len() + role.len() > MAX {
            omitted = true;
            if included.is_empty() {
                let mut end = MAX - 24;
                while !words.is_char_boundary(end) { end -= 1; }
                included.push(format!("[{role}] {}…", &words[..end]));
            }
            break;
        }
        size += words.len() + role.len();
        included.push(format!("[{role}] {words}"));
    }
    if included.is_empty() { return None; }
    included.reverse();
    let prefix = if omitted { "Recent side chat context (earlier text omitted)" } else { "Side chat context" };
    Some(format!("{prefix}\n\n{}\n\nEnd of side chat context.", included.join("\n\n")))
}

impl VrikshApp {
    /// The chat on screen.
    fn main(&self) -> Option<i64> {
        self.tabs.get(self.active).map(|t| t.chat.id)
    }

    /// The side chat of this chat. It is made when it is needed for the first time.
    fn side_tab(&mut self, main: i64) -> Option<&mut Tab> {
        if !self.sides.contains_key(&main) {
            let known = self.store.side_chat(main).ok().flatten().filter(|chat| self.store.accounts.get(&chat.account).is_some());
            if let Err(error) = self.open_side(main, known) {
                self.tell_problem(format!("The side chat could not be saved: {error}"));
                return None;
            }
        }
        self.sides.get_mut(&main)
    }

    fn open_side(&mut self, main: i64, known: Option<Chat>) -> Result<(), Box<dyn Error + Send + Sync>> {
        let Some(tab) = self.tabs.iter().find(|t| t.chat.id == main) else { return Ok(()) };
        let mut lightest = false;
        let chat = match known {
            Some(chat) => chat,
            None => {
                let (model, effort, light) = first_model(&self.store, &tab.chat.account, tab.chat.agent, &tab.chat);
                lightest = light;
                let mode = side::side_mode(tab.chat.agent).into();
                let mut chat = Chat { id: 0, title: "Side chat".into(), model, effort, mode, conversation: None, open: false, ..tab.chat.clone() };
                chat.id = self.store.add_side_chat(main, &chat)?;
                chat
            }
        };
        let mut side = Tab::open(&self.store, chat);
        side.links = self.links.clone();
        side.project = tab.project.clone();
        let mut beside = Side::new(main);
        beside.lightest = lightest;
        side.side = Some(beside);
        self.sides.insert(main, side);
        Ok(())
    }

    /// The chat is closed or gone, and so is what stands beside it.
    pub(super) fn end_side(&mut self, main: i64) {
        self.beside.seen_pages.remove(&main);
        let Some(mut side) = self.sides.remove(&main) else { return };
        side.end(&self.store);
        side.disconnect();
        if !side.started() {
            let _ = self.store.delete_if_empty(side.chat.id);
        }
    }

    pub(super) fn add_side_to_draft(&mut self) {
        let Some(main) = self.main() else { return };
        let Some(side) = self.sides.get(&main).filter(|side| !side.busy) else { return };
        match self.store.messages(side.chat.id, None, 120) {
            Ok(messages) => {
                if let Some(text) = side_excerpt(&messages) { self.into_draft(&text); }
            }
            Err(error) => self.tell_problem(format!("The side chat could not be read. {error}")),
        }
    }

    pub(super) fn new_side(&mut self) {
        let Some(main) = self.main() else { return };
        let unsent = self.sides.get_mut(&main).map(|side| side.take_unsent(&self.store));
        self.end_side(main);
        self.beside.seen_pages.insert(main);
        if let Err(error) = self.open_side(main, None) {
            self.tell_problem(format!("The side chat could not be saved: {error}"));
        }
        // The old one cannot be opened again, so what waits there comes along.
        if let Some((side, (text, images, quote))) = self.sides.get_mut(&main).zip(unsent) {
            (side.draft, side.images, side.quote) = (text, images, quote);
        }
        self.focus_side();
    }

    fn focus_side(&mut self) {
        self.beside.focus = self.main().and_then(|main| self.sides.get(&main)).map(|side| side.chat.id);
    }

    pub(super) fn show_side(&mut self, on: bool) {
        if self.main().is_none() {
            return;
        }
        self.show_browser(false);
        self.beside.part = Part::Side;
        self.layout.open_beside(on);
        self.persist();
        if on {
            self.focus_side();
        }
    }

    /// The Git of the project or a terminal, in the panel.
    pub(super) fn show_part(&mut self, part: Part) {
        self.show_side(true);
        if part != Part::Side && self.main().is_some() {
            (self.beside.part, self.beside.focus) = (part, None);
        }
    }

    /// The user writes in the side chat of this chat.
    pub(super) fn writes_beside(&self, _ctx: &egui::Context) -> Option<i64> {
        self.beside.writes.filter(|main| self.layout.beside() && Some(*main) == self.main())
    }

    /// Agents of side chats that nobody looks at end, because each one takes memory. They go on with the next question.
    pub(super) fn rest_sides(&mut self) {
        let seen = self.main().filter(|_| self.layout.beside());
        for (main, side) in &mut self.sides {
            if Some(*main) != seen && !side.busy && !side.signing_in && side.connected() {
                side.disconnect();
            }
        }
        // The first page of a chat opens the panel. After that it is the user's choice.
        let Some(chat) = self.main() else { return };
        if self.browsing.pages.get(&chat).is_some_and(|page| !page.url().is_empty()) && self.beside.seen_pages.insert(chat) && !self.layout.beside() {
            self.beside.part = Part::Side;
            self.layout.open_beside(true);
            self.persist();
        }
    }

    /// Asks the side chat, which learns first how the main chat stands.
    fn ask_side(&mut self, what: What) {
        let Some(main) = self.main() else { return };
        if self.side_tab(main).is_some() {
            self.ask_side_of(main, what);
        }
    }

    pub(super) fn ask_side_of(&mut self, main: i64, what: What) {
        let tab = self.tabs.iter().find(|t| t.chat.id == main);
        let (Some(tab), Some(side)) = (tab, self.sides.get_mut(&main)) else { return };
        if side.busy {
            return;
        }
        if side.chat.project != tab.chat.project || side.place() != tab.place() {
            side.copy.clone_from(&tab.copy);
            side.moved_to(&tab.chat.project);
            side.save(&self.store);
        }
        side.project = tab.project.clone();
        side.selected = side.quote.as_ref().filter(|_| what == What::Draft).map(|quote| tab.about_quote(quote)).unwrap_or_default();
        if let Some(beside) = &mut side.side {
            beside.look(tab);
        }
        match what {
            What::Edit => side.send_edit(&self.store, &self.programs, &self.tell),
            What::Waiting(id) => _ = side.send_waiting(&self.store, &self.programs, &self.tell, id),
            What::Draft => {
                if side.draft.trim().is_empty() && side.quote.is_some() {
                    side.draft = "What is this?".into();
                }
                side.send(&self.store, &self.programs, &self.tell);
            }
        }
        side.show_end();
    }

    /// One of the offers. What is typed already stays.
    pub(super) fn ask_beside(&mut self, question: &str) {
        let Some(side) = self.main().and_then(|main| self.side_tab(main)) else { return };
        let typed = std::mem::replace(&mut side.draft, question.to_owned());
        self.ask_side(What::Draft);
        if let Some(side) = self.main().and_then(|main| self.sides.get_mut(&main)).filter(|side| side.busy) {
            side.draft = typed;
        }
    }

    /// A click in the side chat.
    pub(super) fn act_beside(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Send => self.ask_side(What::Draft),
            Act::SendEdit => self.ask_side(What::Edit),
            Act::Waiting(id, Do::Send) => self.ask_side(What::Waiting(id)),
            Act::Account(id) => self.switch_agent(self.active, &id, true),
            Act::Model(_) | Act::Effort(_) | Act::Stop | Act::Again | Act::Wait(_) | Act::Waiting(..) | Act::Attach | Act::DropImage(_) | Act::Answer(..) | Act::SignIn
            | Act::CancelSignIn | Act::Hide(..) | Act::Edit(_) | Act::CancelEdit | Act::Open(..) | Act::UsualSandbox | Act::Unquote => self.act_in(act, true, ctx),
            act => self.act(act, ctx),
        }
    }

    /// For another agent in a side chat: a light model of it.
    pub(super) fn light_model(store: &Store, side: &mut Tab, main: &Chat) {
        let (model, effort, lightest) = first_model(store, &side.chat.account, side.chat.agent, main);
        side.chat.mode = side::side_mode(side.chat.agent).into();
        (side.chat.model, side.chat.effort) = (model, effort);
        if let Some(beside) = &mut side.side {
            beside.lightest = lightest;
        }
    }

    pub(super) fn quote(&mut self, picked: Picked, beside: bool) {
        self.beside.offer = None;
        let Picked { mut quote, beside: from_side } = picked;
        if !beside {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.quote = Some(quote);
                self.beside.focus = Some(tab.chat.id);
            }
            return;
        }
        if from_side {
            quote.at = None;
        }
        self.show_side(true);
        if let Some(side) = self.main().and_then(|main| self.side_tab(main)) {
            side.quote = Some(quote);
        }
        self.focus_side();
    }

    /// The panel, below the title bar at the right of the chat.
    pub(super) fn panel(&mut self, ui: &mut Ui) {
        self.beside.side_marks.clear();
        self.beside.side_over = Rect::NOTHING;
        let Some(main) = self.main() else { return };
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0., look::veil(5));
        let large = self.browsing.big == Some(main);
        let page = self.browsing.pages.contains_key(&main);
        let head = Rect::from_min_size(area.min + vec2(8., 4.), vec2(area.width() - 14., HEIGHT + 4.));
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("panel head").max_rect(head).layout(Layout::left_to_right(Align::Center)));
        row.spacing_mut().item_spacing.x = 4.;
        let git = self.tabs.get(self.active).is_some_and(|tab| !tab.chat.project.is_empty());
        if self.beside.part == Part::Git && !git {
            self.beside.part = Part::Side;
        }
        let part = self.beside.part;
        for (words, shows, there) in [("Side chat", Some(Part::Side), true), ("Git", Some(Part::Git), git), ("Terminal", Some(Part::Terminal), true), ("Browser", None, page)] {
            if !there {
                continue;
            }
            let chosen = if large { shows.is_none() } else { shows == Some(part) };
            let text = RichText::new(words).color(if chosen { ink() } else { dim() });
            let button = if chosen { Button::new(text).fill(look::chosen()) } else { quiet(text) };
            if row.add(button).clicked() && !chosen {
                self.acts.push(shows.map_or(Act::ShowBrowser(true), Act::ShowPart));
            }
        }
        row.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon(ui, Icon::Close, "Close the panel").clicked() {
                self.acts.push(Act::ShowSide(false));
            }
            let started = self.sides.get(&main).is_some_and(Tab::started);
            if !large && part == Part::Side && started && icon(ui, Icon::Plus, "New side chat").clicked() {
                self.acts.push(Act::NewSide);
            }
        });
        let below = area.with_min_y(head.bottom() + 2.);
        workspace::region(ui, "beside", below, |ui| {
            if large {
                self.browsing.large(ui, main, &mut self.acts);
            } else {
                match part {
                    Part::Side => self.side_chat(ui, main),
                    Part::Git => self.git_page(ui),
                    Part::Terminal => self.terminal_page(ui),
                }
            }
        });
    }

    fn side_chat(&mut self, ui: &mut Ui, main: i64) {
        if self.side_tab(main).is_none() {
            return;
        }
        let (Some(tab), Some(side)) = (self.tabs.get(self.active), self.sides.get_mut(&main)) else { return };
        let mut area = ui.max_rect();
        let id = side.chat.id;
        // The browser stays in view above the chat, as large as the chat has room for it.
        let mut top = ui.new_child(egui::UiBuilder::new().id_salt("card").max_rect(area.shrink2(vec2(12., 0.))));
        let high = area.height() * if side.started() { 0.3 } else { 0.42 };
        let browser = self.browsing.small(&mut top, main, high, &mut self.acts);
        if side.started() && !side.busy
            && hint(top.add(quiet("Add side chat to draft")), "Copies the recent side conversation into the main draft for you to review.").clicked()
        {
            self.acts.push(Act::AddSideToDraft);
        }
        if browser || side.started() && !side.busy {
            area.min.y = top.min_rect().bottom() + 8.;
        }
        let height_id = Id::unique(("side height", id));
        let height = ui.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(84.);
        let y = (area.bottom() - 8. - height).max(area.top() + 20.);
        let mut acts = Vec::new();
        let over = area.with_max_y(y - 4.);
        self.beside.side_over = over;
        if side.started() {
            workspace::region(ui, "side messages", over, |ui| {
                let room = message::Room { area: over, above: 4., below: 14., rail: 4., margin: 14., beside: true };
                message::all(ui, side, room, &mut self.markdown, &mut self.glide, &mut acts, &mut self.beside.side_marks, |_, _| {});
                glide::begin(&mut self.glide, ui, over, id);
            });
        } else {
            workspace::region(ui, "side offers", over, |ui| {
                // In a low window the offers need the room more than the words about it.
                let low = over.height() < 230.;
                ui.add_space((over.height() * 0.5 - if low { 80. } else { 100. }).max(4.));
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Ask about this chat").font(egui::FontId::new(17., look::bold())));
                    ui.add_space(2.);
                    let about = "It sees how the main chat stands, also while the agent works. It cannot change anything.";
                    if !low {
                        ui.scope(|ui| {
                            ui.set_max_width((over.width() - 40.).min(300.));
                            ui.add(Label::new(RichText::new(about).small().color(dim())).wrap());
                        });
                        ui.add_space(8.);
                    }
                    if tab.started() {
                        // Only whole ones, in a very low window too.
                        let fit = ((over.bottom() - ui.cursor().top()) / (controls::HEIGHT + ui.spacing().item_spacing.y)) as usize;
                        for question in questions(tab).into_iter().take(fit) {
                            if ui.add(quiet(question).wrap()).clicked() {
                                self.acts.push(Act::AskBeside(question));
                            }
                        }
                    }
                });
            });
        }
        let rect = Rect::from_min_max(pos2(area.left() + 10., y), pos2(area.right() - 10., area.bottom() - 8.));
        let mut dock = ui.new_child(egui::UiBuilder::new().id_salt(("side dock", id)).max_rect(rect));
        dock.spacing_mut().item_spacing.y = 5.;
        ScrollArea::vertical().id_salt("side alerts").max_height((area.height() * 0.55).max(100.)).overlay(&mut dock, |ui| {
            notices(ui, side, look::raised(), self.codex_sandbox == Some(false), None, &mut acts);
            for ask in &mut side.asks {
                asking(ui, ask, look::raised(), &mut acts);
            }
        });
        composer::compose(&mut dock, side, &mut acts, &self.limits, &self.accounts, &mut self.voice, Default::default());
        let writes = ui.memory(|m| m.has_focus(composer::draft_id(id)));
        // Its agent starts when the user begins to write, so that the answer comes sooner.
        if writes && self.beside.writes != Some(main) {
            side.connect(&self.programs, &self.tell);
        }
        self.beside.writes = writes.then_some(main);
        let h = dock.min_rect().height();
        if (height - h).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(height_id, h));
            ui.ctx().request_repaint();
        }
        self.acts.extend(acts.into_iter().map(|act| Act::Side(Box::new(act))));
    }

    /// Offers to ask about what the user has just selected.
    pub(super) fn selection(&mut self, ctx: &egui::Context) {
        if let Some(chat) = self.beside.focus.take() {
            ctx.memory_mut(|m| m.request_focus(composer::draft_id(chat)));
        }
        let settled = ctx.with_plugin(|selected: &mut Selected| selected.0.take()).flatten();
        let Some(main) = self.main().filter(|_| self.settings.is_none() && self.modal.is_none() && self.points.is_none()) else {
            (self.beside.offer, self.beside.press) = (None, None);
            return;
        };
        let (pressed, pointer, escape) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.interact_pos(), i.key_pressed(Key::Escape)));
        let area = Id::unique("ask about it");
        let on_offer = pointer.is_some_and(|p| ctx.layer_id_at(p).is_some_and(|layer| layer.id == area));
        if escape || (pressed && !on_offer) || self.beside.offer.as_ref().is_some_and(|offer| offer.3 != main) {
            self.beside.offer = None;
        }
        if let Some(p) = pointer.filter(|_| pressed && !on_offer) {
            let background = ctx.layer_id_at(p).is_none_or(|layer| layer.order == egui::Order::Background);
            self.beside.press = [false, true].into_iter().filter(|_| background).find_map(|beside| {
                let (marks, over) = self.beside.marks(beside);
                let (at, mark) = marks.iter().find(|(_, mark)| over.contains(p) && mark.contains(p))?;
                Some(Press { beside, at: *at, top: mark.top() })
            });
        }
        if let (Some(text), Some(press), Some(p)) = (settled.filter(|text| !text.trim().is_empty()), self.beside.press, pointer) {
            let from = if press.beside { self.sides.get(&main) } else { self.tabs.get(self.active) };
            let at = from.map(|tab| tab.step_with(press.at, &text));
            let text = match (from, at) {
                (Some(tab), Some(at)) => side::whole_words(&tab.messages[at].visible(), text.trim()),
                _ => text.trim().to_owned(),
            };
            let picked = Picked { quote: Quote { text, at }, beside: press.beside };
            let top = self.beside.marks(press.beside).0.iter().find(|(at, _)| *at == press.at).map_or(press.top, |(_, mark)| mark.top());
            self.beside.offer = Some((picked, press, pos2(p.x, p.y - top), main));
        }
        let Some((picked, press, below, _)) = &self.beside.offer else { return };
        let (marks, over) = self.beside.marks(press.beside);
        // It moves with its message, and is gone while that is out of view.
        let Some(mark) = marks.iter().find(|(at, _)| *at == press.at) else { return };
        let place = pos2(below.x, mark.1.top() + below.y);
        if !over.expand(4.).contains(place) {
            return;
        }
        let mut chosen = None;
        let menu = egui::Area::new(area).order(egui::Order::Foreground).fixed_pos(place + vec2(6., 10.)).constrain_to(ctx.content_rect().shrink(8.));
        menu.show(ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let offers: &[(&str, bool)] = if picked.beside { &[("Ask about this", true)] } else { &[("Ask about this", true), ("Quote in message", false)] };
                    for (words, beside) in offers {
                        if ui.add(quiet(*words)).clicked() {
                            chosen = Some(*beside);
                        }
                    }
                });
            });
        });
        if let Some(beside) = chosen {
            if let Some((picked, ..)) = self.beside.offer.take() {
                self.acts.push(Act::Quote(picked, beside));
            }
        }
    }
}
