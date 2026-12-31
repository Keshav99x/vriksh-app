#![cfg(windows)]
//! Measures what is really drawn: every control has its icon or words in the middle, equal room at both ends,
//! rounded corners instead of half circles, and nothing cut off.

use vriksh_app::app::VrikshApp;
use vriksh_app::{controls, look, programs::Programs};
use vriksh_core::agent::*;
use egui::{epaint::ClippedShape, pos2, vec2, Rect, Shape};
use egui_kittest::kittest::{By, NodeT, Queryable};
use egui_kittest::Harness;

type Window = Harness<'static, Option<VrikshApp>>;
/// At most half a point off.
const OFF: f32 = 0.5;

fn open(scale: f32, size: egui::Vec2) -> (Window, tempfile::TempDir) {
    let data = tempfile::tempdir().unwrap();
    let chats = data.path().join("chats.db");
    let programs = Programs { data: Some(data.path().to_owned()), ..Default::default() };
    let mut ready = false;
    let mut h = Harness::builder().with_size(size).with_pixels_per_point(scale).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()
            }).draw(ui);
        },
        None,
    );
    h.run_steps(4);
    let project = data.path().join("rain-film");
    std::fs::create_dir_all(&project).unwrap();
    for title in ["Storyboard", "A very long name of a chat that cannot fit into any of the two sidebars"] {
        let a = h.state_mut().as_mut().unwrap();
        let tab = a.tabs.last_mut().unwrap();
        tab.chat.project = project.display().to_string();
        tab.sent(&a.store, "Hello".into());
        tab.apply(&a.store, Event::Text { item: "m".into(), delta: "Here it is:\n\n```\ncode\n```\n".into() });
        tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        tab.chat.title = title.into();
        tab.save(&a.store);
        tab.problem = None;
        // The name of the folder moves the tabs a little.
        h.run_steps(1);
        click(&mut h, "New tab");
    }
    let a = h.state_mut().as_mut().unwrap();
    a.active = 1;
    for tab in &mut a.tabs {
        tab.problem = None;
    }
    h.run_steps(4);
    (h, data)
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

fn flat(shapes: &[ClippedShape]) -> Vec<(Rect, Shape)> {
    fn add(clip: Rect, shape: &Shape, to: &mut Vec<(Rect, Shape)>) {
        match shape {
            Shape::Vec(all) => all.iter().for_each(|s| add(clip, s, to)),
            Shape::Noop => {}
            one => to.push((clip, one.clone())),
        }
    }
    let mut all = Vec::new();
    shapes.iter().for_each(|s| add(s.clip_rect, &s.shape, &mut all));
    all
}

/// The box around a drawn line or dot, without the thickness of the pen.
fn ink(shape: &Shape) -> Option<Rect> {
    match shape {
        // Wider lines are the wheel of a logo that is still being loaded.
        Shape::Path(path) if path.stroke.width > 2.0 => None,
        Shape::Path(path) => Some(Rect::from_points(&path.points)),
        Shape::LineSegment { points, .. } => Some(Rect::from_points(points)),
        Shape::Circle(c) => Some(Rect::from_center_size(c.center, vec2(2.0 * c.radius, 2.0 * c.radius))),
        Shape::Rect(r) if r.fill.a() == 0 || r.rect.width() == 10.0 => Some(r.rect),
        _ => None,
    }
}

/// Every button that is visible now, with its name.
fn buttons(h: &Window) -> Vec<(String, Rect)> {
    let window = h.ctx.content_rect();
    let found = h.query_all(By::new().role(egui::Role::Button));
    let all: Vec<(String, Rect)> =
        found.map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())).filter(|(_, r)| window.expand(0.5).contains_rect(*r)).collect();
    // A menu comes later and covers what is below it.
    let covered = |at: usize| all[at + 1..].iter().any(|(_, r)| r.shrink(1.0).intersects(all[at].1.shrink(1.0)));
    (0..all.len()).filter(|at| !covered(*at)).map(|at| all[at].clone()).collect()
}

/// Measures all visible controls. Returns how many had something in them to measure.
fn measure(h: &mut Window, place: &str) -> usize {
    let shapes = flat(&h.output().shapes);
    let mut wrong = Vec::new();
    for (clip, shape) in &shapes {
        if let Shape::Rect(r) = shape {
            let round = r.corner_radius.nw.max(r.corner_radius.se);
            if round > look::CARD_CORNER && r.rect.height() > 22.0 {
                wrong.push(format!("a pill of {:?} at {:?}", r.rect.size(), r.rect.min));
            }
            // What lies behind a control is never cut at its ends. Above and below, a list may scroll.
            if round == look::CORNER && r.rect.height() == controls::HEIGHT && clip.intersects(r.rect) && (r.rect.left() < clip.left() - 0.6 || r.rect.right() > clip.right() + 0.6) {
                wrong.push(format!("cut off: {:?} by {clip:?}", r.rect));
            }
        }
    }
    let mut measured = 0;
    for (name, rect) in buttons(h) {
        // The rows of the right sidebar have two lines, and are looked at for themselves.
        if rect.height() > 45.0 || name.is_empty() {
            continue;
        }
        // A button that a menu covers in part is not measured.
        if shapes.iter().any(|(_, s)| matches!(s, Shape::Rect(r) if r.fill == look::menu() && r.rect.intersects(rect) && !r.rect.contains_rect(rect))) {
            continue;
        }
        // Nothing below an open menu counts.
        let menu = shapes.iter().rposition(|(_, s)| matches!(s, Shape::Rect(r) if r.fill == look::menu() && r.rect.contains(rect.center())));
        // Its words or its icon are drawn before the menu, so the menu covers it whole.
        let own = |s: &Shape| match s {
            Shape::Text(t) => t.galley.text() == name && rect.contains_rect(t.visual_bounding_rect()),
            Shape::Path(p) => rect.contains_rect(s.visual_bounding_rect()) && (Rect::from_points(&p.points).center() - rect.center()).length() <= OFF,
            _ => false,
        };
        if menu.is_some_and(|at| shapes[..at].iter().any(|(_, s)| own(s))) {
            continue;
        }
        let inside: Vec<&(Rect, Shape)> = shapes[menu.map_or(0, |at| at + 1)..].iter().filter(|(clip, s)| clip.intersects(rect) && rect.expand(1.0).contains_rect(s.visual_bounding_rect())).collect();
        let mut words = None;
        let mut icon: Option<Rect> = None;
        for (_, shape) in &inside {
            if let Shape::Text(text) = shape {
                // A Q has a tail below the line.
                let capital = text.galley.rows.iter().flat_map(|row| row.glyphs.iter().map(move |g| (row.pos, g))).find(|(_, g)| g.chr.is_ascii_uppercase() && g.chr != 'Q');
                if let Some((row, g)) = capital.filter(|_| text.galley.rows.len() == 1) {
                    let top = text.pos.y + row.y + g.pos.y + g.uv_rect.offset.y;
                    let middle = top + g.uv_rect.size.y / 2.0;
                    if (middle - rect.center().y).abs() > OFF {
                        wrong.push(format!("“{name}”: the words are {:.2} below the middle", middle - rect.center().y));
                    }
                    measured += 1;
                }
                words = Some(text.galley.rect.translate(text.pos.to_vec2()));
            } else if let Some(ink) = ink(shape) {
                icon = Some(icon.map_or(ink, |i| i.union(ink)));
            }
        }
        match (words, icon) {
            (None, Some(icon)) => {
                let off = icon.center() - rect.center();
                measured += 1;
                if off.x.abs() > OFF || off.y.abs() > OFF {
                    wrong.push(format!("“{name}”: the icon is {off:?} from the middle"));
                }
            }
            (Some(words), None) if rect.width() < 200.0 && !inside.iter().any(|(_, s)| matches!(s, Shape::Rect(r) if r.brush.is_some())) => {
                let (left, right) = (words.left() - rect.left(), rect.right() - words.right());
                if (left - right).abs() > OFF && left > controls::PAD + OFF {
                    wrong.push(format!("“{name}”: {left:.1} on the left and {right:.1} on the right"));
                }
            }
            (Some(_), Some(icon)) if (icon.center().y - rect.center().y).abs() > OFF => {
                wrong.push(format!("“{name}”: its icon is {:.2} below the middle", icon.center().y - rect.center().y));
            }
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{place} at {}:\n{}", h.ctx.pixels_per_point(), wrong.join("\n"));
    measured
}

/// The text of the message box. The code in a reply is a text field too, further up.
fn field(h: &Window) -> Rect {
    h.query_all_by_role(egui::Role::MultilineTextInput).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap()
}

/// The middle of the drawn icons of these controls, and of the hint in the message box.
fn one_line(h: &Window) {
    let centre = |label: &str| h.get_by_label(label).rect().center().y;
    let field = field(h).center().y;
    for label in ["Add", "Dictate", "Approvals"] {
        assert!((centre(label) - field).abs() <= OFF, "{label}: {} and the text {field}", centre(label));
    }
}

#[test]
fn everything_is_in_the_middle_at_every_scale() {
    for (scale, side) in [(1.0, false), (1.25, false), (1.5, false), (2.0, false), (1.0, true), (1.5, true)] {
        let (mut h, _data) = open(scale, vec2(1180.0, 780.0));
        h.state_mut().as_mut().unwrap().set_side_tabs(side);
        h.run_steps(8);
        one_line(&h);
        assert!(measure(&mut h, "the window") > 15);
        // Also with the pointer on each of them.
        for (name, rect) in buttons(&h) {
            h.hover_at(rect.center());
            h.run_steps(3);
            measure(&mut h, &format!("with the pointer on “{name}”"));
        }
        h.hover_at(pos2(600.0, 300.0));
        for menu in ["Add", "Approvals", "Agent", "Model", "Memory", "Accounts", "Settings"] {
            click(&mut h, menu);
            measure(&mut h, menu);
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
        }
        let a = h.state_mut().as_mut().unwrap();
        let tab = &mut a.tabs[1];
        tab.problem = Some("Something went wrong.".into());
        tab.unsaved = Some("The file is locked.".into());
        tab.sign_in = Some("Sign in first.".into());
        h.run_steps(4);
        assert!(measure(&mut h, "warnings") > 18);
        let cross = h.query_all_by_label("Close this warning").count();
        assert_eq!(cross, 3);
        let a = h.state_mut().as_mut().unwrap();
        let tab = &mut a.tabs[1];
        (tab.problem, tab.unsaved, tab.sign_in) = (None, None, None);
        tab.sent(&a.store, "Go".into());
        let ask = Ask::Permission { title: "Run a command".into(), detail: "dir".into(), reason: String::new(), can_remember: true };
        tab.apply(&a.store, Event::Ask { id: "1".into(), ask });
        h.run_steps(4);
        measure(&mut h, "a question");
        one_line_busy(&h);
    }
}

fn one_line_busy(h: &Window) {
    let y = h.get_by_label("Stop").rect().center().y;
    assert!((h.get_by_label("Add").rect().center().y - y).abs() <= OFF);
}

#[test]
fn nothing_at_the_bottom_is_cut_off_in_a_small_window() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for size in [vec2(760.0, 480.0), vec2(1180.0, 780.0)] {
            let (mut h, _data) = open(scale, size);
            for label in ["New chat", "Search", "Projects", "Accounts", "Settings"] {
                let row = h.get_by_label(label).rect();
                assert_eq!(row.height(), controls::ROW, "{label}");
                h.hover_at(row.center());
                h.run_steps(3);
                let shapes = flat(&h.output().shapes);
                let plate = shapes.iter().find(|(_, s)| matches!(s, Shape::Rect(r) if r.rect == row && r.fill.a() > 0));
                let (clip, _) = plate.unwrap_or_else(|| panic!("nothing lies behind {label}"));
                assert!(clip.expand(0.6).contains_rect(row), "{label} is cut: {row:?} in {clip:?}");
                assert!(row.bottom() < size.y - 5.0);
            }
            let (new, accounts) = (h.get_by_label("New chat").rect(), h.get_by_label("Accounts").rect());
            assert_eq!((new.left(), new.right()), (accounts.left(), accounts.right()), "one column");
            click(&mut h, "Accounts");
            click(&mut h, "Options for Codex 2");
            measure(&mut h, "Options");
            click(&mut h, "Rename");
            measure(&mut h, "Rename");
            click(&mut h, "Cancel");
            for menu in ["Accounts", "Settings"] {
                click(&mut h, menu);
                measure(&mut h, menu);
                h.key_press(egui::Key::Escape);
                h.run_steps(3);
            }
        }
    }
}

#[test]
fn with_more_lines_the_icons_stay_at_the_last_one() {
    let (mut h, _data) = open(1.5, vec2(1180.0, 780.0));
    let one = field(&h);
    let below = h.get_by_label("Add").rect().bottom() - one.bottom();
    h.state_mut().as_mut().unwrap().tabs[1].draft = "One\nTwo\nThree".into();
    h.run_steps(4);
    let three = field(&h);
    let add = h.get_by_label("Add").rect();
    assert!(three.height() > 2.5 * one.height());
    assert!((add.bottom() - three.bottom() - below).abs() <= OFF, "the same room below the text as with one line");
    assert_eq!(add.center().y, h.get_by_label("Dictate").rect().center().y);
}

#[test]
fn every_step_of_adding_an_agent_is_in_the_middle_too() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for size in [vec2(760.0, 480.0), vec2(1180.0, 780.0)] {
            let data = tempfile::tempdir().unwrap();
            let (folder, mut ready) = (data.path().to_owned(), false);
            let fake = |name: &str| Some(std::path::PathBuf::from(name));
            let programs = Programs { claude: fake(env!("CARGO_BIN_EXE_fake-agent")), data: Some(folder.clone()), sources: vriksh_app::install::sources(), ..Programs::default() };
            let mut h = Harness::builder().with_size(size).with_pixels_per_point(scale).allow_missing_glyphs().build_ui_state(
                move |ui, app: &mut Option<VrikshApp>| {
                    if !std::mem::replace(&mut ready, true) {
                        look::apply(ui.ctx());
                        egui_extras::install_image_loaders(ui.ctx());
                        return;
                    }
                    app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &folder.join("chats.db"), programs.clone(), Default::default()).unwrap()).draw(ui);
                },
                None,
            );
            h.run_steps(6);
            assert!(measure(&mut h, "the first start") > 5);
            // Everything a step has must be reachable, also in the smallest window.
            let inside = |h: &Window, label: &str| {
                let rect = h.get_by_label(label).rect();
                assert!(h.ctx.content_rect().contains_rect(rect), "{label} is outside at {scale} in {size:?}: {rect:?}");
            };
            click(&mut h, "Add agent");
            measure(&mut h, "which agent");
            inside(&h, "Cancel");
            click(&mut h, "Codex");
            measure(&mut h, "its program");
            inside(&h, "Download and install");
            h.state_mut().as_mut().unwrap().pretend_loading(80_000_000);
            h.run_steps(3);
            measure(&mut h, "loading");
            inside(&h, "Stop");
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            click(&mut h, "Add Claude Code");
            measure(&mut h, "its sign-in");
            inside(&h, "Continue");
            click(&mut h, "Continue");
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while h.query_by_label("Continue").is_none() {
                assert!(std::time::Instant::now() < end);
                std::thread::sleep(std::time::Duration::from_millis(10));
                h.step();
            }
            h.run_steps(3);
            measure(&mut h, "signed in");
            click(&mut h, "Continue");
            measure(&mut h, "its name");
            click(&mut h, "Save");
            measure(&mut h, "ready");
            inside(&h, "Start a chat");
        }
    }
}

/// The words that are really drawn, each with the number of its lines.
fn drawn(h: &Window) -> Vec<(String, usize)> {
    let words = flat(&h.output().shapes).into_iter().filter_map(|(_, shape)| match shape {
        Shape::Text(text) => Some((text.galley.rows.iter().flat_map(|row| row.glyphs.iter().map(|g| g.chr)).collect(), text.galley.rows.len())),
        _ => None,
    });
    words.collect()
}

#[test]
fn the_status_of_a_chat_and_an_address_are_whole_and_on_one_line() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let (mut h, _data) = open(scale, vec2(1180.0, 780.0));
        let a = h.state_mut().as_mut().unwrap();
        a.set_side_tabs(true);
        a.tabs[0].problem = Some("Something went wrong.".into());
        let long = "maya.with.a.very.long.name@studio.example.com";
        for id in ["codex-1", "codex-2"] {
            a.accounts.insert(id.into(), long.into());
        }
        h.run_steps(4);
        for status in ["Attention", "Finished", "Ready"] {
            assert!(drawn(&h).iter().any(|(words, _)| words.starts_with(status)), "{status} at {scale}: {:?}", drawn(&h));
        }
        click(&mut h, "Agent");
        click(&mut h, "Codex");
        let words = drawn(&h);
        let addresses: Vec<_> = words.iter().filter(|(words, _)| words.starts_with("maya.with")).collect();
        assert!(addresses.len() == 2 && addresses.iter().all(|(_, lines)| *lines == 1), "{addresses:?}");
    }
}

/// Text of an agent never starts left of the message box, and every reply starts at the same place.
#[test]
fn every_reply_starts_in_one_line_inside_the_message_box() {
    for (scale, size) in [(1.0, vec2(1180.0, 780.0)), (1.5, vec2(1180.0, 780.0)), (1.0, vec2(760.0, 480.0))] {
        let (mut h, _data) = open(scale, size);
        let a = h.state_mut().as_mut().unwrap();
        let tab = &mut a.tabs[1];
        for n in 0..6 {
            tab.sent(&a.store, format!("Question {n}"));
            tab.apply(&a.store, Event::Text { item: "m".into(), delta: format!("Reply {n}") });
            tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        }
        h.set_size(vec2(size.x, 3000.0));
        h.run_steps(8);
        let left = |words: &str| {
            let found = flat(&h.output().shapes).into_iter().filter_map(|(_, s)| match s {
                Shape::Text(t) if t.galley.text() == words => Some((t.pos.x, t.pos.x + t.galley.rect.right())),
                _ => None,
            });
            found.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_else(|| panic!("{words} is not drawn"))
        };
        let replies: Vec<f32> = (0..6).map(|n| left(&format!("Reply {n}")).0).collect();
        let asked: Vec<f32> = (0..6).map(|n| left(&format!("Question {n}")).1).collect();
        let bar = h.get_by_label("Add").rect().left() - 8.0;
        assert!(replies.iter().all(|x| (x - replies[0]).abs() < 0.1 && *x >= bar), "{replies:?} and the box at {bar}");
        assert!(asked.iter().all(|x| (x - asked[0]).abs() < 0.1), "{asked:?}");
    }
}

#[test]
fn every_section_of_the_settings_is_in_the_middle_too() {
    use vriksh_app::app::settings::Section;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for size in [vec2(640.0, 480.0), vec2(1180.0, 780.0)] {
            let (mut h, _data) = open(scale, size);
            click(&mut h, "Settings");
            for section in Section::ALL.into_iter().filter(|s| *s != Section::Memory) {
                let name = section.words().0;
                // A page may have a button that leads to another section.
                h.get_all_by_label(name).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
                h.run_steps(6);
                measure(&mut h, name);
            }
        }
    }
}
