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
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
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
fn an_agent_without_a_list_shows_what_it_does_while_it_works() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Make the button blue".into());
    tell(&mut h, step(0, "Read a file", "src/button.rs", ToolStatus::Done));
    assert!(h.query_by_label("Show less").is_none(), "one thing needs no list");
    tell(&mut h, step(1, "Read a file", "src/look.rs", ToolStatus::Done));
    tell(&mut h, step(2, "Change a file", "src/button.rs\n- red\n+ blue", ToolStatus::Done));
    tell(&mut h, step(3, "Run a command", "cargo test", ToolStatus::Running));
    for point in ["Read files in 2 steps", "Changed button.rs", "Running cargo test"] {
        h.get_by_label(point);
    }
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}live-list.png")).unwrap();
    }
    click(&mut h, "Show less");
    assert!(h.query_by_label("Changed button.rs").is_none() && h.query_by_label("Running cargo test").is_some());
    click(&mut h, "Show all");
    // Its own list is better, and nothing of this is left when it is done.
    tell(&mut h, Event::Plan(vec![Point { text: "Paint it".into(), status: None }]));
    assert!(h.query_by_label("Changed button.rs").is_none() && h.query_by_label("Paint it").is_some());
    tell(&mut h, Event::Plan(Vec::new()));
    h.get_by_label("Changed button.rs");
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    assert!(h.query_by_label("Changed button.rs").is_none());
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
fn a_new_version_offers_a_restart_and_can_be_closed() {
    const LINE: &str = "There is an update. Click Restart to update the app.";
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    assert!(h.query_by_label(LINE).is_none());
    app(&mut h).new_version = Some(true);
    h.run_steps(3);
    h.get_by_label(LINE);
    click(&mut h, "Close this message");
    assert!(h.query_by_label(LINE).is_none() && app(&mut h).new_version.is_none());

    // Work is not cut off without a question.
    let folder = data.path().join("app");
    std::fs::create_dir(&folder).unwrap();
    let own = folder.join("Vriksh.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_fake-agent"), &own).unwrap();
    let a = app(&mut h);
    a.own = Some(own.clone());
    a.held = Some(vriksh_app::update::hold(data.path()).unwrap());
    a.new_version = Some(true);
    a.tabs[0].busy = true;
    h.run_steps(3);
    click(&mut h, "Restart");
    h.get_by_label("Restart now?");
    click(&mut h, "Cancel");
    eframe::App::on_exit(app(&mut h), None);
    assert!(app(&mut h).held.is_some(), "a usual end starts nothing");
    // What is typed is kept, so it needs none.
    app(&mut h).tabs[0].busy = false;
    app(&mut h).tabs[0].draft = "Not sent".into();
    h.run_steps(3);
    click(&mut h, "Restart");
    assert!(h.query_by_label("Restart now?").is_none());
    eframe::App::on_exit(app(&mut h), None);
    let (id, store) = (app(&mut h).tabs[0].chat.id, vriksh_core::store::Store::open(&data.path().join("chats.db")).unwrap());
    assert!(store.draft(id).unwrap().unwrap().contains("Not sent"));
    vriksh_app::update::hold(data.path()).expect("the next start can take the new version");
    let since = std::time::Instant::now();
    while !own.with_extension("again").exists() {
        assert!(since.elapsed().as_secs() < 20, "it did not start again");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn moving_the_long_text_ends_the_warning_in_all_chats() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let project = data.path().join("project");
    let a = app(&mut h);
    let mut chat = a.tabs[0].chat.clone();
    chat.id = a.store.add_chat(&chat).unwrap();
    let second = vriksh_app::tab::Tab::open(&a.store, chat);
    a.tabs.push(second);
    let notes = vriksh_core::memory::Notes { state: "Begun".into(), ..Default::default() };
    let task = vriksh_core::memory::Task { when: "2026-12-26 21:00", agent: "Codex", asked: "Begin", outcome: "Begun", chat: 1, title: "A chat" };
    vriksh_core::memory::record(&project, &task, &notes).unwrap();
    let page = std::fs::read_to_string(project.join("project.md")).unwrap();
    std::fs::write(project.join("project.md"), format!("{}\n{page}", "A long line about the wood and the tools.\n".repeat(90))).unwrap();
    a.tabs.iter_mut().for_each(|t| t.look_at_length());
    h.run_steps(3);
    click(&mut h, "Move old text to context.md");
    assert!(h.query_by_label("project.md is long").is_none());
    app(&mut h).active = 1;
    h.run_steps(3);
    assert!(h.query_by_label("project.md is long").is_none());
}

#[test]
fn a_command_shows_what_it_says_while_it_runs_and_how_it_ended() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Test it".into());
    tell(&mut h, step(0, "Run a command", "cargo test", ToolStatus::Running));
    let more = |text: &str| Event::Saying { item: "t0".into(), text: text.into(), all: false };
    for n in 0..9 {
        tell(&mut h, more(&format!("\u{1b}[32mline {n}\u{1b}[0m\n")));
    }
    tell(&mut h, more("password=sword"));
    assert!(h.query_by_label_contains("line 8").is_none(), "closed like all steps");
    click(&mut h, "Running commands");
    h.get_by_label("line 4\nline 5\nline 6\nline 7\nline 8");
    tell(&mut h, more("fish\nend\n"));
    h.get_by_label_contains("[hidden: 9 characters]\nend");
    assert!(h.query_by_label_contains("swordfish").is_none() && h.query_by_label_contains("password=sword\n").is_none());
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}live-command.png")).unwrap();
    }
    click(&mut h, "cargo test");
    h.get_by_label("Its last lines");
    h.get_by_label_contains("line 0\n");
    tell(&mut h, step(0, "Run a command", "cargo test", ToolStatus::Done));
    tell(&mut h, Event::Output { item: "t0".into(), text: "12 passed".into() });
    h.get_by_label("It worked. The end of what it said");
    h.get_by_label("12 passed");

    // One that fails without telling why in its own row keeps what it said so far.
    tell(&mut h, step(1, "Run a command", "cargo run", ToolStatus::Running));
    tell(&mut h, Event::Saying { item: "t1".into(), text: "no port\n".into(), all: true });
    tell(&mut h, step(1, "Run a command", "cargo run", ToolStatus::Failed));
    click(&mut h, "cargo run");
    h.get_by_label("It failed. The end of what it said");
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}command-ended.png")).unwrap();
    }
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });

    // It is still there after a restart, once it is opened.
    let a = app(&mut h);
    let again = vriksh_app::tab::Tab::open(&a.store, a.tabs[0].chat.clone());
    assert!(again.messages.iter().all(|m| m.inside.said.text().is_empty()));
    a.tabs[0] = again;
    h.run_steps(5);
    click(&mut h, "Ran 2 commands, 1 failed");
    click(&mut h, "cargo test");
    h.get_by_label("12 passed");
    click(&mut h, "cargo run");
    h.get_by_label("no port");
}

#[test]
fn a_helper_shows_what_it_does_below_the_step_that_started_it() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Find the fault".into());
    let of = |of: usize, event: Event| Event::Within { step: format!("t{of}"), event: Box::new(event) };
    tell(&mut h, step(0, "Start a helper", "Look at the server", ToolStatus::Running));
    tell(&mut h, step(1, "Start a helper", "Look at the window", ToolStatus::Running));
    tell(&mut h, of(0, step(10, "Read a file", "server.rs", ToolStatus::Done)));
    tell(&mut h, of(1, step(11, "Read a file", "window.rs", ToolStatus::Done)));
    tell(&mut h, of(0, step(12, "Run a command", "curl --password swordfish", ToolStatus::Running)));
    assert_eq!(app(&mut h).tabs[0].messages.len(), 3, "the chat itself has only the two steps");
    let closed = app(&mut h).tabs[0].messages.iter().map(|m| m.text.clone()).collect::<String>();
    assert!(!closed.contains("server.rs"));
    click(&mut h, "Running commands");
    h.get_by_label("curl --password [hidden: 9 characters]");
    h.get_by_label("window.rs");
    assert!(h.query_by_label("server.rs").is_none(), "only what it does now");
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}helpers.png")).unwrap();
    }
    click(&mut h, "Start a helper Look at the server");
    h.get_by_label("server.rs");
    tell(&mut h, step(0, "Start a helper", "Look at the server", ToolStatus::Done));
    tell(&mut h, of(0, Event::Message { item: "answer".into(), text: "The port is wrong.".into() }));
    h.get_by_label("The port is wrong.");
    // The end of the turn ends all that still ran.
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    assert!(app(&mut h).tabs[0].messages.iter().all(|m| m.inside.did.iter().all(|did| !did.running)));
    let a = app(&mut h);
    let mut again = vriksh_app::tab::Tab::open(&a.store, a.tabs[0].chat.clone());
    again.look_inside(&a.store, 1);
    let words: Vec<_> = again.messages[1].inside.did.iter().map(|did| did.about.as_str()).collect();
    assert_eq!(words, ["server.rs", "curl --password [hidden: 9 characters]", "The port is wrong."]);
    assert!(again.messages[1].inside.did[1].failed, "it never ended");
}

#[test]
fn a_command_that_codex_leaves_running_stays_one_step() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    for (says, ends) in [("grown", ToolStatus::Done), ("", ToolStatus::Failed)] {
        let a = app(&mut h);
        a.tabs[0].chat.agent = AgentKind::Codex;
        a.tabs[0].sent(&a.store, "Let it grow".into());
        tell(&mut h, step(0, "Run a command", "grow --slowly", ToolStatus::Running));
        tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        let last = |a: &mut VrikshApp| {
            let steps: Vec<_> = a.tabs[0].messages.iter().filter(|m| m.is_step()).collect();
            (steps.len(), steps.last().unwrap().status, steps.last().unwrap().id.unwrap())
        };
        let (count, status, id) = last(app(&mut h));
        assert_eq!(status, Some(ToolStatus::Done), "it did not fail");
        // The user goes on, and the command ends in the middle of that.
        let a = app(&mut h);
        a.tabs[0].sent(&a.store, "Tell me more".into());
        tell(&mut h, step(0, "Run a command", "grow --slowly", ends));
        tell(&mut h, Event::Output { item: "t0".into(), text: says.into() });
        assert_eq!(last(app(&mut h)), (count, Some(ends), id));
        let a = app(&mut h);
        assert_eq!(a.store.output(id).unwrap().unwrap_or_default(), says);
        assert_eq!(a.store.failed_steps(a.tabs[0].chat.id).unwrap().contains(&id), ends == ToolStatus::Failed);
        tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    }
}
