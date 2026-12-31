//! The to-do list of the agent, at the end of the chat while it works on something long.
use super::*;
use egui::{Pos2, Rect};

/// Where the words begin, after the sign.
const WORDS: f32 = 26.0;
/// More points than this are only counted.
const MOST: usize = 40;

/// The sign of a point stands in the middle of its first line.
fn sign(ui: &mut Ui, c: Pos2, status: Option<ToolStatus>, busy: bool) {
    match status {
        Some(ToolStatus::Done) => {
            ui.painter().circle_filled(c, 8.0, Color32::from_gray(150));
            let mut tick = egui::Shape::Vec(Icon::Check.shapes(Pos2::ZERO, look::behind(), 0.0));
            tick.transform(egui::emath::TSTransform::new(c.to_vec2(), 0.75));
            ui.painter().add(tick);
        }
        Some(_) if busy => _ = ui.put(Rect::from_center_size(c, vec2(16.0, 16.0)), look::Spinner(16.0)),
        _ => (0..9).for_each(|n| {
            let dot = c + egui::Vec2::angled(n as f32 * std::f32::consts::TAU / 9.0) * 7.0;
            ui.painter().circle_filled(dot, 1.0, dim());
        }),
    }
}

/// `gone` says that the words are crossed out, as those of a done point are.
fn row(ui: &mut Ui, point: &Point, busy: bool, gone: bool) {
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let text = RichText::new(&point.text).color(if gone { dim() } else { ink() });
    let left = ui.cursor().min;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(WORDS);
        ui.add(Label::new(if gone { text.strikethrough() } else { text }).wrap());
    });
    sign(ui, left + vec2(8.0, line / 2.0), point.status, busy);
}

pub(super) fn show(ui: &mut Ui, tab: &Tab, acts: &mut Vec<Act>) {
    // Without a list of its own, one is made of what the agent does, for as long as it works.
    let made = if tab.plan.is_empty() && tab.busy { crate::steps::as_points(&tab.messages[tab.turn_from().min(tab.messages.len())..]) } else { Vec::new() };
    let points = if tab.plan.is_empty() { &made } else { &tab.plan };
    if points.is_empty() {
        return;
    }
    let done = points.iter().filter(|p| p.status == Some(ToolStatus::Done)).count();
    ui.add_space(4.0);
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 9.0;
        if !tab.plan_folded {
            points.iter().take(MOST).for_each(|point| row(ui, point, tab.busy, made.is_empty() && point.status == Some(ToolStatus::Done)));
        } else if let Some(last) = made.last() {
            row(ui, last, tab.busy, false);
        } else if done == points.len() {
            row(ui, &Point { text: if done == 1 { "The only point is done".into() } else { format!("All {done} points are done") }, status: Some(ToolStatus::Done) }, false, false);
        } else if let Some(now) = points.iter().find(|p| p.status == Some(ToolStatus::Running)).or(points.iter().find(|p| p.status.is_none())) {
            row(ui, now, tab.busy, false);
        }
        if points.len() < 2 {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // The words of the button stand in one column with those of the points.
            ui.add_space(WORDS - ui.spacing().button_padding.x);
            let words = match tab.plan_folded {
                false => "Show less".to_owned(),
                true if !made.is_empty() => "Show all".into(),
                true if done == points.len() => "Show all".into(),
                true => format!("Show all, {done} of {} done", points.len()),
            };
            if ui.add(controls::quiet(RichText::new(words).color(dim()))).clicked() {
                acts.push(Act::FoldList);
            }
        });
    });
    ui.add_space(4.0);
}
