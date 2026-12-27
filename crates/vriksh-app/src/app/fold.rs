//! Lines of a chat that open with an arrow: the steps of an agent, and what was saved.
use super::*;
use crate::controls::plate;
use crate::steps;
use egui::{pos2, text::LayoutJob};

const LINE: f32 = 30.0;
/// Where the words begin, after the arrow.
const WORDS: f32 = 24.0;

/// One line with an arrow. It is as wide as it may be, or only as its words.
pub(super) fn line(ui: &mut Ui, label: &str, words: &[(&str, Color32)], open: bool, wide: bool) -> egui::Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = LayoutJob::default();
    for (at, (text, colour)) in words.iter().filter(|w| !w.0.is_empty()).enumerate() {
        job.append(text, if at == 0 { 0.0 } else { 10.0 }, egui::TextFormat::simple(font.clone(), *colour));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - WORDS - 8.0).max(8.0));
    let words = ui.painter().layout_job(job);
    let size = vec2(if wide { ui.available_width() } else { WORDS + words.size().x + 8.0 }, LINE);
    let r = ui.allocate_response(size, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
    plate(ui, &r, true, false);
    let middle = r.rect.center().y;
    let turned = look::moved(ui.ctx(), r.id.with("arrow"), open, 0.18);
    ui.painter().extend(Icon::Right.shapes(pos2(r.rect.left() + 12.0, middle), DIM, turned));
    ui.painter().galley(pos2(r.rect.left() + WORDS, middle - words.size().y / 2.0), words, TEXT);
    r
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::same(4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// Steps that follow each other, in one section. `at` is the place of the first one.
pub(super) fn section(ui: &mut Ui, run: &[Shown], at: usize, working: bool, acts: &mut Vec<Act>) {
    let running = run.iter().rev().find(|m| m.status == Some(ToolStatus::Running));
    let now = running.or(run.last().filter(|_| working));
    let (said, failed) = steps::summary(run);
    let failed = match failed {
        0 => String::new(),
        n => format!("{n} failed"),
    };
    let open = run[0].steps_open;
    card(ui, |ui| {
        let r = match now {
            Some(step) => {
                let (title, about) = steps::parts(step);
                let about = if about.is_empty() { title } else { &about };
                line(ui, "Running commands", &[("Running commands", TEXT), (&failed, AMBER), (about, DIM)], open, true)
            }
            None => line(ui, &[&said, &failed].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "), &[(&said, DIM), (&failed, AMBER)], open, true),
        };
        if r.clicked() {
            acts.push(Act::Open(at, true));
        }
        if !open {
            return;
        }
        for (n, shown) in run.iter().enumerate().filter(|(_, m)| m.is_step()) {
            ui.push_id(n, |ui| step(ui, shown, at + n, acts));
        }
        ui.add_space(4.0);
    });
}

fn step(ui: &mut Ui, shown: &Shown, at: usize, acts: &mut Vec<Act>) {
    let (title, about) = steps::parts(shown);
    let mark = match shown.status {
        Some(ToolStatus::Running) => ("running", TEXT),
        Some(ToolStatus::Failed) => ("failed", AMBER),
        _ => ("", DIM),
    };
    ui.horizontal(|ui| {
        ui.add_space(WORDS - 12.0);
        // The words of a command say enough.
        let title = if title == "Run a command" && !about.is_empty() { "" } else { title };
        let label = [title, &about].join(" ");
        if line(ui, label.trim(), &[mark, (title, DIM), (&about, DIM)], shown.open, true).clicked() {
            acts.push(Act::Open(at, false));
        }
    });
    if shown.open {
        let detail = shown.text.split_once('\n').map_or("", |parts| parts.1);
        let margin = Margin { left: (WORDS * 2.0 - 12.0) as i8, right: 8, top: 2, bottom: 8 };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.add(Label::new(RichText::new(detail).monospace()).wrap());
        });
    }
}

/// What the next agent gets of the chat: closed one line with its size, and open the whole text.
pub(super) fn hands_over(ui: &mut Ui, tab: &Tab) {
    let id = ui.scope_id().with(("hands over", tab.chat.id));
    let open_id = id.with("open");
    // Its parts are read from files, so it is made again only when the chat goes on, another agent is chosen or it is opened.
    let state = (tab.messages.len(), tab.chat.account.clone(), ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false));
    let known = ui.data(|d| d.get_temp::<((usize, String, bool), std::sync::Arc<str>)>(id)).filter(|known| known.0 == state);
    let text = known.map_or_else(|| {
        let text: std::sync::Arc<str> = tab.hands_over().into();
        ui.data_mut(|d| d.insert_temp(id, (state.clone(), text.clone())));
        text
    }, |known| known.1);
    if text.is_empty() {
        return;
    }
    let open = state.2;
    let tokens = (text.len() * 2 / 7).max(1);
    let size = if tokens < 1000 { format!("{}", tokens.div_ceil(100) * 100) } else { format!("{},{}00", tokens / 1000, tokens % 1000 / 100) };
    let words = format!("Hands over about {size} tokens");
    if hint(line(ui, &words, &[(&words, DIM)], open, false), "What the new agent gets with your next message. Click to read all of it.").clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
    }
    if open {
        Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.add(Label::new(RichText::new("Goes along with your next message. Parts of context.md and of older messages that fit it are added then.").small().color(DIM)).wrap());
            ui.add(Label::new(RichText::new(&*text).color(DIM)).wrap());
        });
    }
}

fn reason(why: &str) -> &'static str {
    match why {
        "files" => "Saved because files changed",
        "decision" => "Saved because you decided something",
        "learned" => "Saved because the next agent should know this",
        "asked" => "Saved because you asked for it",
        "liked" => "Saved because you liked the result",
        "agreed" => "Saved because you agreed to it",
        _ => "",
    }
}

/// What was saved: closed one line, and open exactly the lines that came and went.
pub(super) fn saved(ui: &mut Ui, shown: &Shown, at: usize, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let words = shown.text.clone();
        if line(ui, &words, &[(&words, DIM)], shown.open, false).clicked() {
            acts.push(Act::Open(at, false));
        }
        let undo = ui.add(controls::quiet(RichText::new("Undo").color(DIM).underline()));
        let about = if shown.page.is_some() { "Takes this out of project.md and context.md again. What came later stays." } else { "Takes this out of the memory of all projects. project.md stays as it is." };
        if hint(undo, about).clicked() {
            acts.push(Act::UndoSaved(at));
        }
    });
    if !shown.open {
        return;
    }
    let mut why = "";
    let mut groups: Vec<(&str, Vec<&str>, Vec<&str>)> = Vec::new();
    if let Some(page) = &shown.page {
        why = &page.why;
        for part in &page.parts {
            groups.push((part.title(), part.gone.iter().map(String::as_str).collect(), part.added.iter().map(String::as_str).collect()));
        }
    } else {
        for change in shown.undo.iter().flatten() {
            why = &change.why;
            let title = match change.file.as_str() {
                vriksh_core::everywhere::PROJECTS => "List of your projects",
                vriksh_core::everywhere::ABOUT => "About you",
                _ => "Notes about this project",
            };
            let (gone, added) = change.lines();
            groups.push((title, gone, added));
        }
    }
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        if !reason(why).is_empty() {
            ui.label(RichText::new(reason(why)).color(DIM));
        }
        for (title, gone, added) in groups {
            ui.add_space(4.0);
            ui.label(RichText::new(title).small().color(DIM));
            for (lines, sign, colour) in [(gone, "\u{2212}", DIM), (added, "+", TEXT)] {
                for text in lines {
                    let text = vriksh_core::memory::readable(text).trim_start_matches("- ").trim_start_matches("### ").trim_start_matches("## ").replace("**", "");
                    ui.add(Label::new(RichText::new(format!("{sign} {text}")).color(colour)).wrap());
                }
            }
        }
    });
}
