//! Colours, fonts and shapes: neutral dark glass over the blurred desktop. All colour comes from the desktop picture.

use egui::{vec2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextStyle, Ui};
use std::cell::Cell;
use std::sync::Arc;

thread_local! {
    /// The window is drawn by one thread, which knows how it is drawn now.
    static LIGHT: Cell<bool> = const { Cell::new(false) };
    static TINT: Cell<Tint> = const { Cell::new(Tint::None) };
}

/// A colour for the whole window, over dark or light. The usual one has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tint {
    #[default]
    None,
    Ocean,
    Forest,
    Sand,
    Dusk,
    /// No colour, but the strongest letters and lines.
    Strong,
}

impl Tint {
    pub const ALL: [(Self, &'static str); 6] =
        [(Self::None, "Neutral"), (Self::Ocean, "Ocean"), (Self::Forest, "Forest"), (Self::Sand, "Sand"), (Self::Dusk, "Dusk"), (Self::Strong, "Strong contrast")];

    /// How much of red, green and blue a dark ground has, and the colour of what stands out most, dark and light.
    fn mix(self) -> Option<([f32; 3], [Color32; 2])> {
        let rgb = Color32::from_rgb;
        Some(match self {
            Self::None | Self::Strong => return None,
            Self::Ocean => ([0.78, 0.98, 1.30], [rgb(178, 212, 255), rgb(22, 62, 122)]),
            Self::Forest => ([0.82, 1.10, 0.88], [rgb(184, 228, 192), rgb(20, 74, 42)]),
            Self::Sand => ([1.16, 1.02, 0.80], [rgb(244, 218, 176), rgb(96, 58, 14)]),
            Self::Dusk => ([1.06, 0.88, 1.28], [rgb(218, 200, 255), rgb(74, 38, 124)]),
        })
    }
}

/// Which colour the window has.
pub fn tint() -> Tint {
    TINT.get()
}

/// The ground of a pane, a card or a menu in the colour of the window.
fn ground(colour: Color32) -> Color32 {
    let Some((mix, _)) = tint().mix() else {
        // Nothing shines through between the letters.
        return if tint() == Tint::Strong && colour.a() == 255 { two(Color32::from_gray(colour.r() / 3), Color32::WHITE) } else { colour };
    };
    let [r, g, b, a] = colour.to_srgba_unmultiplied();
    let [r, g, b] = std::array::from_fn(|n| {
        let old = f32::from([r, g, b][n]);
        // A light ground only loses a little of the other colours.
        let new = if is_light() { old * (1.0 - (1.30 - mix[n]).max(0.0) * 0.10) } else { old * mix[n] };
        new.round().clamp(0.0, 255.0) as u8
    });
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// What stands out most, in the colour of the window.
fn standing(dark: Color32, light: Color32) -> Color32 {
    let usual = two(dark, light);
    tint().mix().map_or(usual, |(_, [dark, light])| two(dark, light))
}

/// Whether the window is drawn light now.
pub fn is_light() -> bool {
    LIGHT.get()
}

/// The colour of the dark window, which came first and stays as it was, and the one of the light window.
fn two(dark: Color32, light: Color32) -> Color32 {
    if is_light() { light } else { dark }
}

/// The fill of what stands out most: the main button, a switch that is on.
pub fn accent() -> Color32 {
    standing(Color32::from_gray(242), Color32::from_gray(30))
}
/// The same, while the pointer is elsewhere.
pub fn accent_resting() -> Color32 {
    let resting = two(Color32::from_gray(204), Color32::from_gray(58));
    // A coloured one gets quieter, and does not turn grey.
    if tint().mix().is_some() { accent().lerp_to_gamma(two(Color32::BLACK, Color32::WHITE), 0.14) } else { resting }
}
/// Under the pointer.
pub fn accent_over() -> Color32 {
    let over = two(Color32::WHITE, Color32::BLACK);
    if tint().mix().is_some() { accent().lerp_to_gamma(over, 0.4) } else { over }
}
pub fn on_accent() -> Color32 {
    two(Color32::from_gray(18), Color32::from_gray(250))
}
pub fn ink() -> Color32 {
    if tint() == Tint::Strong {
        // Links are told from it by their colour, see [`underline_links`].
        return two(Color32::from_gray(253), Color32::from_gray(2));
    }
    two(Color32::from_gray(246), Color32::from_gray(24))
}
pub fn dim() -> Color32 {
    if tint() == Tint::Strong {
        return two(Color32::from_gray(222), Color32::from_gray(38));
    }
    two(Color32::from_gray(177), Color32::from_gray(80))
}
/// Links differ from other text by their underline. See [`underline_links`].
pub fn link() -> Color32 {
    two(Color32::WHITE, Color32::BLACK)
}
/// Only for warnings and errors.
pub fn amber() -> Color32 {
    two(Color32::from_rgb(255, 206, 128), Color32::from_rgb(120, 68, 0))
}
pub fn red() -> Color32 {
    two(Color32::from_rgb(255, 184, 176), Color32::from_rgb(152, 22, 14))
}
/// Shown where there is no glass.
pub fn behind() -> Color32 {
    ground(two(Color32::from_gray(10), Color32::from_gray(232)))
}
/// Menus and dialogs, dense enough that nothing below them can be read through them.
pub fn menu() -> Color32 {
    ground(two(Color32::from_gray(30), Color32::from_gray(253)))
}
/// A card that lies on the chat.
pub fn raised() -> Color32 {
    ground(two(Color32::from_gray(37), Color32::WHITE))
}
/// The message box.
pub fn field() -> Color32 {
    ground(two(Color32::from_gray(45), Color32::WHITE))
}
/// Where a picture will be.
pub fn still() -> Color32 {
    ground(two(Color32::from_gray(28), Color32::from_gray(238)))
}
/// Behind the message box, so that the chat ends above it.
pub fn dock() -> Color32 {
    ground(two(Color32::from_rgb(22, 22, 23), Color32::from_gray(251)))
}
/// Behind the title bar.
pub fn header(alpha: u8) -> Color32 {
    ground(two(Color32::from_rgba_unmultiplied(26, 26, 26, alpha), Color32::from_rgba_unmultiplied(248, 248, 248, alpha)))
}
/// Something that stands out from what is below it: a line, a chosen row, what is under the pointer.
pub fn veil(alpha: u8) -> Color32 {
    let alpha = if tint() == Tint::Strong { alpha.saturating_mul(2).min(alpha.max(84)) } else { alpha };
    // The same step looks larger on a light ground.
    two(Color32::from_white_alpha(alpha), Color32::from_black_alpha((f32::from(alpha) * 0.68).round() as u8))
}
/// Below a sign that lies on a picture.
pub fn on_picture() -> Color32 {
    two(Color32::from_black_alpha(170), Color32::from_white_alpha(215))
}
/// Something that lies deeper: a text field, code.
pub fn sunken(alpha: u8) -> Color32 {
    two(Color32::from_black_alpha(alpha), Color32::from_black_alpha(alpha / 9))
}

/// The corners of a control, a line of a list and a text field.
pub const CORNER: u8 = 8;
/// The corners of a card, a menu and a dialog. A line of a menu keeps the same distance all round.
pub const CARD_CORNER: u8 = 14;
pub const MENU_MARGIN: i8 = 6;
pub const HINT_CORNER: u8 = 7;

/// egui takes scrollbar colours from ordinary widgets. Apply these colours
/// only to the scroll area itself, leaving buttons and text inside it alone.
pub(crate) trait OverlayScroll {
    fn overlay(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui));
    /// Leaves `room` at the right for the bar, so that it never lies on the contents.
    fn overlay_beside(self, ui: &mut Ui, room: f32, contents: impl FnOnce(&mut Ui));
    fn overlay_viewport(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui, Rect));
}

impl OverlayScroll for egui::ScrollArea {
    fn overlay(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
        self.overlay_viewport(ui, |ui, _| contents(ui));
    }

    fn overlay_beside(self, ui: &mut Ui, room: f32, contents: impl FnOnce(&mut Ui)) {
        self.overlay(ui, |ui| {
            let full = ui.max_rect().right();
            ui.set_max_width(ui.available_width() - room);
            contents(ui);
            // Only at the end: a ui never gets narrower than what it already holds.
            ui.expand_to_include_x(full);
        });
    }

    fn overlay_viewport(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui, Rect)) {
        let original = ui.style().clone();
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = two(Color32::from_gray(94), Color32::from_gray(178));
        widgets.hovered.bg_fill = widgets.inactive.bg_fill;
        widgets.active.bg_fill = two(Color32::from_rgb(192, 192, 193), Color32::from_gray(110));
        self.show_viewport(ui, |ui, view| {
            ui.set_style(original.clone());
            contents(ui, view);
        });
        ui.set_style(original);
    }
}
/// Half circles at both ends, only for a bar and a switch.
const CAPSULE: CornerRadius = CornerRadius::same(100);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Strength {
    Clear,
    #[default]
    Normal,
    Solid,
}

impl Strength {
    pub const ALL: [(Self, &'static str); 3] = [(Self::Clear, "Clear"), (Self::Normal, "Normal"), (Self::Solid, "Solid")];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map_or("Normal", |s| s.1)
    }
    pub fn named(name: &str) -> Self {
        Self::ALL.iter().find(|s| s.1 == name).map_or(Self::Normal, |s| s.0)
    }
}

/// Frosted charcoal over the desktop. Sidebars add a small white gradient.
pub fn pane_fill(strength: Strength, calm: bool) -> Color32 {
    let alpha = match (strength, is_light()) {
        (Strength::Solid, _) => 255,
        (Strength::Normal, false) => 237,
        (Strength::Clear, false) => 213,
        // Dark letters need more of the light below them.
        (Strength::Normal, true) => 245,
        (Strength::Clear, true) => 232,
    };
    let base = match (is_light(), calm) { (false, true) => 21, (false, false) => 36, (true, true) => 251, (true, false) => 238 };
    ground(Color32::from_rgba_unmultiplied(base, base, base, if tint() == Tint::Strong { 255 } else { alpha }))
}
/// A part of a pane that stands out a little.
pub fn card() -> Color32 {
    veil(18)
}
/// The chat, tab or line that is chosen.
pub fn chosen() -> Color32 {
    veil(46)
}
pub fn edge() -> Stroke {
    Stroke::new(1.0, veil(20))
}

/// A piece of glass with its own content. Panes never lie on each other.
pub fn pane<R>(ui: &mut Ui, fill: Color32, margin: Margin, warning: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shown = Frame::new().fill(fill).corner_radius(CARD_CORNER).inner_margin(margin).show(ui, add);
    let rect = shown.response.rect;
    if warning {
        ui.painter().rect_stroke(rect, CARD_CORNER, Stroke::new(1.0, amber()), StrokeKind::Inside);
        return shown.inner;
    }
    ui.painter().rect_stroke(rect, CARD_CORNER, edge(), StrokeKind::Inside);
    // Light falls on the upper edge.
    let top = Stroke::new(1.0, two(Color32::from_white_alpha(20), Color32::TRANSPARENT));
    for part in [0.15, 0.4, 0.8] {
        let clip = Rect::from_min_size(rect.min, vec2(rect.width(), CARD_CORNER as f32 * part)).intersect(ui.clip_rect());
        ui.painter().with_clip_rect(clip).rect_stroke(rect, CARD_CORNER, top, StrokeKind::Inside);
    }
    shown.inner
}

/// The one prominent button of a pane.
pub fn primary(text: &str) -> Button<'static> {
    Button::new(RichText::new(text).color(on_accent()).family(bold())).fill(accent())
}

/// A thick rounded bar that fills up, like a slider on a phone.
pub fn bar(ui: &mut Ui, part: f32, fill: Color32) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(part as f64);
        info
    });
    ui.painter().rect_filled(rect, CAPSULE, veil(32));
    if part > 0.0 {
        let mut full = rect;
        full.set_width((rect.width() * part.min(1.0)).max(rect.height()));
        ui.painter().rect_filled(full, CAPSULE, fill);
    }
}

/// White when it is on, with a dark knob.
pub fn switch(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let words = ui.painter().layout_no_wrap(text.to_owned(), font, ui.visuals().text_color());
    let (track, gap) = (vec2(36.0, 20.0), 10.0);
    let size = vec2(track.x + gap + words.size().x, ui.spacing().interact_size.y);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, text));
    let track = Rect::from_min_size(rect.left_center() - vec2(0.0, track.y / 2.0), track);
    let (fill, knob, x) = if *on { (accent(), on_accent(), track.right() - 10.0) } else { (veil(46), accent(), track.left() + 10.0) };
    ui.painter().rect_filled(track, CAPSULE, fill);
    ui.painter().circle_filled(egui::pos2(x, track.center().y), 7.0, knob);
    if response.has_focus() {
        ui.painter().rect_stroke(track.expand(2.0), CAPSULE, Stroke::new(1.0, accent()), StrokeKind::Inside);
    }
    let at = egui::pos2(track.right() + gap, rect.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, ui.visuals().text_color());
    response
}

/// Draws a line under every link in what `add` draws, and the copy button as an icon. egui underlines only below the pointer.
pub fn underline_links<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layer = ui.layer_id();
    let from = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
    let shown = add(ui);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for at in from..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(at), |shape| {
                if let egui::Shape::Text(text) = &mut shape.shape {
                    if text.fallback_color == link() {
                        text.underline = Stroke::new(1.0, link());
                    }
                    // The copy button of a code block is written with a sign.
                    let icon = match text.galley.text() {
                        "🗐" => crate::controls::Icon::Copy,
                        "✔" => crate::controls::Icon::Check,
                        _ => return,
                    };
                    let middle = text.pos + text.galley.rect.center().to_vec2();
                    shape.shape = egui::Shape::Vec(icon.shapes(middle, dim(), 0.0));
                }
            });
        }
    });
    shown
}

/// Quiet colours for code on a neutral surface.
pub const CODE_THEME: &[u8] = include_bytes!("code.tmTheme");
pub const CODE_THEME_LIGHT: &[u8] = include_bytes!("code-light.tmTheme");

/// Whether the user wants fewer animations.
#[derive(Clone, Copy)]
struct Calm(bool);

pub fn set_calm(ctx: &egui::Context, calm: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, Calm(calm)));
    ctx.all_styles_mut(|s| s.animation_time = if calm { 0.0 } else { MOVES });
}
pub fn calm(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Calm>(egui::Id::NULL)).is_some_and(|c| c.0)
}
/// Goes from 0 to 1 and back, at once for those who want no animations.
pub fn moved(ctx: &egui::Context, id: egui::Id, on: bool, time: f32) -> f32 {
    ctx.animate_bool_with_time(id, on, if calm(ctx) { 0.0 } else { time })
}
/// Draws again soon, because something small turns or beats for as long as an agent works. That can be hours, so it gets as many
/// pictures as it needs to look smooth, and not as many as the screen can show. Behind other windows fewer are enough.
pub fn go_on(ctx: &egui::Context) {
    ctx.request_repaint_after(std::time::Duration::from_millis(if ctx.input(|i| i.focused) { 33 } else { 100 }));
}

/// The turning arc of egui, which would draw as often as the screen can.
pub struct Spinner(pub f32);

impl egui::Widget for Spinner {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(self.0, self.0), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::new(egui::Role::ProgressIndicator));
        if ui.is_rect_visible(rect) {
            // Who wants no animations sees most of a circle.
            let time = if calm(ui.ctx()) { 0.25 } else { ui.input(|i| i.time) };
            let start = time * std::f64::consts::TAU;
            let end = start + 240_f64.to_radians() * time.sin();
            let end = if calm(ui.ctx()) { start + 240_f64.to_radians() } else { end };
            let radius = rect.width() * 0.5 - 2.0;
            let count = (radius.round() as u32).clamp(8, 128);
            let points = (0..count).map(|n| rect.center() + radius * egui::Vec2::angled(egui::lerp(start..=end, f64::from(n) / f64::from(count)) as f32)).collect();
            ui.painter().add(egui::Shape::line(points, egui::Stroke::new(3.0, ui.visuals().strong_text_color())));
            if !calm(ui.ctx()) {
                go_on(ui.ctx());
            }
        }
        response
    }
}

/// A list that slides out from under the line above it, and back. Nothing of it is drawn while it is closed.
pub fn unfold(ui: &mut Ui, id: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("unfold", id));
    let part = moved(ui.ctx(), id, open, MOVES);
    if part <= 0.0 {
        return;
    }
    let part = part * part * (3.0 - 2.0 * part);
    // How high it is was measured in the frame before. In its very first one it is only measured.
    let known = ui.data(|d| d.get_temp::<f32>(id));
    let full = known.unwrap_or(0.0);
    let mut place = ui.available_rect_before_wrap();
    let (top, bottom) = (place.top(), place.top() + full * part);
    place.min.y = top - full * (1.0 - part);
    place.max.y = f32::INFINITY;
    let mut list = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(place));
    if part < 1.0 {
        let mut clip = ui.clip_rect();
        (clip.min.y, clip.max.y) = (clip.min.y.max(top), clip.max.y.min(bottom));
        list.set_clip_rect(clip);
        list.multiply_opacity(part);
    }
    add(&mut list);
    let height = list.min_rect().height();
    if known != Some(height) {
        ui.data_mut(|d| d.insert_temp(id, height));
        ui.ctx().request_repaint();
    }
    let shown = if part < 1.0 { full * part } else { height };
    ui.allocate_rect(Rect::from_min_size(egui::pos2(place.left(), top), vec2(place.width(), shown)), Sense::hover());
}

/// How long a usual small movement takes.
const MOVES: f32 = 0.22;

/// The same, for tests that draw only a part of the window.
#[cfg(test)]
pub fn apply_once(ctx: &egui::Context) {
    let id = egui::Id::unique("look applied");
    if !ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id, false), true)) {
        apply(ctx);
        set_calm(ctx, false);
    }
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts(None, None));
    set_tint(ctx, false, Tint::None);
}

/// Draws the window light or dark from now on, in this colour.
pub fn set_tint(ctx: &egui::Context, light: bool, tint: Tint) {
    TINT.set(tint);
    set_light(ctx, light);
}

/// Draws the window light or dark from now on.
pub fn set_light(ctx: &egui::Context, light: bool) {
    LIGHT.set(light);
    ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
    ctx.all_styles_mut(style);
    // The style is new, and forgot this.
    set_calm(ctx, calm(ctx));
}

/// Takes other letters for the text and for code, or the usual ones.
pub fn set_letters(ctx: &egui::Context, text: Option<&str>, code: Option<&str>) {
    ctx.set_fonts(fonts(text, code));
}

/// Fonts of Windows and of Office that are good to read: their name, their file, and the file of the heavy one.
const LETTERS: [(&str, &str, &str); 9] = [
    ("Arial", "arial.ttf", "arialbd.ttf"),
    ("Calibri", "calibri.ttf", "calibrib.ttf"),
    ("Candara", "Candara.ttf", "Candarab.ttf"),
    ("Comic Sans MS", "comic.ttf", "comicbd.ttf"),
    ("Georgia", "georgia.ttf", "georgiab.ttf"),
    ("Tahoma", "tahoma.ttf", "tahomabd.ttf"),
    ("Times New Roman", "times.ttf", "timesbd.ttf"),
    ("Trebuchet MS", "trebuc.ttf", "trebucbd.ttf"),
    ("Verdana", "verdana.ttf", "verdanab.ttf"),
];
const CODE_LETTERS: [(&str, &str); 4] = [("Cascadia Code", "CascadiaCode.ttf"), ("Consolas", "consola.ttf"), ("Courier New", "cour.ttf"), ("Lucida Console", "lucon.ttf")];

fn font_folder() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts")
}

/// The other fonts that this PC has, for the text and for code.
pub fn letters() -> (Vec<&'static str>, Vec<&'static str>) {
    let folder = font_folder();
    let text = LETTERS.iter().filter(|(_, file, heavy)| folder.join(file).is_file() && folder.join(heavy).is_file()).map(|(name, ..)| *name).collect();
    let code = CODE_LETTERS.iter().filter(|(_, file)| folder.join(file).is_file()).map(|(name, _)| *name).collect();
    (text, code)
}

pub fn style(style: &mut egui::Style) {
    style.animation_time = MOVES;
    style.text_styles = [
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
        (TextStyle::Heading, FontId::new(20.0, bold())),
    ]
    .into();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(crate::controls::PAD, 4.0);
    style.spacing.interact_size.y = crate::controls::HEIGHT;
    let scroll = &mut style.spacing.scroll;
    scroll.fade.strength = 0.0;
    scroll.floating = true;
    scroll.floating_allocated_width = 0.0;
    scroll.floating_width = 6.0;
    scroll.bar_width = scroll.floating_width;
    scroll.bar_outer_margin = 2.0;
    scroll.foreground_color = false;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.0;
    scroll.interact_background_opacity = 0.0;
    scroll.dormant_handle_opacity = 1.0;
    scroll.active_handle_opacity = 1.0;
    scroll.interact_handle_opacity = 1.0;
    style.spacing.menu_margin = Margin::same(MENU_MARGIN);
    style.spacing.tooltip_width = 300.0;
    style.spacing.window_margin = Margin::same(16);
    let v = &mut style.visuals;
    v.override_text_color = Some(ink());
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = menu();
    v.window_stroke = Stroke::new(1.0, veil(34));
    v.window_corner_radius = CornerRadius::same(CARD_CORNER);
    v.menu_corner_radius = CornerRadius::same(CARD_CORNER);
    v.extreme_bg_color = sunken(110);
    v.ime_composition.active_underline_stroke.color = accent();
    v.ime_composition.inactive_underline_stroke.color = dim();
    v.weak_text_color = Some(dim());
    v.disabled_alpha = 0.65;
    v.code.bg_color = veil(26);
    v.faint_bg_color = veil(8);
    v.hyperlink_color = link();
    v.text_cursor.stroke.color = accent();
    v.warn_fg_color = amber();
    v.error_fg_color = red();
    v.selection.bg_fill = veil(60);
    v.selection.stroke = Stroke::new(1.0, ink());
    for (state, fill) in [
        (&mut v.widgets.noninteractive, 10),
        (&mut v.widgets.inactive, 24),
        (&mut v.widgets.hovered, 44),
        (&mut v.widgets.active, 60),
        (&mut v.widgets.open, 40),
    ] {
        state.corner_radius = CornerRadius::same(CORNER);
        state.bg_fill = veil(fill);
        state.weak_bg_fill = state.bg_fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke.color = ink();
        state.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = edge();
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Windows' own fonts, with others behind them for scripts and symbols they lack.
fn fonts(text: Option<&str>, code: Option<&str>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let folder = font_folder();
    let chosen = LETTERS.iter().find(|(name, ..)| Some(*name) == text);
    let chosen_code = CODE_LETTERS.iter().find(|(name, _)| Some(*name) == code);
    let mut load = |name: &str, file: &str| {
        std::fs::read(folder.join(file)).is_ok_and(|data| {
            fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(data)));
            true
        })
    };
    // One that was removed from this PC since then is not missed.
    let (own, own_heavy) = chosen.map_or((false, false), |(_, file, heavy)| (load("text", file), load("heavy", heavy)));
    let own_code = chosen_code.is_some_and(|(_, file)| load("code", file));
    let (text, heavy) = (own || load("text", "SegUIVar.ttf") || load("text", "segoeui.ttf"), own_heavy || load("heavy", "seguisb.ttf"));
    let code = own_code || load("code", "CascadiaMono.ttf") || load("code", "consola.ttf");
    let behind: Vec<String> =
        [("indic", "Nirmala.ttc"), ("symbols", "seguisym.ttf")].into_iter().filter(|(n, f)| load(n, f)).map(|(n, _)| n.to_owned()).collect();
    let mut family = |family: FontFamily, first: Option<&str>, from: FontFamily| {
        let mut list: Vec<String> = first.map(str::to_owned).into_iter().collect();
        list.extend(fonts.families.get(&from).cloned().unwrap_or_default());
        list.extend(behind.clone());
        fonts.families.insert(family, list);
    };
    family(bold(), heavy.then_some("heavy"), FontFamily::Proportional);
    family(FontFamily::Proportional, text.then_some("text"), FontFamily::Proportional);
    family(FontFamily::Monospace, code.then_some("code"), FontFamily::Monospace);
    centre(&mut fonts);
    fonts
}

/// Moves the letters of each font so that a capital stands exactly in the middle of its line. Whatever centres
/// a line of text then centres the letters too, in every control and at every size.
fn centre(fonts: &mut FontDefinitions) {
    const SIZE: f32 = 64.0;
    let mut measure = egui::epaint::text::Fonts::new(Default::default(), fonts.clone());
    let mut view = measure.with_pixels_per_point(4.0);
    let mut moved = Vec::new();
    for family in [FontFamily::Proportional, bold(), FontFamily::Monospace] {
        let Some(first) = fonts.families.get(&family).and_then(|list| list.first()) else { continue };
        let capital = view.layout_no_wrap("H".into(), FontId::new(SIZE, family), Color32::WHITE);
        moved.push((first.clone(), (capital.rect.center().y - capital.mesh_bounds.center().y) / SIZE));
    }
    for (name, by) in moved {
        if let Some(data) = fonts.font_data.get_mut(&name).filter(|data| data.tweak.y_offset_factor == 0.0) {
            Arc::make_mut(data).tweak.y_offset_factor = by;
        }
    }
}
