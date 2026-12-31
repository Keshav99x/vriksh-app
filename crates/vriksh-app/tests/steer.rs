#![cfg(windows)]
//! Branches of a chat, going on after a limit, and the marks in the lists. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::tab::{now_seconds, resets::GO_ON, Tab};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::forks::Mark;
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

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(30);
}

fn last(tab: &Tab) -> String {
    tab.messages.iter().rfind(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

/// What the agents were really given, the newest last.
fn given(folder: &Path) -> Vec<String> {
    let all = std::fs::read_to_string(folder.join("given.txt")).unwrap();
    all.split("\n----\n").filter(|said| !said.is_empty()).map(str::to_owned).collect()
}

fn own(tab: &Tab) -> Vec<&str> {
    tab.messages.iter().filter(|m| m.role == Role::User).map(|m| m.text.as_str()).collect()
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

fn go(folder: &Path) {
    std::fs::write(folder.join("go.txt"), "").unwrap();
}

fn picture(h: &mut Window, name: &str) {
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}{name}.png")).unwrap();
    }
}

fn marked(h: &mut Window, mark: Mark) -> Vec<i64> {
    app(h).store.marked(mark).unwrap().into_iter().collect()
}

#[test]
fn a_branch_begins_after_any_reply_and_knows_what_was_said() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, "say roses are red");
    send(&mut h, "say oaks are tall");
    let first = app(&mut h).tabs[0].chat.id;
    // The chat may be at work meanwhile, and what it says now is no place for a branch.
    enter(&mut h, "work on it");
    wait(&mut h, "the step", |a| a.tabs[0].messages.iter().any(|m| m.text.contains("plant --all")));
    assert_eq!(h.query_all_by_label("Branch from here").count(), 2);
    assert_eq!(h.query_all_by_label("Go back to here").count(), 0);
    h.get_all_by_label("Branch from here").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    h.run_steps(20);
    let a = app(&mut h);
    assert_eq!((a.tabs.len(), a.active, own(&a.tabs[1])), (2, 1, vec!["say roses are red"]));
    assert_eq!((a.tabs[1].chat.title.as_str(), a.tabs[0].busy), ("say roses are red (branch)", true));
    picture(&mut h, "branch");
    go(folder.path());
    wait(&mut h, "the first chat", |a| !a.tabs[0].busy);
    send(&mut h, "say more");
    let told = given(folder.path()).pop().unwrap();
    assert!(told.contains("This is a branch of") && told.contains("roses are red") && !told.contains("oaks") && told.ends_with("say more"), "{told}");
    // Once it has answered, it is a chat like any other.
    send(&mut h, "say again");
    assert!(!given(folder.path()).pop().unwrap().contains("This is a branch of"));
    let a = app(&mut h);
    assert_eq!((a.tabs[0].chat.id, own(&a.tabs[0]).len(), last(&a.tabs[0]).as_str()), (first, 3, "All seeds are in the ground."));
}

#[test]
fn a_chat_goes_on_by_itself_when_its_limit_starts_anew() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "say hello");
    send(&mut h, "limit");
    h.get_by_label("Claude Code has reached its limit");
    assert!(h.query_by_label_contains("Go on at").is_none(), "nobody said when");
    // The account's limits say it, those that are used up.
    let soon = now_seconds() + 3000;
    let limit = |label: &str, used_percent: f64, resets_at: i64| Usage { label: label.into(), used_percent, resets_at: Some(resets_at) };
    app(&mut h).limits.entry("claude".into()).or_default().take(vec![limit("5 hours", 100.0, soon), limit("Week", 40.0, soon + 90_000)], now_seconds());
    h.run_steps(3);
    assert_eq!(app(&mut h).tabs[0].resets_at, Some(soon));
    picture(&mut h, "limit");
    h.get_by_label_contains("Go on at").click();
    h.run_steps(5);
    assert!(h.query_by_label("Claude Code has reached its limit").is_none() && h.query_by_label_contains("Goes on at").is_some());
    picture(&mut h, "goes-on");
    // It can be taken back, and a message of the user takes its place.
    click(&mut h, "Don't go on by itself");
    h.get_by_label("Claude Code has reached its limit");
    assert_eq!(app(&mut h).tabs[0].goes_on_at, None);
    let id = app(&mut h).tabs[0].chat.id;
    let saved = |h: &mut Window| app(h).store.setting(&format!("go on {id}")).unwrap();
    let a = app(&mut h);
    a.tabs[0].plan_go_on(&a.store, Some(soon));
    assert!(saved(&mut h).is_some());
    send(&mut h, "say I was faster");
    assert!(saved(&mut h).is_none() && app(&mut h).tabs[0].goes_on_at.is_none());

    // The time has come. What is typed stays, and the agent is told only to go on.
    app(&mut h).tabs[0].draft = "half a thought".into();
    let a = app(&mut h);
    a.tabs[0].plan_go_on(&a.store, Some(now_seconds() - 61));
    wait(&mut h, "going on", |a| own(&a.tabs[0]).last() == Some(&GO_ON) && !a.tabs[0].busy);
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.draft.as_str(), tab.chat.account.as_str()), ("half a thought", "claude"));
    assert!(saved(&mut h).is_none());

    // A request that was never read is sent again, and at another limit it does not go on for ever.
    app(&mut h).tabs[0].draft.clear();
    send(&mut h, "limit");
    let before = own(&app(&mut h).tabs[0]).len();
    let a = app(&mut h);
    a.tabs[0].plan_go_on(&a.store, Some(now_seconds() - 61));
    wait(&mut h, "the same limit", |a| own(&a.tabs[0]).len() == before + 1 && !a.tabs[0].busy);
    h.run_steps(10);
    let tab = &app(&mut h).tabs[0];
    assert_eq!((own(tab).len(), own(tab).last(), tab.goes_on_at), (before + 1, Some(&"limit"), None));

    // After a start that came too late, the user is asked.
    let a = app(&mut h);
    a.tabs[0].plan_go_on(&a.store, Some(now_seconds() - 600));
    a.tabs[0] = Tab::open(&a.store, a.tabs[0].chat.clone());
    h.run_steps(5);
    assert!(app(&mut h).tabs[0].goes_on_at.unwrap().missed && h.query_by_label_contains("started anew").is_some());
    picture(&mut h, "missed");
    click(&mut h, "Leave it");
    assert!(saved(&mut h).is_none());
}

#[test]
fn what_ended_unseen_is_marked_until_it_is_seen() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "say hello");
    assert!(marked(&mut h, Mark::Unread).is_empty(), "the user looked on");
    enter(&mut h, "work on it");
    let first = app(&mut h).tabs[0].chat.id;
    wait(&mut h, "the step", |a| a.tabs[0].messages.iter().any(|m| m.text.contains("plant --all")));
    click(&mut h, "New tab");
    go(folder.path());
    wait(&mut h, "the end", |a| !a.tabs[0].busy);
    assert_eq!(marked(&mut h, Mark::Unread), [first]);
    picture(&mut h, "unread");
    click(&mut h, "Tab say hello");
    assert!(marked(&mut h, Mark::Unread).is_empty());

    // By hand, also for the chat in front. It stays until the user comes back to it.
    h.get_by_label("Tab say hello").click_secondary();
    h.run_steps(10);
    click(&mut h, "Mark as unread");
    assert_eq!(marked(&mut h, Mark::Unread), [first]);
    click(&mut h, "Tab New chat");
    assert_eq!(marked(&mut h, Mark::Unread), [first]);
    click(&mut h, "Tab say hello");
    assert!(marked(&mut h, Mark::Unread).is_empty());
}

#[test]
fn a_chat_that_is_put_away_leaves_the_list_and_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "say hello");
    let first = app(&mut h).tabs[0].chat.id;
    assert!(h.query_by_label("Put away").is_none());
    h.get_by_label("Tab say hello").click_secondary();
    h.run_steps(10);
    click(&mut h, "Put away");
    assert!(app(&mut h).tabs.iter().all(|t| t.chat.id != first), "its tab closes");
    assert!(h.query_by_label("say hello").is_none());
    click(&mut h, "Put away");
    h.get_by_label("say hello");
    picture(&mut h, "put-away");
    click(&mut h, "Put away");
    h.run_steps(20);
    assert!(h.query_by_label("say hello").is_none());
    // The search finds it, and it is no other chat than before.
    click(&mut h, "Search");
    click(&mut h, "say hello");
    let a = app(&mut h);
    assert_eq!(a.tabs[a.active].chat.id, first);
    assert_eq!(marked(&mut h, Mark::PutAway), [first], "looking at it does not bring it back");
    send(&mut h, "say more");
    assert!(marked(&mut h, Mark::PutAway).is_empty());
}

/// A section that is opened keeps the page where it is, so that nothing jumps. What the user sends after that must still be seen.
#[test]
fn what_the_user_sends_is_seen_wherever_the_chat_was() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, "First");
    let a = app(&mut h);
    for n in 0..60 {
        a.tabs[0].apply(&a.store, Event::Text { item: format!("m{n}"), delta: format!("Line {n}.") });
    }
    h.run_steps(10);
    let area = h.ctx.content_rect();
    h.event(egui::Event::PointerMoved(area.center()));
    let up = |h: &mut Window| {
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0., 900.), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Unknown });
        h.run_steps(30);
    };
    up(&mut h);
    let in_view = |h: &Window, text: &str| h.query_all_by_label(text).any(|n| n.rect().top() > 60. && n.rect().bottom() < area.bottom() - 100.);
    assert!(!in_view(&h, "Line 59."), "the user reads further up");
    send(&mut h, "Second question");
    h.run_steps(10);
    picture(&mut h, "sent-from-above");
    assert!(in_view(&h, "Second question"));
    // What goes by itself does not take the user away from what they read.
    up(&mut h);
    assert!(!in_view(&h, "Second question"));
    let a = app(&mut h);
    a.tabs[0].plan_go_on(&a.store, Some(now_seconds() - 61));
    wait(&mut h, "going on", |a| !a.tabs[0].busy && own(&a.tabs[0]).last() == Some(&GO_ON));
    assert!(!in_view(&h, "Second question") && !in_view(&h, GO_ON));
}
