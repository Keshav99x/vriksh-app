//! Formulas, diagrams and pictures in a reply. The text of the reply itself is never changed: this only decides how it is shown.
//! Formulas are drawn on a thread of their own, and everything else that is read here goes through the reader process (see `tab::reading`).
//! A picture from the internet is loaded only after a click, because its address could tell someone else what was written.

use crate::install::{self, Progress};
use crate::{look, programs};
use egui::{vec2, Color32, ColorImage, Label, RichText, Sense, TextureHandle, Ui, Vec2};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The kind of block that stands for a picture on a line of its own.
const PICTURE: &str = "vriksh-picture";
/// What the reader process gets: a diagram for a dark or a light window, or a picture of any kind.
pub const DARK: &str = "mermaid-dark";
pub const LIGHT: &str = "mermaid-light";
pub const ANY: &str = "picture";
/// Formulas are a little larger than the text, as in books.
const LARGER: f32 = 1.08;
/// How far a formula in the text may reach into the gaps to the lines above and below. A higher one gets a line of its own.
const BESIDE: f32 = 11.0;
/// More than this is not a formula or a diagram that anyone could read.
const LONGEST_FORMULA: usize = 6000;
const LONGEST_DIAGRAM: usize = 60_000;
const DEEPEST: usize = 60;
const BIGGEST_DOWNLOAD: u64 = 25 << 20;
const PATIENCE: Duration = Duration::from_secs(30);
/// So many drawn things are kept. After that, those that were not seen for a while go.
const KEPT: usize = 300;
const SHOWN: Vec2 = vec2(560.0, 420.0);

#[derive(Clone, PartialEq, Eq, Hash)]
enum What {
    Formula { tex: String, inline: bool, colour: Color32, pixels: u32 },
    Diagram { text: String, dark: bool },
    /// The place of the message is part of it: an agent may write a picture anew, and the next message shows the new one.
    Local { path: PathBuf, chat: i64, at: usize },
    Internet(String),
}

#[derive(Clone)]
struct Drawn {
    picture: TextureHandle,
    /// In points.
    size: Vec2,
    /// How much of a formula is below the line.
    depth: f32,
    /// What opens with a click.
    file: Option<PathBuf>,
}

#[derive(Clone)]
enum State {
    Waits,
    Ready(Drawn),
    Failed(String),
}

#[derive(Default)]
struct Inner {
    all: HashMap<What, (State, u64)>,
    formulas: Option<Sender<What>>,
    files: Option<Sender<What>>,
    /// This app, which starts itself to read a file.
    reader: Option<PathBuf>,
}

#[derive(Clone, Default)]
pub struct Rich(Arc<Mutex<Inner>>);

/// Where a reply stands.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub chat: i64,
    pub at: usize,
    pub project: &'a str,
    /// The agent is still writing it.
    pub writing: bool,
}

impl Rich {
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data_mut(|data| data.get_temp_mut_or_default::<Self>(egui::Id::NULL).clone())
    }

    /// Without a reader there are no diagrams and pictures, only their texts.
    pub fn set_reader(&self, reader: Option<PathBuf>) {
        self.lock().reader = reader;
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn state(&self, what: &What, now: u64) -> Option<State> {
        let mut inner = self.lock();
        let (state, seen) = inner.all.get_mut(what)?;
        *seen = now;
        Some(state.clone())
    }

    /// How it stands. If nobody asked for it before, the work begins.
    fn ask(&self, ctx: &egui::Context, what: &What) -> State {
        let now = ctx.cumulative_pass_nr();
        if let Some(state) = self.state(what, now) {
            return state;
        }
        let mut inner = self.lock();
        if inner.all.len() >= KEPT {
            inner.all.retain(|_, (state, seen)| matches!(state, State::Waits) || *seen + 600 > now);
        }
        inner.all.insert(what.clone(), (State::Waits, now));
        let reader = inner.reader.clone();
        if let What::Internet(_) = what {
            // Each on its own: a slow place must not hold up the others.
            let (rich, ctx, what) = (self.clone(), ctx.clone(), what.clone());
            std::thread::spawn(move || rich.finish(&ctx, &what, reader.as_deref()));
            return State::Waits;
        }
        let line = if matches!(what, What::Formula { .. }) { &mut inner.formulas } else { &mut inner.files };
        let line = line.get_or_insert_with(|| {
            let (sender, asked) = channel::<What>();
            let (weak, ctx) = (Arc::downgrade(&self.0), ctx.clone());
            // Formulas can be nested, which needs room.
            let _ = std::thread::Builder::new().stack_size(32 << 20).spawn(move || {
                while let (Ok(what), Some(inner)) = (asked.recv(), weak.upgrade()) {
                    Rich(inner).finish(&ctx, &what, reader.as_deref());
                }
            });
            sender
        });
        let _ = line.send(what.clone());
        State::Waits
    }

    fn finish(&self, ctx: &egui::Context, what: &What, reader: Option<&Path>) {
        let made = catch_unwind(AssertUnwindSafe(|| make(ctx, what, reader))).unwrap_or_else(|_| Err("It is of an unusual kind.".into()));
        let state = made.map_or_else(State::Failed, State::Ready);
        let now = ctx.cumulative_pass_nr();
        self.lock().all.insert(what.clone(), (state, now));
        ctx.request_repaint();
    }

    fn forget(&self, what: &What) {
        self.lock().all.remove(what);
    }

    /// Shows a reply. `show` gets the text as it is to be shown and draws it with the three functions.
    pub fn viewer<R>(&self, text: &str, place: Place, show: impl FnOnce(&str, egui_commonmark::CommonMarkViewer) -> R) -> R {
        let shown: Arc<str> = prepare(text).into();
        let rich = || self.clone();
        let (inline, block, diagrams, pictures, whole) = (rich(), rich(), rich(), rich(), shown.clone());
        let (chat, at, writing, project) = (place.chat, place.at, place.writing, place.project.to_owned());
        let formula = move |ui: &mut Ui, tex: &str, one: bool| inline.formula(ui, tex, one);
        let block = move |ui: &mut Ui, tex: String| block.formula(ui, &tex, false);
        let diagram = move |ui: &mut Ui, code: String| {
            // An unfinished diagram changes with every word.
            let whole = !writing || whole.contains(&format!("{}\n```", code.trim_end()));
            diagrams.diagram(ui, &code, whole);
        };
        let picture = move |ui: &mut Ui, about: String| pictures.picture(ui, &about, Place { chat, at, writing, project: &project });
        let viewer = egui_commonmark::CommonMarkViewer::new()
            .render_math_fn(Some(&formula))
            .render_codeblock_fn("math", Some(&block))
            .render_codeblock_fn("mermaid", Some(&diagram))
            .render_codeblock_fn(PICTURE, Some(&picture));
        show(&shown, viewer)
    }

    fn formula(&self, ui: &mut Ui, tex: &str, inline: bool) {
        let around = if inline { "$" } else { "$$" };
        let original = format!("{around}{tex}{around}");
        let font = egui::TextStyle::Body.resolve(ui.style());
        let pixels = (font.size * LARGER * ui.pixels_per_point() * 16.0).round() as u32;
        let formula = |pixels| self.ask(ui.ctx(), &What::Formula { tex: tex.trim().to_owned(), inline, colour: ui.visuals().text_color(), pixels });
        let State::Ready(mut drawn) = formula(pixels) else {
            ui.add(Label::new(original).wrap());
            return;
        };
        let (line, below) = ui.fonts_mut(|fonts| {
            let galley = fonts.layout_no_wrap("x".into(), font.clone(), Color32::WHITE);
            let up = galley.rows.first().and_then(|row| row.glyphs.first()).map_or(font.size * 0.9, |x| x.pos.y);
            (galley.size().y, galley.size().y - up)
        });
        let reach = |drawn: &Drawn| (drawn.depth - below).max(drawn.size.y - drawn.depth + below - line);
        if inline && reach(&drawn) > BESIDE {
            // A fraction can be a little smaller, so that it stays in its line.
            let smaller = (1.0 - (reach(&drawn) - BESIDE) / drawn.size.y * 2.2).max(0.0);
            if smaller >= 0.75 {
                if let State::Ready(small) = formula((pixels as f32 * smaller).round() as u32) {
                    drawn = small;
                }
            }
        }
        let room = ui.max_rect().width();
        let paint = |ui: &Ui, at: egui::Pos2, size: Vec2| {
            let dense = ui.pixels_per_point();
            let at = (at.to_vec2() * dense).round() / dense;
            ui.painter().image(drawn.picture.id(), egui::Rect::from_min_size(at.to_pos2(), size), egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        };
        let size = drawn.size;
        let lower = drawn.depth - below;
        let fits = size.x <= room && reach(&drawn) <= BESIDE + 0.5;
        let r = if inline && fits {
            // Its letters stand on the line of the text. The line is not made higher, because the words before it would stay where they are.
            let (rect, r) = ui.allocate_exact_size(vec2(size.x + 2.0, line), Sense::click());
            paint(ui, egui::pos2(rect.left() + 1.0, rect.bottom() + lower - size.y), size);
            r
        } else {
            let high = size.y + 6.0;
            let area = egui::ScrollArea::horizontal().id_salt(("formula", ui.next_auto_id())).auto_shrink([false, true]);
            let shown = ui.allocate_ui(vec2(room, high), |ui| {
                area.show(ui, |ui| {
                    let (rect, r) = ui.allocate_exact_size(vec2(size.x.max(ui.available_width()), high), Sense::click());
                    paint(ui, rect.center() - size / 2.0, size);
                    r
                })
            });
            shown.inner.inner
        };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &original));
        r.context_menu(|ui| {
            if ui.button("Copy formula").clicked() {
                ui.copy_text(tex.trim().to_owned());
                ui.close();
            }
        });
    }

    fn diagram(&self, ui: &mut Ui, code: &str, whole: bool) {
        let what = What::Diagram { text: code.to_owned(), dark: ui.visuals().dark_mode };
        let state = if whole { self.ask(ui.ctx(), &what) } else { State::Waits };
        let id = ui.scope_id().with(("diagram as text", hash(code)));
        let mut as_text = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
        ui.vertical(|ui| {
            match &state {
                State::Ready(drawn) if !as_text => opens(ui, drawn, ui.available_width().min(900.0), "The diagram"),
                _ => as_code(ui, code),
            }
            match state {
                State::Ready(_) => {
                    if ui.link(RichText::new(if as_text { "Show diagram" } else { "Show its text" }).small()).clicked() {
                        as_text = !as_text;
                        ui.data_mut(|data| data.insert_temp(id, as_text));
                    }
                }
                State::Waits if whole => drop(ui.label(RichText::new("Drawing the diagram").small().weak())),
                State::Waits => {}
                State::Failed(_) => drop(ui.label(RichText::new("This diagram could not be drawn, so you see its text.").small().weak())),
            }
        });
    }

    fn picture(&self, ui: &mut Ui, about: &str, place: Place) {
        let mut lines = about.lines();
        let (to, name) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
        let name = if name.is_empty() { "Picture" } else { name };
        if let Some(path) = local(to, place.project) {
            let what = What::Local { path: path.clone(), chat: place.chat, at: place.at };
            // A picture that is still being made would be cut off.
            let state = if place.writing { State::Waits } else { self.ask(ui.ctx(), &what) };
            match state {
                State::Ready(drawn) => opens(ui, &drawn, SHOWN.x, name),
                _ => {
                    if ui.link(name).on_hover_text(path.to_string_lossy()).clicked() {
                        let _ = programs::open(&path);
                    }
                }
            }
            return;
        }
        let Some(host) = to.strip_prefix("https://").and_then(|rest| rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()).filter(|host| !host.is_empty()) else {
            ui.hyperlink_to(name, to);
            return;
        };
        let what = What::Internet(to.to_owned());
        let state = self.state(&what, ui.ctx().cumulative_pass_nr());
        if let Some(State::Ready(drawn)) = &state {
            return opens(ui, drawn, SHOWN.x, name);
        }
        egui::Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.hyperlink_to(name, to);
                match state {
                    Some(State::Waits) => drop(ui.label(RichText::new(format!("Loading from {host}")).small().weak())),
                    other => {
                        if let Some(State::Failed(why)) = &other {
                            ui.add(Label::new(RichText::new(why).small().weak()).wrap());
                        }
                        ui.add(Label::new(RichText::new(format!("A picture on {host}. It is loaded only if you want it.")).small().weak()).wrap());
                        if ui.button(if other.is_some() { "Try again" } else { "Load picture" }).clicked() {
                            self.forget(&what);
                            self.ask(ui.ctx(), &what);
                        }
                    }
                }
            });
        });
    }
}

/// A picture that is as wide as fits and opens with a click.
fn opens(ui: &mut Ui, drawn: &Drawn, most: f32, name: &str) {
    let fits = (most.min(ui.max_rect().width()) / drawn.size.x).min(SHOWN.y.max(most) / drawn.size.y).min(1.0);
    let image = egui::Image::new((drawn.picture.id(), drawn.size * fits)).corner_radius(look::CORNER).sense(Sense::click()).alt_text(name);
    let r = ui.add(image).on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some(file) = drawn.file.as_ref().filter(|_| r.clicked()) {
        let _ = programs::open(file);
    }
}

fn as_code(ui: &mut Ui, code: &str) {
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(look::CORNER).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(code.trim_end()).monospace()).wrap());
    });
}

fn hash(what: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    hasher.finish()
}

/// The file on this PC that a picture names. Never one of another computer: opening it would tell that one who we are.
pub fn local(to: &str, project: &str) -> Option<PathBuf> {
    let to = to.strip_prefix("file:///").unwrap_or(to).replace("%20", " ").replace('/', "\\");
    let end = to.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(end.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg") || to.starts_with('\\') {
        return None;
    }
    let mut start = to.chars();
    let drive = start.next().is_some_and(|c| c.is_ascii_alphabetic()) && start.next() == Some(':');
    match (drive, to.contains(':')) {
        (true, _) if start.next() == Some('\\') && !start.as_str().contains(':') => Some(to.into()),
        (false, false) if !project.is_empty() && !project.starts_with(['\\', '/']) => Some(Path::new(project).join(to)),
        _ => None,
    }
}

fn make(ctx: &egui::Context, what: &What, reader: Option<&Path>) -> Result<Drawn, String> {
    match what {
        What::Formula { tex, inline, colour, pixels } => {
            let em = *pixels as f32 / 16.0;
            let (image, depth) = formula(tex, *inline, *colour, em)?;
            let points = ctx.pixels_per_point();
            let size = vec2(image.resolution()[0] as f32, image.resolution()[1] as f32) / points;
            Ok(Drawn { picture: ctx.load_texture("formula", image, Default::default()), size, depth: depth / points, file: None })
        }
        What::Diagram { text, dark } => {
            if text.len() > LONGEST_DIAGRAM {
                return Err("It is too long.".into());
            }
            let folder = folder()?;
            let end = if *dark { DARK } else { LIGHT };
            let own = folder.join(format!("{:016x}-{}-{end}.png", hash(text), env!("CARGO_PKG_VERSION")));
            if !own.exists() {
                let from = own.with_extension(end);
                std::fs::write(&from, text).map_err(|error| error.to_string())?;
                // Only a whole one gets its name.
                let new = own.with_extension("new");
                let read = read(reader, &from, &new).and_then(|()| std::fs::rename(&new, &own).map_err(|error| error.to_string()));
                let _ = std::fs::remove_file(from);
                read?;
            }
            // It is made with two pixels for each point.
            shown(ctx, &own, 2.0, own.clone())
        }
        What::Local { path, .. } => {
            let copy = folder()?.join(format!("{:016x}-{}.png", hash(what), std::process::id()));
            if !path.is_file() {
                return Err("It is not there.".into());
            }
            read(reader, path, &copy)?;
            let drawn = shown(ctx, &copy, 1.0, path.clone());
            let _ = std::fs::remove_file(copy);
            drawn
        }
        What::Internet(url) => {
            let own = folder()?.join(format!("{:016x}-{}.png", hash(url), std::process::id()));
            let loaded = own.with_extension(ANY);
            let made = install::load(url, BIGGEST_DOWNLOAD, &loaded, &Progress::default()).and_then(|()| read(reader, &loaded, &own));
            let _ = std::fs::remove_file(loaded);
            made?;
            shown(ctx, &own, 1.0, own.clone())
        }
    }
}

/// For drawn diagrams and loaded pictures. Old ones go when the first new one is made.
fn folder() -> Result<PathBuf, String> {
    static CLEAN: std::sync::Once = std::sync::Once::new();
    let folder = std::env::temp_dir().join("vriksh-pictures");
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    CLEAN.call_once(|| {
        for file in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let old = file.metadata().and_then(|about| about.modified()).is_ok_and(|then| then.elapsed().is_ok_and(|age| age > Duration::from_secs(7 * 86400)));
            if old {
                let _ = std::fs::remove_file(file.path());
            }
        }
    });
    Ok(folder)
}

fn read(reader: Option<&Path>, from: &Path, to: &Path) -> Result<(), String> {
    let reader = reader.ok_or("There is nothing to read it with.")?;
    let mut command = Command::new(reader);
    command.arg(crate::tab::reading::READ_ONE).arg(from).arg(to);
    crate::find::run(&mut command, PATIENCE, &AtomicBool::new(false), |_| {}).map(drop)
}

/// A picture that the reader process made. `dense` is how many of its pixels make one point.
fn shown(ctx: &egui::Context, made: &Path, dense: f32, opens: PathBuf) -> Result<Drawn, String> {
    let picture = image::open(made).map_err(|error| error.to_string())?.into_rgba8();
    let size = [picture.width() as usize, picture.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &picture);
    let picture = ctx.load_texture("picture", image, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
    Ok(Drawn { picture, size: vec2(size[0] as f32, size[1] as f32) / dense, depth: 0.0, file: Some(opens) })
}

/// Draws a formula with letters of this height. Returns also how many pixels of it are below the line.
pub fn formula(tex: &str, inline: bool, colour: Color32, em: f32) -> Result<(ColorImage, f32), String> {
    use ratex_layout::{layout, to_display_list, LayoutOptions};
    let (mut deep, mut deepest) = (0usize, 0);
    for c in tex.chars() {
        match c {
            '{' | '[' | '(' => deep += 1,
            '}' | ']' | ')' => deep = deep.saturating_sub(1),
            _ => {}
        }
        deepest = deepest.max(deep);
    }
    if tex.trim().is_empty() || tex.len() > LONGEST_FORMULA || deepest > DEEPEST {
        return Err("It is too long or empty.".into());
    }
    let parts = ratex_parser::parser::parse(tex).map_err(|error| error.to_string())?;
    let [r, g, b, _] = colour.to_array().map(|part| f32::from(part) / 255.0);
    let options = LayoutOptions {
        style: if inline { ratex_types::math_style::MathStyle::Text } else { ratex_types::math_style::MathStyle::Display },
        color: ratex_types::color::Color { r, g, b, a: 1.0 },
        ..Default::default()
    };
    let list = to_display_list(&layout(&parts, &options));
    const EDGE: f64 = 1.0;
    let options = ratex_svg::SvgOptions { font_size: em.into(), padding: EDGE, stroke_width: f64::from(em) * 0.04, embed_glyphs: true, ..Default::default() };
    let picture = picture_of(&ratex_svg::render_to_svg(&list, &options), 1.0, false)?;
    let size = [picture.width() as usize, picture.height() as usize];
    Ok((ColorImage::from_rgba_premultiplied(size, picture.data()), (list.depth * f64::from(em) + EDGE) as f32))
}

fn picture_of(svg: &str, scale: f32, letters: bool) -> Result<resvg::tiny_skia::Pixmap, String> {
    use resvg::{tiny_skia, usvg};
    const MOST: f32 = 8000.0;
    let options = usvg::Options { font_family: "Segoe UI".into(), ..Default::default() };
    let fonts = letters.then(usvg::FontdbResolver::system);
    let mut resolvers = usvg::Resolvers::default();
    if let Some(fonts) = &fonts {
        resolvers.font = fonts;
    }
    // Never another file or address that is named inside.
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(svg, &options, &resolvers).map_err(|error| error.to_string())?;
    let size = tree.size();
    let scale = scale.min(MOST / size.width()).min(MOST / size.height());
    let (wide, high) = ((size.width() * scale).ceil(), (size.height() * scale).ceil());
    if wide * high > 24e6 {
        return Err("It is too big.".into());
    }
    let mut picture = tiny_skia::Pixmap::new(wide.max(1.0) as u32, high.max(1.0) as u32).ok_or("It has no size.")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut picture.as_mut());
    Ok(picture)
}

/// What the reader process makes of a diagram or of a picture: a PNG.
pub fn read_picture(from: &Path) -> Result<Vec<u8>, String> {
    const LONGEST_SIDE: u32 = 2400;
    let unusual = |error: String| format!("It is damaged or of an unusual kind. {error}");
    if from.metadata().is_ok_and(|about| about.len() > 4 * BIGGEST_DOWNLOAD) {
        return Err("It is too big.".into());
    }
    let bytes = std::fs::read(from).map_err(|error| format!("It could not be opened: {error}"))?;
    let end = from.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let png = |picture: image::DynamicImage| {
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).map_err(|error| unusual(error.to_string()))?;
        Ok(out.into_inner())
    };
    let svg = |svg: &str, scale| {
        let picture = picture_of(svg, scale, true).map_err(unusual)?;
        let (wide, high) = (picture.width(), picture.height());
        let picture = image::RgbaImage::from_raw(wide, high, picture.take_demultiplied()).ok_or_else(|| unusual(String::new()))?;
        png(picture.into())
    };
    if end == DARK || end == LIGHT {
        use mermaid_rs_renderer::{render_with_options, RenderOptions, Theme};
        let mut theme = if end == DARK { Theme::dark() } else { Theme::mermaid_default() };
        theme.font_family = "Segoe UI, Nirmala UI, Segoe UI Emoji, sans-serif".into();
        theme.background = "transparent".into();
        let text = String::from_utf8_lossy(&bytes);
        let drawn = render_with_options(&text, RenderOptions { theme, ..Default::default() }).map_err(|error| unusual(error.to_string()))?;
        return svg(&drawn, 2.0);
    }
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(2000)]);
    if start.contains("<svg") {
        return svg(&String::from_utf8_lossy(&bytes), 1.0);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|error| unusual(error.to_string()))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(600 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|error| unusual(error.to_string()))?;
    let turned = image::ImageDecoder::orientation(&mut decoder).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(|error| unusual(error.to_string()))?;
    picture.apply_orientation(turned);
    png(if picture.width().max(picture.height()) > LONGEST_SIDE { picture.thumbnail(LONGEST_SIDE, LONGEST_SIDE) } else { picture })
}

/// The reply as it is given to the reader of Markdown: formulas all in one way of writing, and pictures as blocks or links.
pub fn prepare(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut part = String::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        let mark = bare.chars().next().filter(|c| matches!(c, '`' | '~'));
        let long = mark.map_or(0, |mark| bare.chars().take_while(|c| *c == mark).count());
        if let Some((opened, at_least)) = fence {
            out.push_str(line);
            if mark == Some(opened) && long >= at_least && bare.chars().all(|c| c == opened) {
                fence = None;
            }
            continue;
        }
        if long >= 3 && !(mark == Some('`') && bare[long..].contains('`')) {
            formulas(&mut out, &part);
            part.clear();
            fence = mark.map(|mark| (mark, long));
            out.push_str(line);
            continue;
        }
        if let Some((name, to)) = alone(bare) {
            formulas(&mut out, &part);
            part.clear();
            let before = &line[..line.len() - line.trim_start().len()];
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&format!("{before}```{PICTURE}\n{before}{to}\n{before}{name}\n{before}```\n"));
            continue;
        }
        part.push_str(line);
        if bare.is_empty() {
            formulas(&mut out, &part);
            part.clear();
        }
    }
    formulas(&mut out, &part);
    out
}

/// A picture that is alone on its line: its name and where it is.
fn alone(line: &str) -> Option<(String, String)> {
    let (name, rest) = line.strip_prefix("![")?.split_once("](")?;
    let to = rest.strip_suffix(')')?.trim();
    if name.contains(['[', ']', '`']) || to.contains("](") || to.contains('`') {
        return None;
    }
    // It may have a title.
    let to = match to.strip_suffix('"').and_then(|to| to.rsplit_once(" \"")) {
        Some((to, _)) => to.trim(),
        None => to,
    };
    let to = to.strip_prefix('<').and_then(|to| to.strip_suffix('>')).unwrap_or(to);
    // Anything else stays the link that it was.
    (to.starts_with("https://") || local(to, "C:\\")?.is_absolute()).then(|| (name.trim().replace(['$', '\\'], ""), to.to_owned()))
}

fn formulas(out: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    let part = &crate::app::no_remote_pictures(part);
    if !part.contains('$') && !part.contains("\\(") && !part.contains("\\[") {
        return out.push_str(part);
    }
    let mut rest = part.as_str();
    while let Some(at) = rest.find(['`', '\\', '$']) {
        out.push_str(&rest[..at]);
        let begins = part[..part.len() - rest.len() + at].rsplit('\n').next().is_some_and(|line| line.trim().is_empty());
        rest = &rest[at..];
        // Code stays as it is.
        if rest.starts_with('`') {
            let ticks = &rest[..rest.len() - rest.trim_start_matches('`').len()];
            let mut end = ticks.len();
            for (at, more) in rest[ticks.len()..].match_indices(ticks) {
                let after = ticks.len() + at + more.len();
                if !rest[after..].starts_with('`') && !rest[..after - more.len()].ends_with('`') {
                    end = after;
                    break;
                }
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let written = [("\\(", "\\)", "$"), ("\\[", "\\]", "$$")].into_iter().find_map(|(open, close, mark)| {
            let inside = rest.strip_prefix(open)?;
            let end = inside.find(close)?;
            let tex = inside[..end].trim();
            let sure = mark == "$$" && begins || tex.len() <= 3 || tex.contains(['\\', '^', '_', '=', '+', '<', '>', '/']);
            (sure && !tex.is_empty() && !tex.contains('$')).then(|| (format!("{mark}{tex}{mark}"), open.len() + end + close.len()))
        });
        if let Some((tex, long)) = written {
            out.push_str(&tex);
            rest = &rest[long..];
        } else if rest.starts_with('\\') {
            let long = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..long]);
            rest = &rest[long..];
        } else if let Some(end) = rest.strip_prefix("$$").and_then(|inside| inside.find("$$").filter(|end| !inside[..*end].trim().is_empty())) {
            out.push_str(&rest[..end + 4]);
            rest = &rest[end + 4..];
        } else if let Some(end) = one(rest) {
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        } else {
            // A price or a name. Alone in its part it needs nothing.
            out.push_str(if rest[1..].contains('$') || out.contains('$') { "\\$" } else { "$" });
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
}

/// Where a formula between two single signs ends. Prices and names of variables have these signs, too.
fn one(text: &str) -> Option<usize> {
    let inside = &text[1..];
    let mut end = None;
    let mut before = ' ';
    for (at, c) in inside.char_indices() {
        if c == '$' && before != '\\' {
            end = Some(at);
            break;
        }
        before = c;
    }
    let end = end?;
    let (tex, after) = (&inside[..end], &inside[end + 1..]);
    if tex.is_empty() || tex.starts_with(char::is_whitespace) || tex.ends_with(char::is_whitespace) || after.starts_with(char::is_alphanumeric) || tex.contains('`') {
        return None;
    }
    let sure = tex.contains(['\\', '^', '_', '=']);
    let words = tex.split(|c: char| !c.is_alphabetic()).any(|word| word.chars().count() > 2);
    (sure || !words).then_some(end + 2)
}
