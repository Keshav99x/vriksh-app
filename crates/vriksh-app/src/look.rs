//! Colours, fonts and shapes: neutral dark glass over the blurred desktop. All colour comes from the desktop picture.

use egui::{vec2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextStyle, Ui};
use std::sync::Arc;

pub const WHITE: Color32 = Color32::from_gray(242);
pub const ON_WHITE: Color32 = Color32::from_gray(18);
pub const TEXT: Color32 = Color32::from_gray(246);
pub const DIM: Color32 = Color32::from_gray(177);
/// Links differ from other text by their underline. See [`underline_links`].
pub const LINK: Color32 = Color32::WHITE;
/// Only for warnings and errors.
pub const AMBER: Color32 = Color32::from_rgb(255, 206, 128);
pub const RED: Color32 = Color32::from_rgb(255, 184, 176);
/// Shown where there is no glass.
pub const BEHIND: Color32 = Color32::from_gray(10);
/// Menus and dialogs, dark enough that nothing below them can be read through them.
pub const MENU: Color32 = Color32::from_gray(30);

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
        widgets.inactive.bg_fill = Color32::from_gray(94);
        widgets.hovered.bg_fill = widgets.inactive.bg_fill;
        widgets.active.bg_fill = Color32::from_rgb(192, 192, 193);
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
    let alpha = match strength { Strength::Normal => 237, Strength::Clear => 213, Strength::Solid => 255 };
    let base = if calm { 21 } else { 36 };
    Color32::from_rgba_unmultiplied(base, base, base, alpha)
}
/// A part of a pane that stands out a little.
pub fn card() -> Color32 {
    Color32::from_white_alpha(18)
}
/// The chat, tab or line that is chosen.
pub fn chosen() -> Color32 {
    Color32::from_white_alpha(46)
}
pub fn edge() -> Stroke {
    Stroke::new(1.0, Color32::from_white_alpha(20))
}

/// A piece of glass with its own content. Panes never lie on each other.
pub fn pane<R>(ui: &mut Ui, fill: Color32, margin: Margin, warning: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shown = Frame::new().fill(fill).corner_radius(CARD_CORNER).inner_margin(margin).show(ui, add);
    let rect = shown.response.rect;
    if warning {
        ui.painter().rect_stroke(rect, CARD_CORNER, Stroke::new(1.0, AMBER), StrokeKind::Inside);
        return shown.inner;
    }
    ui.painter().rect_stroke(rect, CARD_CORNER, edge(), StrokeKind::Inside);
    // Light falls on the upper edge.
    let top = Stroke::new(1.0, Color32::from_white_alpha(20));
    for part in [0.15, 0.4, 0.8] {
        let clip = Rect::from_min_size(rect.min, vec2(rect.width(), CARD_CORNER as f32 * part)).intersect(ui.clip_rect());
        ui.painter().with_clip_rect(clip).rect_stroke(rect, CARD_CORNER, top, StrokeKind::Inside);
    }
    shown.inner
}

/// The one prominent button of a pane.
pub fn primary(text: &str) -> Button<'static> {
    Button::new(RichText::new(text).color(ON_WHITE).family(bold())).fill(WHITE)
}

/// A thick rounded bar that fills up, like a slider on a phone.
pub fn bar(ui: &mut Ui, part: f32, fill: Color32) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(part as f64);
        info
    });
    ui.painter().rect_filled(rect, CAPSULE, Color32::from_white_alpha(32));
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
    let (fill, knob, x) = if *on { (WHITE, ON_WHITE, track.right() - 10.0) } else { (Color32::from_white_alpha(46), WHITE, track.left() + 10.0) };
    ui.painter().rect_filled(track, CAPSULE, fill);
    ui.painter().circle_filled(egui::pos2(x, track.center().y), 7.0, knob);
    if response.has_focus() {
        ui.painter().rect_stroke(track.expand(2.0), CAPSULE, Stroke::new(1.0, WHITE), StrokeKind::Inside);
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
                    if text.fallback_color == LINK {
                        text.underline = Stroke::new(1.0, LINK);
                    }
                    // The copy button of a code block is written with a sign.
                    let icon = match text.galley.text() {
                        "🗐" => crate::controls::Icon::Copy,
                        "✔" => crate::controls::Icon::Check,
                        _ => return,
                    };
                    let middle = text.pos + text.galley.rect.center().to_vec2();
                    shape.shape = egui::Shape::Vec(icon.shapes(middle, DIM, 0.0));
                }
            });
        }
    });
    shown
}

/// Quiet colours for code on a dark neutral surface.
pub const CODE_THEME: &[u8] = include_bytes!("code.tmTheme");

/// Whether Windows was asked to show no animations.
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

#[cfg(windows)]
fn windows_is_calm() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut on: i32 = 1;
    // SAFETY: it writes one BOOL, for which there is room.
    let told = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    told != 0 && on == 0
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
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(style);
    #[cfg(windows)]
    set_calm(ctx, windows_is_calm());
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
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = MENU;
    v.window_stroke = Stroke::new(1.0, Color32::from_white_alpha(34));
    v.window_corner_radius = CornerRadius::same(CARD_CORNER);
    v.menu_corner_radius = CornerRadius::same(CARD_CORNER);
    v.extreme_bg_color = Color32::from_black_alpha(110);
    v.ime_composition.active_underline_stroke.color = WHITE;
    v.ime_composition.inactive_underline_stroke.color = DIM;
    v.weak_text_color = Some(DIM);
    v.disabled_alpha = 0.65;
    v.code.bg_color = Color32::from_white_alpha(26);
    v.faint_bg_color = Color32::from_white_alpha(8);
    v.hyperlink_color = LINK;
    v.text_cursor.stroke.color = WHITE;
    v.warn_fg_color = AMBER;
    v.error_fg_color = RED;
    v.selection.bg_fill = Color32::from_white_alpha(60);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    for (state, fill) in [
        (&mut v.widgets.noninteractive, 10),
        (&mut v.widgets.inactive, 24),
        (&mut v.widgets.hovered, 44),
        (&mut v.widgets.active, 60),
        (&mut v.widgets.open, 40),
    ] {
        state.corner_radius = CornerRadius::same(CORNER);
        state.bg_fill = Color32::from_white_alpha(fill);
        state.weak_bg_fill = state.bg_fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke.color = TEXT;
        state.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = edge();
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Windows' own fonts, with others behind them for scripts and symbols they lack.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let folder = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut load = |name: &str, file: &str| {
        std::fs::read(folder.join(file)).is_ok_and(|data| {
            fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(data)));
            true
        })
    };
    let (text, heavy) = (load("text", "SegUIVar.ttf") || load("text", "segoeui.ttf"), load("heavy", "seguisb.ttf"));
    let code = load("code", "CascadiaMono.ttf") || load("code", "consola.ttf");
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
