#![cfg(windows)]
//! The list of what was decided, refused and left open in a chat, and the way from a line to its message.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::points::PointKind;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { ..Programs::default() };
            app.get_or_insert_with(|| {
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    if !app(&mut h).tabs[0].started() {
        app(&mut h).tabs[0].chat.project = folder.display().to_string();
    }
    h.run_steps(2);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

fn happens(h: &mut Window, event: Event) {
    let a = app(h);
    a.tabs[0].apply(&a.store, event);
}


fn turn(h: &mut Window, asked: &str, reply: &str, notes: &str) {
    let a = app(h);
    a.tabs[0].sent(&a.store, asked.into());
    let text = if notes.is_empty() { reply.to_owned() } else { format!("{reply}\n\n```vriksh-notes\n{notes}\n```") };
    happens(h, Event::Message { item: "1".into(), text });
    happens(h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(3);
}

fn lines(h: &mut Window, kind: PointKind) -> Vec<String> {
    let a = app(h);
    a.store.points(a.tabs[0].chat.id).unwrap().into_iter().filter(|p| p.kind == kind).map(|p| p.line).collect()
}

fn list(h: &mut Window) {
    h.get_by_label("Tab Garden plan").click_secondary();
    h.run_steps(6);
    click(h, "Decisions and open points");
}

#[test]
fn every_line_leads_to_the_message_that_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    turn(&mut h, "Paint the gate blue, never green, and later we add a small lamp", "The gate is blue now.",
        r#"{"why":"decision","chat":{"decisions":["Paint the gate blue"],"rejected":["A green gate"],"todo":["Add a small lamp"]},"limits":["Never fetch anything from the internet"]}"#);
    assert_eq!(lines(&mut h, PointKind::Decided), ["Paint the gate blue"], "nobody said the other one");
    assert_eq!(lines(&mut h, PointKind::Refused), ["A green gate"]);
    assert_eq!(lines(&mut h, PointKind::Open), ["Add a small lamp"]);
    // "Yes" says nothing by itself: the line is in the proposal.
    turn(&mut h, "How do we store the plants?", "I propose SQLite for the plants.", "");
    let proposal = app(&mut h).tabs[0].messages.last().unwrap().id.unwrap();
    turn(&mut h, "yes", "Done.", r#"{"chat":{"decisions":["Use SQLite for the plants","Paint the gate blue"]}}"#);
    let a = app(&mut h);
    let all = a.store.points(a.tabs[0].chat.id).unwrap();
    assert_eq!(all.iter().filter(|p| p.kind == PointKind::Decided).count(), 2, "nothing stands there twice");
    assert_eq!(all.iter().find(|p| p.line.contains("SQLite")).unwrap().message, proposal);
    // The same line in other words takes its place, and is not lost.
    turn(&mut h, "Do not use SQLite for the plants", "Then a file.", r#"{"chat":{"decisions":["Do not use SQLite for the plants"]}}"#);
    assert_eq!(lines(&mut h, PointKind::Decided), ["Paint the gate blue", "Do not use SQLite for the plants"]);
    turn(&mut h, "Use SQLite for the plants again", "Yes.", r#"{"chat":{"decisions":["Use SQLite for the plants"]}}"#);
    turn(&mut h, "Is the lamp in?", "The lamp is in.", r#"{"chat":{"done":["Add a small lamp"]}}"#);
    assert!(lines(&mut h, PointKind::Open).is_empty());

    for n in 0..30 {
        turn(&mut h, &format!("Tell me about flower {n}"), &"It has leaves.\n\n".repeat(6), "");
    }
    let a = app(&mut h);
    a.tabs[0].chat.title = "Garden plan".into();
    a.store.save_chat(&a.tabs[0].chat).unwrap();
    h.run_steps(4);
    let first = "Paint the gate blue, never green, and later we add a small lamp";
    assert!(h.query_by_label(first).is_none_or(|n| n.rect().bottom() < 0.0 || n.rect().top() > 780.0));
    list(&mut h);
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}points.png")).unwrap();
    }
    click(&mut h, "Paint the gate blue");
    assert!(h.query_by_label("Still open").is_none(), "the list is closed");
    let at = h.get_by_label(first).rect();
    assert!(at.top() > 0.0 && at.bottom() < 500.0, "{at:?}");
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}points-at.png")).unwrap();
    }

    list(&mut h);
    h.get_all_by_label("Remove from the list").next().unwrap().click();
    h.run_steps(4);
    assert_eq!(lines(&mut h, PointKind::Decided), ["Use SQLite for the plants"]);
    // It goes with its chat.
    let a = app(&mut h);
    let id = a.tabs[0].chat.id;
    a.store.delete_chat(id).unwrap();
    assert!(a.store.points(id).unwrap().is_empty());
}
