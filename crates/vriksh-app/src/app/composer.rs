//! The floating message box and its menus.
use super::*;
use crate::tab::plain_name;
use crate::tab::queue::Place;
use crate::controls::{choice, hint, icon_at, picker, popup, submenu, under, HEIGHT, TEXT_AT};
use egui::{emath::GuiRounding, pos2, Popup, Rect, RectAlign, Stroke};

/// With more models than this, one can search in them.
const MANY: usize = 12;

/// What the user looks for in the list of models. The words go when the list closes, and the rest stays.
#[derive(Clone, Default)]
struct Wanted {
    words: String,
    only_free: bool,
    seen: u64,
}

fn models(ui: &mut Ui, t: &Tab, acts: &mut Vec<Act>) {
    let all: Vec<&Model> = t.choices().collect();
    if all.is_empty() {
        return controls::caption(ui, "The agent has not named its models yet");
    }
    let (many, free) = (all.len() > MANY, all.iter().filter(|m| t.is_free(m)).count());
    let (key, now) = (egui::Id::unique("wanted models"), ui.ctx().cumulative_pass_nr());
    let mut wanted: Wanted = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    if wanted.seen + 2 < now || !many {
        wanted.words.clear();
    }
    wanted.seen = now;
    if many {
        ui.add(controls::field(&mut wanted.words, "Search").desired_width(230.));
    }
    let some = free > 0 && free < all.len();
    if some {
        ui.add_space(4.);
        look::switch(ui, &mut wanted.only_free, "Only free ones");
        ui.add_space(4.);
    }
    let words: Vec<String> = wanted.words.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let on = t.model().map(|m| &m.id);
    let mut shown = 0;
    for m in all {
        let is_free = t.is_free(m);
        let text = format!("{} {}", m.name, m.id).to_lowercase();
        if some && wanted.only_free && !is_free || !words.iter().all(|word| text.contains(word)) {
            continue;
        }
        shown += 1;
        let about = format!("{}\n{}", m.description, if m.real.is_empty() { &m.id } else { &m.real });
        let mut row = Row::new(plain_name(m)).mark((on == Some(&m.id)).then_some(Icon::Check));
        if is_free {
            row = row.note("Free");
        }
        if hint(row.show(ui), about.trim()).clicked() {
            acts.push(Act::Model(if m.id == "default" { &m.real } else { &m.id }.clone()));
            ui.close();
        }
    }
    if shown == 0 {
        controls::caption(ui, "No model has these words");
    }
    ui.data_mut(|d| d.insert_temp(key, wanted));
}

fn model_picker(ui: &mut Ui, t: &Tab, acts: &mut Vec<Act>) {
    let model = t.model_shown();
    let r = picker(ui, "Model", None, &model, !t.busy);
    // A click into the field for searching must not close it.
    popup(&r, RectAlign::TOP_END, 230., true, |ui| {
        controls::submenu_to_use(ui, Row::new("Models"), &first_line(&model, 23), |ui| models(ui, t, acts));
        let Some(model) = t.model().filter(|m| !m.efforts.is_empty()) else { return };
        let effort = t.effort_shown();
        submenu(ui, Row::new("Effort"), effort.unwrap_or_default(), |ui| {
            for e in &model.efforts {
                if choice(ui, e, effort == Some(e)).clicked() {
                    acts.push(Act::Effort(e.clone()))
                }
            }
        });
    });
}
fn agent_picker(ui: &mut Ui, t: &Tab, acts: &mut Vec<Act>, limits: &HashMap<String, Limits>, accounts: &HashMap<String, String>) {
    let r = picker(ui, "Agent", Some(workspace::logo(t.chat.agent)), &t.agent_name(), !t.busy && !t.signing_in);
    popup(&r, RectAlign::TOP_START, 230., false, |ui| {
        let mut account = |ui: &mut Ui, a: &Account| {
            let (id, selected) = (&a.id, t.chat.account == a.id);
            if Row::new(&a.name).logo(workspace::logo(a.kind)).mark(selected.then_some(Icon::Check)).show(ui).clicked() {
                if !selected {
                    acts.push(Act::Account(id.clone()))
                }
                ui.close()
            }
            let indent = TEXT_AT - controls::PAD;
            if let Some(who) = accounts.get(id) {
                under(ui, indent, RichText::new(first_line(who, 32)).small().color(dim()));
            }
            for u in limits.get(id).iter().flat_map(|l| l.current(now_seconds())) {
                let used = format!("{} · {:.0}% used", u.label, u.used_percent.clamp(0., 100.));
                under(ui, indent, RichText::new(used).small().color(dim()));
            }
        };
        let all = t.accounts.all();
        let mut kinds: Vec<AgentKind> = Vec::new();
        all.iter().for_each(|a| if !kinds.contains(&a.kind) { kinds.push(a.kind) });
        for kind in kinds {
            let same: Vec<&Account> = all.iter().filter(|a| a.kind == kind).collect();
            if let [only] = same[..] {
                account(ui, only);
                continue;
            }
            let value = if t.chat.agent == kind { first_line(&t.agent_name(), 18) } else { format!("{} accounts", same.len()) };
            submenu(ui, Row::new(kind.name()).logo(workspace::logo(kind)), &value, |ui| same.iter().for_each(|a| account(ui, a)));
        }
        if t.started() {
            ui.separator();
            controls::caption(ui, "Your next message shares this chat");
        }
    });
}
fn approvals(ui: &mut Ui, at: Rect, t: &Tab, acts: &mut Vec<Act>) {
    let r = icon_at(ui, at, Icon::Sliders, "Approvals", true);
    popup(&r, RectAlign::TOP_END, 230., false, |ui| {
        ui.add_enabled_ui(!t.busy, |ui| {
            for (at, m) in modes(t.chat.agent).iter().enumerate().filter(|(_, m)| !t.only_talks || m.id == t.mode().id) {
                if at == LEVELS.len() && !t.only_talks {
                    controls::caption(ui, &format!("Only in {}", t.chat.agent.name()));
                }
                let r = hint(choice(ui, m.label, m.id == t.mode().id), m.description);
                if r.clicked() && m.id != t.mode().id {
                    acts.push(Act::Mode(m.id))
                }
            }
        });
        ui.separator();
        submenu(ui, Row::new("Agent collaboration"), if t.auto_calls { "Auto" } else { "Ask" }, |ui| {
            for (on, label) in [(false, "Calls: ask me"), (true, "Calls: automatic")] {
                if hint(choice(ui, label, on == t.auto_calls), "Automatic calls can use more of your limits.").clicked() {
                    acts.push(Act::AutoCalls(on))
                }
            }
        });
    });
}
/// The plus, which is a cross while something is recorded: `turned` goes from 0 to 1. Returns whether that was discarded.
fn attach(ui: &mut Ui, at: Rect, t: &mut Tab, acts: &mut Vec<Act>, voice: &voice::Voice, turned: f32, choices: &[slash::Choice]) -> bool {
    let records = voice.records(t.chat.id);
    let label = if records { "Discard recording" } else { "Add" };
    let sense = if voice.just_ended() { Sense::hover() } else { Sense::click() };
    let r = ui.interact(at, ui.scope_id().with("add"), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    controls::plate(ui, &r, true, false);
    let opened = look::moved(ui.ctx(), r.id.with("moved"), !records && controls::is_open(&r), 0.24);
    // An eighth of a turn against the clock, and the same way back.
    ui.painter().extend(Icon::Plus.shapes(at.center(), ink(), opened - turned / 4.));
    if records {
        return hint(r, label).clicked();
    }
    if !controls::is_open(&r) {
        hint(r.clone(), label);
    }
    popup(&r, RectAlign::TOP_START, 210., false, |ui| {
        if Row::new("Add photos and files").show(ui).clicked() {
            acts.push(Act::Attach);
            ui.close()
        }
        if Row::new("Add a folder").show(ui).clicked() {
            acts.push(Act::AttachFolder);
            ui.close()
        }
        if t.side.is_some() {
            return;
        }
        if Row::new("Capture a window").show(ui).clicked() {
            acts.push(Act::CaptureWindow);
            ui.close()
        }
        let writes = !t.draft.trim().is_empty() || !t.images.is_empty();
        if writes && Row::new("Put this message aside").show(ui).clicked() {
            acts.push(Act::PutAside);
            ui.close()
        }
        if !t.in_job && Row::new(jobs::NAME).show(ui).clicked() {
            acts.push(Act::Together);
            ui.close()
        }
        submenu(ui, Row::new("Slash commands"), "", |ui| {
            if choices.is_empty() && Row::new("Type a command").show(ui).clicked() {
                t.draft.insert(0, '/');
                ui.close();
            }
            for skill in choices {
                let row = Row::new(&skill.name);
                let r = if skill.off { row.note("Off here") } else { row }.show(ui);
                let r = if skill.about.is_empty() { r } else { hint(r, &skill.about) };
                if r.clicked() {
                    t.draft = format!("/{} {}", skill.name, t.draft);
                    ui.close()
                }
            }
        });
    });
    false
}

/// The microphone. When it is pressed it slides to the end of the box, and from half way on it turns into the tick.
fn microphone(ui: &mut Ui, from: Rect, to: Rect, moved: f32, records: bool, enabled: bool, quick: bool) -> egui::Response {
    // It can be pressed at once where it is going to be.
    let r = ui.interact(if records { to } else { from }, ui.scope_id().with("microphone"), if enabled && !quick { Sense::click() } else { Sense::hover() });
    let label = if records { "Transcribe" } else { "Dictate" };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let at = Rect::from_center_size(from.center().lerp(to.center(), moved), from.size());
    controls::plate_at(ui, at, &r, enabled, false);
    let colour = if enabled { ink() } else { dim().gamma_multiply(0.6) };
    let turned = (moved * 2. - 1.).max(0.);
    if turned < 1. {
        let mut shapes = egui::Shape::Vec(Icon::Microphone.shapes(pos2(0., 0.), colour.gamma_multiply(1. - turned), 0.));
        shapes.transform(egui::emath::TSTransform::new(at.center().to_vec2(), 1. - 0.55 * turned));
        ui.painter().add(shapes);
    }
    if turned > 0. {
        // Drawn like a pen would, out of what is left of the microphone.
        let [start, corner, end] = [(-5., 0.), (-1.7, 3.6), (5., -3.6)].map(|(x, y)| at.center() + vec2(x, y));
        let (short, long) = (start.distance(corner), corner.distance(end));
        let drawn = turned * (short + long);
        let mut line = vec![start, start.lerp(corner, (drawn / short).min(1.))];
        if drawn > short {
            line.push(corner.lerp(end, (drawn - short) / long));
        }
        ui.painter().add(egui::Shape::line(line, Stroke::new(1.6, colour.gamma_multiply(turned.sqrt()))));
    }
    hint(r, label)
}

/// A place of its own in the row, more or less see-through.
fn faded(ui: &mut Ui, name: &str, at: Rect, seen: f32) -> Ui {
    let mut part = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(at));
    part.multiply_opacity(seen.clamp(0., 1.));
    part
}

/// The message box of a chat.
pub(super) fn draft_id(chat: i64) -> egui::Id {
    egui::Id::unique(("draft", chat))
}

/// Puts the cursor behind the last letter of the message, and the keyboard into the box.
pub(super) fn cursor_to_end(ctx: &egui::Context, tab: &Tab) {
    let id = draft_id(tab.chat.id);
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let end = egui::text::CCursor::new(tab.draft.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Whether Enter was pressed to send. Shift+Enter is left for the text field, which starts a new line.
pub(super) fn enter(ui: &Ui, id: egui::Id) -> bool {
    pressed_enter(ui, id, Modifiers::NONE)
}

fn pressed_enter(ui: &Ui, id: egui::Id, with: Modifiers) -> bool {
    let mut enter = false;
    if ui.memory(|m| m.has_focus(id)) && !Popup::is_any_open(ui.ctx()) {
        // consume_key would also match with Shift.
        ui.input_mut(|i| {
            i.events.retain(|event| {
                if let egui::Event::Key { key: Key::Enter, pressed: true, modifiers, repeat, .. } = event {
                    if modifiers.matches_exact(with) {
                        enter |= !repeat;
                        return false;
                    }
                }
                true
            })
        });
    }
    enter
}

/// The icons, and the text between them. With one line all have one middle. With more, the icons stay at the last one.
/// While something is recorded, its sound takes the place of the text.
fn line(ui: &mut Ui, t: &mut Tab, acts: &mut Vec<Act>, voice: &mut voice::Voice, offer: slash::Offer) {
    let slash::Offer { choices, rest, open } = offer;
    const GAP: f32 = 4.;
    let id = draft_id(t.chat.id);
    let beside = t.side.is_some();
    let records = voice.records(t.chat.id);
    let moved = look::moved(ui.ctx(), id.with("recording"), records, 0.24);
    let moved = moved * moved * (3. - 2. * moved);
    let at_once = !records && t.busy && pressed_enter(ui, id, Modifiers::COMMAND);
    let enter = !records && enter(ui, id);
    if !records && !open {
        writing::recall(ui, t);
    }
    let has_words = |t: &Tab| !t.draft.trim().is_empty() || !t.images.is_empty() || t.quote.is_some();
    let waits = t.busy && has_words(t);
    let around = HEIGHT + 6.;
    let width = (ui.available_width() - around - if beside { if waits { 2. } else { 1. } } else { 3. } * (HEIGHT + GAP) - 6.).max(60.);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let one = ui.text_style_height(&egui::TextStyle::Body);
    let most = (ui.ctx().content_rect().height() * 0.19).clamp(one, 168.);
    let written = ui.painter().layout(t.draft.clone(), font.clone(), ink(), width);
    let words = written.size().y.clamp(one, most);
    let pad = ((HEIGHT - one) / 2.).round_ui();
    let high = egui::lerp(words + 2. * pad..=HEIGHT, moved);
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
    let place = |x: f32| Rect::from_min_size(pos2(x, all.bottom() - HEIGHT), vec2(HEIGHT, HEIGHT));
    // The ring around the last one needs a little more room.
    let from_right = |n: f32| place(all.right() - HEIGHT - n * (HEIGHT + GAP) - if n > 0. { 4. } else { 0. });

    if attach(ui, place(all.left()), t, acts, voice, moved, choices) {
        voice.cancel();
    }
    let text = Rect::from_min_size(pos2(all.left() + around, all.top() + pad), vec2(width, words));
    let last_line = Rect::from_min_max(pos2(text.left(), all.bottom() - HEIGHT), pos2(text.right(), all.bottom()));
    if records {
        if moved < 0.5 && !t.draft.is_empty() {
            let part = faded(ui, "leaving", text, 1. - 2. * moved);
            part.painter().with_clip_rect(text.intersect(all)).galley(text.min, written, ink());
        }
        let end = egui::lerp(from_right(2.).left()..=from_right(0.).left(), moved) - 6.;
        let mut part = faded(ui, "sounding", last_line, (moved - 0.35) / 0.65);
        voice.sound(&mut part, last_line.with_max_x(end));
    } else if !voice.reading(ui, t.chat.id, last_line) {
        let about = if beside { "Ask about this chat…".into() } else { format!("Message {}…", t.agent_name()) };
        let long = ui.painter().layout_no_wrap(about.clone(), font, ink()).size().x > width - 6.;
        let about = if long { "Message…".into() } else { about };
        let mut field = faded(ui, "text", text, 1. - moved);
        ScrollArea::vertical().id_salt("draft").max_height(words).min_scrolled_height(words).overlay(&mut field, |ui| {
            // A field is otherwise as high as a button, and its text no longer in line with the icons.
            ui.spacing_mut().interact_size.y = 0.;
            ui.add(
                egui::TextEdit::multiline(&mut t.draft)
                    .id(id)
                    .hint_text(about)
                    .desired_rows(1)
                    .desired_width(width)
                    .frame(Frame::new())
                    // Tab picks from the list then, and does not go to the next control.
                    .lock_focus(open)
                    .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
            );
        });
        let end = text.left() + written.size().x;
        if !rest.is_empty() && moved == 0. && written.rows.len() == 1 && end < text.right() {
            let rest = ui.painter().layout_no_wrap(rest.to_owned(), egui::TextStyle::Body.resolve(ui.style()), dim());
            ui.painter().with_clip_rect(text).galley(pos2(end, text.top()), rest, dim());
        }
    }

    let ready = !t.draft.trim().is_empty() || !t.images.is_empty() || (beside && t.quote.is_some());
    let mut pressed = false;
    if moved < 0.5 {
        let mut part = faded(ui, "end", all, 1. - 2. * moved);
        if !beside {
            approvals(&mut part, from_right(1.), t, acts);
        }
        pressed = controls::send(&mut part, from_right(0.), ready, t.busy, t.stopping.is_some()).clicked();
        pressed &= !records && !voice.just_ended();
    }
    // Last, so that it lies above the others on its way.
    let usable = records || (voice.idle() && !t.busy);
    if waits && !records {
        // In the place of the microphone, which rests while the agent works.
        let label = if t.can_add() { "Send next (Enter). Ctrl+Enter sends it now, while the agent works." } else { "Send next (Enter), when the agent is done" };
        if ui.push_id("wait", |ui| icon_at(ui, from_right(if beside { 1. } else { 2. }), Icon::Send, label, true)).inner.clicked() {
            acts.push(Act::Wait(false));
        }
    } else if !beside && microphone(ui, from_right(2.), from_right(0.), moved, records, usable, !records && voice.just_ended()).clicked() {
        if records {
            voice.finish();
        } else if let Err(e) = voice.start(t.chat.id, ui.ctx()) {
            t.problem = Some(e)
        }
    }
    if t.busy {
        // What was sent a moment ago may have to be read first, but the words must not get lost.
        if has_words(t) && (enter || at_once) {
            acts.push(Act::Wait(at_once));
        }
        // The second click of a double click on "Send" is no wish to stop.
        if pressed && t.since.is_none_or(|since| since.elapsed() > Duration::from_millis(350)) {
            acts.push(Act::Stop);
        }
    } else if ready && (enter || pressed) {
        acts.push(Act::Send);
    }
}

/// The messages that wait, above the box. The first line of each is shown, and all of it in its hint.
fn waiting(ui: &mut Ui, t: &Tab, acts: &mut Vec<Act>) {
    if t.queue.is_empty() {
        return;
    }
    const ROW: f32 = 28.;
    Frame::new().fill(look::raised()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical().id_salt("waiting").max_height(4.5 * ROW).overlay(ui, |ui| {
            for one in &t.queue {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("waits", one.id)).max_rect(row).layout(Layout::right_to_left(Align::Center)));
                ui.spacing_mut().item_spacing.x = 2.;
                let going = one.place == Place::Going;
                if !going {
                    let mut small = |icon, label: &str, what| {
                        let (place, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                        if controls::small_icon(&mut ui, place, icon, label, false, true).clicked() {
                            acts.push(Act::Waiting(one.id, what));
                        }
                    };
                    small(Icon::Close, "Do not send this", Do::Drop);
                    small(Icon::Pencil, "Change this", Do::Change);
                    let button = match one.place {
                        _ if !t.busy => Some(("Send", "Sends this message", Do::Send)),
                        Place::Held => Some(("Send next", "Sends this message when the agent is done", Do::Next)),
                        _ if t.may_add(one) => Some(("Send now", "The agent reads it before its next step and goes on working", Do::Now)),
                        _ => None,
                    };
                    if let Some((words, about, what)) = button {
                        if hint(ui.add(controls::quiet(words)), about).clicked() {
                            acts.push(Act::Waiting(one.id, what));
                        }
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    let state = match one.place {
                        Place::Next => "Next",
                        Place::Going => "Read at the next step",
                        Place::Held => "On hold",
                    };
                    ui.add(Label::new(RichText::new(state).small().color(dim())).selectable(false));
                    let (quote, words) = crate::tab::side::quote_of(&one.text);
                    let words = if words.is_empty() { quote.as_deref().unwrap_or("Picture") } else { words };
                    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    let r = ui.add(Label::new(RichText::new(&line).color(ink())).truncate().selectable(false).show_tooltip_when_elided(false));
                    hint(r, &one.text);
                });
            }
        });
    });
}

/// Returns the place of the box itself.
#[allow(clippy::too_many_arguments)]
pub(super) fn compose(
    ui: &mut Ui,
    t: &mut Tab,
    acts: &mut Vec<Act>,
    limits: &HashMap<String, Limits>,
    accounts: &HashMap<String, String>,
    voice: &mut voice::Voice,
    offer: slash::Offer,
) -> Rect {
    const INSIDE: i8 = 8;
    waiting(ui, t, acts);
    ui.spacing_mut().item_spacing.x = 4.;
    let place = Frame::new()
        .fill(look::field())
        .stroke(Stroke::new(1., look::veil(36)))
        .corner_radius(look::CARD_CORNER)
        .inner_margin(Margin::same(INSIDE))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !t.images.is_empty() {
                ScrollArea::horizontal().id_salt("attachments").overlay(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (at, path) in t.images.iter().enumerate() {
                            let picture = egui::Image::new(picture_uri(&path.display().to_string())).max_size(vec2(68., 48.));
                            let r = ui.add(picture.corner_radius(look::CORNER));
                            let corner = Rect::from_center_size(r.rect.right_top() + vec2(-11., 11.), vec2(18., 18.));
                            ui.painter().rect_filled(corner, 5., look::on_picture());
                            if ui.push_id(at, |ui| icon_at(ui, corner, Icon::Close, "Remove", true)).inner.clicked() {
                                acts.push(Act::DropImage(at))
                            }
                        }
                    });
                });
            }
            if !t.reading.is_empty() {
                let names = t.reading.iter().map(|reading| reading.name.as_str()).collect::<Vec<_>>().join(", ");
                ui.horizontal(|ui| {
                    ui.add_space(8.);
                    ui.add(look::Spinner(12.));
                    ui.add(Label::new(RichText::new(format!("Reading {names}{}", if t.sends_then { ", then it is sent" } else { "" })).small().color(dim())).truncate());
                });
            }
            if let Some(quote) = &t.quote {
                let (width, line) = (ui.available_width() - HEIGHT, ui.text_style_height(&egui::TextStyle::Body));
                let quoted = message::quoted(ui, &quote.text, width - message::QUOTE_AT - 8., 2);
                let r = ui.horizontal(|ui| {
                    ui.add_space(8.);
                    ui.set_width(width);
                    message::show_quote(ui, quoted);
                });
                let place = r.response.rect;
                let cross = Rect::from_center_size(pos2(place.left() + width + HEIGHT / 2., place.top() + line / 2.), vec2(HEIGHT, HEIGHT) * 0.8);
                if controls::cross_at(ui, cross, "Leave out the selected part") {
                    acts.push(Act::Unquote);
                }
                ui.add_space(2.);
            }
            line(ui, t, acts, voice, offer);
        })
        .response
        .rect;
    // In one column with the icons at both ends of the box.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space(f32::from(INSIDE));
        agent_picker(ui, t, acts, limits, accounts);
        if t.side.is_none() {
            ui.add_space(4.);
            let mode = t.mode();
            let shown = RichText::new(format!("·   {}", mode.label)).color(if mode.unsafe_mode { red() } else { dim() }).small();
            hint(ui.add(Label::new(shown).selectable(false)), mode.description);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(f32::from(INSIDE) - 4.);
            usage_box::ring(ui, t, limits.get(&t.chat.account), acts);
            model_picker(ui, t, acts)
        });
    });
    place
}
