//! Scrolling with the middle mouse button: press it in the chat, then move the pointer away from there.

use super::*;
use egui::{Event, Painter, PointerButton, Pos2, Rect, Stroke, Vec2};

/// Around the point of the press nothing moves, so the hand need not be perfectly still.
const STILL: f32 = 12.;

pub(super) struct Glide {
    from: Pos2,
    chat: i64,
    /// The button is still down. Letting go ends it if the pointer has moved away by then.
    held: bool,
    /// The place where it can begin was drawn in this frame.
    seen: bool,
}

/// Points in a second, for so many points between the pointer and the press. Below it goes to newer messages.
fn speed(away: f32) -> f32 {
    let far = (away.abs() - STILL).max(0.);
    (3. * far.powf(1.35)).min(9000.) * away.signum()
}

/// Whether it goes on in this chat.
pub(super) fn is_on(glide: &Option<Glide>, chat: i64) -> bool {
    glide.as_ref().is_some_and(|g| g.chat == chat)
}

/// Before anything else is drawn: ends it, or takes the wish to end away from everything else.
pub(super) fn check(glide: &mut Option<Glide>, ctx: &egui::Context) {
    let Some(on) = glide else { return };
    let mut end = !std::mem::take(&mut on.seen);
    let escaped = ctx.input_mut(|i| {
        let away = i.pointer.latest_pos().is_some_and(|p| (p.y - on.from.y).abs() > STILL);
        let let_go = on.held && !i.pointer.middle_down();
        on.held &= !let_go;
        end |= !i.focused || (let_go && away);
        end |= i.events.iter().any(|e| matches!(e, Event::PointerButton { pressed: true, .. } | Event::MouseWheel { .. }));
        i.key_pressed(Key::Escape) && i.consume_key(Modifiers::NONE, Key::Escape)
    });
    if end || escaped {
        *glide = None;
    }
}

/// Inside the chat's scroll area: moves it on.
pub(super) fn go_on(glide: &mut Option<Glide>, ui: &Ui, chat: i64) {
    let Some(on) = glide.as_mut().filter(|g| g.chat == chat) else { return };
    on.seen = true;
    let (pointer, time) = ui.input(|i| (i.pointer.latest_pos(), i.unstable_dt.min(0.05)));
    let speed = pointer.map_or(0., |p| speed(p.y - on.from.y));
    if speed != 0. {
        ui.scroll_with_delta_animation(vec2(0., -speed * time), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

/// After the chat was drawn: begins where the middle button was pressed on it.
pub(super) fn begin(glide: &mut Option<Glide>, ui: &Ui, area: Rect, chat: i64) {
    // A link opens with this button too.
    let link = ui.ctx().output(|o| o.cursor_icon == egui::CursorIcon::PointingHand);
    if glide.is_some() || link || egui::Popup::is_any_open(ui.ctx()) || !ui.is_enabled() {
        return;
    }
    let Some(from) = ui.input(|i| i.pointer.button_pressed(PointerButton::Middle).then(|| i.pointer.interact_pos()).flatten()) else { return };
    if area.contains(from) && ui.ctx().layer_id_at(from).is_none_or(|layer| layer == ui.layer_id()) {
        *glide = Some(Glide { from, chat, held: true, seen: true });
    }
}

/// Over everything: the mark, the pointer, and a cover, so that the click that ends it does nothing else.
pub(super) fn draw(glide: &Option<Glide>, ctx: &egui::Context) {
    let Some(on) = glide else { return };
    let all = ctx.content_rect();
    egui::Area::new(egui::Id::unique("glide")).order(egui::Order::Tooltip).fixed_pos(all.min).fade_in(false).show(ctx, |ui| {
        ui.allocate_exact_size(all.size(), Sense::click_and_drag());
        let painter = ui.painter();
        painter.circle(on.from, 13., Color32::from_white_alpha(14), Stroke::new(1., Color32::from_white_alpha(60)));
        painter.circle_filled(on.from, 2., Color32::from_white_alpha(90));
        if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
            pointer(painter, at);
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    });
}

fn pointer(painter: &Painter, at: Pos2) {
    painter.circle(at, 13.5, Color32::WHITE, Stroke::new(1., Color32::from_gray(150)));
    painter.circle_filled(at, 1.8, Color32::BLACK);
    for up in [-1., 1.] {
        let corner = |x: f32, y: f32| at + Vec2::new(x, y * up);
        painter.add(egui::Shape::convex_polygon(vec![corner(0., 9.8), corner(3.9, 5.2), corner(-3.9, 5.2)], Color32::BLACK, Stroke::NONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_farther_the_faster_and_still_in_the_middle() {
        assert_eq!([0., 11., -12.].map(speed), [0.; 3]);
        assert!(speed(20.) > 0. && speed(60.) > 2. * speed(30.) && speed(200.) > 3. * speed(60.));
        assert_eq!(speed(-80.), -speed(80.));
        assert_eq!(speed(5000.), 9000.);
    }
}
