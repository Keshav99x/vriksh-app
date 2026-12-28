#![cfg(windows)]
//! An agent that comes back to a chat, and the handover that the user can change. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { claude: Some(env!("CARGO_BIN_EXE_fake-agent").into()), ..Programs::default() };
            app.get_or_insert_with(|| {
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
        std::fs::write(folder.join("given.txt"), "").unwrap();
    }
    h.run_steps(2);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn send(h: &mut Window, text: &str) -> String {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    h.get_all_by_role(egui::Role::MultilineTextInput).last().unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let end = Instant::now() + Duration::from_secs(20);
    while app(h).tabs[0].busy {
        assert!(Instant::now() < end, "no reply to {text}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
    app(h).tabs[0].messages.iter().rfind(|m| m.role == Role::Agent).unwrap().text.clone()
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

fn happens(h: &mut Window, event: Event) {
    let a = app(h);
    a.tabs[0].apply(&a.store, event);
}

/// Codex works on the chat for a while, without a program.
fn codex_carries_on(h: &mut Window) {
    click(h, "Agent");
    click(h, "Codex");
    click(h, "Codex 1");
    assert_eq!(app(h).tabs[0].chat.account, "codex-1");
    let a = app(h);
    a.tabs[0].sent(&a.store, "Paint the gate blue".into());
    happens(h, Event::Tool { item: "t".into(), title: "Change a file".into(), detail: "art/gate.svg".into(), status: ToolStatus::Done });
    happens(h, Event::Message { item: "1".into(), text: "The gate is blue now".into() });
    happens(h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(4);
}

fn claude_comes_back(h: &mut Window) {
    click(h, "Agent");
    click(h, "Claude Code");
    assert_eq!(app(h).tabs[0].chat.account, "claude");
    h.run_steps(4);
}

fn given(folder: &Path) -> Vec<String> {
    let all = std::fs::read_to_string(folder.join("given.txt")).unwrap();
    all.split("\n----\n").filter(|m| !m.is_empty()).map(str::to_owned).collect()
}

/// Claude Code answered, and its conversation grew by so many tokens.
fn begun(folder: &Path, grew: u64) -> Window {
    let mut h = open(folder);
    assert_eq!(send(&mut h, "say The gate is red"), "The gate is red");
    happens(&mut h, Event::Size(27_000));
    happens(&mut h, Event::Size(27_000 + grew));
    h
}

#[test]
fn an_agent_that_comes_back_goes_on_and_gets_only_what_is_new() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project.md"), "<!-- vriksh:limits -->\n- Never touch old/\n<!-- /vriksh:limits -->\n").unwrap();
    let mut h = begun(dir.path(), 300);
    assert!(given(dir.path())[0].contains("Never touch old/"));
    codex_carries_on(&mut h);
    std::fs::write(dir.path().join("project.md"), "<!-- vriksh:limits -->\n- Never touch old/\n- No green\n<!-- /vriksh:limits -->\n").unwrap();
    claude_comes_back(&mut h);
    assert!(h.query_by_label_contains("Goes on with its own chat").is_some());
    // It is still so after a restart.
    drop(h);
    let mut h = open(dir.path());
    assert!(h.query_by_label_contains("Goes on with its own chat").is_some());
    send(&mut h, "say on");
    let told = given(dir.path()).pop().unwrap();
    for new in ["You worked on this chat before, up to #", "Paint the gate blue", "The gate is blue now", "Files changed: art/gate.svg", "- No green"] {
        assert!(told.contains(new), "{new}: {told}");
    }
    for known in ["The gate is red", "Never touch old/"] {
        assert!(!told.contains(known), "{known}: {told}");
    }
    assert!(told.ends_with("Current user request:\nsay on"), "{told}");
    // From then on it is a chat like every other.
    assert!(h.query_by_label_contains("Goes on with its own chat").is_none());
    send(&mut h, "say thanks");
    assert_eq!(given(dir.path()).pop().unwrap(), "say thanks");
    let args = send(&mut h, "args");
    assert!(args.contains("--resume=s"), "{args}");
}

#[test]
fn it_begins_a_new_one_when_that_costs_less_and_the_user_may_choose() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = begun(dir.path(), 180_000);
    codex_carries_on(&mut h);
    claude_comes_back(&mut h);
    assert!(app(&mut h).tabs[0].chat.conversation.is_none());
    h.get_by_label_contains("Hands over about").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Claude Code was here before.").is_some());
    click(&mut h, "Go on with its own chat");
    assert_eq!(app(&mut h).tabs[0].chat.conversation.as_deref(), Some("s"));
    click(&mut h, "Begin a new one");
    let args = send(&mut h, "args");
    assert!(!args.contains("--resume="), "{args}");
    let told = given(dir.path()).pop().unwrap();
    assert!(told.contains("Carry on with this chat.") && told.contains("The gate is red") && told.contains("The gate is blue now"), "{told}");
    // Nobody is sure about one that never told its size, so nothing is different from before.
    let store = Store::open(&dir.path().join("chats.db")).unwrap();
    let id = app(&mut h).tabs[0].chat.id;
    assert!(store.own_chat(id, "claude").unwrap().is_none(), "the old one is over");
    codex_carries_on(&mut h);
    claude_comes_back(&mut h);
    assert!(app(&mut h).tabs[0].chat.conversation.is_none() && app(&mut h).tabs[0].earlier.is_some());
}

#[test]
fn one_that_did_not_answer_still_knows_only_what_it_knew() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = begun(dir.path(), 300);
    codex_carries_on(&mut h);
    claude_comes_back(&mut h);
    // The user changes their mind, and comes back once more.
    codex_carries_on(&mut h);
    claude_comes_back(&mut h);
    send(&mut h, "say fine");
    let told = given(dir.path()).pop().unwrap();
    assert!(told.contains("You worked on this chat before") && told.matches("Paint the gate blue").count() == 2, "{told}");
}

#[test]
fn the_user_changes_the_handover_once_and_the_chat_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = begun(dir.path(), 180_000);
    codex_carries_on(&mut h);
    claude_comes_back(&mut h);
    let before: Vec<String> = app(&mut h).tabs[0].messages.iter().map(|m| m.text.clone()).collect();
    let line = h.get_by_label_contains("Hands over about");
    line.click();
    h.run_steps(4);
    let field = h.get_all_by_role(egui::Role::MultilineTextInput).next().unwrap();
    field.focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_all_by_role(egui::Role::MultilineTextInput).next().unwrap().type_text("Only the gate matters.");
    h.run_steps(4);
    assert!(h.query_by_label_contains("Hands over your version, about 100 tokens").is_some());
    // What is typed there is kept like every other word.
    std::thread::sleep(Duration::from_millis(1100));
    h.run_steps(3);
    drop(h);
    let mut h = open(dir.path());
    assert_eq!(app(&mut h).tabs[0].handed.as_deref(), Some("Only the gate matters."));
    send(&mut h, "say done");
    assert_eq!(given(dir.path()).pop().unwrap(), "Only the gate matters.\n\nCurrent user request:\nsay done");
    send(&mut h, "say more");
    assert_eq!(given(dir.path()).pop().unwrap(), "say more");
    let after: Vec<String> = app(&mut h).tabs[0].messages.iter().map(|m| m.text.clone()).take(before.len()).collect();
    assert_eq!(after, before);
}

/// Pictures of both ways, for the eye.
#[test]
fn pictures_of_the_handover() {
    let Ok(to) = std::env::var("SHOTS") else { return };
    for (name, grew) in [("goes-on", 300), ("begins-new", 180_000)] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = begun(dir.path(), grew);
        codex_carries_on(&mut h);
        claude_comes_back(&mut h);
        let line = if grew < 1000 { "Goes on with its own chat" } else { "Hands over about" };
        h.get_by_label_contains(line).click();
        h.run_steps(6);
        h.render().unwrap().save(format!("{to}{name}.png")).unwrap();
    }
}
