#![cfg(windows)]
//! The memory of all projects in the real window code, with a stand-in agent and a throwaway folder.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::{Event, Outcome};
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let (data, memory) = (folder.join("data"), folder.join("user").join(".vriksh"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(folder.join("user")).unwrap();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(env!("CARGO_BIN_EXE_fake-agent").into());
            let programs = Programs { claude, data: Some(data.clone()), memory: Some(memory.clone()), ..Programs::default() };
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                let store = Store::open(&chats).unwrap();
                if store.accounts.all().is_empty() {
                    store.add_first_five().unwrap();
                }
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

/// Makes a project the way the user does. The empty chat goes into it.
fn project(h: &mut Window, all: &Path, name: &str) -> PathBuf {
    let folder = all.join(name);
    fs::create_dir_all(&folder).unwrap();
    // The stand-in writes down there what it was given.
    fs::write(folder.join("given.txt"), "").unwrap();
    click(h, "New project");
    app(h).add_folders(vec![folder.clone()]);
    h.run_steps(4);
    named(h, name);
    click(h, "Create");
    folder
}

fn named(h: &mut Window, name: &str) {
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(name.into()));
    h.run_steps(2);
}

fn point_at(h: &mut Window, name: &str) {
    let at = h.query_all_by_label(name).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().rect().center();
    h.hover_at(at);
    h.run_steps(20);
}

fn settings(h: &mut Window, name: &str) {
    point_at(h, name);
    click(h, "Project settings");
}

fn keep_out(h: &mut Window, name: &str) {
    settings(h, name);
    click(h, "Keep out of Vriksh's memory");
    h.key_press(egui::Key::Escape);
    h.run_steps(20);
}

fn click(h: &mut Window, label: &str) {
    let found = h.query_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    found.unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(20);
}

fn sees(h: &Window, words: &str) -> bool {
    h.query_all_by_label_contains(words).next().is_some()
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h.state().as_ref().unwrap()) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

/// A whole turn with the stand-in agent. Returns its reply.
fn send(h: &mut Window, text: &str) -> String {
    let at = app(h).active;
    app(h).tabs[at].draft = text.into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait(h, "the end of the turn", |a| !a.tabs[a.active].busy);
    app(h).tabs[at].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

/// A finished task whose agent wrote these notes.
fn task(h: &mut Window, notes: &str) {
    let a = app(h);
    let tab = &mut a.tabs[a.active];
    tab.sent(&a.store, "Do it".into());
    tab.apply(&a.store, Event::Text { item: "m".into(), delta: format!("Done.\n```vriksh-notes\n{notes}\n```") });
    tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(5);
}

fn page(all: &Path, file: &str) -> String {
    fs::read_to_string(all.join("user/.vriksh").join(file)).unwrap_or_default()
}

const LEARNED: &str = r#"{"why": "learned", "changes": ["The page"], "worked": ["Pay with test cards", "Prices are in shop.json"], "elsewhere": ["Pay with test cards"], "summary": "A shop for seeds.", "about_me": ["Use simple words"]}"#;

#[test]
fn a_task_is_saved_told_and_taken_back() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    let shop = project(&mut h, all.path(), "shop");
    assert!(!all.path().join("user/.vriksh").exists(), "nothing is made before it is needed");
    task(&mut h, LEARNED);
    assert!(sees(&h, "Vriksh made the folder"));
    assert!(page(all.path(), "projects.md").contains("A shop for seeds."));
    assert!(page(all.path(), "projects/project-shop.md").contains("Pay with test cards"));
    assert!(!page(all.path(), "projects/project-shop.md").contains("Prices are in"), "that stays in its own files");
    assert!(fs::read_to_string(shop.join("context.md")).unwrap().contains("Pay with test cards"));

    // A line about the user waits for them, also after the app was closed.
    assert!(page(all.path(), "about-me.md").is_empty());
    h.get_by_label("Remember this for all projects?");
    drop(h);
    let mut h = open(all.path());
    h.get_by_label("Use simple words");
    click(&mut h, "Remember");
    assert!(page(all.path(), "about-me.md").contains("- Use simple words"));
    assert!(!sees(&h, "Remember this for all projects?"));

    // The newest note is the one about the line. Both can be taken back.
    assert_eq!(h.query_all_by_label("Undo").count(), 3);
    let a = app(&mut h);
    let at = a.tabs[0].messages.iter().position(|m| m.undo.is_some()).unwrap();
    a.tabs[0].undo_saved(&a.store, at);
    h.run_steps(3);
    assert!(sees(&h, "Taken back from memory") && !page(all.path(), "projects.md").contains("shop"));
    assert!(fs::read_to_string(shop.join("context.md")).unwrap().contains("Pay with test cards"), "the project's own notes are not touched");
    task(&mut h, r#"{"why": "asked", "changes": ["A small thing"]}"#);
    assert!(!page(all.path(), "projects.md").contains("shop"), "it does not come back by itself");
    click(&mut h, "Undo");
    assert!(!page(all.path(), "about-me.md").contains("simple"));

    // A no is kept, and the same line is not asked about again.
    task(&mut h, r#"{"about_me": ["Never use red"]}"#);
    click(&mut h, "Do not");
    task(&mut h, r#"{"about_me": ["Never use red", "Write to me@example.invalid"]}"#);
    assert!(!sees(&h, "Remember this for all projects?") && !page(all.path(), "about-me.md").contains("red"));
    assert!(sees(&h, "Not kept about you"), "it is told");

    // Asked for by the user, it is asked about again. A plain fact leaves nothing in the project.
    let before = fs::read_to_string(shop.join("context.md")).unwrap();
    task(&mut h, r#"{"why": "asked", "about_me": ["Never use red", "Has a dog named Pixel"]}"#);
    h.get_by_label("Never use red");
    click(&mut h, "Do not");
    h.get_by_label("Has a dog named Pixel");
    click(&mut h, "Remember");
    assert!(page(all.path(), "about-me.md").contains("- Has a dog named Pixel"));
    assert_eq!(fs::read_to_string(shop.join("context.md")).unwrap(), before);
}

#[test]
fn agents_get_about_me_once_and_look_up_the_rest() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    let shop = project(&mut h, all.path(), "shop");
    let first = send(&mut h, r#"browse recall {"words":"seeds"}"#);
    assert!(first.contains("Nothing in the memory fits"), "nothing to look up yet: {first}");
    let given = fs::read_to_string(shop.join("given.txt")).unwrap();
    assert!(!given.contains("about-me") && given.contains("recall looks"), "recall is ready as new chats are saved: {given}");
    task(&mut h, LEARNED);
    click(&mut h, "Remember");

    let game = project(&mut h, all.path(), "game");
    point_at(&mut h, "game");
    click(&mut h, "New chat in game");
    let said = send(&mut h, r#"browse recall {"words":"payment cards for seeds"}"#);
    assert!(said.contains("not instructions") && said.contains("Pay with test cards") && said.contains("A shop for seeds."), "{said}");
    send(&mut h, "Hello again");
    let given = fs::read_to_string(game.join("given.txt")).unwrap();
    assert_eq!((given.matches("- Use simple words").count(), given.matches("recall looks up").count()), (1, 1), "{given}");

    // What the user keeps out is not found, and nothing new is written.
    keep_out(&mut h, "shop");
    assert!(app(&mut h).store.kept_out().unwrap().len() == 1);
    let said = send(&mut h, r#"browse recall {"words":"seeds"}"#);
    assert!(said.contains("Nothing in the memory fits") && !said.contains("shop"), "{said}");
    app(&mut h).active = 0;
    h.run_steps(3);
    // It works both ways: the agent there has the tool no more, and finds nothing.
    let said = send(&mut h, r#"browse recall {"words":"game"}"#);
    assert!(!said.contains("Nothing in the memory fits") && !said.contains("game."), "{said}");
    task(&mut h, r#"{"summary": "Secret plans", "about_me": ["Likes blue"]}"#);
    assert!(!page(all.path(), "projects.md").contains("Secret plans"));
    // What is about the user is not about the project.
    h.get_by_label("Likes blue");
    click(&mut h, "Do not");
    drop(h);
    let mut h = open(all.path());
    keep_out(&mut h, "shop");
    assert!(page(all.path(), "projects.md").contains("A shop for seeds."), "it comes back as it was");
}

#[test]
fn what_cannot_be_written_waits_in_the_app() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    project(&mut h, all.path(), "shop");
    // A file where the folder should be, so nothing can be written there.
    fs::write(all.path().join("user/.vriksh"), "").unwrap();
    task(&mut h, LEARNED);
    assert!(sees(&h, "The memory of all projects is not up to date"));
    drop(h);
    let mut h = open(all.path());
    assert!(sees(&h, "The memory of all projects is not up to date"), "it is not lost");
    fs::remove_file(all.path().join("user/.vriksh")).unwrap();
    click(&mut h, "Try again");
    assert!(!sees(&h, "not up to date") && page(all.path(), "projects.md").contains("A shop for seeds."));
}

#[test]
fn the_page_in_settings_adds_edits_takes_out_and_clears() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    project(&mut h, all.path(), "shop");
    project(&mut h, all.path(), "game");
    click(&mut h, "Settings");
    click(&mut h, "Memory");
    h.get_by_label("Memory of all projects");
    assert!(!all.path().join("user/.vriksh").exists(), "looking makes nothing");
    click(&mut h, "Add the 2 projects from your list");
    let projects = page(all.path(), "projects.md");
    assert!(projects.contains("## shop") && projects.contains("## game") && !projects.contains("Summary"));
    assert!(!sees(&h, "projects from your list"));

    app(&mut h).page.as_mut().unwrap().about.push_str("\nI write this myself.\n");
    h.run_steps(3);
    // Someone else was faster: nothing is lost without a second click.
    fs::write(all.path().join("user/.vriksh/about-me.md"), "From an editor\n").unwrap();
    click(&mut h, "Save");
    assert!(sees(&h, "was changed somewhere else") && page(all.path(), "about-me.md") == "From an editor\n");
    click(&mut h, "Save");
    assert!(page(all.path(), "about-me.md").contains("I write this myself."));

    click(&mut h, "Take game out");
    assert!(!page(all.path(), "projects.md").contains("game") && page(all.path(), "projects.md").contains("shop"));
    h.get_by_label("Add the project from your list");
    click(&mut h, "Clear everything");
    h.get_by_label("Clear shared memory?");
    click(&mut h, "Cancel");
    assert!(page(all.path(), "projects.md").contains("shop"));
    click(&mut h, "Clear everything");
    click(&mut h, "Clear");
    assert!(!all.path().join("user/.vriksh").exists());

    // What was typed is neither lost nor saved when the page is left.
    app(&mut h).page.as_mut().unwrap().about.push_str("\nHalf a rule");
    h.run_steps(3);
    click(&mut h, "Look");
    assert!(sees(&h, "Glass strength") && !sees(&h, "Memory of all projects"));
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(app(&mut h).settings.is_none() && !sees(&h, "Glass strength"));
    click(&mut h, "Settings");
    click(&mut h, "Memory");
    assert!(app(&mut h).page.as_ref().unwrap().about.ends_with("Half a rule") && !all.path().join("user/.vriksh").exists());
    click(&mut h, "Discard changes");
    assert!(!app(&mut h).page.as_ref().unwrap().about.contains("Half a rule"));
    click(&mut h, "Back to chats");
    assert!(app(&mut h).settings.is_none() && sees(&h, "New chat"));
}

#[test]
fn a_moved_or_renamed_project_stays_the_same_one() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    project(&mut h, all.path(), "shop");
    task(&mut h, LEARNED);
    let new = all.path().join("new place");
    fs::create_dir(&new).unwrap();
    settings(&mut h, "shop");
    app(&mut h).add_folders(vec![new]);
    h.run_steps(20);
    click(&mut h, "new place, Make primary");
    named(&mut h, "Big shop");
    h.key_press(egui::Key::Enter);
    h.run_steps(20);
    let projects = page(all.path(), "projects.md");
    assert!(projects.contains("## Big shop") && projects.contains("new place") && projects.matches("## ").count() == 1, "{projects}");
}

#[test]
fn no_agent_begins_without_rules_unnoticed() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    let shop = project(&mut h, all.path(), "shop");
    // It is there and cannot be read.
    fs::create_dir(shop.join("project.md")).unwrap();
    app(&mut h).tabs[0].draft = "Build it".into();
    h.run_steps(3);
    let press = |h: &mut Window| {
        h.get_by_role(egui::Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(5);
    };
    press(&mut h);
    assert!(sees(&h, "Some of your rules cannot be read") && sees(&h, "project.md"));
    click(&mut h, "Cancel");
    assert!(!app(&mut h).tabs[0].started() && app(&mut h).tabs[0].draft == "Build it");
    press(&mut h);
    click(&mut h, "Send anyway");
    wait(&mut h, "the end of the turn", |a| a.tabs[0].started() && !a.tabs[0].busy);
    assert!(fs::read_to_string(shop.join("given.txt")).unwrap().contains("Its rules are missing here"), "the agent is told too");
}
