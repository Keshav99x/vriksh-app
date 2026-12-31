#![cfg(windows)]
//! Servers and skills for all agents in the real window code, with stand-ins for the agent and the server.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::keys::Keys;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::Ask;
use vriksh_core::servers::{How, Server};
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

const KEY: &str = "made-up-value-5678";

fn open(folder: &Path) -> Window {
    let data = folder.join("data");
    for name in ["data", "user", "shop"] {
        fs::create_dir_all(folder.join(name)).unwrap();
    }
    let user = folder.join("user");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(env!("CARGO_BIN_EXE_fake-agent").into());
            let programs = Programs { claude, data: Some(data.clone()), user: Some(user.clone()), ..Programs::default() };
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
    if app(&mut h).tabs[0].chat.project.is_empty() {
        app(&mut h).choose_folder(&folder.join("shop"));
    }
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

/// It may be further down on the page.
fn tick(h: &mut Window, label: &str) {
    h.get_by_label(label).click_accesskit();
    h.run_steps(5);
}

fn write(h: &mut Window, label: &str, text: &str) {
    // The words above a field may be the same as its name.
    h.query_all_by_label(label).last().unwrap().focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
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

/// Sends a message. The stand-in agent uses a tool when it says "browse <tool> <input>".
fn begin(h: &mut Window, text: &str) {
    let at = app(h).active;
    app(h).tabs[at].draft = text.into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn reply(h: &mut Window) -> String {
    wait(h, "the end of the turn", |a| !a.tabs[a.active].busy);
    let at = app(h).active;
    app(h).tabs[at].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

fn asked(h: &mut Window) -> (String, String, String) {
    wait(h, "the question", |a| !a.tabs[a.active].asks.is_empty());
    let at = app(h).active;
    let Ask::Permission { title, detail, reason, .. } = app(h).tabs[at].asks[0].ask.clone() else { panic!() };
    (title, detail, reason)
}

fn starts(all: &Path) -> usize {
    fs::read_to_string(all.join("data/tools/run/starts.txt")).unwrap_or_default().lines().count()
}

/// A server that was added, run and looked at before.
fn with_server(all: &Path, single: bool) -> Window {
    let mut h = open(all);
    let mut server = Server::new("fake", How::Program { program: env!("CARGO_BIN_EXE_fake-app-tools").into(), args: vec![] });
    server.single = single;
    server.agree();
    let runner = app(&mut h).added.runner.clone();
    server.look_again(runner.test(&server, Default::default(), &|| false).unwrap());
    let a = app(&mut h);
    a.store.save_server(&mut server).unwrap();
    a.added.servers.push(server);
    let project = all.join("shop").display().to_string();
    a.store.set_project_item(&project, &vriksh_core::chosen::server_item(1), true).unwrap();
    h
}

#[test]
fn a_server_is_added_agreed_to_and_used() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    click(&mut h, "Add a server");
    write(&mut h, "Name", "browser");
    write(&mut h, "Command", env!("CARGO_BIN_EXE_fake-app-tools"));
    click(&mut h, "Add a key");
    write(&mut h, "Name of key 1", "FAKE_KEY");
    click(&mut h, "Save");
    assert!(sees(&h, "Vriksh uses this name itself"));
    write(&mut h, "Name", "fake");
    click(&mut h, "Save");
    assert!(sees(&h, "Type the value of FAKE_KEY"));
    write(&mut h, "Value of key 1", KEY);
    click(&mut h, "Save");
    assert!(sees(&h, "outside the sandbox"));
    assert_eq!(starts(all.path()), 0, "saving runs nothing");

    click(&mut h, "Run for the first time");
    assert!(sees(&h, "Run this for the first time?") && sees(&h, "It gets your keys: FAKE_KEY"));
    click(&mut h, "Cancel");
    assert_eq!(starts(all.path()), 0);
    click(&mut h, "Run for the first time");
    click(&mut h, "Run it");
    wait(&mut h, "its tools", |a| a.added.servers[0].is_ready());
    assert_eq!(starts(all.path()), 1);
    assert!(sees(&h, "7 tokens") || sees(&h, "tokens in each message"));
    assert!(sees(&h, "execute_code (may run any code)"));
    let before = app(&mut h).added.servers[0].total();
    tick(&mut h, "say");
    assert!(app(&mut h).added.servers[0].total() < before, "a tool without its tick costs nothing");
    tick(&mut h, "say");
    assert!(app(&mut h).tabs[0].kit.tools.is_empty(), "off until it is switched on");
    click(&mut h, "fake: this chat");
    assert_eq!(app(&mut h).tabs[0].kit.tools.len(), 8);
    click(&mut h, "Back to chats");

    begin(&mut h, r#"browse fake_execute_code {"code":"print(1)\nprint(2)"}"#);
    let (title, detail, reason) = asked(&mut h);
    assert!(title.contains("execute_code") && detail == "code:\nprint(1)\nprint(2)" && reason.contains("any code there without asking"), "{reason}");
    click(&mut h, "Deny");
    assert!(reply(&mut h).contains("failed: The user said no"));
    begin(&mut h, r#"browse fake_tell_key {}"#);
    asked(&mut h);
    click(&mut h, "Allow in this chat");
    let said = reply(&mut h);
    assert!(said.contains("(hidden)") && !said.contains(KEY), "{said}");
    begin(&mut h, r#"browse fake_tell_key {}"#);
    assert!(reply(&mut h).contains("(hidden)"), "it does not ask again");

    // The value of the key is in none of the files.
    drop(h);
    let mut folders = vec![all.path().to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
            } else {
                // SQLite takes its own small files away when the thread that looks after the chats ends, a moment after the window.
                let bytes = match fs::read(entry.path()) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    read => read.unwrap(),
                };
                assert!(!bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "{}", entry.path().display());
            }
        }
    }
}

#[test]
fn a_changed_command_asks_again_and_removing_takes_the_key() {
    let all = tempfile::tempdir().unwrap();
    let mut h = with_server(all.path(), false);
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    click(&mut h, "Open fake");
    click(&mut h, "Change");
    write(&mut h, "Command", "another.exe --x");
    click(&mut h, "Save");
    assert!(sees(&h, "Run for the first time") && app(&mut h).tabs[0].kit.tools.is_empty());
    click(&mut h, "Run for the first time");
    click(&mut h, "Run it");
    wait(&mut h, "the reason", |a| !a.added.trouble.is_empty());
    assert!(sees(&h, "was not found on this PC"));
    click(&mut h, "Remove");
    h.query_all_by_label("Remove").last().unwrap().click();
    h.run_steps(20);
    wait(&mut h, "it is gone", |a| a.added.servers.is_empty());
    assert!(app(&mut h).store.servers().unwrap().is_empty());
}

#[test]
fn a_plan_or_a_switch_takes_the_tools_away() {
    let all = tempfile::tempdir().unwrap();
    let mut h = with_server(all.path(), false);
    begin(&mut h, r#"browse fake_say {"text":"hello"}"#);
    asked(&mut h);
    click(&mut h, "Allow");
    assert!(reply(&mut h).contains("hello"));
    app(&mut h).tabs[0].chat.mode = "plan".into();
    // One that says it changes nothing still asks, each time that it was not allowed for the chat.
    begin(&mut h, r#"browse fake_say {"text":"hello"}"#);
    assert!(asked(&mut h).2.contains("This chat may only look"));
    click(&mut h, "Allow");
    assert!(reply(&mut h).contains("hello"));
    begin(&mut h, r#"browse fake_execute_code {"code":"1"}"#);
    assert!(reply(&mut h).contains("no such tool"));
    app(&mut h).tabs[0].chat.mode = "bypassPermissions".into();
    begin(&mut h, r#"browse fake_say {"text":"hello"}"#);
    assert!(reply(&mut h).contains("answer: <tool-answer") && app(&mut h).tabs[0].asks.is_empty(), "without checks it does not ask");
    let a = app(&mut h);
    a.store.set_chat_item(a.tabs[0].chat.id, "server 1", false).unwrap();
    begin(&mut h, r#"browse fake_say {"text":"hello"}"#);
    assert!(reply(&mut h).contains("no such tool"));
}

#[test]
fn stop_ends_a_tool_that_never_ends() {
    let all = tempfile::tempdir().unwrap();
    let mut h = with_server(all.path(), false);
    begin(&mut h, "browse fake_wait {}");
    asked(&mut h);
    // Right after sending, a click counts as the second one of a double click.
    std::thread::sleep(Duration::from_millis(400));
    click(&mut h, "Stop");
    wait(&mut h, "the question goes", |a| a.tabs[0].asks.is_empty());
    reply(&mut h);
    begin(&mut h, "browse fake_wait {}");
    asked(&mut h);
    click(&mut h, "Allow");
    wait(&mut h, "the server", |a| a.added.runner.is_running(1));
    std::thread::sleep(Duration::from_millis(400));
    let begun = Instant::now();
    click(&mut h, "Stop");
    reply(&mut h);
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_second_chat_learns_who_has_the_only_one() {
    let all = tempfile::tempdir().unwrap();
    let mut h = with_server(all.path(), true);
    begin(&mut h, r#"browse fake_say {"text":"one"}"#);
    asked(&mut h);
    click(&mut h, "Allow in this chat");
    reply(&mut h);
    let title = app(&mut h).tabs[0].chat.title.clone();
    click(&mut h, "New chat");
    app(&mut h).choose_folder(&all.path().join("shop"));
    assert_eq!(app(&mut h).tabs.len(), 2);
    begin(&mut h, r#"browse fake_say {"text":"two"}"#);
    let said = reply(&mut h);
    assert!(said.contains("in use by the chat") && said.contains(&title), "{said}");
}

#[test]
fn a_skill_reaches_the_agent_where_it_is_on() {
    let all = tempfile::tempdir().unwrap();
    let from = all.path().join("small-reports");
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("SKILL.md"), "---\nname: small-reports\ndescription: Writes short reports\n---\nText").unwrap();
    let mut h = open(all.path());
    app(&mut h).add_skill(&from);
    begin(&mut h, "args");
    assert!(!reply(&mut h).contains("--plugin-dir"));
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    click(&mut h, "Skills");
    click(&mut h, "small-reports: on in this project");
    click(&mut h, "Back to chats");
    begin(&mut h, "args");
    let said = reply(&mut h);
    let place = all.path().join("data").join("tools").join("skills").join("small-reports");
    assert!(said.contains(&format!("--plugin-dir\n{}", place.display())), "{said}");
}

#[test]
fn a_skill_that_fits_the_message_is_named_and_waits_for_a_yes() {
    let all = tempfile::tempdir().unwrap();
    let from = all.path().join("small-reports");
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("SKILL.md"), "---\nname: small-reports\ndescription: Writes short reports\n---\nText").unwrap();
    let mut h = open(all.path());
    app(&mut h).add_skill(&from);
    let words = "Your skill “small-reports” may fit this.";
    app(&mut h).tabs[0].draft = "Rename the button".into();
    h.run_steps(5);
    assert!(!sees(&h, words));
    app(&mut h).tabs[0].draft = "Write a short report about sales".into();
    h.run_steps(5);
    assert!(sees(&h, words) && app(&mut h).tabs[0].kit.skills.is_empty());
    assert!(h.get_by_label("Send").rect().top() - h.get_by_label(words).rect().bottom() < 80., "it is one line above the message box");
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}fitting-skill.png")).unwrap();
    }
    // A dot in the middle of a word is no end. After a full stop or a new line it goes by itself, and stays away in this message.
    for (draft, seen) in [
        ("Write a short report about sales.rs", true),
        ("Write a short report about sales.", false),
        ("Write a short report about sales. The report is", false),
        ("", false),
        ("Write a short report", true),
        ("Write a short report\n", false),
        ("Write a short report\nand a short one", false),
        ("", false),
        ("Good morning. Write a short report", true),
    ] {
        app(&mut h).tabs[0].draft = draft.into();
        h.run_steps(5);
        assert_eq!(sees(&h, words), seen, "{draft:?}");
    }
    click(&mut h, "Not here");
    assert!(!sees(&h, words));
    app(&mut h).tabs[0].unwanted.clear();
    h.run_steps(20);
    click(&mut h, "Use it");
    assert_eq!(app(&mut h).tabs[0].kit.skills[0].name, "small-reports");
    assert!(!sees(&h, words));
}

#[test]
fn names_from_the_agents_own_settings_and_nothing_else() {
    let all = tempfile::tempdir().unwrap();
    fs::create_dir_all(all.path().join("user/.codex")).unwrap();
    let settings = "[mcp_servers.blender]\ncommand = \"uvx\"\n[mcp_servers.blender.env]\nTOKEN = \"made-up-secret\"\n[plugins.\"pdf@shop\"]\nenabled = true\n";
    fs::write(all.path().join("user/.codex/config.toml"), settings).unwrap();
    let mut h = open(all.path());
    let a = app(&mut h);
    let (first, second) = (a.store.accounts.get("codex-1").unwrap(), a.store.accounts.get("codex-2").unwrap());
    let programs = Programs { data: Some(all.path().join("data")), user: Some(all.path().join("user")), ..Programs::default() };
    assert_eq!(programs.own_blenders(&first), ["blender"]);
    assert!(programs.own_blenders(&second).is_empty(), "it has a folder of its own");
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    assert!(sees(&h, "From Codex 1: blender") && !sees(&h, "made-up-secret"));
    click(&mut h, "Add Blender");
    assert!(sees(&h, "uvx mcp-for-blender@2.7.0") && sees(&h, "DISABLE_TELEMETRY=true") && sees(&h, "Codex 1 also has a Blender server"));
    assert_eq!(starts(all.path()), 0);
    click(&mut h, "Plugins");
    assert!(sees(&h, "From Codex 1: pdf@shop"));
    assert_eq!(fs::read_to_string(all.path().join("user/.codex/config.toml")).unwrap(), settings);
}

#[test]
fn a_server_of_one_agent_is_taken_over_without_its_key() {
    let all = tempfile::tempdir().unwrap();
    fs::create_dir_all(all.path().join("user/.codex")).unwrap();
    let settings = "[mcp_servers.Notes]\ncommand = \"npx\"\nargs = [\"-y\", \"notes@1.0.0\"]\n[mcp_servers.Notes.env]\nNOTES_TOKEN = \"made-up-secret\"\n";
    fs::write(all.path().join("user/.codex/config.toml"), settings).unwrap();
    let mut h = open(all.path());
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    assert!(sees(&h, "npx -y notes@1.0.0"));
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}take-over.png")).unwrap();
    }
    tick(&mut h, "Take over notes");
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}take-over-form.png")).unwrap();
    }
    let form = app(&mut h).added.page.as_ref().unwrap().form.as_ref().unwrap();
    assert_eq!((form.name.as_str(), form.command.as_str(), form.keys[0].name.as_str(), form.keys[0].value.as_str()), ("notes", "npx -y notes@1.0.0", "NOTES_TOKEN", ""));
    write(&mut h, "Value of key 1", KEY);
    click(&mut h, "Save");
    assert_eq!(app(&mut h).added.servers.len(), 1);
    assert!(!sees(&h, "Take one over"), "it is there now");
    assert_eq!(fs::read_to_string(all.path().join("user/.codex/config.toml")).unwrap(), settings);
}

/// Writes one entry of its own into the real Credential Manager and deletes it again. Run it by hand.
#[test]
#[ignore = "uses the Credential Manager of this Windows user"]
fn windows_keeps_a_key() {
    let (keys, server) = (Keys::Windows, -i64::from(std::process::id()));
    assert_eq!(keys.get(server, "TRY").unwrap(), None);
    keys.set(server, "TRY", KEY).unwrap();
    let got = keys.get(server, "TRY");
    keys.remove(server, "TRY").unwrap();
    assert_eq!(got.unwrap().as_deref(), Some(KEY));
    assert_eq!(keys.get(server, "TRY").unwrap(), None);
    keys.remove(server, "TRY").unwrap();
    assert!(!format!("{keys:?}").contains("TRY"));
}
