#![cfg(windows)]
//! The settings page in the real window code.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::{Ask, Event};
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path, size: [f32; 2]) -> Window {
    let folder = folder.to_owned();
    let mut ready = false;
    let mut h = Harness::builder().with_size(size).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                let chats = folder.join("chats.db");
                Store::open(&chats).unwrap().add_first_five().unwrap();
                let programs = Programs { data: Some(folder.clone()), memory: Some(folder.join(".vriksh")), ..Programs::default() };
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

fn click(h: &mut Window, label: &str) {
    let found = h.query_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    found.unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(20);
}

#[test]
fn every_section_opens_from_the_list_in_any_window() {
    for size in [[1180.0, 780.0], [600.0, 480.0]] {
        let folder = tempfile::tempdir().unwrap();
        let mut h = open(folder.path(), size);
        click(&mut h, "Settings");
        assert!(h.query_by_label("New chat").is_none(), "it takes the place of the chats");
        for section in Section::ALL {
            let (name, title, _) = section.words();
            // In a small window the list has to be scrolled first, as with a screen reader.
            h.get_all_by_label(name).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().scroll_to_me();
            h.run_steps(20);
            click(&mut h, name);
            assert_eq!(app(&mut h).settings, Some(section));
            let title = h.get_by_label(title).rect();
            let list = h.get_by_label("Back to chats").rect();
            assert!(title.right() <= size[0] && title.left() >= list.right(), "{name}: {title:?}");
        }
        for label in ["Minimise", "Maximise", "Close window"] {
            h.get_by_label(label);
        }
        click(&mut h, "Back to chats");
        assert!(app(&mut h).settings.is_none());
        assert!(h.query_all_by_label("New chat").next().is_some());
    }
}

#[test]
fn choices_are_kept_and_escape_goes_one_step_at_a_time() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), [1180.0, 780.0]);
    click(&mut h, "Settings");
    click(&mut h, "Dictation");
    // With an NVIDIA card there are other models.
    let (choice, kept) = if vriksh_app::whisper::has_card(None) { ("Whisper Small", "\"small\":true") } else { ("Exact", "\"dictation_exact\":true") };
    click(&mut h, choice);
    // With such a card there is more above it, and it may be out of view.
    h.get_by_label("Show the words while I speak").scroll_to_me();
    h.run_steps(20);
    click(&mut h, "Show the words while I speak");
    click(&mut h, "Agents");
    click(&mut h, "Options for Codex 2");
    h.get_by_label("Rename");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(h.query_by_label("Rename").is_none() && app(&mut h).settings == Some(Section::Agents), "only the menu closes");
    click(&mut h, "Options for Codex 2");
    click(&mut h, "Rename");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert_eq!(app(&mut h).settings, Some(Section::Agents), "only the question closes");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(app(&mut h).settings.is_none());
    drop(h);
    let saved = Store::open(&folder.path().join("chats.db")).unwrap().setting("workspace").unwrap().unwrap();
    assert!(saved.contains(kept) && saved.contains("\"dictation_at_end\":true"), "{saved}");
}

#[test]
fn a_question_of_an_agent_is_seen_from_the_settings() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), [1180.0, 780.0]);
    click(&mut h, "Settings");
    let a = app(&mut h);
    let ask = Ask::Permission { title: "Run a command".into(), detail: "dir".into(), reason: String::new(), can_remember: true };
    a.tabs[0].sent(&a.store, "Go".into());
    a.tabs[0].apply(&a.store, Event::Ask { id: "1".into(), ask });
    h.run_steps(4);
    let words = format!("{} has a question", app(&mut h).tabs[0].agent_name());
    click(&mut h, &words);
    assert!(app(&mut h).settings.is_none());
    h.get_by_label("Allow");
}
