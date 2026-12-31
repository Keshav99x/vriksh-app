#![cfg(windows)]
//! The open chats as tabs in the title bar, their names, the keys that go through them, and the lists that slide open.

use egui::{vec2, Key, Modifiers, Role};
use egui_kittest::kittest::{By, NodeT, Queryable};
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path, size: [f32; 2]) -> Window {
    let folder = folder.to_owned();
    let mut ready = false;
    let mut h = Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                look::set_calm(ui.ctx(), false);
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                let chats = folder.join("chats.db");
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                let programs = Programs { claude: Some(PathBuf::from(env!("CARGO_BIN_EXE_fake-agent"))), data: Some(folder.clone()), ..Programs::default() };
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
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

/// The tabs from left to right, with their names.
fn tabs(h: &Window) -> Vec<(String, egui::Rect)> {
    let all = h.query_all(By::new().role(Role::Tab));
    let mut all: Vec<_> = all.map(|n| (n.accesskit_node().label().unwrap_or_default().trim_start_matches("Tab ").to_owned(), n.rect())).collect();
    all.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    all
}

fn more(h: &mut Window, count: usize) {
    for _ in 1..count {
        h.get_by_label("New tab").click();
        h.run_steps(4);
    }
}

#[test]
fn tabs_stand_in_the_title_bar_and_the_column_is_a_choice() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    more(&mut h, 3);
    let all = tabs(&h);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|(_, r)| r.center().y == all[0].1.center().y && r.bottom() < 46.0), "{all:?}");
    assert!(all.windows(2).all(|two| two[0].1.right() < two[1].1.left()), "{all:?}");
    h.hover_at(all[0].1.center());
    h.run_steps(3);
    assert_eq!(tabs(&h), all, "nothing moves under the pointer");
    let from = h.get_by_label("Memory").rect().right();
    assert!(all[0].1.left() >= from && all.windows(2).all(|two| two[1].1.left() - two[0].1.right() == 4.0), "{all:?} after {from}");
    let new = h.get_by_label("New tab").rect();
    assert!(new.left() > all[2].1.right() && new.right() < h.get_by_label("Minimise").rect().left());
    assert!(h.query_by_label("Active chats").is_none() && h.query_by_label("Hide active chats").is_none());

    h.event(egui::Event::PointerMoved(all[0].1.center()));
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: all[0].1.center(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.run_steps(2);
    }
    assert_eq!(app(&mut h).active, 0);

    app(&mut h).settings = Some(Section::Look);
    h.run_steps(4);
    h.get_by_label("At the side").click();
    h.run_steps(4);
    h.key_press(Key::Escape);
    h.run_steps(24);
    assert!(tabs(&h).is_empty());
    h.get_by_label("Active chats");
    drop(h);
    let h = open(dir.path(), [1180.0, 780.0]);
    h.get_by_label("Active chats");
}

#[test]
fn many_tabs_scroll_and_the_one_in_use_is_always_in_view() {
    for size in [[1180.0, 780.0], [760.0, 480.0]] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = open(dir.path(), size);
        more(&mut h, 12);
        h.run_steps(40);
        let (plus, minimise) = (h.get_by_label("New tab").rect(), h.get_by_label("Minimise").rect());
        assert!(plus.right() < minimise.left(), "{size:?}: {plus:?} {minimise:?}");
        let in_view = |h: &mut Window, at: usize| {
            app(h).active = at;
            h.run_steps(40);
            let tab = tabs(h)[at].1;
            let from = h.get_by_label("Memory").rect().right();
            assert!(tab.left() >= from && tab.right() <= plus.left(), "{size:?}, {at}: {tab:?} between {from} and {plus:?}");
        };
        for at in [11, 0, 6] {
            in_view(&mut h, at);
        }
    }
}

#[test]
fn ctrl_tab_goes_round_but_not_while_typing_or_when_it_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    more(&mut h, 3);
    let press = |h: &mut Window, modifiers| {
        h.key_press_modifiers(modifiers, Key::Tab);
        h.run_steps(3);
        app(h).active
    };
    let back = Modifiers::CTRL | Modifiers::SHIFT;
    assert_eq!(app(&mut h).active, 2);
    assert_eq!(press(&mut h, Modifiers::CTRL), 0, "after the last comes the first");
    assert_eq!(press(&mut h, Modifiers::CTRL), 1);
    assert_eq!(press(&mut h, back), 0);
    assert_eq!(press(&mut h, back), 2);

    h.get_by_role(Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.event(egui::Event::Text("Hal".into()));
    h.run_steps(2);
    assert_eq!(press(&mut h, Modifiers::CTRL), 2, "in the middle of a word");
    h.run_steps(80);
    assert_eq!(press(&mut h, Modifiers::CTRL), 0, "the user has stopped typing");
    assert_eq!(app(&mut h).tabs[2].draft, "Hal", "what was typed stays with its chat");

    app(&mut h).set_tab_key(false);
    assert_eq!(press(&mut h, Modifiers::CTRL), 0);
    drop(h);
    let mut h = open(dir.path(), [1180.0, 780.0]);
    more(&mut h, 2);
    let now = app(&mut h).active;
    assert_eq!(press(&mut h, Modifiers::CTRL), now, "it stays off after a restart");
}

#[test]
fn the_first_answer_names_the_chat() {
    // A light model may write the name in a form of its own.
    for name in ["<chat-name>Export button</chat-name>", "<Export button>"] {
        names_the_chat(name);
    }
}

fn names_the_chat(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    let send = |h: &mut Window, text: &str| {
        app(h).tabs[0].draft = text.into();
        h.run_steps(3);
        h.get_by_role(Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
        let end = Instant::now() + Duration::from_secs(20);
        while app(h).tabs[0].busy || app(h).tabs[0].messages.last().is_none_or(|m| m.role == vriksh_core::store::Role::User) {
            assert!(Instant::now() < end, "no answer to {text}");
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        h.run_steps(3);
    };
    // The stand-in repeats these words, so its answer begins with the name.
    send(&mut h, &format!("say {name}\n\nThe button on the export page does nothing."));
    let a = app(&mut h);
    assert_eq!(a.tabs[0].chat.title, "Export button");
    let reply = a.tabs[0].messages.last().unwrap().text.clone();
    assert_eq!(reply, "The button on the export page does nothing.");
    assert!(a.store.chats().unwrap().iter().any(|c| c.title == "Export button"), "it is saved");
    assert_eq!(tabs(&h)[0].0, "Export button");
    send(&mut h, "say <chat-name>Another</chat-name> Second.");
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.chat.title.as_str(), tab.messages.last().unwrap().text.as_str()), ("Export button", "Second."), "only the first one counts");
    // A light model may repeat it in the wrong form.
    send(&mut h, "say <export-button>\n\nThird.");
    assert_eq!(app(&mut h).tabs[0].messages.last().unwrap().text, "Third.");
    send(&mut h, "say <other-button>\n\nFourth.");
    assert!(app(&mut h).tabs[0].messages.last().unwrap().text.contains("other-button"), "that is no name of this chat");
    // It says nothing else, and does something then. So it is a name all the same.
    let a = app(&mut h);
    a.tabs[0].busy = true;
    for (item, text) in [("a", "<other-button>"), ("b", "started")] {
        a.tabs[0].apply(&a.store, Event::Message { item: item.into(), text: text.into() });
    }
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    let last: Vec<&str> = a.tabs[0].messages.iter().rev().take(2).map(|m| m.text.as_str()).collect();
    assert_eq!(last, ["started", ""]);
}

#[test]
fn the_name_is_asked_for_once_and_never_seen_while_it_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("given.txt"), "").unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    app(&mut h).choose_folder(&work);
    h.run_steps(3);
    for text in ["One", "Two"] {
        app(&mut h).tabs[0].draft = text.into();
        h.run_steps(3);
        h.get_by_role(Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
        let end = Instant::now() + Duration::from_secs(20);
        while app(&mut h).tabs[0].busy {
            assert!(Instant::now() < end);
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let given = std::fs::read_to_string(work.join("given.txt")).unwrap();
    assert_eq!(given.matches("<chat-name>").count(), 1, "{given}");
    assert!(given.find("<chat-name>") < given.find("Two"));
    assert_eq!(app(&mut h).tabs[0].chat.title, "One", "without a name it keeps the first words");

    more(&mut h, 2);
    let a = app(&mut h);
    let tab = a.tabs.last_mut().unwrap();
    tab.sent(&a.store, "Fix it".into());
    for part in ["<chat", "-name>Exp", "ort</chat-"] {
        tab.apply(&a.store, Event::Text { item: "m".into(), delta: part.into() });
        assert_eq!(tab.messages.last().unwrap().visible(), "");
    }
    tab.apply(&a.store, Event::Text { item: "m".into(), delta: "name>\nHello".into() });
    assert_eq!(tab.messages.last().unwrap().visible(), "Hello");
}

#[test]
fn the_projects_slide_out_from_under_their_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    for name in ["rain-film", "herbs"] {
        let work = dir.path().join(name);
        std::fs::create_dir_all(&work).unwrap();
        app(&mut h).choose_folder(&work);
        more(&mut h, 2);
    }
    h.run_steps(30);
    // The title bar has the name of the project too.
    let first = |h: &Window, name: &str| h.query_all_by_label(name).map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    let recents = |h: &Window| h.get_by_label("Recents").rect().top();
    let opened = recents(&h);
    let line = h.get_by_label("Projects").rect();
    h.get_by_label("Projects").click();
    h.run_steps(40);
    let closed = recents(&h);
    assert!(opened > closed + 60.0 && first(&h, "herbs").left() > 226.0);

    h.get_by_label("Projects").click();
    let mut seen = Vec::new();
    for _ in 0..40 {
        h.step();
        seen.push(recents(&h));
    }
    assert!(seen.windows(2).all(|two| two[0] <= two[1]), "it only grows: {seen:?}");
    let between = seen.iter().filter(|y| **y > closed + 1.0 && **y < opened - 1.0).count();
    assert!(between >= 5, "it is a movement, not a jump: {seen:?}");
    assert_eq!(*seen.last().unwrap(), opened);
    assert!(first(&h, "herbs").top() >= line.bottom());
}

#[test]
fn names_never_run_into_the_cross() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), [1180.0, 780.0]);
    app(&mut h).tabs[0].chat.title = "A very long name of a chat that cannot fit into any tab".into();
    h.run_steps(4);
    let (tab, cross) = (tabs(&h)[0].1, h.get_by_label("Close tab").rect());
    assert!(tab.contains_rect(cross) && (tab.center().y - cross.center().y).abs() < 0.5);
    let words = h.output().shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if tab.contains(t.pos) => Some(t.visual_bounding_rect()),
        _ => None,
    });
    let words: Vec<_> = words.collect();
    assert_eq!(words.len(), 1, "{words:?}");
    assert!(words[0].right() <= cross.left() && words[0].expand2(vec2(0.0, -1.0)).top() > tab.top(), "{words:?} {cross:?}");
}
