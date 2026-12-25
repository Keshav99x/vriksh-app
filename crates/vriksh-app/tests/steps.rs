#![cfg(windows)]
//! The section with the steps of an agent, and the lines that say what was saved.

use egui_kittest::{kittest::Queryable, Harness};
use std::path::Path;
use vriksh_app::{app::VrikshApp, look, programs::Programs};
use vriksh_core::agent::*;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(data: &Path) -> Window {
    let (chats, mut ready) = (data.join("chats.db"), false);
    let programs = Programs { codex: Some("made-up/agent.exe".into()), ..Programs::default() };
    let mut h = Harness::builder().with_size([1180.0, 780.0]).build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    let project = data.join("project");
    std::fs::create_dir(&project).unwrap();
    app(&mut h).tabs[0].chat.project = project.display().to_string();
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn tell(h: &mut Window, event: Event) {
    let a = app(h);
    a.tabs[0].apply(&a.store, event);
    a.tabs[0].problem = None;
    h.run_steps(3);
}

fn step(n: usize, title: &str, detail: &str, status: ToolStatus) -> Event {
    Event::Tool { item: format!("t{n}"), title: title.into(), detail: detail.into(), status }
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(20);
}

fn top(h: &Window, label: &str) -> f32 {
    h.get_by_label(label).rect().top()
}

#[test]
fn steps_are_one_closed_section_that_opens() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Look around".into());
    tell(&mut h, Event::Text { item: "a".into(), delta: "Line\n\n".repeat(30) });
    let command = |n: usize| format!("pwsh.exe -Command 'Get-Content {n}.txt'");
    for n in 0..8 {
        tell(&mut h, step(n, "Run a command", &command(n), ToolStatus::Running));
        assert!(h.query_by_label("Running commands").is_some() && h.query_by_label("Get-Content 0.txt").is_none());
        tell(&mut h, step(n, "Run a command", &command(n), if n == 1 { ToolStatus::Failed } else { ToolStatus::Done }));
    }
    // It opens where it is, also at the end of the chat, and stays open while more comes.
    let before = top(&h, "Running commands");
    click(&mut h, "Running commands");
    assert!((top(&h, "Running commands") - before).abs() < 1.0, "the page jumped");
    h.get_by_label("Get-Content 0.txt");
    tell(&mut h, step(8, "Change a file", "a.txt\n- old\n+ new", ToolStatus::Done));
    h.get_by_label("Change a file a.txt");
    tell(&mut h, Event::Text { item: "b".into(), delta: "Done.".into() });
    let whole = "Ran 8 commands, edited 1 file, 1 failed";
    h.get_by_label(whole);
    click(&mut h, "Get-Content 1.txt");
    h.get_by_label(&command(1));
    click(&mut h, whole);
    assert!(h.query_by_label("Get-Content 0.txt").is_none());

    // A question of the agent is outside of it. The next steps are a section of their own.
    tell(&mut h, step(9, "Read a file", "b.txt", ToolStatus::Running));
    let ask = Ask::Permission { title: "Run a command".into(), detail: "del b.txt".into(), reason: String::new(), can_remember: false };
    tell(&mut h, Event::Ask { id: "q".into(), ask });
    h.get_by_label("Allow");
    h.get_by_label("Running commands");
    h.get_by_label(whole);
}

#[test]
fn what_was_saved_opens_and_is_taken_back() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let page = data.path().join("project/project.md");
    std::fs::write(&page, "Mine\n").unwrap();
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Use blue".into());
    let reply = "Done.\n```vriksh-notes\n{\"why\": \"decision\", \"preferences\": [\"Blue\"]}\n```";
    tell(&mut h, Event::Message { item: "m".into(), text: reply.into() });
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.get_by_label("This folder already has a project.md");
    click(&mut h, "Add below");
    assert!(h.query_by_label("This folder already has a project.md").is_none());
    assert!(h.query_by_label_contains("Saved because").is_none(), "closed at first");
    click(&mut h, "Saved to project.md");
    h.get_by_label("Saved because you decided something");
    h.get_by_label("+ Blue");
    click(&mut h, "Undo");
    h.get_by_label("Taken back from project.md");
    assert_eq!(std::fs::read_to_string(&page).unwrap(), "Mine\n");
}

#[test]
fn an_approval_says_that_something_is_hidden_and_can_show_it() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go".into());
    let ask = Ask::Permission { title: "Run a command".into(), detail: "tool --password swordfish".into(), reason: String::new(), can_remember: false };
    tell(&mut h, Event::Ask { id: "1".into(), ask });
    h.get_by_label("tool --password [hidden: 9 characters]");
    h.get_by_label("What looks like a password or key is hidden here.");
    click(&mut h, "Show");
    h.get_by_label("tool --password swordfish");
    h.get_by_label("What looks like a password or key is shown here.");
    click(&mut h, "Hide");
    assert!(h.query_by_label("tool --password swordfish").is_none());
    click(&mut h, "Allow");
    assert!(app(&mut h).tabs[0].asks.is_empty());
    let ask = Ask::Permission { title: "Run a command".into(), detail: "git status".into(), reason: String::new(), can_remember: false };
    tell(&mut h, Event::Ask { id: "2".into(), ask });
    h.get_by_label("git status");
    assert!(h.query_by_label("Show").is_none());
}

#[test]
fn a_new_version_is_one_line_that_can_be_closed() {
    const LINE: &str = "A new version is ready. It opens the next time you start Vriksh.";
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    assert!(h.query_by_label(LINE).is_none());
    app(&mut h).new_version = Some(true);
    h.run_steps(3);
    h.get_by_label(LINE);
    click(&mut h, "Close this message");
    assert!(h.query_by_label(LINE).is_none() && app(&mut h).new_version.is_none());
}
