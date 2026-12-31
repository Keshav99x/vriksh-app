#![cfg(windows)]
//! Agents that nobody uses are ended, and only when nothing is lost. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let data = folder.join("data");
    std::fs::create_dir_all(&data).unwrap();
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
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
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

fn wait(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h.state().as_ref().unwrap()) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn enter(h: &mut Window, text: &str) {
    let a = app(h);
    a.tabs[a.active].draft = text.into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn send(h: &mut Window, text: &str) {
    enter(h, text);
    wait(h, "the reply", |a| !a.tabs[a.active].busy);
}


/// Lets some time pass, in which every agent counts as not used for long.
fn pass(h: &mut Window) -> bool {
    app(h).rests_after = Duration::ZERO;
    h.run_steps(5);
    std::thread::sleep(Duration::from_millis(50));
    h.run_steps(5);
    app(h).rests_after = Duration::from_secs(3600);
    !app(h).tabs[0].connected()
}

/// The next look at whether something of the agent still runs comes after half a minute.
fn look_again(h: &mut Window) {
    app(h).tabs[0].look_again();
}

#[test]
fn an_unused_agent_rests_and_goes_on_with_the_same_conversation() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "think");
    assert!(app(&mut h).tabs[0].connected());
    h.run_steps(20);
    assert!(app(&mut h).tabs[0].connected(), "it was just used");
    assert!(pass(&mut h));
    let count = app(&mut h).tabs[0].messages.len();
    // Nothing of that is shown, and looking at the chat does not start it.
    h.run_steps(20);
    let tab = &app(&mut h).tabs[0];
    assert!(tab.rests && !tab.connected() && tab.problem.is_none() && !tab.last_failed && tab.messages.len() == count);
    // It is there again when the user begins to write, and knows which conversation it was.
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.event(egui::Event::Text("args".into()));
    h.run_steps(3);
    assert!(app(&mut h).tabs[0].connected());
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait(&mut h, "the reply", |a| !a.tabs[0].busy);
    let said = app(&mut h).tabs[0].messages.iter().rfind(|m| m.role == Role::Agent).unwrap().text.clone();
    assert!(said.contains("--resume"), "{said}");
}

#[test]
fn an_agent_with_something_to_do_stays() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "think");
    enter(&mut h, "work on it");
    wait(&mut h, "the step", |a| a.tabs[0].messages.iter().any(|m| m.text.contains("plant --all")));
    assert!(!pass(&mut h), "it works");
    // A message that waits.
    std::fs::write(folder.path().join("go.txt"), "").unwrap();
    wait(&mut h, "the reply", |a| !a.tabs[0].busy);
    // Its helper goes on in the background.
    send(&mut h, "leave a helper");
    assert!(!pass(&mut h), "a helper works");
    send(&mut h, "end the helper");
    send(&mut h, "leave a program");
    look_again(&mut h);
    assert!(!pass(&mut h), "a program of it runs");
    std::fs::remove_file(folder.path().join("runs.txt")).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    look_again(&mut h);
    // The user has to answer something.
    send(&mut h, "say it is quiet");
    enter(&mut h, "ask to write");
    wait(&mut h, "the question", |a| !a.tabs[0].asks.is_empty());
    assert!(!pass(&mut h), "it asks");
    let a = app(&mut h);
    let (store, id) = (&a.store, a.tabs[0].asks[0].id.clone());
    a.tabs[0].apply(store, Event::AskWithdrawn { id });
    a.tabs[0].apply(store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(5);
    look_again(&mut h);
    assert!(pass(&mut h), "now nothing is left");
}

#[test]
fn a_long_quiet_chat_is_shortened_while_that_is_cheap() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, "say hello");
    let long = |h: &mut Window, tokens: u64| {
        let a = app(h);
        a.tabs[0].apply(&a.store, Event::Size(tokens));
        a.shortens_when = Some(Duration::ZERO..Duration::from_secs(60));
        h.run_steps(5);
    };
    let limited = |h: &mut Window, used_percent: f64| {
        let week = vriksh_core::agent::Usage { label: "Week".into(), used_percent, resets_at: None };
        app(h).limits.entry("claude".into()).or_default().take(vec![week], 1);
    };
    let shortened = |a: &VrikshApp| a.tabs[0].messages.iter().any(|m| m.text.contains("which was about 250,000 tokens"));
    long(&mut h, 150_000);
    app(&mut h).shortens_from = None;
    long(&mut h, 250_000);
    app(&mut h).shortens_from = Some(200_000);
    app(&mut h).shortens_when = None;
    h.run_steps(5);
    app(&mut h).shortens_when = Some(Duration::ZERO..Duration::from_secs(60));
    h.run_steps(5);
    limited(&mut h, 95.0);
    h.run_steps(5);
    app(&mut h).shortens_when = None;
    limited(&mut h, 40.0);
    let given = || std::fs::read_to_string(folder.path().join("given.txt")).unwrap();
    assert!(!given().contains("/compact"), "not long, not wanted, no plan, close to its limit, or too early");
    long(&mut h, 250_000);
    // The user is faster, and gets the answer all the same.
    send(&mut h, "say more");
    wait(&mut h, "the note", shortened);
    let tab = &app(&mut h).tabs[0];
    assert!(tab.messages.iter().any(|m| m.role == Role::Agent && m.text == "more") && !tab.busy && !tab.last_failed);
    assert_eq!(tab.messages.iter().filter(|m| m.role == Role::User).count(), 2, "nothing is sent in the name of the user");
    // Until the user writes again, once is enough, also when it is still long.
    app(&mut h).shortens_from = Some(1_000);
    h.run_steps(20);
    assert_eq!(given().matches("/compact").count(), 1);
    app(&mut h).shortens_when = None;
    let a = app(&mut h);
    a.tabs[0].apply(&a.store, Event::Size(42_100));
    send(&mut h, "say again");
    let saved = |a: &VrikshApp| a.tabs[0].messages.iter().filter(|m| m.text.contains("your message read about 43,000 tokens and not 250,000")).count();
    assert_eq!(saved(h.state().as_ref().unwrap()), 1);
    send(&mut h, "say once more");
    assert_eq!(saved(h.state().as_ref().unwrap()), 1);
}
