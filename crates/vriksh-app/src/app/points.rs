//! The list of what was decided, refused and left open in a chat. A line leads to the message that it came from.

use super::*;
use crate::controls::small_icon;
use egui::{pos2, Rect};
use vriksh_core::points::{Point, PointKind};

pub(super) const NAME: &str = "Decisions and open points";

/// The list that is open.
pub(super) struct Points {
    chat: i64,
    title: String,
    all: Vec<Point>,
}

impl VrikshApp {
    pub(super) fn open_points(&mut self, chat: i64) {
        let title = self.store.chat(chat).ok().flatten().map(|chat| chat.title).unwrap_or_default();
        match self.store.points(chat) {
            Ok(all) => self.points = Some(Points { chat, title, all }),
            Err(error) => self.tell_problem(format!("The list could not be read: {error}")),
        }
    }

    pub(super) fn draw_points(&mut self, ctx: &egui::Context) {
        let Some(points) = &self.points else { return };
        let (mut go, mut drop, mut close) = (None, None, false);
        let shown = egui::Modal::new(egui::Id::unique("points")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(480.0_f32.min(ctx.content_rect().width() - 80.));
            ui.label(RichText::new(NAME).heading());
            ui.add(Label::new(RichText::new(&points.title).color(dim())).truncate());
            ui.add_space(4.);
            let most = (ctx.content_rect().height() - 200.0).max(80.0);
            ScrollArea::vertical().id_salt("points").max_height(most).overlay(ui, |ui| {
                if points.all.is_empty() {
                    ui.add(Label::new("Nothing yet. After a reply, an agent notes what you decided, turned down or left for later. A line comes here only if it stands in a message of the chat.").wrap());
                }
                for (kind, title) in [(PointKind::Decided, "Decided"), (PointKind::Refused, "Refused"), (PointKind::Open, "Still open")] {
                    let mut all = points.all.iter().filter(|p| p.kind == kind).peekable();
                    if all.peek().is_none() {
                        continue;
                    }
                    ui.add_space(6.);
                    ui.label(RichText::new(title).color(dim()).small());
                    for point in all {
                        ui.push_id(point.id, |ui| {
                            let width = ui.available_width();
                            let words = ui.painter().layout(point.line.clone(), egui::TextStyle::Body.resolve(ui.style()), ink(), width - 48.);
                            let (rect, r) = ui.allocate_exact_size(vec2(width, words.size().y + 12.), Sense::click());
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &point.line));
                            let near = r.contains_pointer() || r.has_focus();
                            if near {
                                ui.painter().rect_filled(rect, look::CORNER, look::chosen());
                            }
                            ui.painter().galley(rect.min + vec2(10., 6.), words, ink());
                            let cross = Rect::from_center_size(pos2(rect.right() - 18., rect.center().y), vec2(24., 24.));
                            if small_icon(ui, cross, Icon::Close, "Remove from the list", false, true).clicked() {
                                drop = Some(point.id);
                            } else if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                go = Some(point.message);
                            }
                        });
                    }
                }
            });
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button("Close").clicked());
        });
        let chat = points.chat;
        if let Some(id) = drop {
            match self.store.drop_point(id) {
                Ok(()) => self.open_points(chat),
                Err(error) => self.tell_problem(format!("The line could not be removed: {error}")),
            }
        }
        if let Some(message) = go {
            self.points = None;
            self.acts.push(Act::Reopen(chat));
            self.acts.push(Act::GoTo(chat, message));
        } else if close || shown.should_close() {
            self.points = None;
        }
    }
}

/// A frame around the message that a line led to, which fades.
pub(super) fn mark(ui: &Ui, around: Rect, seen: f64) {
    const LASTS: f64 = 2.0;
    let left = 1.0 - (ui.input(|i| i.time) - seen) / LASTS;
    if left > 0.0 {
        let line = egui::Stroke::new(1.5, look::dim().gamma_multiply((left * 1.5).min(1.0) as f32));
        ui.painter().rect_stroke(around.expand(6.), look::CORNER, line, egui::StrokeKind::Outside);
        ui.ctx().request_repaint();
    }
}
