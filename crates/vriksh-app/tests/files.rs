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
    let mut h = Harness::builder().with_size([1180.0, 900.0]).allow_missing_glyphs().build_ui_state(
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

/// Points at a message of the user, so that its buttons are there, and clicks one.
fn click_over(h: &mut Window, words: &str, label: &str) {
    let place = h.get_by_label(words).rect().center();
    h.hover_at(place);
    h.run_steps(20);
    let all: Vec<_> = h.query_all_by_label(label).map(|node| node.rect().center()).collect();
    let nearest = *all.iter().min_by(|a, b| a.distance(place).total_cmp(&b.distance(place))).expect("the button");
    h.hover_at(nearest);
    h.run_steps(2);
    let button = egui::PointerButton::Primary;
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: nearest, button, pressed, modifiers: Default::default() });
    }
    h.run_steps(20);
}

fn picture(h: &mut Window, name: &str) {
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}{name}.png")).unwrap();
    }
}

#[test]
fn going_back_takes_the_files_and_the_memory_along_or_leaves_them() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let garden = folder.path().join("garden");
    let read = |name: &str| fs::read_to_string(garden.join(name)).ok();
    fs::write(garden.join("roses.txt"), "red").unwrap();
    let said = |why: &str| format!("Done.\n```vriksh-notes\n{{\"why\": \"decision\", {why}}}\n```");
    turn_with(&mut h, "Plant oaks", &said(r#""changes": ["oaks.txt is new"]"#), || fs::write(garden.join("oaks.txt"), "tall").unwrap());
    turn_with(&mut h, "Paint them", &said(r#""changes": ["roses.txt is pink now"], "decisions": ["Only bright colours"]"#), || fs::write(garden.join("roses.txt"), "pink").unwrap());
    turn_with(&mut h, "Paint again", "Blue.", || fs::write(garden.join("roses.txt"), "blue").unwrap());
    let page = || fs::read_to_string(garden.join("project.md")).unwrap() + &fs::read_to_string(garden.join("context.md")).unwrap_or_default();
    assert!(page().contains("roses.txt is pink now"), "{}", page());
    app(&mut h).tabs[0].chat.conversation = Some("own".into());

    // Only the chat.
    app(&mut h).tabs[0].draft = "typed already".into();
    click_over(&mut h, "Paint again", "Go back to here");
    h.get_by_label("Go back to this message?");
    assert!(h.query_by_label_contains("Since then agents changed a file: roses.txt.").is_some());
    picture(&mut h, "go-back");
    click(&mut h, "Chat only");
    assert_eq!(read("roses.txt").as_deref(), Some("blue"));
    let a = app(&mut h);
    let tab = &a.tabs[0];
    assert_eq!((tab.draft.as_str(), tab.chat.conversation.as_deref()), ("Paint again\n\ntyped already", None));
    assert!(tab.messages.last().unwrap().text.contains("The files were left as they are now"));
    assert!(tab.continuation("go on").contains("The user went back to this place of the chat") && tab.continuation("go on").contains("The files were left as they are now"));
    let later = a.store.chats().unwrap().into_iter().find(|c| c.title.ends_with("(before going back)")).unwrap();
    assert_eq!((later.conversation.as_deref(), later.open), (Some("own"), false));
    picture(&mut h, "went-back");

    // With the files, and a change of the user's own that would go too.
    app(&mut h).tabs[0].draft.clear();
    fs::write(garden.join("roses.txt"), "mine").unwrap();
    click_over(&mut h, "Paint them", "Go back to here");
    assert!(h.query_by_label_contains("Changed again after the agent's last turn: roses.txt").is_some());
    click(&mut h, "Cancel");
    assert_eq!((read("roses.txt").as_deref(), app(&mut h).tabs[0].messages.iter().filter(|m| m.is_request()).count()), (Some("mine"), 2));
    click_over(&mut h, "Paint them", "Go back to here");
    click(&mut h, "Chat and files");
    assert_eq!((read("roses.txt").as_deref(), read("oaks.txt").as_deref()), (Some("red"), Some("tall")));
    assert!(!page().contains("roses.txt is pink now") && page().contains("oaks.txt is new") && page().contains("Only bright colours"), "{}", page());
    let a = app(&mut h);
    // The made-up agent is no program.
    assert!(a.tabs[0].problem.take().unwrap().contains("was not found"));
    assert_eq!((a.tabs[0].draft.as_str(), a.tabs[0].messages.iter().filter(|m| m.is_request()).count()), ("Paint them", 1));
    assert!(a.tabs[0].continuation("go on").contains("The files are as they were here"));

    // The other chat has the files, and can put them back.
    let later = a.store.chats().unwrap().into_iter().filter(|c| c.title.ends_with("(before going back)")).max_by_key(|c| c.id).unwrap();
    let mut later = Tab::open(&a.store, later);
    later.use_snapshots(a.snapshots.clone());
    let at = later.messages.iter().rposition(|m| m.files.is_some()).unwrap();
    later.turn_back(&a.store, at, None, false);
    assert_eq!((later.problem.as_deref(), read("roses.txt").as_deref()), (None, Some("mine")));
    assert!(page().contains("roses.txt is pink now"));
}

#[test]
fn going_back_leaves_files_alone_that_may_be_from_another_chat() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let garden = folder.path().join("garden");
    let read = |name: &str| fs::read_to_string(garden.join(name)).unwrap();
    for name in ["roses.txt", "oaks.txt"] {
        fs::write(garden.join(name), "old").unwrap();
    }
    turn(&mut h, "First", || for name in ["roses.txt", "oaks.txt"] { fs::write(garden.join(name), "first").unwrap() });
    // Another chat is at work in the folder during the second turn.
    let snapshots = app(&mut h).snapshots.clone().unwrap();
    let mut other = None;
    turn(&mut h, "Second", || {
        other = snapshots.begin(99, &[garden.clone()], std::time::SystemTime::now());
        fs::write(garden.join("roses.txt"), "second").unwrap();
    });
    drop(other);
    let a = app(&mut h);
    let later = a.tabs[0].later(0);
    assert_eq!((later.files, later.left), (vec!["oaks.txt".to_owned()], vec!["roses.txt".to_owned()]));
    assert!(a.tabs[0].go_back(&a.store, 0, true));
    assert_eq!((read("oaks.txt").as_str(), read("roses.txt").as_str()), ("old", "second"));
    assert!(a.tabs[0].messages[0].text.contains("except for roses.txt"));
}
