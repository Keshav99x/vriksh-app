//! The terminal beside the chat. It belongs to the folder and not to the chat, so it goes on when the chat is closed.
use super::*;
use crate::controls::{context_menu, quiet, small_icon, HEIGHT};
use crate::terminal::{bytes, Size, Terminal, NARROWEST};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{FontId, Pos2, Rect, Stroke, StrokeKind};

/// More at once in one folder would hardly be found again.
const MOST: usize = 6;
/// So many lines go to the agent if nothing is selected.
const LINES: usize = 60;

#[derive(Default)]
struct Place {
    all: Vec<Terminal>,
    shown: usize,
    /// Lines that were pasted and would each run at once.
    pasted: Option<String>,
    problem: Option<String>,
    /// Turns of the wheel that were less than a line.
    turned: f32,
    focus: bool,
    actions: Vec<(&'static str, &'static str)>,
    checked: Option<std::time::Instant>,
}

/// The terminals of each folder.
#[derive(Default)]
pub struct Terminals(HashMap<PathBuf, Place>);

impl Terminals {
    /// Ends all of them.
    pub fn end(&mut self) {
        self.0.clear();
    }

    /// For the tests.
    pub fn shown(&self, folder: &Path) -> Option<&Terminal> {
        self.0.get(folder).and_then(|place| place.all.get(place.shown))
    }
}

/// The sixteen colours that programs call by name: for the dark window, and darker ones for the light one.
const DARK: [u32; 16] = [0x3b4252, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xc8ccd4, 0x6b7280, 0xf08a92, 0xb5e08e, 0xf5d58c, 0x86c5ff, 0xdb9aee, 0x7bd3de, 0xffffff];
const LIGHT: [u32; 16] = [0x24292f, 0xb42318, 0x1a7f37, 0x8a6100, 0x0a5cc2, 0x8a3ffc, 0x0e7490, 0x57606a, 0x4b5563, 0xcf222e, 0x116329, 0x7a5200, 0x0550ae, 0x6f2dbd, 0x155e75, 0x111827];

fn rgb(n: u32) -> Color32 {
    let [_, r, g, b] = n.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// `None` is the colour that is there without any.
fn colour(colour: Color, bold: bool) -> Option<Color32> {
    let named = |n: usize| rgb(if look::is_light() { LIGHT } else { DARK }[n]);
    match colour {
        Color::Spec(c) => Some(Color32::from_rgb(c.r, c.g, c.b)),
        Color::Indexed(n @ 0..8) if bold => Some(named(usize::from(n) + 8)),
        Color::Indexed(n @ 0..16) => Some(named(usize::from(n))),
        Color::Indexed(n @ 16..232) => {
            let part = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            let n = n - 16;
            Some(Color32::from_rgb(part(n / 36), part(n / 6 % 6), part(n % 6)))
        }
        Color::Indexed(n) => Some(Color32::from_gray(8 + 10 * (n - 232))),
        Color::Named(name) => match name as usize {
            n @ 0..8 if bold => Some(named(n + 8)),
            n @ 0..16 => Some(named(n)),
            _ if name == NamedColor::BrightForeground => Some(ink()),
            n if n >= NamedColor::DimBlack as usize && n <= NamedColor::DimWhite as usize => Some(named(n - NamedColor::DimBlack as usize).gamma_multiply(0.7)),
            _ if name == NamedColor::DimForeground => Some(dim()),
            _ => None,
        },
    }
}

/// One piece of a line that looks the same all along.
struct Run {
    line: usize,
    column: usize,
    text: String,
    ink: Color32,
    under: bool,
    through: bool,
}

/// Draws what the terminal shows. Returns how large a letter is.
fn paint(ui: &Ui, rect: Rect, terminal: &Terminal, font: &FontId, cell: egui::Vec2, focused: bool) {
    let at = |line: usize, column: usize| -> Pos2 { rect.min + vec2(column as f32 * cell.x, line as f32 * cell.y) };
    let painter = ui.painter_at(rect.expand(2.));
    let (mut runs, mut fills): (Vec<Run>, Vec<(Rect, Color32)>) = (Vec::new(), Vec::new());
    let cursor = {
        let term = terminal.term.lock();
        let content = term.renderable_content();
        let offset = i32::try_from(content.display_offset).unwrap_or(0);
        for one in content.display_iter {
            let (Ok(line), column, flags) = (usize::try_from(one.point.line.0 + offset), one.point.column.0, one.cell.flags) else { continue };
            if flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let wide = if flags.contains(Flags::WIDE_CHAR) { 2. } else { 1. };
            let (mut front, mut back) = (colour(one.cell.fg, flags.contains(Flags::BOLD)), colour(one.cell.bg, false));
            if flags.contains(Flags::INVERSE) {
                (front, back) = (Some(back.unwrap_or(look::behind())), Some(front.unwrap_or(ink())));
            }
            let selected = content.selection.is_some_and(|selection| selection.contains(one.point));
            if let Some(back) = if selected { Some(ui.visuals().selection.bg_fill) } else { back } {
                let place = Rect::from_min_size(at(line, column), vec2(cell.x * wide, cell.y));
                match fills.last_mut() {
                    // One area has no seams.
                    Some((last, same)) if *same == back && last.top() == place.top() && (last.right() - place.left()).abs() < 0.1 => last.max.x = place.max.x,
                    _ => fills.push((place, back)),
                }
            }
            if flags.contains(Flags::HIDDEN) || one.cell.c.is_control() {
                continue;
            }
            let mut front = front.unwrap_or(ink());
            if flags.contains(Flags::DIM) {
                front = front.gamma_multiply(0.7);
            }
            let (under, through) = (flags.intersects(Flags::ALL_UNDERLINES), flags.contains(Flags::STRIKEOUT));
            if one.cell.c == ' ' && !under && !through {
                continue;
            }
            // Other letters can come from another font and be wider or narrower, so each has a place of its own.
            let plain = one.cell.c.is_ascii();
            match runs.last_mut() {
                Some(run) if plain && run.line == line && run.column + run.text.len() == column && run.text.is_ascii() && (run.ink, run.under, run.through) == (front, under, through) => run.text.push(one.cell.c),
                _ => {
                    let mut text = one.cell.c.to_string();
                    text.extend(one.cell.zerowidth().into_iter().flatten());
                    runs.push(Run { line, column, text, ink: front, under, through });
                }
            }
        }
        usize::try_from(content.cursor.point.line.0 + offset).ok().map(|line| (line, content.cursor.point.column.0, content.cursor.shape))
    };
    for (place, fill) in fills {
        painter.rect_filled(place, 0., fill);
    }
    for run in runs {
        let place = at(run.line, run.column);
        let wide = run.text.chars().count() as f32 * cell.x;
        painter.text(place, egui::Align2::LEFT_TOP, &run.text, font.clone(), run.ink);
        let stroke = Stroke::new(1., run.ink);
        if run.under {
            painter.hline(place.x..=place.x + wide, place.y + cell.y - 1.5, stroke);
        }
        if run.through {
            painter.hline(place.x..=place.x + wide, place.y + cell.y / 2., stroke);
        }
    }
    if let Some((line, column, shape)) = cursor.filter(|(_, _, shape)| *shape != CursorShape::Hidden && !terminal.ended()) {
        let place = Rect::from_min_size(at(line, column), cell);
        match shape {
            _ if !focused => _ = painter.rect_stroke(place, 0., Stroke::new(1., dim()), StrokeKind::Inside),
            CursorShape::Beam => _ = painter.rect_filled(place.with_max_x(place.left() + 2.), 0., ink()),
            CursorShape::Underline => _ = painter.rect_filled(place.with_min_y(place.bottom() - 2.), 0., ink()),
            _ => _ = painter.rect_filled(place, 0., ink().gamma_multiply(0.55)),
        }
    }
}

fn project_actions(folder: &Path) -> Vec<(&'static str, &'static str)> {
    use std::io::Read;
    let mut actions = Vec::new();
    if folder.join("Cargo.toml").is_file() {
        actions.extend([("Start", "cargo run"), ("Test", "cargo test"), ("Build", "cargo build")]);
    } else if let Ok(file) = std::fs::File::open(folder.join("package.json")) {
        let mut bytes = Vec::new();
        if file.take(256 * 1024).read_to_end(&mut bytes).is_ok() {
            if let Ok(package) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                for (script, label, command) in [
                    ("start", "Start", "npm.cmd run start"), ("dev", "Start", "npm.cmd run dev"),
                    ("test", "Test", "npm.cmd run test"), ("build", "Build", "npm.cmd run build"),
                ] {
                    if package["scripts"][script].is_string() && !actions.iter().any(|(name, _)| *name == label) {
                        actions.push((label, command));
                    }
                }
            }
        }
    }
    actions
}

impl Place {
    fn quick_actions(&mut self, ui: &mut Ui, folder: &Path, size: Size) {
        if self.checked.is_none_or(|at| at.elapsed().as_secs() >= 3) {
            self.checked = Some(std::time::Instant::now());
            self.actions = project_actions(folder);
        }
        if self.actions.is_empty() { return; }
        let mut run = None;
        ui.horizontal_wrapped(|ui| {
            for &(label, command) in &self.actions {
                if hint(ui.add_enabled(self.all.len() < MOST, Button::new(label)), command).clicked() { run = Some(command); }
            }
        });
        if let Some(command) = run {
            let number = (1..).find(|n| self.all.iter().all(|t| t.number != *n)).unwrap_or(1);
            let ctx = ui.ctx().clone();
            match Terminal::project_action(folder, command, size, number, move || ctx.request_repaint()) {
                Ok(terminal) => {
                    self.all.push(terminal);
                    (self.shown, self.problem, self.focus) = (self.all.len() - 1, None, true);
                }
                Err(error) => self.problem = Some(format!("Could not start {command}. {error}")),
            }
        }
    }

    fn open(&mut self, folder: &Path, size: Size, ctx: &egui::Context) {
        let number = (1..).find(|n| self.all.iter().all(|t| t.number != *n)).unwrap_or(1);
        let ctx = ctx.clone();
        match Terminal::start(folder, size, number, move || ctx.request_repaint()) {
            Ok(terminal) => {
                self.all.push(terminal);
                (self.shown, self.problem, self.focus) = (self.all.len() - 1, None, true);
            }
            Err(error) => self.problem = Some(format!("The terminal could not be opened: {error}.")),
        }
    }

    /// The numbers, a new one, and what can be done with the one that is shown. Returns what goes to the agent.
    fn head(&mut self, ui: &mut Ui, folder: &Path, size: Size) -> Option<String> {
        let mut given = None;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if let Some(terminal) = self.all.get(self.shown) {
                if hint(ui.add(quiet("Give to the agent")), "Puts what is selected here, or the last lines, into your message. You can read it before you send it.").clicked() {
                    given = Some(terminal.selected().unwrap_or_else(|| terminal.last(LINES)));
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                for at in 0..self.all.len() {
                    let (title, number) = (self.all[at].title(), self.all[at].number);
                    let button = if at == self.shown { Button::new(number.to_string()).fill(look::chosen()) } else { quiet(number.to_string()) };
                    let r = ui.add(button);
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, at == self.shown, format!("Terminal {number}")));
                    if hint(r, if title.is_empty() { format!("Terminal {number}") } else { title }).clicked() {
                        (self.shown, self.focus) = (at, true);
                    }
                }
                if self.all.len() < MOST && controls::icon(ui, Icon::Plus, "New terminal").clicked() {
                    self.open(folder, size, ui.ctx());
                }
                if !self.all.is_empty() {
                    let (rect, _) = ui.allocate_exact_size(vec2(HEIGHT, HEIGHT), Sense::hover());
                    let words = if self.all.get(self.shown).is_some_and(Terminal::works) { "End this terminal and what runs in it" } else { "End this terminal" };
                    if small_icon(ui, rect, Icon::Close, words, false, true).clicked() {
                        self.all.remove(self.shown);
                        self.shown = self.shown.min(self.all.len().saturating_sub(1));
                        (self.pasted, self.focus) = (None, true);
                    }
                }
            });
        });
        given
    }
}

/// What the user typed goes to the shell. Returns text to paste that has to be asked about.
fn typed(ui: &Ui, terminal: &Terminal, page: i32) -> Option<String> {
    let mut asked = None;
    let mode = terminal.mode();
    let events = ui.input(|i| i.events.clone());
    let mut said: Vec<u8> = Vec::new();
    for event in events {
        match event {
            egui::Event::Text(text) => {
                let alt = ui.input(|i| i.modifiers.alt && !i.modifiers.ctrl);
                if alt {
                    said.push(0x1b);
                }
                said.extend(text.bytes());
            }
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => said.extend(text.bytes()),
            // Windows sends these in place of the keys.
            egui::Event::Copy => match terminal.selected() {
                Some(text) => {
                    ui.ctx().copy_text(text);
                    terminal.unselect();
                }
                None => said.push(3),
            },
            egui::Event::Cut => said.push(0x18),
            egui::Event::Paste(text) => {
                // The last end of a line would run it before it was read.
                let text = text.trim_end_matches(['\r', '\n']).to_owned();
                if text.contains('\n') && !terminal.takes_a_block() { asked = Some(text) } else { terminal.paste(&text) }
            }
            egui::Event::Key { key: Key::PageUp, pressed: true, modifiers, .. } if modifiers.shift && !mode.contains(TermMode::ALT_SCREEN) => terminal.wheel(page),
            egui::Event::Key { key: Key::PageDown, pressed: true, modifiers, .. } if modifiers.shift && !mode.contains(TermMode::ALT_SCREEN) => terminal.wheel(-page),
            egui::Event::Key { key, pressed: true, modifiers, .. } => said.extend(bytes(key, modifiers, mode).unwrap_or_default()),
            _ => {}
        }
    }
    if !said.is_empty() {
        terminal.unselect();
        terminal.write(said);
    }
    asked
}

impl VrikshApp {
    pub(super) fn terminal_page(&mut self, ui: &mut Ui) {
        let Some(folder) = self.tabs.get(self.active).and_then(|tab| tab.working_folder(&self.programs).ok()) else { return };
        let area = ui.available_rect_before_wrap().shrink2(vec2(12., 6.));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("terminal", &folder)).max_rect(area));
        let ui = &mut ui;
        let font = FontId::monospace(egui::TextStyle::Monospace.resolve(ui.style()).size);
        let cell = ui.ctx().fonts_mut(|f| vec2(f.glyph_width(&font, 'M'), f.row_height(&font).ceil()));
        let fits = |rect: Rect| Size { columns: ((rect.width() / cell.x) as usize).max(NARROWEST), lines: ((rect.height() / cell.y) as usize).max(4) };
        let place = self.terminals.0.entry(folder.clone()).or_insert_with(|| Place { focus: true, ..Place::default() });
        let size = fits(area.with_min_y(area.top() + HEIGHT + 6.));
        place.quick_actions(ui, &folder, size);
        let given = place.head(ui, &folder, size);
        if let Some(problem) = &place.problem {
            ui.add(Label::new(RichText::new(problem).color(amber())).wrap());
        }
        if place.all.is_empty() {
            ui.add_space(8.);
            ui.add(Label::new(RichText::new("A terminal in the folder of this project. It has all your rights, and no agent can write into it. It goes on when you close the chat, and ends when Vriksh ends.").color(dim())).wrap());
            if ui.add(look::primary("Open a terminal")).clicked() {
                place.open(&folder, fits(area.with_min_y(area.top() + HEIGHT + 6.)), ui.ctx());
            }
            return;
        }
        if let Some(text) = place.pasted.clone() {
            let (mut yes, mut no) = (false, false);
            notices::card(ui, look::card(), true, false, |ui| {
                ui.add(Label::new(format!("This has {} lines, and each one runs as soon as it is pasted.", text.lines().count())).wrap());
                ui.horizontal(|ui| {
                    yes = ui.button("Paste and run them").clicked();
                    no = ui.add(quiet("Do not paste")).clicked();
                });
            });
            if yes {
                place.all[place.shown].paste(&text);
            }
            if yes || no {
                (place.pasted, place.focus) = (None, true);
            }
        }
        let rect = ui.available_rect_before_wrap();
        let terminal = &mut place.all[place.shown];
        let size = fits(rect);
        terminal.resize(size);
        let r = ui.interact(rect, ui.scope_id().with(terminal.number), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Terminal, true, "Terminal"));
        if std::mem::take(&mut place.focus) || r.clicked() || r.drag_started() {
            r.request_focus();
        }
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(searching::own_keys(), r.id));
            // Tab, the arrows and Escape belong to the shell and not to the window.
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            if let Some(text) = typed(ui, terminal, size.lines as i32 - 1) {
                place.pasted = Some(text);
            }
        }
        let place_of = |at: Pos2| {
            let (x, y) = (((at.x - rect.left()) / cell.x).max(0.), ((at.y - rect.top()) / cell.y).max(0.));
            (y as usize, x as usize, x.fract() > 0.5)
        };
        if let Some(at) = r.interact_pointer_pos() {
            let (line, column, right) = place_of(at);
            if r.triple_clicked() {
                terminal.select(line, column, right, Some(3));
            } else if r.double_clicked() {
                terminal.select(line, column, right, Some(2));
            } else if r.drag_started_by(egui::PointerButton::Primary) {
                let (line, column, right) = place_of(ui.input(|i| i.pointer.press_origin()).unwrap_or(at));
                terminal.select(line, column, right, Some(1));
            } else if r.dragged_by(egui::PointerButton::Primary) {
                terminal.select(line, column, right, None);
            } else if r.clicked() {
                terminal.unselect();
            }
        }
        if r.contains_pointer() {
            place.turned += ui.input(|i| i.smooth_scroll_delta().y) / cell.y;
            let lines = place.turned.trunc();
            place.turned -= lines;
            terminal.wheel(lines as i32);
        }
        let mut hands = None;
        context_menu(&r, |ui| {
            let selected = terminal.selected();
            if ui.add_enabled_ui(selected.is_some(), |ui| Row::new("Copy").show(ui)).inner.clicked() {
                ui.ctx().copy_text(selected.clone().unwrap_or_default());
                terminal.unselect();
                ui.close();
            }
            if Row::new("Paste").show(ui).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                r.request_focus();
                ui.close();
            }
            if Row::new("Give to the agent").show(ui).clicked() {
                hands = Some(selected.unwrap_or_else(|| terminal.last(LINES)));
                ui.close();
            }
        });
        paint(ui, rect, terminal, &font, cell, r.has_focus());
        if terminal.ended() {
            ui.painter().text(rect.left_bottom(), egui::Align2::LEFT_BOTTOM, "This terminal has ended.", egui::TextStyle::Body.resolve(ui.style()), dim());
        }
        if let Some(text) = given.or(hands).filter(|text| !text.trim().is_empty()) {
            // More marks than the text itself has, so that it cannot end the block.
            let marks = "`".repeat(text.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
            let text = vriksh_core::secrets::hide(text.trim_end());
            self.into_draft(&format!("My terminal shows:\n{marks}\n{text}\n{marks}"));
        }
    }
}
