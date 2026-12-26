#![cfg(windows)]
//! Projects in the sidebar, clicked and typed into without a screen.

use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::store::Store;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(data: &Path) -> Window {
    let chats = data.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs::default(), Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn folder(data: &Path, name: &str) -> PathBuf {
    let folder = data.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// The title bar shows the name of the project too, so the one furthest to the left is meant.
fn left<'a>(h: &'a Window, label: &'a str) -> egui_kittest::Node<'a> {
    let found = h.query_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    found.unwrap_or_else(|| panic!("no {label}"))
}

fn press(h: &mut Window, label: &str) {
    left(h, label).click();
    h.run_steps(20);
}

/// Makes a project the way the user does, with the folders chosen in Windows' own window.
fn make(h: &mut Window, name: &str, folders: Vec<PathBuf>) {
    press(h, "New project");
    app(h).add_folders(folders);
    h.run_steps(4);
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(name.into()));
    h.run_steps(2);
    press(h, "Create");
}

fn point_at(h: &mut Window, label: &str) {
    let at = left(h, label).rect().center();
    h.hover_at(at);
    h.run_steps(4);
}

#[test]
fn a_new_project_grows_from_the_plus_and_takes_the_empty_chat() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    h.get_by_label("No projects yet");
    make(&mut h, "Rain film", vec![folder(data.path(), "rain"), folder(data.path(), "sound")]);
    let rain = data.path().join("rain").display().to_string();
    let a = app(&mut h);
    assert_eq!(a.projects.len(), 1);
    assert_eq!((a.projects[0].name.as_str(), a.projects[0].folders.len(), &a.projects[0].primary), ("Rain film", 2, &rain));
    assert_eq!(a.tabs[0].chat.project, rain, "the chat that had no folder yet works there");
    assert!(a.draft().is_none(), "the box is closed");
    assert_eq!(h.query_all_by_label("Rain film").count(), 2, "in the sidebar, and in the title bar instead of the folder");
    // Its name is not lost between starts, and neither is what is open.
    h.get_by_label("No chats yet");
    press(&mut h, "Rain film");
    assert!(h.query_by_label("No chats yet").is_none());
    let shown = |h: &Window| h.query_all_by_label("Rain film").any(|n| n.rect().left() < 100.0);
    assert!(shown(&h));
    press(&mut h, "Projects");
    assert!(!shown(&h));
    drop(h);
    let mut h = open(data.path());
    assert!(!shown(&h));
    press(&mut h, "Projects");
    assert!(shown(&h));
    assert!(h.query_by_label("No chats yet").is_none());
}

#[test]
fn two_projects_cannot_share_a_primary_folder() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    make(&mut h, "One", vec![folder(data.path(), "one")]);
    make(&mut h, "Two", vec![folder(data.path(), "one")]);
    assert_eq!(app(&mut h).projects.len(), 1);
    h.get_by_label_contains("“One” already works in one.");
    // With another primary folder it can be made, and the first folder stays beside it.
    app(&mut h).add_folders(vec![folder(data.path(), "two")]);
    h.run_steps(4);
    press(&mut h, "two, Make primary");
    press(&mut h, "Create");
    let a = app(&mut h);
    assert_eq!(a.projects.iter().map(|p| (p.name.as_str(), p.folders.len())).collect::<Vec<_>>(), [("Two", 2), ("One", 1)]);
}

#[test]
fn a_projects_buttons_come_with_the_pointer_and_its_name_stays_in_place() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let long = "A project with a name that is much longer than the sidebar is wide";
    make(&mut h, long, vec![folder(data.path(), "one")]);
    h.hover_at(egui::pos2(600.0, 300.0));
    h.run_steps(4);
    assert!(h.query_by_label("Project settings").is_none());
    let words = |h: &Window| {
        let found = h.output().shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("A project with") => Some((t.pos, t.galley.size())),
            _ => None,
        });
        found.expect("the name")
    };
    let before = words(&h);
    point_at(&mut h, long);
    assert_eq!(words(&h), before);
    let (dots, new) = (h.get_by_label("Project settings").rect(), h.get_by_label(&format!("New chat in {long}")).rect());
    assert!(before.0.x + before.1.x <= dots.left() && dots.right() <= new.left(), "the name, the dots, the new chat");
    // A new chat works in that project.
    let count = app(&mut h).tabs.len();
    press(&mut h, &format!("New chat in {long}"));
    let a = app(&mut h);
    assert_eq!(a.tabs.len(), count + 1);
    let chat = &a.tabs[a.active].chat;
    assert_eq!((a.chat_projects.get(&chat.id), &chat.project), (Some(&a.projects[0].id), &a.projects[0].primary));
    let in_project = a.active;
    for button in ["New chat", "New tab"] {
        app(&mut h).active = in_project;
        h.run_steps(2);
        press(&mut h, button);
        let a = app(&mut h);
        let chat = &a.tabs[a.active].chat;
        assert!(chat.project.is_empty() && !a.chat_projects.contains_key(&chat.id), "{button} starts outside the project");
    }
}

#[test]
fn settings_rename_pin_and_remove_and_the_chats_stay() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    make(&mut h, "One", vec![folder(data.path(), "one")]);
    make(&mut h, "Two", vec![folder(data.path(), "two")]);
    let a = app(&mut h);
    let tab = &mut a.tabs[0];
    tab.sent(&a.store, "Draw the rain".into());
    h.run_steps(4);
    let settings = |h: &mut Window, name: &str| {
        point_at(h, name);
        press(h, "Project settings");
    };
    settings(&mut h, "One");
    press(&mut h, "Pin project");
    assert_eq!(app(&mut h).projects[0].name, "One");
    settings(&mut h, "One");
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.event(egui::Event::Text(" more".into()));
    h.run_steps(2);
    // A click beside the box keeps what was typed.
    let beside = egui::pos2(700.0, 60.0);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(beside));
        h.event(egui::Event::PointerButton { pos: beside, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.run_steps(2);
    }
    h.run_steps(20);
    let one = app(&mut h).projects[0].clone();
    assert_eq!((one.name.as_str(), one.pinned), ("One more", true));
    settings(&mut h, "One more");
    press(&mut h, "Remove project");
    press(&mut h, "Remove");
    let a = app(&mut h);
    assert_eq!(a.projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Two"]);
    assert_eq!(a.store.chats().unwrap().len(), 1);
    assert!(data.path().join("one").is_dir());
    assert!(h.query_all_by_label("Draw the rain").count() > 0);
}

#[test]
fn another_primary_folder_gets_the_notes_and_keeps_its_own() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let (one, two, three) = (folder(data.path(), "one"), folder(data.path(), "two"), folder(data.path(), "three"));
    std::fs::write(one.join("project.md"), "the first page").unwrap();
    std::fs::create_dir(one.join("recipes")).unwrap();
    std::fs::write(one.join("recipes/zoom.md"), "zoom").unwrap();
    std::fs::write(three.join("project.md"), "its own page").unwrap();
    make(&mut h, "One", vec![one.clone(), two.clone(), three.clone()]);
    let read = |file: PathBuf| std::fs::read_to_string(file).unwrap();
    for (name, page) in [("two", "the first page"), ("three", "its own page")] {
        point_at(&mut h, "One");
        press(&mut h, "Project settings");
        press(&mut h, &format!("{name}, Make primary"));
        h.key_press(egui::Key::Escape);
        h.run_steps(20);
        let a = app(&mut h);
        assert_eq!(a.projects[0].primary, data.path().join(name).display().to_string());
        assert_eq!(a.tabs[0].chat.project, a.projects[0].primary);
        assert_eq!(read(data.path().join(name).join("project.md")), page);
    }
    assert_eq!((read(one.join("project.md")), read(two.join("recipes/zoom.md"))), ("the first page".into(), "zoom".into()));
    assert!(!three.join("recipes").exists(), "a folder with its own page is left as it is");
}

#[test]
fn a_missing_folder_is_shown_and_never_made() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let gone = folder(data.path(), "gone");
    make(&mut h, "Gone", vec![gone.clone()]);
    std::fs::remove_dir(&gone).unwrap();
    point_at(&mut h, "Gone");
    let tabs = app(&mut h).tabs.len();
    press(&mut h, "New chat in Gone");
    std::thread::sleep(std::time::Duration::from_millis(200));
    h.run_steps(4);
    assert_eq!(app(&mut h).tabs.len(), tabs, "no chat without its folder");
    h.get_by_label_contains("was not found");
    point_at(&mut h, "Gone");
    press(&mut h, "Project settings");
    h.get_by_label("gone, Primary, not found");
    assert!(!gone.exists());
}
