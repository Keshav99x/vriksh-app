#![cfg(windows)]
//! Renaming, moving and removing connected agents, and a list with many of them. With stand-in agents.

use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::Store;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

/// `make` fills the list before the window opens.
fn open(data: &Path, size: [f32; 2], make: impl FnOnce(&Store)) -> Window {
    let data = data.to_owned();
    make(&Store::open(&data.join("chats.db")).unwrap());
    let mut ready = false;
    let mut h = Harness::builder().with_size(size).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let fake = env!("CARGO_BIN_EXE_fake-agent");
            let programs = Programs { claude: Some(fake.into()), codex: Some(env!("CARGO_BIN_EXE_fake-codex").into()), opencode: Some(fake.into()), data: Some(data.clone()), ..Programs::default() };
            app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &data.join("chats.db"), programs, Default::default()).unwrap()).draw(ui);
        },
        None,
    );
    h.run_steps(5);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(5);
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(4);
}

fn sees(h: &Window, words: &str) -> bool {
    h.query_all_by_label_contains(words).next().is_some()
}

fn names(h: &mut Window) -> Vec<String> {
    app(h).store.accounts.all().into_iter().map(|a| a.name).collect()
}

fn options(h: &mut Window, name: &str) {
    if !sees(h, "Options for") {
        click(h, "Accounts");
    }
    click(h, &format!("Options for {name}"));
}

const SIZE: [f32; 2] = [1180.0, 780.0];

#[test]
fn an_agent_can_be_renamed_and_moved() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| store.add_first_five().unwrap());
    options(&mut h, "Codex 2");
    click(&mut h, "Move up");
    assert_eq!(names(&mut h), ["Claude Code", "Codex 2", "Codex 1", "Codex 3", "OpenCode"]);
    // The menu stays, so that it can move further.
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    options(&mut h, "Codex 2");
    click(&mut h, "Rename");
    h.get_by_label("Rename Codex 2");
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Name").type_text("Claude code");
    h.run_steps(3);
    h.get_by_label("Another agent has this name.");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(names(&mut h)[1], "Codex 2", "a taken name is not saved");
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Name").type_text("Studio");
    h.run_steps(3);
    click(&mut h, "Save");
    assert_eq!(names(&mut h)[1], "Studio");
    assert_eq!(app(&mut h).store.accounts.badge("codex-2").as_deref(), Some("S"));
    // It is all still there the next time.
    drop(h);
    let store = Store::open(&data.path().join("chats.db")).unwrap();
    assert_eq!(store.accounts.all()[1].name, "Studio");
}

#[test]
fn removing_deletes_its_own_folder_and_keeps_the_chats() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| store.add_first_five().unwrap());
    let home = |id: &str| data.path().join("accounts").join(id);
    for id in ["codex-2", "codex-3"] {
        fs::create_dir_all(home(id).join("sessions")).unwrap();
        fs::write(home(id).join("account.txt"), "studio@example.invalid").unwrap();
    }
    let a = app(&mut h);
    let tab = &mut a.tabs[0];
    (tab.chat.agent, tab.chat.account) = (AgentKind::Codex, "codex-2".into());
    tab.chat.title = "Storyboard".into();
    tab.sent(&a.store, "Hello".into());
    // While it works, it stays.
    options(&mut h, "Codex 2");
    click(&mut h, "Remove");
    assert!(sees(&h, "Codex 2 is still working") && !sees(&h, "Remove this agent?"));
    let a = app(&mut h);
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    let chat = a.tabs[0].chat.id;

    options(&mut h, "Codex 2");
    click(&mut h, "Remove");
    assert!(sees(&h, "Its sign-in folder is deleted for good") && sees(&h, "Your chats stay in Vriksh"));
    click(&mut h, "Cancel");
    assert!(home("codex-2").join("account.txt").exists() && names(&mut h).len() == 5);
    options(&mut h, "Codex 2");
    click(&mut h, "Remove");
    click(&mut h, "Remove");
    wait(&mut h, "the removal", |h| h.state().as_ref().unwrap().store.accounts.all().len() == 4);
    assert!(!home("codex-2").exists() && home("codex-3").join("account.txt").exists(), "only its own folder");
    assert_eq!(fs::read_dir(data.path().join("accounts")).unwrap().count(), 1, "nothing is left of it");
    // The chat can be read, and says who it was.
    let a = app(&mut h);
    assert!(a.tabs[0].chat.id == chat && a.tabs[0].agent_name() == "Codex 2" && a.tabs[0].started());
    assert!(a.store.chats().unwrap().iter().any(|c| c.id == chat));
    // Another agent can carry on with it.
    click(&mut h, "Agent");
    click(&mut h, "OpenCode");
    assert_eq!(app(&mut h).tabs[0].chat.account, "opencode");
}

#[test]
fn a_folder_that_is_in_use_stays_whole() {
    use std::os::windows::fs::OpenOptionsExt;
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| store.add_first_five().unwrap());
    let home = data.path().join("accounts/codex-3");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("account.txt"), "x").unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(home.join("account.txt")).unwrap();
    options(&mut h, "Codex 3");
    click(&mut h, "Remove");
    click(&mut h, "Remove");
    wait(&mut h, "the message", |h| sees(h, "Codex 3 could not be removed"));
    assert!(names(&mut h).len() == 5 && home.join("account.txt").exists());
    drop(held);
}

#[test]
fn removing_a_usual_sign_in_only_takes_it_off_the_list() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| {
        store.add_account(AgentKind::Claude, false, None, true).unwrap();
    });
    let beside = data.path().join("accounts/other");
    fs::create_dir_all(&beside).unwrap();
    options(&mut h, "Claude Code");
    click(&mut h, "Remove");
    assert!(sees(&h, "It uses the usual Claude Code sign-in of this PC, which stays as it is."));
    click(&mut h, "Remove");
    // Without any agent the first start is there again.
    wait(&mut h, "the first start", |h| sees(h, "Connect your first agent"));
    assert!(beside.exists() && app(&mut h).tabs.is_empty());
    // It can come back, as a new one.
    click(&mut h, "Add Claude Code");
    click(&mut h, "Continue");
    wait(&mut h, "the sign-in", |h| sees(h, "Signed in as usual@example.invalid"));
    assert_eq!(app(&mut h).store.accounts.all()[0].id, "claude-2");
}

/// A path without a folder in front means wherever the app was started.
#[test]
fn a_chat_without_a_folder_writes_nothing_where_the_app_was_started() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| store.add_first_five().unwrap());
    let a = app(&mut h);
    let tab = &mut a.tabs[0];
    assert!(tab.chat.project.is_empty());
    tab.sent(&a.store, "Hello".into());
    let notes = r#"{"changes": ["Something"], "recipe": {"title": "A", "goal": "B"}}"#;
    tab.apply(&a.store, Event::Text { item: "m".into(), delta: format!("Done.\n```vriksh-notes\n{notes}\n```") });
    tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    tab.write_notes(&a.store);
    assert!(tab.problem.is_none() && tab.unsaved.is_none(), "{:?}", tab.problem);
    assert!(a.store.notes("").unwrap().is_empty());
    for name in ["project.md", "recipes", ".vriksh", "pasted-images"] {
        assert!(!Path::new(name).exists(), "{name} was made where the test runs");
    }
}

#[test]
fn many_agents_fit_into_every_menu() {
    for size in [[760.0, 480.0], SIZE] {
        let data = tempfile::tempdir().unwrap();
        let mut h = open(data.path(), size, |store| {
            store.add_first_five().unwrap();
            for kind in AgentKind::ALL {
                for _ in 0..3 {
                    store.add_account(kind, true, None, true).unwrap();
                }
            }
        });
        assert_eq!(names(&mut h).len(), 5 + 3 * AgentKind::ALL.len());
        let window = h.ctx.content_rect();
        let inside = |h: &Window, label: &str| {
            let rect = h.get_by_label(label).rect();
            assert!(window.contains_rect(rect), "{label} is outside {window:?}: {rect:?}");
        };
        click(&mut h, "Accounts");
        inside(&h, "Add agent");
        inside(&h, "Options for Claude Code");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        click(&mut h, "Agent");
        for kind in ["Claude Code", "Codex", "OpenCode", "Grok Build"] {
            inside(&h, kind);
        }
        click(&mut h, "Codex");
        inside(&h, "Codex 1");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        // The limit card offers all the others.
        let a = app(&mut h);
        let tab = &mut a.tabs[0];
        tab.sent(&a.store, "Hello".into());
        tab.apply(&a.store, Event::LimitReached { message: "Try again at 5.".into(), resets_at: None });
        h.run_steps(5);
        assert!(sees(&h, "Claude Code has reached its limit"));
        assert_eq!(app(&mut h).tabs[0].chat.account, "claude", "it never switches by itself");
        for name in ["Codex 1", "OpenCode"] {
            assert!(sees(&h, name));
        }
    }
}

#[test]
fn two_entries_with_one_account_are_shown() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), SIZE, |store| store.add_first_five().unwrap());
    for id in ["codex-2", "codex-3"] {
        let home = data.path().join("accounts").join(id);
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("account.txt"), "maya@example.invalid").unwrap();
    }
    click(&mut h, "Accounts");
    wait(&mut h, "the note", |h| sees(h, "Same account as Codex 3") && sees(h, "Same account as Codex 2"));
    assert!(!sees(&h, "Same account as Codex 1"));
}
