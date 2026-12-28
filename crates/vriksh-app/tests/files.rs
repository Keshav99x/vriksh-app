#![cfg(windows)]
//! What an agent changed is shown below its reply and can be undone. Only in made-up folders.

use egui_kittest::{kittest::Queryable, Harness};
use std::fs;
use std::path::Path;
use std::time::Duration;
use vriksh_app::{app::VrikshApp, look, programs::Programs, tab::Tab};
use vriksh_core::agent::*;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(data: &Path) -> Window {
    let (chats, mut ready) = (data.join("chats.db"), false);
    let programs = Programs { codex: Some("made-up/agent.exe".into()), data: Some(data.to_owned()), ..Programs::default() };
    let mut h = Harness::builder().with_size([1180.0, 900.0]).build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    let project = data.join("garden");
    fs::create_dir_all(&project).unwrap();
    app(&mut h).tabs[0].chat.project = project.display().to_string();
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn settle(h: &mut Window) {
    assert!(app(h).snapshots.as_ref().unwrap().wait(Duration::from_secs(60)));
    h.run_steps(6);
}

/// One whole turn, in which a command does `act`.
fn turn(h: &mut Window, asked: &str, act: impl FnOnce()) {
    turn_with(h, asked, "Done.", act);
}

fn turn_with(h: &mut Window, asked: &str, said: &str, act: impl FnOnce()) {
    std::thread::sleep(Duration::from_millis(80));
    let a = app(h);
    a.tabs[0].sent(&a.store, asked.into());
    settle(h);
    act();
    let a = app(h);
    let step = |status| Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "do it".into(), status };
    for event in [step(ToolStatus::Running), step(ToolStatus::Done), Event::Message { item: "m".into(), text: said.into() }, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }] {
        a.tabs[0].apply(&a.store, event);
    }
    settle(h);
    app(h).tabs[0].problem = None;
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(20);
}

#[test]
fn a_reply_shows_the_changed_files_and_undoes_one_or_all() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let at = |name: &str| folder.path().join("garden").join(name);
    let read = |name: &str| fs::read_to_string(at(name)).ok();
    fs::write(at("roses.txt"), "red\nwhite\n").unwrap();
    fs::write(at("tulips.txt"), "yellow\n").unwrap();
    turn(&mut h, "Only look", || {});
    assert!(h.query_by_label_contains("changed").is_none());
    turn(&mut h, "Change the garden", || {
        fs::write(at("roses.txt"), "red\npink\n").unwrap();
        fs::remove_file(at("tulips.txt")).unwrap();
        fs::write(at("oaks.txt"), "tall\n").unwrap();
    });
    // Closed at first, then each file and its lines.
    assert!(h.query_by_label("roses.txt").is_none());
    click(&mut h, "3 files changed");
    assert!(h.query_by_label("oaks.txt").is_some());
    click(&mut h, "roses.txt");
    assert!(h.query_by_label("+ pink").is_some() && h.query_by_label("\u{2212} white").is_some() && h.query_by_label("  red").is_some());
    click(&mut h, "Undo roses.txt");
    assert_eq!((read("roses.txt").unwrap().as_str(), read("tulips.txt"), read("oaks.txt").is_some()), ("red\nwhite\n", None, true));
    click(&mut h, "Undo all");
    assert_eq!((read("tulips.txt").unwrap().as_str(), read("oaks.txt")), ("yellow\n", None));
    assert!(h.query_by_label("3 files changed, undone").is_some());

    // The agent learns it once, and so does the next one.
    let a = app(&mut h);
    assert!(a.snapshots.as_ref().unwrap().news(a.tabs[0].chat.id).unwrap().contains("undid your changes to"));
    assert!(a.tabs[0].handover().contains("The user took the last changes to these files back: oaks.txt, roses.txt, tulips.txt"));

    // It is all there after a restart.
    let mut again = Tab::open(&a.store, a.store.chat(a.tabs[0].chat.id).unwrap().unwrap());
    again.use_snapshots(a.snapshots.clone());
    assert_eq!(again.messages.iter().filter_map(|m| m.files.as_ref()).map(|f| f.words()).collect::<Vec<_>>(), ["3 files changed, undone"]);

    click(&mut h, "Put all back");
    assert_eq!((read("roses.txt").unwrap().as_str(), read("tulips.txt"), read("oaks.txt").is_some()), ("red\npink\n", None, true));
}

#[test]
fn undo_asks_when_a_file_was_changed_again_and_waits_for_an_agent() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let file = folder.path().join("garden/roses.txt");
    fs::write(&file, "red").unwrap();
    turn(&mut h, "Paint them", || fs::write(&file, "pink").unwrap());
    fs::write(&file, "pink, and mine").unwrap();
    click(&mut h, "Undo all");
    assert_eq!(fs::read_to_string(&file).unwrap(), "pink, and mine");
    assert!(h.query_by_label_contains("Changed again after this reply: roses.txt").is_some());
    click(&mut h, "Cancel");
    assert_eq!(fs::read_to_string(&file).unwrap(), "pink, and mine");

    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "More".into());
    let at = a.tabs[0].messages.iter().position(|m| m.files.is_some()).unwrap();
    a.tabs[0].turn_back(&a.store, at, None, true);
    assert!(a.tabs[0].problem.as_ref().unwrap().contains("An agent is working in this folder"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "pink, and mine");
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    settle(&mut h);
    click(&mut h, "Undo all");
    click(&mut h, "Undo anyway");
    assert_eq!(fs::read_to_string(&file).unwrap(), "red");
}

#[test]
fn the_settings_turn_it_off_and_delete_the_copies() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let file = folder.path().join("garden/roses.txt");
    fs::write(&file, "red").unwrap();
    turn(&mut h, "Paint them", || fs::write(&file, "pink").unwrap());
    click(&mut h, "Settings");
    click(&mut h, "Files");
    click(&mut h, "Delete all copies");
    click(&mut h, "Delete");
    click(&mut h, "Show and undo what agents change");
    click(&mut h, "Back to chats");
    assert!(h.query_by_label("1 file changed").is_none());
    turn(&mut h, "Again", || fs::write(&file, "white").unwrap());
    assert!(h.query_by_label("1 file changed").is_none());
    assert_eq!(app(&mut h).store.setting("undo files").unwrap().as_deref(), Some("off"));
}

#[test]
fn the_memory_of_the_project_follows_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let garden = folder.path().join("garden");
    let page = || fs::read_to_string(garden.join("project.md")).unwrap_or_default() + &fs::read_to_string(garden.join("context.md")).unwrap_or_default();
    let has = |words: &[&str]| words.iter().map(|word| page().contains(word)).collect::<Vec<_>>();
    let said = |notes: &str| format!("Done.\n```vriksh-notes\n{{{notes}}}\n```");
    turn_with(&mut h, "Plant roses", &said(r#""why": "decision", "decisions": ["No plastic pots"], "state": "The roses and oaks stand", "changes": ["roses.txt holds the colour", "oaks.txt holds the height"]"#), || {
        fs::write(garden.join("roses.txt"), "red\n").unwrap();
        fs::write(garden.join("oaks.txt"), "tall\n").unwrap();
    });
    let words = ["No plastic pots", "The roses and oaks stand", "roses.txt holds", "oaks.txt holds", "The tulips stand"];
    assert_eq!(has(&words), [true, true, true, true, false], "{}", page());
    let before = page();
    click(&mut h, "2 files changed");
    click(&mut h, "Undo roses.txt");
    assert_eq!(has(&words), [true, true, false, true, false], "only what names this file");
    assert!(h.query_by_label_contains("1 line went out with the files").is_some());
    click(&mut h, "Undo all");
    assert_eq!(has(&words), [true, false, false, false, false], "what the user decided stays");
    if let Ok(to) = std::env::var("SHOTS") {
        click(&mut h, "Saved to project.md, 3 lines went out with the files");
        h.render().unwrap().save(format!("{to}memory-follows.png")).unwrap();
        click(&mut h, "Saved to project.md, 3 lines went out with the files");
    }

    // After a restart everything can still come back.
    let a = app(&mut h);
    let mut again = Tab::open(&a.store, a.store.chat(a.tabs[0].chat.id).unwrap().unwrap());
    again.use_snapshots(a.snapshots.clone());
    let at = again.messages.iter().position(|m| m.files.is_some()).unwrap();
    again.turn_back(&a.store, at, None, false);
    assert_eq!((again.problem.as_deref(), page().as_str()), (None, before.as_str()));
    again.turn_back(&a.store, at, None, true);
    a.tabs[0] = again;
    h.run_steps(6);

    // Another turn knows only its own files.
    turn_with(&mut h, "Plant tulips", &said(r#""state": "The tulips stand", "changes": ["tulips.txt is new"]"#), || fs::write(garden.join("tulips.txt"), "yellow\n").unwrap());
    let a = app(&mut h);
    let at = a.tabs[0].messages.iter().position(|m| m.files.is_some()).unwrap();
    a.tabs[0].turn_back(&a.store, at, None, false);
    assert_eq!(has(&words), [true, false, true, true, true], "the newer state stays");
    a.tabs[0].turn_back(&a.store, at, None, true);
    let last = a.tabs[0].messages.iter().rposition(|m| m.files.is_some()).unwrap();
    a.tabs[0].turn_back(&a.store, last, None, true);
    assert_eq!(has(&words), [true, false, false, false, false]);
    assert!(!page().contains("tulips.txt is new"));

    // The memory's own Undo takes the rest, and then the files bring nothing back.
    let place = a.tabs[0].messages.iter().position(|m| m.page.is_some()).unwrap();
    a.tabs[0].undo_saved(&a.store, place);
    a.tabs[0].turn_back(&a.store, at, None, false);
    assert_eq!(has(&words), [false; 5], "{}", page());
}
