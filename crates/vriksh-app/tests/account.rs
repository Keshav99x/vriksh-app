#![cfg(windows)]
//! Signing in and out, and a project that cannot be written to, in the real window code with a stand-in Codex.

use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::memory;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(data: &Path) -> Window {
    let data = data.to_owned();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { codex: Some(env!("CARGO_BIN_EXE_fake-codex").into()), claude: Some("nowhere/claude.exe".into()), opencode: Some("nowhere/opencode.exe".into()), data: Some(data.clone()), ..Programs::default() };
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&data.join("chats.db")).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &data.join("chats.db"), programs, Default::default()).unwrap()
            }).draw(ui);
        },
        None,
    );
    h.run_steps(4);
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

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn pick(h: &mut Window, agent: &str) {
    click(h, "Agent");
    if agent.starts_with("Codex") { click(h, "Codex"); }
    click(h, agent);
    let at = app(h).active;
    wait(h, "the account", move |a| a.tabs[at].account.is_some());
}

fn home(data: &Path, account: &str) -> PathBuf {
    data.join("accounts").join(account)
}

fn seen(folder: &Path) -> String {
    fs::read_to_string(folder.join("seen.txt")).unwrap_or_default()
}

fn sign_in(h: &mut Window, data: &Path, account: &str, email: &str) {
    let at = app(h).active;
    click(h, "Sign in");
    wait(h, "the page", move |a| a.tabs[at].sign_in_page.is_some());
    fs::write(home(data, account).join("finish.txt"), email).unwrap();
    wait(h, "the end of the sign-in", move |a| !a.tabs[at].signing_in);
}

fn choose_folder(h: &mut Window, project: &Path) {
    fs::create_dir_all(project).unwrap();
    let a = app(h);
    let at = a.active;
    a.tabs[at].chat.project = project.display().to_string();
}

fn submit(h: &mut Window) {
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn write(h: &mut Window, text: &str) {
    let a = app(h);
    let at = a.active;
    a.tabs[at].draft = text.into();
    h.run_steps(3);
    submit(h);
}

#[test]
fn signs_in_and_sends_a_standalone_chat() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    h.get_by_label("Codex 2 needs you to sign in");
    click(&mut h, "Sign in");
    wait(&mut h, "the page", |a| a.tabs[0].sign_in_page.is_some());
    h.get_by_label("Finish signing in in your browser");

    // The link can be taken to another browser.
    h.get_by_label("Copy link").click();
    let copied = (0..5).any(|_| {
        h.step();
        h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "https://example.invalid/sign-in/1"))
    });
    assert!(copied);

    // Starting again gives a new link, and the end of the old one is no news.
    click(&mut h, "Start again");
    wait(&mut h, "a new page", |a| a.tabs[0].sign_in_page.as_deref().is_some_and(|p| p.ends_with("/2")));
    assert!(app(&mut h).tabs[0].signing_in && app(&mut h).tabs[0].problem.is_none());
    fs::write(home(data.path(), "codex-2").join("finish.txt"), "two@example.invalid").unwrap();
    wait(&mut h, "the end of the sign-in", |a| !a.tabs[0].signing_in);
    assert_eq!(app(&mut h).tabs[0].account, Some((true, "two@example.invalid (plus)".into())));

    write(&mut h, "hello");
    wait(&mut h, "the standalone reply", |a| a.tabs[0].messages.iter().any(|m| m.text == "hi"));
    assert!(app(&mut h).tabs[0].chat.project.is_empty());
    let seen = seen(&home(data.path(), "codex-2"));
    assert!(seen.contains("thread/start") && seen.contains("turn/start"), "{seen}");
    // The link is not kept anywhere.
    drop(h);
    for file in ["chats.db", "chats.db-wal"] {
        let bytes = fs::read(data.path().join(file)).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&bytes).contains("example.invalid"));
    }
}

#[test]
fn a_folder_chosen_while_the_sign_in_waits_does_not_end_it() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    click(&mut h, "Sign in");
    wait(&mut h, "the page", |a| a.tabs[0].sign_in_page.is_some());
    choose_folder(&mut h, &data.path().join("project"));
    fs::write(home(data.path(), "codex-2").join("finish.txt"), "two@example.invalid").unwrap();
    wait(&mut h, "the chat in the folder", |a| a.tabs[0].begun.is_some());
    write(&mut h, "hello");
    wait(&mut h, "the reply", |a| !a.tabs[0].busy);
    assert!(app(&mut h).tabs[0].messages.iter().any(|m| m.text == "hi"));
}

#[test]
fn a_sign_in_can_fail_or_be_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 3");
    sign_in(&mut h, data.path(), "codex-3", "fail");
    assert_eq!(app(&mut h).tabs[0].problem.as_deref(), Some("The sign-in did not finish. The page was closed."));
    assert!(!app(&mut h).tabs[0].started());
    click(&mut h, "Sign in");
    wait(&mut h, "the page", |a| a.tabs[0].sign_in_page.is_some());
    click(&mut h, "Cancel sign-in");
    h.get_by_label("Codex 3 needs you to sign in");
    wait(&mut h, "the cancel", |_| seen(&home(data.path(), "codex-3")).contains("login/cancel"));
    h.run_steps(5);
    assert_eq!(app(&mut h).tabs[0].problem, None);
}

#[test]
fn a_wrong_account_is_easy_to_see_and_to_leave() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    sign_in(&mut h, data.path(), "codex-2", "same@example.invalid");
    click(&mut h, "New tab");
    pick(&mut h, "Codex 3");
    sign_in(&mut h, data.path(), "codex-3", "same@example.invalid");
    h.get_by_label("Codex 3 and Codex 2 are signed in as the same account, so they share its limits.");
    // A third chat with the same account learns of the sign-out too.
    click(&mut h, "New tab");
    wait(&mut h, "the third chat", |a| a.tabs[2].account.is_some());

    click(&mut h, "Accounts");
    click(&mut h, "Sign out of Codex 3");
    h.get_by_label("Sign out of this account?");
    click(&mut h, "Cancel");
    assert!(home(data.path(), "codex-3").join("account.txt").exists(), "nothing happens without a yes");
    click(&mut h, "Accounts");
    click(&mut h, "Sign out of Codex 3");
    click(&mut h, "Sign out");
    wait(&mut h, "the sign-out", |a| a.tabs[1..].iter().all(|t| t.account.as_ref().is_some_and(|x| !x.0)));
    assert!(!home(data.path(), "codex-3").join("account.txt").exists());
    assert!(home(data.path(), "codex-2").join("account.txt").exists(), "the other account is not touched");
    assert!(!seen(&home(data.path(), "codex-2")).contains("logout"));
    assert_eq!(app(&mut h).tabs[0].account.as_ref().map(|a| a.0), Some(true));

    sign_in(&mut h, data.path(), "codex-3", "three@example.invalid");
    assert!(h.query_by_label("Codex 3 and Codex 2 are signed in as the same account, so they share its limits.").is_none());
}

#[test]
fn signing_out_the_usual_codex_says_what_else_it_affects() {
    let data = tempfile::tempdir().unwrap();
    fs::create_dir_all(data.path().join("sign-in/usual")).unwrap();
    fs::write(data.path().join("sign-in/usual/account.txt"), "one@example.invalid").unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 1");
    click(&mut h, "Accounts");
    click(&mut h, "Sign out of Codex 1");
    h.get_by_label_contains("Codex in your terminal and in every other program on this PC that uses it is signed out too");
    click(&mut h, "Cancel");

    // These two have only one sign-in on a PC. Nothing is started before the user says yes.
    for id in ["claude", "opencode"] {
        app(&mut h).known.insert(id.into(), (true, String::new()));
    }
    click(&mut h, "Accounts");
    click(&mut h, "Sign out of Claude Code");
    h.get_by_label_contains("Claude Code in your terminal and in every other program on this PC that uses it is signed out too");
    click(&mut h, "Cancel");
    click(&mut h, "Accounts");
    click(&mut h, "Sign out of OpenCode");
    h.get_by_label_contains("OpenCode in your terminal uses the same sign-ins, so that provider is gone there too");
}

#[test]
fn a_signed_out_account_keeps_the_text_and_shows_the_card() {
    let data = tempfile::tempdir().unwrap();
    let project = data.path().join("project");
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    choose_folder(&mut h, &project);
    write(&mut h, "make a plan");
    let tab = &app(&mut h).tabs[0];
    assert!(tab.draft == "make a plan" && !tab.started() && !tab.busy);
    h.get_by_label("Codex 2 needs you to sign in");

    // Signed in, but the sign-in has expired: Codex is refused, and says so in its own words.
    sign_in(&mut h, data.path(), "codex-2", "two@example.invalid");
    let expired = home(data.path(), "codex-2").join("expired.txt");
    fs::write(&expired, "").unwrap();
    wait(&mut h, "the chat in the folder", |a| a.tabs[0].begun.is_some());
    submit(&mut h);
    wait(&mut h, "the refusal", |a| a.tabs[0].started() && !a.tabs[0].busy);
    let tab = &app(&mut h).tabs[0];
    assert!(tab.messages.iter().all(|m| !m.text.contains("401") && !m.text.contains("WebSockets")));
    assert_eq!(tab.draft, "make a plan");
    h.get_by_label("Codex 2 needs you to sign in");

    // The user signed in elsewhere: the next press finds out, and the one after it sends.
    fs::remove_file(expired).unwrap();
    submit(&mut h);
    wait(&mut h, "the account", |a| a.tabs[0].sign_in.is_none());
    submit(&mut h);
    wait(&mut h, "the reply", |a| !a.tabs[0].busy && a.tabs[0].messages.iter().any(|m| m.text == "hi"));
}

/// A recipe that an agent reports at the end of a turn, in a folder that cannot be written to.
#[test]
fn notes_are_kept_until_the_folder_works() {
    let data = tempfile::tempdir().unwrap();
    let project = data.path().join("project");
    let blocked = project.join("project.md.new");
    fs::create_dir_all(&blocked).unwrap();
    let mut h = open(data.path());
    choose_folder(&mut h, &project);
    let reply = "Done.\n```vriksh-notes\n{\"why\": \"asked\", \"changes\": [\"Blue title\"], \"recipe\": {\"title\": \"Blue\", \"goal\": \"A title\"}}\n```";
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go".into());
    a.tabs[0].apply(&a.store, Event::Message { item: "1".into(), text: reply.into() });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    let tab = &a.tabs[0];
    assert!(tab.unsaved.as_ref().unwrap().contains(&blocked.display().to_string()), "{:?}", tab.unsaved);
    assert!(!tab.messages.iter().any(|m| m.text.contains("Saved as a recipe")), "it is not saved yet");
    assert!(!project.join(memory::FILE).exists());
    h.run_steps(3);
    click(&mut h, "Try again");
    assert!(app(&mut h).tabs[0].unsaved.is_some());
    drop(h);

    // Also after a restart.
    let mut h = open(data.path());
    h.get_by_label("project.md is not up to date");
    fs::remove_dir(&blocked).unwrap();
    click(&mut h, "Try again");
    assert!(app(&mut h).tabs[0].unsaved.is_none());
    assert!(app(&mut h).tabs[0].messages.iter().any(|m| m.text == "Saved as a recipe: Blue"));
    let both = || [memory::FILE, memory::CONTEXT].map(|name| fs::read_to_string(project.join(name)).unwrap());
    let page = both();
    assert_eq!(page.concat().matches("Blue title").count(), 1);
    assert_eq!(fs::read_dir(project.join(memory::RECIPES)).unwrap().count(), 1, "no recipe is left from the failed tries");
    click(&mut h, "New tab");
    assert_eq!(both(), page, "nothing is written twice");
}

/// Whoever allowed Vriksh in Windows Security comes back to the window, and need not press or send anything.
#[test]
fn waiting_notes_are_written_when_the_user_comes_back() {
    let data = tempfile::tempdir().unwrap();
    let project = data.path().join("project");
    let blocked = project.join("project.md.new");
    fs::create_dir_all(&blocked).unwrap();
    let mut h = open(data.path());
    choose_folder(&mut h, &project);
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go".into());
    let reply = "Done.\n```vriksh-notes\n{\"why\": \"decision\", \"preferences\": [\"Blue\"]}\n```";
    a.tabs[0].apply(&a.store, Event::Message { item: "1".into(), text: reply.into() });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    assert!(a.tabs[0].unsaved.is_some());
    h.input_mut().focused = false;
    h.run_steps(2);
    fs::remove_dir(&blocked).unwrap();
    assert!(app(&mut h).tabs[0].unsaved.is_some());
    h.input_mut().focused = true;
    h.run_steps(2);
    assert!(app(&mut h).tabs[0].unsaved.is_none());
    assert!(project.join(memory::FILE).is_file());
    h.get_by_label("Saved to project.md");
}

/// Codex keeps no conversation in which nothing was said. An earlier Vriksh saved its number, and was stuck after that.
#[test]
fn a_conversation_that_codex_never_kept_starts_again_with_the_chat() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    choose_folder(&mut h, &data.path().join("project"));
    sign_in(&mut h, data.path(), "codex-2", "two@example.invalid");
    wait(&mut h, "the chat in the folder", |a| a.tabs[0].begun.is_some());
    assert!(app(&mut h).tabs[0].chat.conversation.is_none(), "nothing was said in it");
    let kept = home(data.path(), "codex-2").join("kept.txt");
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Make it blue".into());
    a.tabs[0].apply(&a.store, Event::Message { item: "1".into(), text: "It is blue.".into() });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    // What the earlier version left behind.
    a.tabs[0].chat.conversation = Some("never-kept".into());
    a.tabs[0].save(&a.store);
    drop(h);

    let mut h = open(data.path());
    write(&mut h, "Now green");
    wait(&mut h, "the reply", |a| !a.tabs[0].busy && a.tabs[0].messages.iter().any(|m| m.text == "hi"));
    let said = fs::read_to_string(&kept).unwrap();
    assert!(said.contains("Make it blue") && said.contains("It is blue."), "{said}");
    assert_eq!(said.matches("Now green").count(), 1, "{said}");
    assert!(said.ends_with("\n[user] Now green"), "Codex gets the user's words by themselves: {said}");
    let tab = &app(&mut h).tabs[0];
    assert!(!tab.messages.iter().any(|m| m.text.contains("no rollout")));
    assert_eq!(tab.chat.conversation.as_deref(), Some("t"));
    write(&mut h, "And red");
    wait(&mut h, "the next reply", |a| !a.tabs[0].busy);
    assert_eq!(fs::read_to_string(&kept).unwrap(), "\n[user] And red", "the chat is not sent twice");
}

/// Another chat is open, and stays as it is.
#[test]
fn every_account_can_sign_in_and_out_whichever_chat_is_open() {
    let data = tempfile::tempdir().unwrap();
    fs::create_dir_all(home(data.path(), "codex-3")).unwrap();
    fs::write(home(data.path(), "codex-3").join("account.txt"), "three@example.invalid").unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    let is = |id: &'static str, on: bool| move |a: &VrikshApp| a.known.get(id).is_some_and(|x| x.0 == on);
    click(&mut h, "Accounts");
    wait(&mut h, "all accounts", |a| ["codex-1", "codex-2", "codex-3"].iter().all(|id| a.known.contains_key(*id)));
    h.get_by_label("three@example.invalid (plus)");
    click(&mut h, "Sign in to Codex 1");
    h.get_by_label("Cancel sign-in");
    fs::write(data.path().join("sign-in/usual/finish.txt"), "one@example.invalid").unwrap();
    wait(&mut h, "the sign-in", is("codex-1", true));
    h.get_by_label("one@example.invalid (plus)");
    click(&mut h, "Sign out of Codex 3");
    click(&mut h, "Sign out");
    wait(&mut h, "the sign-out", is("codex-3", false));
    assert!(!home(data.path(), "codex-3").join("account.txt").exists());
    assert!(data.path().join("sign-in/usual/account.txt").exists(), "the usual account of this PC is not touched");
    assert!(!seen(&home(data.path(), "codex-3")).contains("thread/"));
    let a = app(&mut h);
    assert!(a.tabs.len() == 1 && a.tabs[0].chat.account == "codex-2");
}

#[test]
fn a_closed_warning_comes_back_only_when_it_is_new() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    pick(&mut h, "Codex 2");
    sign_in(&mut h, data.path(), "codex-2", "same@example.invalid");
    click(&mut h, "New tab");
    pick(&mut h, "Codex 3");
    sign_in(&mut h, data.path(), "codex-3", "same@example.invalid");
    let same = "Codex 3 and Codex 2 are signed in as the same account, so they share its limits.";
    h.get_by_label(same);
    click(&mut h, "Close this warning");
    assert!(h.query_by_label(same).is_none());
    // Not in a new chat either, until an account changes.
    click(&mut h, "New tab");
    wait(&mut h, "the third chat", |a| a.tabs[2].account.is_some());
    assert!(h.query_by_label(same).is_none());
    click(&mut h, "Accounts");
    click(&mut h, "Sign out of Codex 3");
    click(&mut h, "Sign out");
    wait(&mut h, "the sign-out", |a| a.tabs[2].sign_in.is_some());
    sign_in(&mut h, data.path(), "codex-3", "same@example.invalid");
    h.get_by_label(same);
    click(&mut h, "Change account");
    h.get_by_label("Sign out of Codex 2");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    click(&mut h, "Close this warning");

    let limit = |a: &mut VrikshApp| a.tabs[2].apply(&a.store, Event::LimitReached { message: "Try again at 5.".into(), resets_at: None });
    limit(app(&mut h));
    h.run_steps(3);
    click(&mut h, "Close this warning");
    assert!(h.query_by_label("Codex 3 has reached its limit").is_none());
    limit(app(&mut h));
    h.run_steps(3);
    h.get_by_label("Codex 3 has reached its limit");
}

#[test]
fn closing_the_card_about_the_notes_keeps_a_reminder() {
    let data = tempfile::tempdir().unwrap();
    let mut h = open(data.path());
    app(&mut h).tabs[0].unsaved = Some("The file is locked.".into());
    h.run_steps(3);
    h.get_by_label("The file is locked.");
    let notes_y = h.get_by_label("Chat notes are not up to date").rect().center().y;
    h.get_all_by_label("Close this warning").min_by(|a, b| {
        (a.rect().center().y - notes_y).abs().total_cmp(&(b.rect().center().y - notes_y).abs())
    }).unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("The file is locked.").is_none());
    assert!(app(&mut h).tabs[0].unsaved.is_some(), "the notes still wait");
    click(&mut h, "Chat notes are not up to date");
    h.get_by_label("The file is locked.");
}

/// Whoever runs the tests from inside Codex has its real folder in `CODEX_HOME`.
#[test]
fn the_stand_ins_never_touch_a_real_account() {
    let work = tempfile::tempdir().unwrap();
    let real = Path::new(env!("CARGO_TARGET_TMPDIR")).join("a real account");
    let _ = fs::remove_dir_all(&real);
    fs::create_dir_all(&real).unwrap();
    fs::write(real.join("account.txt"), "me@example.invalid").unwrap();
    for (program, name, args) in [(env!("CARGO_BIN_EXE_fake-codex"), "CODEX_HOME", &["app-server"][..]), (env!("CARGO_BIN_EXE_fake-agent"), "CLAUDE_CONFIG_DIR", &["auth", "logout"]), (env!("CARGO_BIN_EXE_fake-grok"), "GROK_HOME", &["logout"])] {
        let mut child = std::process::Command::new(program).args(args).current_dir(work.path()).env(name, &real)
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"{\"id\": 1, \"method\": \"account/logout\"}\n").unwrap();
        child.wait().unwrap();
        let left: Vec<_> = fs::read_dir(&real).unwrap().map(|file| file.unwrap().file_name()).collect();
        assert_eq!(left, ["account.txt"], "{name}");
    }
}
