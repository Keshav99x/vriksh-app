//! The open chats as tabs in the title bar, and the keys that go through them.
use super::*;
use crate::controls::{context_menu, hint, icon, icon_with, plate, HEIGHT};
use egui::{pos2, scroll_area::ScrollBarVisibility, Popup, Rect};

/// A tab is never narrower or wider than this. If they need more room, they scroll.
const NARROWEST: f32 = 124.;
const WIDEST: f32 = 210.;
const GAP: f32 = 4.;
/// The cross at the end of a tab.
const CROSS: f32 = 22.;
/// For this long after a letter, the user counts as typing.
const TYPING: f64 = 1.;

impl VrikshApp {
    /// All tabs in this much room, with the button for a new one after them.
    pub(super) fn strip(&mut self, ui: &mut Ui, room: f32) {
        let room = (room - HEIGHT - 2. * GAP).max(40.);
        let count = self.tabs.len() as f32;
        let wide = ((room - GAP * (count - 1.)) / count).clamp(NARROWEST.min(room), WIDEST);
        let all = (count * (wide + GAP) - GAP).min(room);
        let now = self.tabs.get(self.active).map(|t| (t.chat.id, self.tabs.len()));
        let moved = self.layout.in_view != now;
        self.layout.in_view = now;
        ui.allocate_ui_with_layout(vec2(all, HEIGHT), Layout::left_to_right(Align::Center), |ui| {
            let spacing = ui.spacing().item_spacing;
            ui.spacing_mut().item_spacing.x = GAP;
            // The wheel turns them too.
            ui.style_mut().always_scroll_the_only_direction = true;
            let area = ScrollArea::horizontal().id_salt("tabs").max_width(all).auto_shrink([false, false]);
            area.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for at in 0..self.tabs.len() {
                    let r = self.top_tab(ui, at, wide);
                    if moved && at == self.active {
                        r.scroll_to_me(None);
                    }
                }
            });
            ui.spacing_mut().item_spacing = spacing;
        });
        if icon(ui, Icon::Plus, "New tab").clicked() {
            self.acts.push(Act::New);
        }
    }

    fn top_tab(&mut self, ui: &mut Ui, at: usize, wide: f32) -> egui::Response {
        let tab = &self.tabs[at];
        let id = tab.chat.id;
        // Its id is that of the chat, so that a tab that closes does not leave its state to the next one.
        let (rect, _) = ui.allocate_exact_size(vec2(wide, HEIGHT), Sense::hover());
        let r = ui.interact(rect, ui.scope_id().with(("tab", id)), Sense::click());
        let active = at == self.active;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, format!("Tab {}", tab.chat.title)));
        let cross = Rect::from_center_size(pos2(rect.right() - 4. - CROSS / 2., rect.center().y), vec2(CROSS, CROSS));
        // The cross lies on the tab and takes the pointer from it.
        let near = ui.rect_contains_pointer(rect);
        plate(ui, &r, true, active || near);
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let status = self.sign(ui, &painter, pos2(rect.left() + 19., rect.center().y), tab);
        let left = rect.left() + 38.;
        let colour = if active || near { ink() } else { dim() };
        // The name has the place of the cross while that is not there.
        let end = if active || near || r.has_focus() { cross.left() - 4. } else { rect.right() - 10. };
        let mut job = egui::text::LayoutJob::simple_singleline(first_line(&tab.chat.title, 80), egui::TextStyle::Button.resolve(ui.style()), colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width((end - left).max(8.));
        let words = painter.layout_job(job);
        painter.galley(pos2(left, rect.center().y - words.size().y / 2.), words, colour);
        let about = format!("{}\n{status} \u{b7} {}", tab.chat.title, tab.agent_name());
        let mut close = r.middle_clicked();
        if active || near || r.has_focus() {
            close |= icon_with(ui, r.id.with("close"), cross, Icon::Close, "Close tab", true).clicked();
        }
        context_menu(&r, |ui| {
            self.marks_of.menu(ui, &mut self.acts, id, tab.busy);
            if Row::new(points::NAME).show(ui).clicked() {
                self.acts.push(Act::Points(id));
                ui.close();
            }
            if Row::new(export::NAME).show(ui).clicked() {
                self.acts.push(Act::Export(id));
                ui.close();
            }
            if Row::new("Close chat").show(ui).clicked() {
                close = true;
                ui.close();
            }
        });
        if close {
            self.acts.push(Act::CloseTab(id));
        } else if r.clicked() {
            self.acts.push(Act::Show(at));
        }
        if Popup::is_any_open(ui.ctx()) { r } else { hint(r, about) }
    }

    /// Ctrl+Tab goes to the next chat, and with Shift to the one before, but not while the user types or speaks.
    pub(super) fn turn_tabs(&mut self, ctx: &egui::Context) {
        let (now, types) = ctx.input(|i| {
            let types = i.events.iter().any(|e| {
                matches!(e, egui::Event::Text(_) | egui::Event::Ime(_) | egui::Event::Paste(_) | egui::Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. })
            });
            (i.time, types)
        });
        if types {
            self.typed = now;
        }
        let in_front = self.settings.is_some() || self.in_front() || Popup::is_any_open(ctx);
        if !self.layout.tab_key() || self.tabs.len() < 2 || in_front || !self.voice.idle() || now - self.typed < TYPING {
            return;
        }
        let back = self.pressed(ctx, shortcuts::Doing::Before, true);
        if back || self.pressed(ctx, shortcuts::Doing::Next, true) {
            self.turn(back);
        }
    }

    /// Goes to the next chat, or to the one before.
    pub(super) fn turn(&mut self, back: bool) {
        let count = self.tabs.len();
        if count > 1 {
            self.active = (self.active + if back { count - 1 } else { 1 }) % count;
            self.connect();
        }
    }
}
