#![cfg(windows)]
//! Several agents side by side on one job, in the real window code, with stand-ins for the agents and made-up folders.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::AgentKind;
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

/// With one account of Claude Code, or with every kind of agent.
fn open(folder: &Path, all: bool, size: [f32; 2]) -> Window {
    let data = folder.join("data");
    fs::create_dir_all(&data).unwrap();
    let mut ready = false;
    let mut h = Harness::builder().with_size(size).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(PathBuf::from(env!("CARGO_BIN_EXE_fake-agent")));
            let codex = all.then(|| PathBuf::from(env!("CARGO_BIN_EXE_fake-codex")));
            let programs = Programs { claude, codex, data: Some(data.clone()), ..Programs::default() };
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                let store = Store::open(&chats).unwrap();
                if store.accounts.is_empty() && all {
                    store.add_first_five().unwrap();
                } else if store.accounts.is_empty() {
                    store.add_account(AgentKind::Claude, false, None, false).unwrap();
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

fn garden(folder: &Path) -> PathBuf {
    let garden = folder.join("garden");
    fs::create_dir_all(garden.join("beds")).unwrap();
    for (name, text) in [("roses.txt", "red\n"), ("oaks.txt", "tall\n"), ("beds/weeds.txt", "many\n"), ("notes.txt", "first\nsecond\n")] {
        fs::write(garden.join(name), text).unwrap();
    }
    garden
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done(h.state().as_ref().unwrap()) {
        let problems: Vec<_> = h.state().as_ref().unwrap().tabs.iter().map(|t| (&t.problem, t.busy, t.messages.last().map(|m| &m.text))).collect();
        assert!(Instant::now() < end, "waited too long: {what} {problems:?}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(4);
}

fn see(h: &mut Window, label: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    while h.query_all_by_label(label).next().is_none() {
        assert!(Instant::now() < end, "never saw: {label}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(h: &mut Window, label: &str) {
    see(h, label);
    h.query_all_by_label(label).last().unwrap().click_accesskit();
    h.run_steps(20);
}

fn shot(h: &mut Window, name: &str) {
    if let Ok(to) = std::env::var("SHOTS") {
        h.run_steps(3);
        h.render().unwrap().save(format!("{to}job-{name}.png")).unwrap();
    }
}

fn text(at: &Path, name: &str) -> Option<String> {
    fs::read_to_string(at.join(name)).ok().map(|text| text.trim_end().to_owned())
}

fn begin(h: &mut Window, garden: &Path) {
    app(h).choose_folder(garden);
    app(h).tabs[0].draft = "put roses.txt=red".into();
    h.run_steps(4);
    click(h, "Add");
    click(h, "Several agents on one job");
    assert_eq!(app(h).tabs.len(), 2);
    assert!(app(h).tabs.iter().all(|t| t.in_job && t.draft.is_empty() && t.mode().label == "Edit freely"));
}

fn idle(a: &VrikshApp) -> bool {
    a.tabs.iter().all(|t| t.copy.is_some() && !t.busy && t.answered())
}

#[test]
fn a_goal_retries_the_last_step_after_a_real_check_fails() {
    let folder = tempfile::tempdir().unwrap();
    let project = garden(folder.path());
    let mut h = open(folder.path(), false, [1280., 820.]);
    app(&mut h).choose_folder(&project);
    let steps = "Plan the garden\nPrepare the garden";
    app(&mut h).tabs[0].draft = steps.into();
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::K);
    h.run_steps(5);
    h.event(egui::Event::Text("Scheduled jobs".into()));
    h.run_steps(6);
    click(&mut h, "Scheduled jobs");
    shot(&mut h, "schedule-empty");
    click(&mut h, "New job");
    shot(&mut h, "schedule-form");
    let command = "if (!(Test-Path first-check.txt)) { Set-Content first-check.txt sample; exit 7 } else { exit 0 }";
    let check = h.get_by_role_and_label(egui::Role::TextInput, "Goal check command");
    check.focus();
    check.type_text(command);
    h.run_steps(5);
    click(&mut h, "Run this command in the project with my Windows permissions.");
    shot(&mut h, "schedule-goal");
    click(&mut h, "Start job");
    see(&mut h, "The check passed.");
    shot(&mut h, "schedule-passed");
    click(&mut h, "Open job chat");
    let a = app(&mut h);
    let requests: Vec<_> = a.tabs[1].messages.iter().filter(|msg| msg.role == Role::User).map(|msg| msg.text.as_str()).collect();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].contains("Plan the garden") && requests[1].contains("Prepare the garden"));
    assert!(requests[2].contains("Prepare the garden") && requests[2].contains("code 7"));
    assert_eq!(a.tabs[0].draft, steps);
    assert_eq!(a.tabs[1].chat.title, "Plan the garden");
    assert!(project.join("first-check.txt").is_file());
}

#[test]
fn two_agents_work_in_copies_and_the_user_takes_files_of_both() {
    let folder = tempfile::tempdir().unwrap();
    let garden = garden(folder.path());
    let mut h = open(folder.path(), false, [1180.0, 860.0]);
    begin(&mut h, &garden);
    shot(&mut h, "begin");
    // What stood in the message box is the task for all. Here each gets one of its own.
    click(&mut h, "Start all");
    wait(&mut h, "the task", idle);
    for (at, files) in [(0, "roses.txt=pink; oaks.txt=old; new.txt=one"), (1, "roses.txt=blue; notes.txt=first; beds/weeds.txt=")] {
        app(&mut h).tabs[at].draft = format!("put {files}");
    }
    let places: Vec<PathBuf> = app(&mut h).tabs.iter().map(|t| PathBuf::from(t.place())).collect();
    assert!(places[0] != places[1] && places.iter().all(|p| p.starts_with(folder.path().join("data/copies"))));
    click(&mut h, "Write to all");
    click(&mut h, "Send to all");
    wait(&mut h, "both", |a| idle(a) && a.tabs.iter().all(|t| t.messages.iter().filter(|m| m.role == Role::User).count() == 2));
    assert!(app(&mut h).snapshots.as_ref().unwrap().wait(Duration::from_secs(30)));
    shot(&mut h, "done");
    // Nothing has reached the project, not even its memory.
    assert_eq!([text(&garden, "roses.txt"), text(&garden, "new.txt"), text(&garden, "project.md")], [Some("red".into()), None, None]);
    assert_eq!([text(&places[0], "roses.txt"), text(&places[1], "roses.txt")], [Some("pink".into()), Some("blue".into())]);

    // The user changes a file meanwhile. That is told, and never chosen by itself.
    fs::write(garden.join("oaks.txt"), "mine\n").unwrap();
    click(&mut h, "Compare");
    click(&mut h, "All from Claude Code (1)");
    see(&mut h, "Take 2 files");
    click(&mut h, "Claude Code (2): +1 \u{2212}1");
    click(&mut h, "Claude Code (2): deletes it");
    click(&mut h, "roses.txt");
    see(&mut h, "+ blue");
    shot(&mut h, "compare");
    click(&mut h, "Take 3 files");
    see(&mut h, "Claude Code (2): in the project");
    let now = |name: &str| text(&garden, name);
    assert_eq!([now("roses.txt"), now("new.txt"), now("oaks.txt"), now("notes.txt"), now("beds/weeds.txt")], [Some("blue".into()), Some("one".into()), Some("mine".into()), Some("first\nsecond".into()), None]);
    // What both noted is true of the project now.
    let unsaved: Vec<_> = app(&mut h).tabs.iter().filter_map(|t| t.unsaved.clone()).collect();
    assert!(unsaved.is_empty(), "{unsaved:?}");
    let page = now("project.md").unwrap() + &now("context.md").unwrap_or_default();
    assert!(page.contains("new.txt=one was put") && page.contains("roses.txt=blue was put"), "{page}");
    // What is about a file that was left waits for it.
    assert!(!["oaks.txt=old was put", "roses.txt=pink was put", "notes.txt=first was put"].iter().any(|left| page.contains(left)), "{page}");
    shot(&mut h, "taken");

    // The conflict can be taken too, when the user says so, and every file can be undone in the chat it came from.
    h.get_all_by_label("Claude Code (1): +1 \u{2212}1").next().unwrap().click_accesskit();
    h.run_steps(5);
    click(&mut h, "Take 1 file");
    wait(&mut h, "the file", |a| a.tabs[0].messages.iter().filter(|m| m.text.contains("in the project now")).count() == 2);
    assert_eq!(now("oaks.txt").unwrap(), "old");
    assert!(now("context.md").unwrap().contains("oaks.txt=old was put"));
    click(&mut h, "Back to the agents");
    let a = app(&mut h);
    for tab in &mut a.tabs {
        for at in 0..tab.messages.len() {
            if tab.messages[at].text.contains("in the project now") {
                tab.turn_back(&a.store, at, None, true);
                assert_eq!(tab.problem, None);
            }
        }
    }
    assert_eq!([now("roses.txt"), now("new.txt"), now("oaks.txt"), now("beds/weeds.txt")], [Some("red".into()), None, Some("mine".into()), Some("many".into())]);
    // So the memory does not tell of them any more, and does again when they are put back.
    let told = || { let page = now("project.md").unwrap_or_default() + &now("context.md").unwrap_or_default(); ["new.txt=one was put", "roses.txt=blue was put", "oaks.txt=old was put"].map(|words| page.contains(words)) };
    assert_eq!(told(), [false; 3]);
    let a = app(&mut h);
    let first = a.tabs[0].messages.iter().position(|m| m.text.contains("in the project now")).unwrap();
    a.tabs[0].turn_back(&a.store, first, None, false);
    assert_eq!(told(), [true, false, false], "only what this one brought");
    a.tabs[0].turn_back(&a.store, first, None, true);
    assert_eq!(told(), [false; 3]);

    // The end: one chat goes on in the project, asks first again, and the copies are gone.
    click(&mut h, "End job");
    click(&mut h, "End job");
    let a = app(&mut h);
    assert_eq!((a.tabs.len(), a.tabs[0].in_job, a.tabs[0].mode().label), (1, false, "Ask first"));
    assert_eq!(PathBuf::from(a.tabs[0].place()), garden);
    assert_eq!(a.store.jobs().unwrap().len(), 0);
    let end = Instant::now() + Duration::from_secs(20);
    while places.iter().any(|p| p.exists()) {
        assert!(Instant::now() < end, "the copies are still there");
        std::thread::sleep(Duration::from_millis(50));
    }
    app(&mut h).tabs[0].draft = "args".into();
    h.run_steps(3);
    click(&mut h, "Send");
    // It is started in the project and knows what became of its copy.
    let is_brief = |text: &str| text.contains("--permission-mode");
    wait(&mut h, "the next answer", |a| !a.tabs[0].busy && a.tabs[0].messages.iter().any(|m| is_brief(&m.text)));
    let given = &app(&mut h).tabs[0].messages.iter().find(|m| is_brief(&m.text)).unwrap().text;
    assert!(given.contains("That copy is deleted") && !given.contains("at the same time"), "{given}");
}

#[test]
fn a_job_is_there_after_a_restart_and_a_normal_chat_knows_nothing_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let garden = garden(folder.path());
    let mut h = open(folder.path(), false, [1180.0, 860.0]);
    begin(&mut h, &garden);
    app(&mut h).tabs[1].draft = "put roses.txt=blue".into();
    click(&mut h, "Start all");
    wait(&mut h, "both", idle);
    let place = app(&mut h).tabs[1].place();
    assert!(app(&mut h).snapshots.as_ref().unwrap().wait(Duration::from_secs(30)));
    drop(h);
    let mut h = open(folder.path(), false, [1180.0, 860.0]);
    assert!(app(&mut h).tabs.len() == 2 && app(&mut h).tabs[1].place() == place);
    see(&mut h, "Compare");
    // One closed column comes back with the other.
    let (first, second) = (app(&mut h).tabs[0].chat.id, app(&mut h).tabs[1].chat.id);
    h.get_all_by_label("Close this column").last().unwrap().click_accesskit();
    h.run_steps(10);
    assert_eq!(app(&mut h).tabs.iter().map(|t| t.chat.id).collect::<Vec<_>>(), [first]);
    assert!(Path::new(&place).exists());
    h.get_all_by_label("Close this column").last().unwrap().click_accesskit();
    h.run_steps(10);
    let a = app(&mut h);
    assert!(a.tabs.len() == 1 && !a.tabs[0].in_job && a.tabs[0].mode().label == "Ask first");
    assert!(h.query_by_label("Compare").is_none());
    let title = app(&mut h).store.chat(second).unwrap().unwrap().title;
    click(&mut h, &title);
    assert_eq!(app(&mut h).tabs.iter().filter(|t| t.in_job).count(), 2);
    see(&mut h, "Compare");
}

/// Only for pictures: four agents, and both themes.
#[test]
fn four_fit_side_by_side() {
    let folder = tempfile::tempdir().unwrap();
    let garden = garden(folder.path());
    let mut h = open(folder.path(), true, [1640.0, 900.0]);
    begin(&mut h, &garden);
    click(&mut h, "Add agent");
    click(&mut h, "Add agent");
    assert_eq!(app(&mut h).tabs.len(), 4);
    assert!(h.query_by_label("Add agent").is_none());
    app(&mut h).tabs[2].draft = "only for this one".into();
    shot(&mut h, "four");
    app(&mut h).set_theme(vriksh_app::app::Theme::Light);
    h.run_steps(5);
    shot(&mut h, "four-light");
    h.set_size(egui::vec2(900.0, 640.0));
    h.run_steps(5);
    shot(&mut h, "small");
    // A task that was never sent is not lost with the job.
    app(&mut h).active = 0;
    click(&mut h, "End job");
    click(&mut h, "End job");
    let a = app(&mut h);
    assert_eq!((a.tabs.len(), a.tabs[0].draft.as_str(), a.tabs[0].in_job), (1, "put roses.txt=red", false));
}

/// An agent that is quick writes its files while the message of the user is still being saved.
#[test]
fn what_a_fast_agent_did_is_noted_also_when_saving_takes_long() {
    let folder = tempfile::tempdir().unwrap();
    let garden = garden(folder.path());
    let mut h = open(folder.path(), false, [1180.0, 860.0]);
    app(&mut h).choose_folder(&garden);
    let mut send = |text: &str| {
        app(&mut h).tabs[0].draft = text.into();
        h.run_steps(3);
        h.get_by_role(egui::Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        wait(&mut h, text, |a| !a.tabs[0].busy && a.tabs[0].answered());
    };
    send("say hello");
    // Each message takes about half a second to save.
    let chats = rusqlite::Connection::open(folder.path().join("data/chats.db")).unwrap();
    chats.execute_batch("CREATE TABLE slow AS WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n LIMIT 6000) SELECT i FROM n;
        CREATE TRIGGER slowly BEFORE INSERT ON messages BEGIN SELECT count(*) FROM slow a, slow b WHERE a.i + b.i > 0; END;").unwrap();
    send("put roses.txt=blue");
    let notes = text(&garden, "context.md").unwrap_or_default();
    assert!(notes.contains("roses.txt=blue was put"), "{notes}");
}
