#![cfg(windows)]
//! The first start and the window that connects an agent, with stand-in agents. Nothing is loaded from the internet.

use vriksh_app::app::{add::dead_here, VrikshApp};
use vriksh_app::install::{self, Progress, Source};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use sha2::{Digest, Sha256, Sha512};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-agent");

fn open(data: &Path, programs: Programs) -> Window {
    let data = data.to_owned();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { data: Some(data.clone()), ..programs.clone() };
            app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &data.join("chats.db"), programs, Default::default()).unwrap()).draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

fn all() -> Programs {
    Programs { claude: Some(FAKE.into()), codex: Some(env!("CARGO_BIN_EXE_fake-codex").into()), opencode: Some(FAKE.into()), grok: Some(env!("CARGO_BIN_EXE_fake-grok").into()), ..Programs::default() }
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Waits until something can be read in the window.
fn see(h: &mut Window, words: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while h.query_all_by_label_contains(words).next().is_none() {
        assert!(Instant::now() < end, "waited too long for “{words}”");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn gone(h: &Window, label: &str) -> bool {
    h.query_all_by_label_contains(label).next().is_none()
}

fn names(h: &mut Window) -> Vec<(String, String)> {
    app(h).store.accounts.all().into_iter().map(|a| (a.id, a.name)).collect()
}

fn source(kind: AgentKind, file: &Path, program: &'static str) -> Source {
    let bytes = fs::read(file).unwrap();
    let checksum = if kind == AgentKind::Codex { hex(&Sha512::digest(&bytes)) } else { hex(&Sha256::digest(&bytes)) };
    let url = format!("file:///{}", file.display().to_string().replace('\\', "/"));
    Source { kind: Some(kind), maker: "Nobody", place: "this test", version: "0.0.0".into(), url, size: bytes.len() as u64, checksum, program }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A stand-in as a maker would publish it.
fn published(folder: &Path) -> PathBuf {
    let file = folder.join("published.exe");
    fs::copy(FAKE, &file).unwrap();
    file
}

#[test]
fn a_new_pc_shows_what_was_found_and_nothing_is_connected_by_itself() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), Programs { claude: Some(FAKE.into()), ..Programs::default() });
    see(&mut h, "Connect your first agent");
    h.get_by_label("Claude Code found");
    assert!(gone(&h, "Codex found") && gone(&h, "OpenCode found"));
    assert!(app(&mut h).tabs.is_empty() && app(&mut h).store.accounts.is_empty() && app(&mut h).known.is_empty());
    // A new chat needs an agent first.
    click(&mut h, "New chat");
    h.get_by_label("Cancel");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    see(&mut h, "Connect your first agent");
    assert!(names(&mut h).is_empty());
}

#[test]
fn with_no_program_at_all_the_window_says_so() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), Programs::default());
    see(&mut h, "No agent was found on this PC");
    click(&mut h, "Add agent");
    click(&mut h, "Codex");
    // Without a source there is nothing to press.
    see(&mut h, "Codex was not found on this PC");
    assert!(gone(&h, "Download and install"));
}

/// The list of everyone who used an earlier version.
#[test]
fn an_existing_list_never_sees_the_first_start() {
    let data = tempfile::tempdir().unwrap();
    vriksh_core::store::Store::open(&data.path().join("chats.db")).unwrap().add_first_five().unwrap();
    let mut h = open(data.path(), all());
    assert!(gone(&h, "Connect your first agent"));
    assert_eq!(app(&mut h).tabs.len(), 1);
}

#[test]
fn the_first_agent_uses_the_sign_in_that_is_there() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), all());
    click(&mut h, "Add Claude Code");
    click(&mut h, "Continue");
    see(&mut h, "Signed in as usual@example.invalid");
    click(&mut h, "Continue");
    see(&mut h, "Give it a name");
    click(&mut h, "Save");
    see(&mut h, "Claude Code is ready");
    h.get_by_label("usual@example.invalid");
    // Nothing was sent to a model to find this out. The test message is up to the user.
    h.get_by_label_contains("This uses a little of the account's limit");
    click(&mut h, "Send a test message");
    see(&mut h, "It answered. All is well.");
    click(&mut h, "Start a chat");
    assert_eq!(names(&mut h), [("claude-1".into(), "Claude Code".into())]);
    let a = app(&mut h);
    assert!(a.tabs.len() == 1 && a.tabs[0].chat.account == "claude-1" && !a.tabs[0].started());
    assert!(!data.path().join("accounts").exists(), "the usual sign-in has no folder here");
    assert_eq!(a.store.chats().unwrap().len(), 1, "the test message is no chat");
}

#[test]
fn more_accounts_of_one_kind_sign_in_apart() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), all());
    let own = |id: &str| data.path().join("accounts").join(id);
    let sign_in = |h: &mut Window, folder: PathBuf, email: &str| {
        see(h, "opens its own sign-in");
        click(h, "Sign in");
        fs::write(folder.join("new.txt"), email).unwrap();
        fs::rename(folder.join("new.txt"), folder.join("finish.txt")).unwrap();
    };
    // Four Codex accounts, the first with the usual sign-in.
    for n in 1..=4 {
        app(&mut h);
        if n == 1 { click(&mut h, "Add Codex"); } else { add(&mut h, "Codex"); }
        if n > 1 {
            h.get_by_label_contains("uses the usual Codex sign-in of this PC");
        }
        click(&mut h, "Continue");
        let folder = if n == 1 { data.path().join("sign-in/usual") } else { own(&format!("codex-{n}")) };
        sign_in(&mut h, folder, &format!("{}@example.invalid", if n == 4 { 3 } else { n }));
        see(&mut h, "Signed in as");
        assert_eq!(gone(&h, "is signed in as the same account"), n != 4);
        click(&mut h, "Continue");
        click(&mut h, "Save");
        click(&mut h, "Done");
    }
    let wanted = ["Codex", "Codex 2", "Codex 3", "Codex 4"].iter().enumerate().map(|(n, name)| (format!("codex-{}", n + 1), (*name).to_owned()));
    assert_eq!(names(&mut h), wanted.collect::<Vec<_>>());

    // A second Claude Code and a second OpenCode.
    for (name, id) in [("Claude Code", "claude"), ("OpenCode", "opencode")] {
        add(&mut h, name);
        click(&mut h, "Continue");
        click_when(&mut h, "Continue");
        click(&mut h, "Save");
        click(&mut h, "Done");
        add(&mut h, name);
        click(&mut h, "Continue");
        sign_in(&mut h, own(&format!("{id}-2")), "studio@example.invalid");
        see(&mut h, if id == "claude" { "Signed in as studio@example.invalid" } else { "1 provider signed in" });
        click(&mut h, "Continue");
        click(&mut h, "Save");
        click(&mut h, "Done");
        assert!(own(&format!("{id}-2")).join("account.txt").exists());
    }
    assert_eq!(names(&mut h).len(), 8);
}

fn add(h: &mut Window, kind: &str) {
    click(h, "Accounts");
    click(h, "Add agent");
    click(h, kind);
}

fn click_when(h: &mut Window, label: &str) {
    see(h, label);
    click(h, label);
}

#[test]
fn a_missing_agent_is_loaded_only_after_a_click() {
    let data = tempfile::tempdir().unwrap();
    let there = tempfile::tempdir().unwrap();
    let sources = vec![source(AgentKind::Claude, &published(there.path()), "claude.exe")];
    let mut h = open(data.path(), Programs { sources, ..Programs::default() });
    click(&mut h, "Add agent");
    click(&mut h, "Claude Code");
    see(&mut h, "Get Claude Code");
    for words in ["Nobody, this test", "0.0.0, the one", " MB to download", "It goes into Vriksh's own folder"] {
        h.get_by_label_contains(words);
    }
    assert!(!data.path().join("programs").exists(), "nothing happens before the click");
    click(&mut h, "Download and install");
    see(&mut h, "The usual sign-in of this PC");
    let program = data.path().join("programs/claude-0.0.0/claude.exe");
    assert!(program.is_file());
    click(&mut h, "Continue");
    see(&mut h, "Signed in as usual@example.invalid");
    // Finishing later keeps it on the list.
    assert_eq!(names(&mut h).len(), 1);
    assert_eq!(fs::read_dir(data.path().join("programs")).unwrap().count(), 1, "nothing else is left");
}

#[test]
fn only_the_published_file_is_used() {
    let data = tempfile::tempdir().unwrap();
    let there = tempfile::tempdir().unwrap();
    let good = source(AgentKind::Claude, &published(there.path()), "claude.exe");
    let is_empty = || fs::read_dir(install::folder(data.path())).unwrap().count() == 0;
    let get = |source: &Source| install::get(source, data.path(), &Progress::default());

    let other = Source { checksum: "0".repeat(64), ..good.clone() };
    assert!(get(&other).unwrap_err().contains("not the file that Nobody published") && is_empty());
    let large = Source { size: 10, ..good.clone() };
    assert!(get(&large).is_err() && is_empty());
    let version = Source { version: "9.9.9".into(), ..good.clone() };
    assert!(get(&version).unwrap_err().contains("version 0.0.0 and not 9.9.9") && is_empty());
    let nowhere = Source { url: good.url.replace("published", "missing"), ..good.clone() };
    assert!(get(&nowhere).unwrap_err().contains("did not finish") && is_empty());
    let stopped = Progress::default();
    stopped.stop.store(true, Ordering::Relaxed);
    assert!(install::get(&good, data.path(), &stopped).unwrap_err().is_empty() && is_empty());

    let program = get(&good).unwrap();
    assert!(program.is_file() && install::installed(&good, data.path()) == Some(program));

    // As OpenAI and OpenCode publish theirs: packed, with the program further inside.
    let packed = there.path().join("package/bin");
    fs::create_dir_all(&packed).unwrap();
    fs::copy(FAKE, packed.join("codex.exe")).unwrap();
    for (kind, name) in [(AgentKind::Codex, "codex.tgz"), (AgentKind::OpenCode, "opencode.zip")] {
        let file = there.path().join(name);
        let tar = std::process::Command::new("C:/Windows/System32/tar.exe").arg("-a").arg("-cf").arg(&file).arg("-C").arg(there.path()).arg("package").status();
        // The program cannot tell a .tgz by its name.
        assert!(tar.unwrap().success());
        let program = get(&source(kind, &file, "package/bin/codex.exe")).unwrap();
        assert!(program.is_file(), "{}", program.display());
    }
}

/// The real sources, as they are written down. Nothing is loaded.
#[test]
fn the_makers_own_files_are_used_over_an_encrypted_connection() {
    let sources = install::sources();
    for kind in AgentKind::ALL {
        let source = sources.iter().find(|s| s.kind == Some(kind)).unwrap();
        assert!(source.url.starts_with("https://") && source.url.contains(&source.version));
        assert!([64, 128].contains(&source.checksum.len()) && source.checksum.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(source.version, vriksh_app::programs::tested(kind));
    }
}

#[test]
fn a_name_must_be_new_and_short() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), all());
    app(&mut h).store.add_account(AgentKind::Codex, false, None, true).unwrap();
    click(&mut h, "Add OpenCode");
    click(&mut h, "Continue");
    click_when(&mut h, "Continue");
    for (typed, says) in [("codex", "Another agent has this name."), ("  ", "Type a name.")] {
        type_name(&mut h, typed);
        see(&mut h, says);
    }
    type_name(&mut h, "Night shift");
    click(&mut h, "Save");
    see(&mut h, "Night shift is ready");
}

fn type_name(h: &mut Window, name: &str) {
    h.get_by_label("Name").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Name").type_text(name);
    h.run_steps(3);
}

#[test]
fn an_address_on_this_pc_is_only_dead_when_nothing_answers() {
    let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = there.local_addr().unwrap().port();
    assert!(!dead_here(&format!("http://127.0.0.1:{port}")) && !dead_here(&format!("http://localhost:{port}/v1")));
    drop(there);
    assert!(dead_here(&format!("http://127.0.0.1:{port}")));
    assert!(!dead_here("https://gateway.example.com") && !dead_here(""));
}

#[test]
fn grok_build_is_found_under_its_old_name_and_works_in_a_chat() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path(), all());
    let answered = |h: &mut Window, text: &str, words: &str| {
        app(h).tabs[0].draft = text.into();
        h.run_steps(3);
        h.get_by_role(egui::Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        see(h, words);
    };
    // The usual sign-in first, then one of its own.
    for n in 1..=2 {
        if n == 1 { click(&mut h, "Add agent"); } else { click(&mut h, "Accounts"); click(&mut h, "Add agent"); }
        click(&mut h, "Grok Build (formerly Cursor)");
        see(&mut h, "It has no sandbox on Windows");
        click(&mut h, "Continue");
        if n == 2 {
            see(&mut h, "opens its own sign-in");
            let own = data.path().join("accounts/grok-2");
            assert!(fs::read_to_string(own.join("config.toml")).unwrap().contains("imported = true"));
            click(&mut h, "Sign in");
            fs::write(own.join("finish.txt"), "studio@example.invalid").unwrap();
        }
        see(&mut h, "Signed in");
        click(&mut h, "Continue");
        click(&mut h, "Save");
        click(&mut h, if n == 1 { "Start a chat" } else { "Done" });
    }
    // The chat of the first one is still open.
    assert_eq!(names(&mut h), [("grok-1".into(), "Grok Build".into()), ("grok-2".into(), "Grok Build 2".into())]);
    let project = data.path().join("project");
    fs::create_dir_all(&project).unwrap();
    app(&mut h).tabs[0].chat.project = project.display().to_string();
    answered(&mut h, "hello", "did hello with grok-a low in default, all allowed: false, rules: true");
    answered(&mut h, "write", "del a.txt");
    click(&mut h, "Allow");
    see(&mut h, "allow-once");
    answered(&mut h, "question", "Which colour?");
    click(&mut h, "Blue");
    click(&mut h, "Send answer");
    see(&mut h, "accepted");
    answered(&mut h, "limit", "You have used up the free Grok Build limit for now.");
    see(&mut h, "Grok Build has reached its limit");
    assert_eq!(app(&mut h).tabs[0].chat.account, "grok-1", "it never switches by itself");
    // An older version does not know the kind. It must leave the chat alone.
    let db = rusqlite::Connection::open(data.path().join("chats.db")).unwrap();
    let kind: String = db.query_row("SELECT agent FROM chats", [], |row| row.get(0)).unwrap();
    assert_eq!(kind, "grok:added");
    // Any word that the real program does not know would be a prompt.
    assert!(!Path::new(env!("CARGO_BIN_EXE_fake-grok")).with_extension("prompted").exists());
}
