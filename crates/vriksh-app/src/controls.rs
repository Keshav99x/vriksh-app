//! One set of controls for the whole window: icons, buttons, rows, menus and hints. Sizes and corners are
//! only decided here and in `look.rs`, and everything is placed by its measured middle.

use crate::look::{self, dim, ink, accent};
use egui::{
    pos2, vec2, Align, Align2, Button, Color32, Frame, Image, Key, Label, Layout, Margin, Painter, Popup, PopupCloseBehavior, Pos2, Rect, RectAlign,
    Response, RichText, Sense, Shape, Stroke, TextStyle, TextWrapMode, Ui, UiKind, UiStackInfo, Vec2, WidgetInfo, WidgetText,
};

/// Every button is this high, and a button with only an icon also this wide.
pub const HEIGHT: f32 = 30.0;
/// A line of a sidebar or a menu.
pub const ROW: f32 = 34.0;
/// The room at both ends of a button or a line.
pub const PAD: f32 = 10.0;
/// Where the text of a line with an icon starts.
pub const TEXT_AT: f32 = PAD + 18.0 + 10.0;
const PEN: f32 = 1.5;

/// Drawn, not written: the signs of a font have room of their own around them and never sit in the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon {
    Plus,
    Close,
    Minimise,
    Maximise,
    Restore,
    PanelLeft,
    PanelRight,
    Search,
    Folder,
    Gear,
    Person,
    Dots,
    Sliders,
    Microphone,
    Check,
    Right,
    Down,
    Up,
    Alert,
    Stop,
    Copy,
    Send,
    Pencil,
    ThumbUp,
    ThumbDown,
    NewChat,
    Pin,
    Back,
    Contrast,
    Book,
    Blocks,
    Globe,
    About,
    Chat,
    Reload,
    Bell,
    Load,
    Leaf,
    Bookmark,
    /// An arrow that turns back.
    Return,
    Branch,
    /// A closed box.
    Box,
    Speaker,
    Keyboard,
    Chart,
}

impl Icon {
    /// Shapes in a box of 16 around `c`. `moved` goes from 0 to 1 while its menu opens.
    pub fn shapes(self, c: Pos2, colour: Color32, moved: f32) -> Vec<Shape> {
        let pen = Stroke::new(PEN, colour);
        let at = |x: f32, y: f32| c + vec2(x, y);
        let line = |points: &[(f32, f32)]| Shape::line(points.iter().map(|p| at(p.0, p.1)).collect(), pen);
        let closed = |points: Vec<Pos2>| Shape::closed_line(points, pen);
        let boxed = |x: f32, y: f32, w: f32, h: f32, round: f32| {
            Shape::rect_stroke(Rect::from_center_size(at(x, y), vec2(w, h)), round, pen, egui::StrokeKind::Middle)
        };
        let arc = |centre: Pos2, size: Vec2, from: f32, to: f32| {
            let turn = std::f32::consts::TAU;
            Shape::line((0..=24).map(|n| centre + Vec2::angled((from + (to - from) * n as f32 / 24.0) * turn) * size).collect(), pen)
        };
        match self {
            Self::Plus => [0.0, 0.5]
                .map(|part| {
                    let d = Vec2::angled((moved + part) * std::f32::consts::PI) * 5.5;
                    Shape::line_segment([c - d, c + d], pen)
                })
                .into(),
            Self::Bell => vec![
                closed([(-5.5, 3.5), (-4.0, 1.0), (-4.0, -1.5), (-2.6, -4.6), (0.0, -5.8), (2.6, -4.6), (4.0, -1.5), (4.0, 1.0), (5.5, 3.5)].iter().map(|p| at(p.0, p.1)).collect()),
                line(&[(-1.6, 6.0), (1.6, 6.0)]),
            ],
            Self::Leaf => {
                let edge = |out: f32| (0..=12).map(move |n| n as f32 / 12.0).map(move |t| (-4.5 + 10.0 * t + out * (t * std::f32::consts::PI).sin(), 4.5 - 10.0 * t + out * (t * std::f32::consts::PI).sin()));
                let both: Vec<Pos2> = edge(-3.6).chain(edge(3.6).collect::<Vec<_>>().into_iter().rev()).map(|p| at(p.0, p.1)).collect();
                vec![closed(both), line(&[(-6.5, 6.5), (1.5, -1.5)])]
            }
            Self::Bookmark => vec![closed([(-4.5, -6.2), (4.5, -6.2), (4.5, 6.2), (0.0, 2.6), (-4.5, 6.2)].map(|p| at(p.0, p.1)).into())],
            Self::Return => {
                let bow = arc(at(0.8, 1.2), vec2(4.6, 4.6), -0.25, 0.25);
                vec![line(&[(-5.8, -3.4), (0.8, -3.4)]), bow, line(&[(0.8, 5.8), (-3.4, 5.8)]), line(&[(-3.0, -6.2), (-5.8, -3.4), (-3.0, -0.6)])]
            }
            Self::Branch => vec![
                Shape::circle_stroke(at(-3.6, -4.6), 1.8, pen),
                Shape::circle_stroke(at(-3.6, 4.6), 1.8, pen),
                Shape::circle_stroke(at(4.0, -2.4), 1.8, pen),
                line(&[(-3.6, -2.8), (-3.6, 2.8)]),
                line(&[(4.0, -0.6), (3.4, 1.0), (1.8, 1.8), (-3.6, 1.8)]),
            ],
            Self::Box => vec![line(&[(-6.0, -5.5), (6.0, -5.5), (6.0, -2.0), (-6.0, -2.0), (-6.0, -5.5), (6.0, -5.5)]), line(&[(-5.0, -2.0), (-5.0, 5.5), (5.0, 5.5), (5.0, -2.0)]), line(&[(-1.8, 1.0), (1.8, 1.0)])],
            Self::Keyboard => vec![
                boxed(0.0, 0.0, 14.0, 10.0, 2.0),
                line(&[(-4.2, -1.8), (-3.4, -1.8)]), line(&[(-0.4, -1.8), (0.4, -1.8)]), line(&[(3.4, -1.8), (4.2, -1.8)]), line(&[(-3.0, 1.8), (3.0, 1.8)]),
            ],
            Self::Chart => vec![line(&[(-5.5, 6.0), (-5.5, 1.0)]), line(&[(0.0, 6.0), (0.0, -6.0)]), line(&[(5.5, 6.0), (5.5, -2.0)])],
            Self::Speaker => vec![
                closed([(-6.0, -2.2), (-3.4, -2.2), (0.2, -5.4), (0.2, 5.4), (-3.4, 2.2), (-6.0, 2.2)].map(|p| at(p.0, p.1)).into()),
                arc(at(0.8, 0.0), vec2(2.4, 2.6), -0.18, 0.18),
                arc(at(0.8, 0.0), vec2(5.4, 5.4), -0.16, 0.16),
            ],
            Self::Load => vec![line(&[(0.0, -6.0), (0.0, 2.5)]), line(&[(-3.2, -0.7), (0.0, 2.5), (3.2, -0.7)]), line(&[(-5.5, 3.0), (-5.5, 6.0), (5.5, 6.0), (5.5, 3.0)])],
            Self::Close => vec![line(&[(-4.5, -4.5), (4.5, 4.5)]), line(&[(-4.5, 4.5), (4.5, -4.5)])],
            Self::Minimise => vec![line(&[(-5.0, 0.0), (5.0, 0.0)])],
            Self::Maximise => vec![boxed(0.0, 0.0, 10.0, 10.0, 2.0)],
            Self::Restore => vec![boxed(-1.5, 1.5, 8.0, 8.0, 1.5), line(&[(-2.5, -5.5), (5.5, -5.5), (5.5, 2.5)])],
            Self::PanelLeft => vec![boxed(0.0, 0.0, 14.0, 12.0, 3.0), line(&[(-2.5, -6.0), (-2.5, 6.0)])],
            Self::PanelRight => vec![boxed(0.0, 0.0, 14.0, 12.0, 3.0), line(&[(2.5, -6.0), (2.5, 6.0)])],
            Self::Search => vec![Shape::circle_stroke(at(-1.2, -1.2), 4.6, pen), line(&[(2.2, 2.2), (5.8, 5.8)])],
            Self::Folder => vec![closed([(-7.0, -5.5), (-2.5, -5.5), (-0.8, -3.5), (7.0, -3.5), (7.0, 5.5), (-7.0, 5.5)].map(|p| at(p.0, p.1)).into())],
            Self::Gear => {
                let edge = (0..32).map(|n| {
                    let far = if (n + 1) % 4 < 2 { 7.0 } else { 5.2 };
                    c + Vec2::angled((n as f32 + 0.5) / 32.0 * std::f32::consts::TAU) * far
                });
                vec![closed(edge.collect()), Shape::circle_stroke(c, 2.2, pen)]
            }
            Self::Person => vec![Shape::circle_stroke(at(0.0, -3.2), 2.9, pen), arc(at(0.0, 6.1), vec2(6.0, 4.4), 0.5, 1.0)],
            // One after the other they jump a little.
            Self::Dots => [-5.0, 0.0, 5.0]
                .map(|x: f32| {
                    let phase = (moved * 1.5 - (x + 5.0) * 0.05).clamp(0.0, 1.0);
                    Shape::circle_filled(at(x, -(phase * std::f32::consts::PI).sin() * 3.5), 1.5, colour)
                })
                .into(),
            // An open square with a pencil across its corner.
            Self::NewChat => vec![
                line(&[(-0.2, -5.2), (-4.4, -5.2), (-5.7, -4.7), (-6.2, -3.4), (-6.2, 4.3), (-5.7, 5.7), (-4.4, 6.2), (3.4, 6.2), (4.7, 5.7), (5.2, 4.3), (5.2, 0.2)]),
                closed([(3.9, -5.7), (4.9, -6.1), (6.1, -4.9), (5.7, -3.9), (0.5, 1.3), (-2.0, 2.0), (-1.3, -0.5)].map(|p| at(p.0, p.1)).into()),
            ],
            Self::Pin => vec![
                line(&[(-3.4, -6.4), (3.4, -6.4)]),
                line(&[(-2.2, -6.4), (-2.2, -1.8), (-4.6, 1.6), (4.6, 1.6), (2.2, -1.8), (2.2, -6.4)]),
                line(&[(0.0, 1.6), (0.0, 6.4)]),
            ],
            Self::Sliders => (0..3)
                .flat_map(|n| {
                    let phase = (moved * 1.4 - n as f32 * 0.2).clamp(0.0, 1.0);
                    let y = (n - 1) as f32 * 5.0 - (phase * std::f32::consts::PI).sin() * 3.0;
                    let knob = Shape::circle_filled(at(if n == 1 { 3.0 } else { -3.0 }, y), 2.0, colour);
                    [line(&[(-7.0, y), (7.0, y)]), knob]
                })
                .collect(),
            Self::Microphone => vec![boxed(0.0, -2.5, 6.0, 10.0, 3.0), arc(at(0.0, -0.5), vec2(5.5, 5.5), 0.0, 0.5), line(&[(0.0, 5.0), (0.0, 7.5)])],
            Self::Back => vec![line(&[(5.5, 0.0), (-5.5, 0.0)]), line(&[(-1.0, -4.5), (-5.5, 0.0), (-1.0, 4.5)])],
            Self::Contrast => {
                let half = (0..=12).map(|n| at(0.0, 0.0) + Vec2::angled((n as f32 / 12.0 - 0.5) * std::f32::consts::PI) * 6.2).collect();
                vec![Shape::circle_stroke(c, 6.2, pen), Shape::convex_polygon(half, colour, Stroke::NONE)]
            }
            Self::Book => vec![boxed(0.0, 0.0, 11.0, 13.0, 2.0), line(&[(-2.6, -6.5), (-2.6, 6.5)]), line(&[(0.3, -2.8), (2.7, -2.8)])],
            Self::Blocks => vec![
                boxed(-3.4, -3.4, 5.0, 5.0, 1.3), boxed(3.4, -3.4, 5.0, 5.0, 1.3), boxed(-3.4, 3.4, 5.0, 5.0, 1.3),
                line(&[(3.4, 0.9), (3.4, 5.9)]), line(&[(0.9, 3.4), (5.9, 3.4)]),
            ],
            Self::Globe => vec![Shape::circle_stroke(c, 6.2, pen), arc(c, vec2(2.7, 6.2), 0.0, 1.0), line(&[(-6.2, 0.0), (6.2, 0.0)])],
            // A speech bubble.
            Self::Chat => vec![closed([
                (-5.2, -5.9), (5.2, -5.9), (6.6, -4.5), (6.6, 2.1), (5.2, 3.5), (0.2, 3.5), (-3.2, 6.6), (-3.2, 3.5), (-5.2, 3.5), (-6.6, 2.1), (-6.6, -4.5),
            ].map(|p| at(p.0, p.1)).into())],
            Self::Reload => vec![arc(c, vec2(5.4, 5.4), 0.02, 0.86), line(&[(4.6, -6.4), (4.1, -3.2), (0.9, -3.7)])],
            Self::About => vec![Shape::circle_stroke(c, 6.2, pen), line(&[(0.0, -0.4), (0.0, 3.2)]), Shape::circle_filled(at(0.0, -3.0), 0.9, colour)],
            Self::Check => vec![line(&[(-5.0, 0.0), (-1.7, 3.6), (5.0, -3.6)])],
            // It turns down while the list below it opens.
            Self::Right => {
                let turned = egui::emath::Rot2::from_angle(moved * std::f32::consts::FRAC_PI_2);
                vec![Shape::line([(-2.0, -4.0), (2.0, 0.0), (-2.0, 4.0)].map(|p| c + turned * vec2(p.0, p.1)).into(), pen)]
            }
            Self::Down => vec![line(&[(-4.0, -2.0), (0.0, 2.0), (4.0, -2.0)])],
            Self::Up => vec![line(&[(-4.0, 2.0), (0.0, -2.0), (4.0, 2.0)])],
            Self::Alert => vec![line(&[(0.0, -5.5), (0.0, 1.5)]), Shape::circle_filled(at(0.0, 4.6), 1.0, colour)],
            Self::Stop => vec![Shape::rect_filled(Rect::from_center_size(c, vec2(10.0, 10.0)), 2.0, colour)],
            Self::Send => vec![line(&[(0.0, 5.5), (0.0, -5.5)]), line(&[(-4.6, -0.9), (0.0, -5.5), (4.6, -0.9)])],
            Self::Pencil => vec![
                closed([(3.2, -6.0), (4.4, -6.0), (6.0, -4.4), (6.0, -3.2), (-2.6, 5.4), (-6.0, 6.0), (-5.4, 2.6)].map(|p| at(p.0, p.1)).into()),
                line(&[(1.4, -4.2), (4.2, -1.4)]),
            ],
            Self::ThumbUp | Self::ThumbDown => {
                let up = if self == Self::ThumbUp { 1.0 } else { -1.0 };
                let hand = [
                    (-3.4, -0.6), (-0.4, -6.4), (0.9, -6.2), (1.8, -5.0), (1.8, -3.8), (1.2, -1.4), (5.2, -1.4), (6.3, -0.8), (6.6, 0.4),
                    (5.4, 5.2), (4.8, 6.1), (3.8, 6.4), (-5.6, 6.4), (-6.6, 5.4), (-6.6, 0.4), (-5.6, -0.6),
                ];
                vec![closed(hand.map(|p| at(p.0, p.1 * up)).into()), line(&[(-3.4, -0.6 * up), (-3.4, 6.4 * up)])]
            }
            Self::Copy => vec![boxed(1.5, 1.5, 8.0, 8.0, 2.0), line(&[(-2.5, 2.5), (-5.5, 2.5), (-5.5, -5.5), (2.5, -5.5), (2.5, -2.5)])],
        }
    }

    pub fn paint(self, painter: &Painter, c: Pos2, colour: Color32) {
        painter.extend(self.shapes(c, colour, 0.0));
    }
}

/// Whether the menu that belongs to a control is open.
pub fn is_open(r: &Response) -> bool {
    Popup::is_id_open(&r.ctx, Popup::default_response_id(r))
}

/// The rounded square behind a control. At rest there is none.
pub fn plate(ui: &Ui, r: &Response, enabled: bool, chosen: bool) {
    plate_at(ui, r.rect, r, enabled, chosen);
}

/// The same for a control that is still on its way to its place.
pub fn plate_at(ui: &Ui, rect: Rect, r: &Response, enabled: bool, chosen: bool) {
    let states = &ui.visuals().widgets;
    let fill = if !enabled {
        None
    } else if r.is_pointer_button_down_on() {
        Some(states.active.weak_bg_fill)
    } else if r.hovered() || r.has_focus() {
        Some(states.hovered.weak_bg_fill)
    } else if is_open(r) {
        Some(states.open.weak_bg_fill)
    } else {
        chosen.then(look::chosen)
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, look::CORNER, fill);
    }
}

fn click_if(enabled: bool) -> Sense {
    if enabled { Sense::click() } else { Sense::hover() }
}

/// A small hint, beside the control and after a moment.
pub fn hint(r: Response, text: impl Into<String>) -> Response {
    hint_under(&r, |ui| {
        ui.add(Label::new(RichText::new(text).small()).wrap());
    });
    r
}
fn hint_under(r: &Response, add: impl FnOnce(&mut Ui)) {
    for tip in [egui::Tooltip::for_enabled(r), egui::Tooltip::for_disabled(r)] {
        if tip.popup.is_open() {
            let mut tip = tip.gap(6.0);
            let frame = Frame::popup(&r.ctx.global_style()).inner_margin(Margin::symmetric(8, 5)).corner_radius(look::HINT_CORNER);
            tip.popup = tip.popup.frame(frame);
            let window = r.ctx.content_rect();
            // Beside a narrow sidebar, and above what is at the bottom, so it covers no other control.
            if r.rect.right() < window.left() + 60.0 {
                tip.popup = tip.popup.align(RectAlign::RIGHT);
            } else if r.rect.left() > window.right() - 60.0 && r.rect.width() < 60.0 && r.rect.top() > 80.0 {
                tip.popup = tip.popup.align(RectAlign::LEFT);
            } else if r.rect.center().y > window.center().y {
                tip.popup = tip.popup.align(RectAlign::TOP);
            }
            return drop(tip.show(add));
        }
    }
}

/// A box with more about a row, at its right side. It comes after a moment, and at once for the next row.
pub fn beside(r: &Response, add: impl FnOnce(&mut Ui)) {
    if Popup::is_any_open(&r.ctx) || r.is_pointer_button_down_on() {
        return;
    }
    let mut tip = egui::Tooltip::for_enabled(r).gap(14.0);
    let frame = Frame::popup(&r.ctx.global_style()).inner_margin(Margin::symmetric(12, 9)).corner_radius(look::CORNER);
    tip.popup = tip.popup.frame(frame).align(RectAlign::RIGHT);
    tip.show(|ui| {
        ui.set_max_width(260.0);
        add(ui);
    });
}

/// A button with only an icon, at a place of its own.
pub fn icon_at(ui: &mut Ui, rect: Rect, icon: Icon, label: &str, enabled: bool) -> Response {
    let id = ui.scope_id().with(("icon", label));
    icon_with(ui, id, rect, icon, label, enabled)
}

/// The same with an id of its own.
pub fn icon_with(ui: &mut Ui, id: egui::Id, rect: Rect, icon: Icon, label: &str, enabled: bool) -> Response {
    let enabled = enabled && ui.is_enabled();
    let r = ui.interact(rect, id, click_if(enabled));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    plate(ui, &r, enabled, false);
    let moved = look::moved(ui.ctx(), r.id.with("moved"), is_open(&r), 0.24);
    let colour = if enabled { ink() } else { dim().gamma_multiply(0.6) };
    ui.painter().extend(icon.shapes(rect.center(), colour, moved));
    if is_open(&r) { r } else { hint(r, label) }
}

/// A smaller one, quiet until the pointer is on it. A chosen one stays bright.
pub fn small_icon(ui: &mut Ui, rect: Rect, icon: Icon, label: &str, chosen: bool, enabled: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("icon", label)), click_if(enabled));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, chosen, label));
    plate(ui, &r, enabled, chosen);
    let colour = match enabled {
        false => dim().gamma_multiply(0.5),
        true if chosen || r.hovered() || r.has_focus() => ink(),
        true => dim(),
    };
    // Drawn a little smaller, with the same middle.
    let mut shapes = Shape::Vec(icon.shapes(Pos2::ZERO, colour, 0.0));
    shapes.transform(egui::emath::TSTransform::new(rect.center().to_vec2(), 0.92));
    ui.painter().add(shapes);
    if chosen { r } else { hint(r, label) }
}

/// Sends, and stops while the agent works: a ring turns around it then. Once pressed to stop, it stays larger until
/// the agent has stopped.
pub fn send(ui: &mut Ui, rect: Rect, ready: bool, busy: bool, stopping: bool) -> Response {
    let enabled = if busy { !stopping } else { ready };
    let label = if busy { "Stop" } else { "Send" };
    let r = ui.interact(rect, ui.scope_id().with("send"), click_if(enabled));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let over = enabled && (r.hovered() || r.has_focus());
    let (fill, sign) = match (busy, enabled || stopping) {
        (false, false) => (look::veil(28), dim()),
        (true, _) if over => (look::red(), look::on_accent()),
        _ if over => (look::accent_over(), look::on_accent()),
        _ => (look::accent_resting(), look::on_accent()),
    };
    let turning = look::moved(ui.ctx(), r.id.with("ring"), busy, 0.18);
    let grown = look::moved(ui.ctx(), r.id.with("grown"), stopping, 0.16);
    let side = rect.width() - 3.0 * turning + 4.0 * grown;
    let middle = rect.center();
    ui.painter().rect_filled(Rect::from_center_size(middle, vec2(side, side)), look::CORNER, fill);
    if turning > 0.0 {
        let ring = Rect::from_center_size(middle, vec2(side, side) + vec2(6.0, 6.0));
        let pen = |alpha: f32| Stroke::new(2.1, accent().gamma_multiply(alpha * turning));
        let round = f32::from(look::CORNER) + 3.0;
        ui.painter().rect_stroke(ring, round, pen(0.16), egui::StrokeKind::Middle);
        if !look::calm(ui.ctx()) {
            let start = ui.input(|i| i.time / 1.3).fract() as f32;
            // It fades towards its tail.
            let points: Vec<Pos2> = (0..=48).map(|n| around(ring, round, start + n as f32 * 0.0075)).collect();
            let head = (points[48] - middle).angle();
            let white = accent().gamma_multiply(turning);
            let stroke = egui::epaint::PathStroke::new_uv(2.1, move |_, at| {
                let behind = (head - (at - middle).angle()).rem_euclid(std::f32::consts::TAU);
                // Just in front of the head is its round end.
                white.gamma_multiply(if behind > 5.0 { 1.0 } else { (1.0 - behind / 2.3).clamp(0.0, 1.0) })
            });
            ui.painter().add(Shape::line(points, stroke));
            look::go_on(ui.ctx());
        }
    }
    let icon = if busy { Icon::Stop } else { Icon::Send };
    ui.painter().extend(icon.shapes(middle, sign, 0.0));
    hint(r, label)
}

/// A place on the edge of a rounded square, from 0 to 1 and round again.
fn around(rect: Rect, round: f32, part: f32) -> Pos2 {
    let straight = rect.width() - 2.0 * round;
    let bend = std::f32::consts::FRAC_PI_2 * round;
    let quarter = part.rem_euclid(1.0) * 4.0;
    let (side, way) = (quarter.floor(), quarter.fract() * (straight + bend));
    // The upper side with the corner after it. The other three are the same, turned.
    let half = rect.width() / 2.0;
    let place = if way < straight {
        vec2(way - straight / 2.0, -half)
    } else {
        vec2(straight / 2.0, -straight / 2.0) + Vec2::angled((way - straight) / round - std::f32::consts::FRAC_PI_2) * round
    };
    rect.center() + egui::emath::Rot2::from_angle(side * std::f32::consts::FRAC_PI_2) * place
}

/// A button with only an icon, next to what came before.
pub fn icon(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(HEIGHT, HEIGHT), Sense::hover());
    icon_at(ui, rect, icon, label, true)
}

/// A button with words. It has no fill until the pointer is on it.
pub fn quiet<'a>(text: impl Into<WidgetText>) -> Button<'a> {
    Button::new(text.into()).frame_when_inactive(false)
}

/// Opens a menu. As wide as its own words need, with the same room at both ends.
pub fn picker(ui: &mut Ui, label: &str, logo: Option<Image<'_>>, text: &str, enabled: bool) -> Response {
    let most = (ui.available_width() - 2.0 * PAD).max(20.0);
    let front = if logo.is_some() { 18.0 + 6.0 } else { 0.0 };
    let words = WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), (most - front).min(190.0), TextStyle::Button);
    let (rect, r) = ui.allocate_exact_size(vec2(front + words.size().x + 2.0 * PAD, HEIGHT), click_if(enabled));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    plate(ui, &r, enabled, false);
    if let Some(logo) = logo {
        logo.paint_at(ui, Rect::from_center_size(pos2(rect.left() + PAD + 9.0, rect.center().y), vec2(16.0, 16.0)));
    }
    let cut = words.elided;
    ui.painter().galley(pos2(rect.left() + PAD + front, rect.center().y - words.size().y / 2.0), words, ink());
    if cut && !is_open(&r) { hint(r, text) } else { r }
}

/// A line of a sidebar or a menu: one rounded rectangle from end to end.
#[derive(Default)]
pub struct Row<'a> {
    text: &'a str,
    icon: Option<Icon>,
    logo: Option<Image<'a>>,
    note: String,
    mark: Option<Icon>,
    chosen: bool,
    fill: bool,
    only_icon: bool,
    indent: f32,
    dim: bool,
    room: f32,
    arrow: Option<bool>,
    boxed: bool,
    unread: bool,
}

impl<'a> Row<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, ..Self::default() }
    }
    /// A box of its own beside the row has the whole text, so the row needs no hint for it.
    pub fn boxed(mut self) -> Self {
        self.boxed = true;
        self
    }
    /// Stronger letters and a dot at the end, until it was read.
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn logo(mut self, logo: Image<'a>) -> Self {
        self.logo = Some(logo);
        self
    }
    /// A few quiet words at the end.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    /// An icon at the end.
    pub fn mark(mut self, mark: Option<Icon>) -> Self {
        self.mark = mark;
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// For a sidebar. A menu gives its lines their width by itself.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    /// For a narrow sidebar.
    pub fn only_icon(mut self, only_icon: bool) -> Self {
        self.only_icon = only_icon;
        self
    }
    pub fn indent(mut self, indent: f32) -> Self {
        self.indent = indent;
        self
    }
    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    /// Room at its end for buttons of its own, which also belong to the line under the pointer.
    pub fn room(mut self, room: f32) -> Self {
        self.room = room;
        self
    }
    /// An arrow right after the words, which shows whether the list below is open.
    pub fn arrow(mut self, open: Option<bool>) -> Self {
        self.arrow = open;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let enabled = ui.is_enabled();
        let colour = if !enabled || self.dim { dim() } else { ink() };
        let front = PAD + self.indent + if self.icon.is_some() || self.logo.is_some() { TEXT_AT - PAD } else { 0.0 };
        let arrow = self.arrow.filter(|_| !self.only_icon);
        let back = if self.room > 0.0 { self.room + 8.0 } else { PAD } + if self.mark.is_some() || arrow.is_some() || self.unread { 16.0 + 6.0 } else { 0.0 };
        let note = (!self.note.is_empty()).then(|| ui.painter().layout_no_wrap(self.note.clone(), TextStyle::Small.resolve(ui.style()), dim()));
        let note_width = note.as_ref().map_or(0.0, |n| n.size().x + 16.0);
        let room = if self.fill { ui.available_width() } else { 360.0 } - front - back - note_width;
        let letters = RichText::new(self.text).color(colour);
        let words = WidgetText::from(if self.unread { letters.family(look::bold()) } else { letters }).into_galley(ui, Some(TextWrapMode::Truncate), room.max(8.0), TextStyle::Button);
        let wide = if self.fill { ui.available_width() } else { front + words.size().x + note_width + back };
        let r = ui.allocate_response(vec2(wide, ROW), click_if(enabled));
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, self.text));
        // Its own buttons lie on it, and take the pointer from it.
        let near = self.room > 0.0 && !r.hovered() && ui.rect_contains_pointer(r.rect);
        plate(ui, &r, enabled, self.chosen || near);
        let (rect, middle) = (r.rect, r.rect.center().y);
        let sign = if self.only_icon { rect.center() } else { pos2(rect.left() + PAD + self.indent + 9.0, middle) };
        if let Some(icon) = self.icon {
            icon.paint(ui.painter(), sign, colour);
        }
        if let Some(logo) = &self.logo {
            logo.paint_at(ui, Rect::from_center_size(sign, vec2(16.0, 16.0)));
        }
        if self.only_icon {
            return hint(r, self.text);
        }
        let cut = words.elided && !self.boxed;
        if let Some(open) = arrow {
            let turned = look::moved(ui.ctx(), r.id.with("arrow"), open, 0.18);
            ui.painter().extend(Icon::Right.shapes(pos2(rect.left() + front + words.size().x + 13.0, middle), dim(), turned));
        }
        if self.unread {
            ui.painter().circle_filled(pos2(rect.right() - PAD - 8.0, middle), 3.4, accent());
        }
        ui.painter().galley(pos2(rect.left() + front, middle - words.size().y / 2.0), words, colour);
        if let Some(note) = note {
            ui.painter().galley(pos2(rect.right() - back - note.size().x, middle - note.size().y / 2.0), note, dim());
        }
        if let Some(mark) = self.mark {
            mark.paint(ui.painter(), pos2(rect.right() - PAD - 7.0, middle), colour);
        }
        if cut { hint(r, self.text) } else { r }
    }
}

/// The height of a folder's line.
pub const FOLDER: f32 = 46.0;

/// A folder: its name with its path below it, and what a click does at its end. Room for a cross is left after that.
pub fn folder_line(ui: &mut Ui, name: &str, path: &str, missing: bool, note: &str, chosen: bool) -> Response {
    let below_colour = if missing { look::amber() } else { dim() };
    let about = format!("{name}, {note}{}", if missing { ", not found" } else { "" });
    let r = ui.allocate_response(vec2(ui.available_width(), FOLDER), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, chosen, &about));
    let near = !r.hovered() && ui.rect_contains_pointer(r.rect);
    plate(ui, &r, true, near);
    let (rect, middle) = (r.rect, r.rect.center().y);
    Icon::Folder.paint(ui.painter(), pos2(rect.left() + PAD + 9.0, middle), ink());
    let small = TextStyle::Small.resolve(ui.style());
    let end = rect.right() - HEIGHT - 4.0;
    // The words that a click would make true are only shown under the pointer. Their room is always kept.
    let seen = chosen || r.contains_pointer() || r.has_focus();
    let words = ui.painter().layout_no_wrap(note.to_owned(), small.clone(), if chosen { ink() } else { dim() });
    let front = rect.left() + TEXT_AT;
    let room = end - 74.0 - front - 8.0;
    if seen {
        ui.painter().galley(pos2(end - words.size().x, middle - words.size().y / 2.0), words, dim());
    }
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), TextStyle::Button.resolve(ui.style()), ink());
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    // The end of a path says more than its beginning.
    let said = if missing { "Not found: " } else { "" };
    let mut cut = path;
    let mut below = ui.painter().layout_no_wrap(format!("{said}{path}"), small.clone(), below_colour);
    while below.size().x > room && !cut.is_empty() {
        cut = &cut[cut.char_indices().nth(1).map_or(cut.len(), |(at, _)| at)..];
        below = ui.painter().layout_no_wrap(format!("{said}…{cut}"), small.clone(), below_colour);
    }
    let name = ui.painter().layout_job(job);
    let elided = name.elided || cut != path;
    for (line, up) in [(name, -9.0), (below, 10.0)] {
        ui.painter().galley(pos2(front, middle + up - line.size().y / 2.0), line, ink());
    }
    if elided { hint(r, path) } else { r }
}

/// A small cross at the end of a line. Returns whether it was pressed.
pub fn cross_at(ui: &mut Ui, rect: Rect, label: &str) -> bool {
    small_icon(ui, rect, Icon::Close, label, false, true).clicked()
}

/// A caption above a few lines, in one column with their text.
pub fn caption(ui: &mut Ui, text: &str) {
    under(ui, 0.0, RichText::new(text).small().color(dim()));
}

/// One line of words. When there is no room for all of them, a hint shows the rest.
pub fn cut(ui: &mut Ui, text: RichText) -> Response {
    let words = text.text().to_owned();
    let all = WidgetText::from(text.clone()).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Body).size().x;
    let fits = all <= ui.available_width() + 0.5;
    let r = ui.add(Label::new(text).truncate().selectable(false).show_tooltip_when_elided(false));
    if fits { r } else { hint(r, words) }
}

/// Words below a line of a menu or a sidebar, in one column with its text.
pub fn under(ui: &mut Ui, indent: f32, text: RichText) -> Response {
    // In a menu that still grows to its width, the words may ask for all they need.
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.set_min_height(22.0);
        ui.add_space(PAD + indent);
        cut(ui, text)
    })
    .inner
}

fn menu_look(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 2.0;
}

/// A menu that grows from its control. With `stay` it also stays open after a click inside.
pub fn popup(r: &Response, align: RectAlign, width: f32, stay: bool, content: impl FnOnce(&mut Ui)) {
    let close = if stay { PopupCloseBehavior::CloseOnClickOutside } else { PopupCloseBehavior::CloseOnClick };
    let popup = Popup::menu(r).info(UiStackInfo::new(UiKind::Menu)).align(align).gap(6.0).close_behavior(close);
    let shown = popup.show(|ui| {
        menu_look(ui);
        ui.set_min_width(width);
        content(ui);
    });
    let Some(shown) = shown else {
        r.ctx.animate_bool_with_time(r.id.with("grow"), false, 0.0);
        return;
    };
    let rect = shown.response.rect;
    let progress = look::moved(&r.ctx, r.id.with("grow"), true, 0.21);
    let x = if (rect.right() - r.rect.right()).abs() < 1.0 { rect.right() } else { rect.left() };
    let y = if rect.center().y < r.rect.center().y { rect.bottom() } else { rect.top() };
    let scale = 1.0 - 0.24 * (1.0 - progress).powi(3);
    r.ctx.transform_layer_shapes(shown.response.layer_id, egui::emath::TSTransform::new(vec2(x, y) * (1.0 - scale), scale));
}

/// The menu of the right mouse button.
pub fn context_menu(r: &Response, content: impl FnOnce(&mut Ui)) {
    Popup::context_menu(r).show(|ui| {
        menu_look(ui);
        content(ui);
    });
}

/// A line that opens more lines beside it.
pub fn submenu(ui: &mut Ui, row: Row<'_>, value: &str, options: impl FnOnce(&mut Ui)) {
    let r = row.note(value).mark(Some(Icon::Right)).show(ui);
    self::options(ui, &r, options);
}

/// The same, and it stays open after a click inside, for a menu that stays too. What is picked must close it.
pub fn submenu_to_use(ui: &mut Ui, row: Row<'_>, value: &str, options: impl FnOnce(&mut Ui)) {
    let r = row.note(value).mark(Some(Icon::Right)).show(ui);
    let config = egui::containers::menu::MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    more(ui, &r, egui::containers::menu::SubMenu::new().config(config), options);
}

/// More lines beside a button in a menu.
pub fn options(ui: &mut Ui, r: &Response, options: impl FnOnce(&mut Ui)) {
    more(ui, r, egui::containers::menu::SubMenu::new(), options);
}

fn more(ui: &mut Ui, r: &Response, menu: egui::containers::menu::SubMenu, options: impl FnOnce(&mut Ui)) {
    menu.show(ui, r, |ui| {
        menu_look(ui);
        ui.set_min_width(210.0);
        use crate::look::OverlayScroll;
        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 65.0).min(450.0)).overlay(ui, |ui| {
            ui.with_layout(Layout::top_down_justified(Align::Min), options);
        });
    });
}

/// One of a few choices in a menu, which closes when it is picked.
pub fn choice(ui: &mut Ui, text: &str, on: bool) -> Response {
    let r = Row::new(text).mark(on.then_some(Icon::Check)).show(ui);
    if r.clicked() {
        ui.close();
    }
    r
}

/// A place in a card for its closing cross, in the middle of the first line.
pub fn cross(ui: &mut Ui, card: Rect, first_line: f32, label: &str) -> bool {
    let middle = pos2(card.right() - HEIGHT / 2.0, card.top() + first_line / 2.0);
    let r = icon_at(ui, Rect::from_center_size(middle, vec2(HEIGHT, HEIGHT)), Icon::Close, label, true);
    r.clicked() || (r.has_focus() && ui.input(|i| i.key_pressed(Key::Delete)))
}

/// A number on a small white disc.
pub fn badge(painter: &Painter, c: Pos2, number: &str) {
    painter.circle_filled(c, 5.5, accent());
    painter.text(c, Align2::CENTER_CENTER, number, egui::FontId::proportional(9.0), look::on_accent());
}

/// A field for one line of text, as high as a button.
pub fn field<'t>(text: &'t mut String, about: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .hint_text(about)
        .frame(Frame::new().fill(look::sunken(90)).corner_radius(look::CORNER).stroke(look::edge()).inner_margin(Margin::symmetric(PAD as i8, 5)))
        .desired_width(f32::INFINITY)
}
