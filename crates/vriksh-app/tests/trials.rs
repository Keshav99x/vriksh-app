#![cfg(windows)]
//! What happens when a version of an agent has failed its trial. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::{settings::Section, VrikshApp};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::AgentKind;
use vriksh_core::trial::Tried;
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
            let programs = Programs { claude, data: Some(data.clone()), tries: true, sources: vriksh_app::install::sources(), ..Programs::default() };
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


fn say(h: &mut Window, text: &str) -> String {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait(h, "the end of the turn", |a| !a.tabs[0].busy || !a.tabs[0].asks.is_empty());
    app(h).tabs[0].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

const FAULT: &str = "It changed a file without asking you first.";

#[test]
fn a_version_that_failed_may_only_talk_until_the_user_says_otherwise() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    say(&mut h, "ask to write");
    assert_eq!(app(&mut h).tabs[0].asks.len(), 1, "as always, it asks");
    // The trial ends while it works: it is stopped.
    app(&mut h).pretend_trial(AgentKind::Claude, "0.0.0", Tried::Bad(FAULT.into()));
    wait(&mut h, "the stop", |a| !a.tabs[0].busy);
    let a = app(&mut h);
    a.tabs[0].chat.mode = "bypassPermissions".into();
    a.tabs[0].changed(&a.store);
    h.run_steps(5);
    h.get_by_label("Claude Code 0.0.0 may only read and talk");
    let tab = &app(&mut h).tabs[0];
    assert!(tab.only_talks && !tab.may_write() && !tab.mode().unsafe_mode);
    // It is told no before anybody sees a question, and an answer still comes.
    say(&mut h, "ask to write");
    let a = app(&mut h);
    assert!(a.tabs[0].asks.is_empty() && a.tabs[0].messages.iter().any(|m| m.text.contains("Vriksh said no to this agent")));
    assert!(say(&mut h, "hello").contains("hello"));
    drop(h);

    // It counts from the first moment of the next start on.
    let mut h = open(folder.path());
    assert!(app(&mut h).tabs[0].only_talks);
    app(&mut h).settings = Some(Section::Agents);
    app(&mut h).pretend_trial(AgentKind::Claude, "0.0.0", Tried::Bad(FAULT.into()));
    h.run_steps(5);
    h.get_by_label_contains(FAULT);
    // It may be further down on the page than the window reaches.
    h.get_by_label("Use it anyway").click_accesskit();
    h.run_steps(5);
    app(&mut h).settings = None;
    h.run_steps(5);
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.only_talks, tab.mode().id), (false, "bypassPermissions"), "the mode of the chat was kept");
    app(&mut h).tabs[0].chat.mode = "default".into();
    say(&mut h, "ask to write");
    assert_eq!(app(&mut h).tabs[0].asks.len(), 1);
}

#[test]
fn a_good_or_unclear_trial_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    app(&mut h).pretend_trial(AgentKind::Claude, "9.9.9", Tried::Unclear("It ended early.".into()));
    h.run_steps(5);
    h.get_by_label("Claude Code 9.9.9 is untested");
    assert!(!app(&mut h).tabs[0].only_talks);
    app(&mut h).pretend_trial(AgentKind::Claude, "9.9.9", Tried::Good);
    h.run_steps(5);
    assert!(h.query_by_label_contains("9.9.9").is_none(), "nothing to warn about");
    app(&mut h).settings = Some(Section::Agents);
    h.run_steps(5);
    h.get_by_label_contains("tried on this PC");
    assert!(!folder.path().join("data/programs").exists(), "nothing was loaded");
}
