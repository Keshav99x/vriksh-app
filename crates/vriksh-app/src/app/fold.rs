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
    ui.painter().extend(Icon::Right.shapes(pos2(r.rect.left() + 12.0, middle), dim(), turned));
    ui.painter().galley(pos2(r.rect.left() + WORDS, middle - words.size().y / 2.0), words, ink());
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
pub(super) fn section(ui: &mut Ui, run: &[Shown], at: usize, working: bool, acts: &mut Vec<Act>, sought: &mut Option<(usize, egui::Rect)>) {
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
                line(ui, "Running commands", &[("Running commands", ink()), (&failed, amber()), (about, dim())], open, true)
            }
            None => line(ui, &[&said, &failed].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "), &[(&said, dim()), (&failed, amber())], open, true),
        };
        if r.clicked() {
            acts.push(Act::Open(at, true));
        }
        if !open {
            return;
        }
        for (n, shown) in run.iter().enumerate().filter(|(_, m)| m.is_step()) {
            let place = ui.push_id(n, |ui| step(ui, shown, at + n, acts)).response.rect;
            if let Some((_, rect)) = sought.as_mut().filter(|(which, _)| *which == n) {
                *rect = place;
            }
        }
        ui.add_space(4.0);
    });
}

fn step(ui: &mut Ui, shown: &Shown, at: usize, acts: &mut Vec<Act>) {
    let (title, about) = steps::parts(shown);
    let mark = match shown.status {
        Some(ToolStatus::Running) => ("running", ink()),
        Some(ToolStatus::Failed) => ("failed", amber()),
        _ => ("", dim()),
    };
    ui.horizontal(|ui| {
        ui.add_space(WORDS - 12.0);
        // The words of a command say enough.
        let title = if title == "Run a command" && !about.is_empty() { "" } else { title };
        let label = [title, &about].join(" ");
        if line(ui, label.trim(), &[mark, (title, dim()), (&about, dim())], shown.open, true).clicked() {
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
    inside(ui, shown);
}

/// What a command says, and what a helper does. While it goes on, the last of it is there without a click.
fn inside(ui: &mut Ui, shown: &Shown) {
    const LAST: usize = 5;
    let running = shown.status == Some(ToolStatus::Running);
    let (said, did) = (&shown.inside.said, &shown.inside.did);
    if !shown.open && !running || said.text().is_empty() && did.is_empty() {
        return;
    }
    let margin = Margin { left: (WORDS * 2.0 + 4.0) as i8, right: 8, top: 0, bottom: 8 };
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if !said.text().is_empty() {
            let (words, colour) = match shown.status {
                Some(ToolStatus::Running) => ("Its last lines", dim()),
                Some(ToolStatus::Failed) => ("It failed. The end of what it said", amber()),
                _ => ("It worked. The end of what it said", dim()),
            };
            if shown.open {
                ui.label(RichText::new(words).small().color(colour));
            }
            let text = if shown.open { said.text() } else { said.last(LAST) };
            Frame::new().fill(look::sunken(70)).corner_radius(look::CORNER).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(text).monospace().color(dim())).wrap());
            });
        }
        if !shown.open {
            if let Some(did) = shown.inside.last() {
                helper_did(ui, did, true);
            }
            return;
        }
        if shown.inside.left_out > 0 {
            ui.label(RichText::new(format!("{} earlier steps are not kept", shown.inside.left_out)).small().color(dim()));
        }
        for did in did {
            helper_did(ui, did, false);
        }
    });
}

/// One thing that a helper did, or what it said.
fn helper_did(ui: &mut Ui, did: &crate::tab::inside::Did, short: bool) {
    let about = steps::about(&did.title, &did.about);
    if did.title.is_empty() {
        let words = if short { first_line(&did.about, 160) } else { did.about.clone() };
        ui.add(Label::new(words).wrap());
        return;
    }
    let mark = if did.running { ("running", ink()) } else if did.failed { ("failed", amber()) } else { ("", dim()) };
    // The words of a command say enough.
    let title = if did.title == "Run a command" && !about.is_empty() { "" } else { &did.title };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (words, colour) in [mark, (title, dim())].into_iter().filter(|(words, _)| !words.is_empty()) {
            ui.label(RichText::new(words).color(colour));
        }
        controls::cut(ui, RichText::new(about).color(dim()));
    });
}

/// What the next agent gets of the chat: closed one line with its size, and open the whole text, which can be changed.
pub(super) fn hands_over(ui: &mut Ui, tab: &mut Tab, acts: &mut Vec<Act>) {
    let id = ui.scope_id().with(("hands over", tab.chat.id));
    let open_id = id.with("open");
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    // Its parts are read from files, so it is made again only when the chat goes on, another agent is chosen or it is opened.
    let state = (tab.messages.len(), tab.chat.account.clone(), open, tab.goes_on.is_some());
    type Known = ((usize, String, bool, bool), std::sync::Arc<str>);
    let known = ui.data(|d| d.get_temp::<Known>(id)).filter(|known| known.0 == state);
    let text = known.map_or_else(|| {
        let handed = tab.handed.take();
        let text: std::sync::Arc<str> = tab.hands_over().into();
        tab.handed = handed;
        ui.data_mut(|d| d.insert_temp::<Known>(id, (state, text.clone())));
        text
    }, |known| known.1);
    if text.is_empty() {
        return;
    }
    let size = about_tokens(tab.handed.as_deref().unwrap_or(&text).len() as u64 * 2 / 7);
    let own = tab.goes_on.is_some();
    let words = match (own, tab.handed.is_some()) {
        (_, true) => format!("Hands over your version, about {size} tokens"),
        (true, _) => format!("Goes on with its own chat and gets what is new, about {size} tokens"),
        _ => format!("Hands over about {size} tokens"),
    };
    if hint(line(ui, &words, &[(&words, dim())], open, false), "What the new agent gets with your next message. Click to read or change it.").clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
    }
    if !open {
        return;
    }
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        if let Some(earlier) = &tab.earlier {
            ui.label(RichText::new(two_ways(tab.agent_name(), earlier)).small().color(dim()));
            if let Some(on) = settings::pick(ui, own, &[(true, "Go on with its own chat"), (false, "Begin a new one")]) {
                acts.push(Act::GoOn(on));
            }
        }
        let about = if tab.handed.is_some() { "Goes exactly like this with your next message, once. The chat itself stays as it is." } else { "Goes along with your next message. Parts of context.md and of older messages that fit it are added then. You can change it here for this one time." };
        ui.label(RichText::new(about).small().color(dim()));
        let mut words = tab.handed.clone().unwrap_or_else(|| text.to_string());
        let field = egui::TextEdit::multiline(&mut words).frame(Frame::NONE).margin(Margin::ZERO).text_color(dim()).desired_width(f32::INFINITY);
        if ui.add(field).changed() {
            tab.handed = Some(words).filter(|words| **words != *text);
        }
        if tab.handed.is_some() && ui.button("Take my changes back").clicked() {
            tab.handed = None;
        }
    });
}

fn about_tokens(tokens: u64) -> String {
    match tokens.max(1) {
        few @ ..1000 => format!("{}", few.div_ceil(100) * 100),
        more => format!("{},{}00", more / 1000, more % 1000 / 100),
    }
}

/// Why it goes on with its own chat or not. Both numbers are what is read for the first time, without the files.
fn two_ways(name: String, earlier: &crate::tab::own::Earlier) -> String {
    let Some(going_on) = earlier.going_on else {
        return format!("{name} was here before, but it does not say how large its own chat is. Going on may cost more than a new one, which is about {} tokens.", about_tokens(earlier.fresh));
    };
    format!("{name} was here before. Going on with its own chat reads about {} tokens again. A new one begins with about {}, the changed files included.", about_tokens(going_on), about_tokens(earlier.fresh))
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
        let words = match shown.page.as_ref().map_or(0, |page| page.out.iter().filter(|out| out.line().is_some()).count()) {
            0 => shown.text.clone(),
            1 => format!("{}, 1 line went out with the files", shown.text),
            n => format!("{}, {n} lines went out with the files", shown.text),
        };
        if line(ui, &words, &[(&words, dim())], shown.open, false).clicked() {
            acts.push(Act::Open(at, false));
        }
        let undo = ui.add(controls::quiet(RichText::new("Undo").color(dim()).underline()));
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
        let out: Vec<&str> = page.out.iter().filter_map(|out| out.line()).collect();
        for part in &page.parts {
            let added: Vec<&str> = part.added.iter().map(String::as_str).filter(|line| !out.contains(line)).collect();
            if !added.is_empty() || !part.gone.is_empty() && part.added.is_empty() {
                groups.push((part.title(), part.gone.iter().map(String::as_str).collect(), added));
            }
        }
        if !out.is_empty() {
            groups.push(("Went out again, because you undid the files", out, Vec::new()));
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
            ui.label(RichText::new(reason(why)).color(dim()));
        }
        for (title, gone, added) in groups {
            ui.add_space(4.0);
            ui.label(RichText::new(title).small().color(dim()));
            for (lines, sign, colour) in [(gone, "\u{2212}", dim()), (added, "+", ink())] {
                for text in lines {
                    let text = vriksh_core::memory::readable(text).trim_start_matches("- ").trim_start_matches("### ").trim_start_matches("## ").replace("**", "");
                    ui.add(Label::new(RichText::new(format!("{sign} {text}")).color(colour)).wrap());
                }
            }
        }
    });
}
