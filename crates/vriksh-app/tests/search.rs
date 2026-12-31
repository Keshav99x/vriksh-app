#![cfg(windows)]
//! Search in all chats, in the memory of the projects, and in one chat. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::{Chat, Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

/// The window with the chats that `fill` makes.
fn open(folder: &Path, fill: impl FnOnce(&Store)) -> Window {
    let data = folder.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let chats = data.join("chats.db");
    let store = Store::open(&chats).unwrap();
    store.add_first_five().unwrap();
    fill(&store);
    drop(store);
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(PathBuf::from(env!("CARGO_BIN_EXE_fake-agent")));
            let programs = Programs { claude, data: Some(data.clone()), ..Programs::default() };
            app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()).draw(ui);
        },
        None,
    );
    h.run_steps(6);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn chat(store: &Store, title: &str, project: &Path, open: bool) -> i64 {
    let project = project.display().to_string();
    let id = store.add_chat(&Chat { id: 0, title: title.into(), project: project.clone(), agent: AgentKind::Claude, account: "claude".into(), model: None, effort: None, mode: "default".into(), conversation: None, open }).unwrap();
    let project = store.project_for(&project).unwrap();
    store.set_chat_project(id, project.id).unwrap();
    id
}

fn see(h: &mut Window, label: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while h.query_by_label(label).is_none() {
        assert!(Instant::now() < end, "waited too long: {label}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(30);
}

fn write(h: &mut Window, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(10);
}

fn picture(h: &mut Window, name: &str) {
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}{name}.png")).unwrap();
    }
}

/// Whether the words with this label are where the user can read them.
fn in_view(h: &Window, label: &str) -> bool {
    h.query_all_by_label_contains(label).any(|node| node.rect().top() >= 60.0 && node.rect().bottom() <= 680.0 && node.rect().left() > 226.0)
}

#[test]
fn a_result_opens_the_chat_at_its_message() {
    let folder = tempfile::tempdir().unwrap();
    let garden = folder.path().join("garden");
    std::fs::create_dir_all(&garden).unwrap();
    let mut ids = Vec::new();
    let mut h = open(folder.path(), |store| {
        let old = chat(store, "Flowers", &garden, false);
        store.add_message(old, Role::User, "Which flower is the first in spring?", &[]).unwrap();
        store.add_message(old, Role::Agent, "The SNOWDROP comes first.", &[]).unwrap();
        // More than are read when a chat is opened.
        for n in 0..2300 {
            store.add_message(old, if n % 2 == 0 { Role::User } else { Role::Agent }, &format!("Line {n} about something else"), &[]).unwrap();
        }
        let other = chat(store, "Trees", &garden, true);
        store.add_message(other, Role::User, "Oaks and beeches", &[]).unwrap();
        let gone = chat(store, "Secret", &garden, false);
        store.add_message(gone, Role::User, "A snowdrop that is deleted", &[]).unwrap();
        ids = vec![old, other, gone];
    });
    let home = vriksh_core::memory::home(&garden);
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("project.md"), "# Garden\n\n## Decisions\n- Plant snowdrops below the oak <!-- chat 1 -->\n").unwrap();
    click(&mut h, "Search");
    write(&mut h, "snowdrop");
    see(&mut h, "Secret");
    see(&mut h, "Flowers");
    see(&mut h, "Project memory");
    assert!(h.query_by_label("Trees").is_none());
    picture(&mut h, "search");
    let a = app(&mut h);
    a.store.delete_chat(ids[2]).unwrap();
    write(&mut h, " ");
    write(&mut h, "first");
    see(&mut h, "Flowers");
    h.run_steps(20);
    assert!(h.query_by_label("Secret").is_none());
    click(&mut h, "Flowers");
    let a = app(&mut h);
    let tab = &a.tabs[a.active];
    assert_eq!((tab.chat.id, tab.messages.len(), tab.messages[1].text.as_str()), (ids[0], 2302, "The SNOWDROP comes first."));
    assert!(in_view(&h, "The SNOWDROP comes first."), "the page is at the message");
    h.get_by_label("1 of 1");
    picture(&mut h, "search-jump");
    h.get_all_by_role(egui::Role::TextInput).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().focus();
    h.run_steps(3);
    write(&mut h, " nowhere");
    see(&mut h, "No chat has these words");
}

#[test]
fn ctrl_f_goes_through_a_chat() {
    let folder = tempfile::tempdir().unwrap();
    let garden = folder.path().join("garden");
    std::fs::create_dir_all(&garden).unwrap();
    let mut h = open(folder.path(), |store| {
        let id = chat(store, "Flowers", &garden, true);
        store.add_message(id, Role::User, "Where do marigolds grow?", &[]).unwrap();
        store.add_message(id, Role::Tool, "Run a command\nplant --kind marigold-seeds", &[]).unwrap();
        let long: Vec<String> = (0..200).map(|n| format!("Paragraph {n} is about soil.")).collect();
        store.add_message(id, Role::Agent, &format!("{}\n\nThe **Marigold** likes the sun.\n\n{}", long[..150].join("\n\n"), long[150..].join("\n\n")), &[]).unwrap();
        for n in 0..30 {
            store.add_message(id, Role::User, &format!("Question {n}"), &[]).unwrap();
        }
    });
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::F);
    h.run_steps(5);
    write(&mut h, "MARIGOLD");
    see(&mut h, "1 of 3");
    h.run_steps(10);
    assert!(in_view(&h, "Marigold"), "in the middle of a long reply");
    picture(&mut h, "find-in-chat");
    h.key_press(egui::Key::Enter);
    h.run_steps(20);
    h.get_by_label("2 of 3");
    assert!(in_view(&h, "marigold-seeds"), "a step is opened");
    click(&mut h, "Earlier one");
    h.get_by_label("3 of 3");
    assert!(in_view(&h, "Where do marigolds grow?"));
    click(&mut h, "Earlier one");
    h.get_by_label("1 of 3");
    click(&mut h, "Later one");
    h.get_by_label("3 of 3");
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::F);
    h.run_steps(5);
    write(&mut h, "tulip");
    see(&mut h, "None");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(h.query_by_label("None").is_none());
}
