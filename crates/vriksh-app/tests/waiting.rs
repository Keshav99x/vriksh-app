#![cfg(windows)]
//! Messages that are written while an agent works, and what is typed but not sent. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::tab::Tab;
use vriksh_app::{look, programs::Programs};
use vriksh_app::tab::queue::Place;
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

fn side(h: &mut Window) -> &mut Tab {
    let a = app(h);
    let main = a.tabs[a.active].chat.id;
    a.sides.get_mut(&main).expect("a side chat")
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

/// Types into the left message box, which is the one of the main chat, or the right one, and sends it.
fn send(h: &mut Window, beside: bool, text: &str) {
    if beside { side(h).draft = text.into() } else { app(h).tabs[0].draft = text.into() }
    h.run_steps(3);
    let mut boxes: Vec<_> = h.get_all_by_role(egui::Role::MultilineTextInput).collect();
    boxes.sort_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    boxes[usize::from(beside)].focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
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

fn step_is_shown(a: &VrikshApp) -> bool {
    a.tabs[0].messages.iter().any(|m| m.text.contains("plant --all"))
}

fn go(folder: &Path) {
    std::fs::write(folder.join("go.txt"), "").unwrap();
}

#[test]
fn messages_wait_in_line_and_are_sent_one_after_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, false, "work in the garden");
    wait(&mut h, "the step", step_is_shown);
    send(&mut h, false, "say second");
    send(&mut h, false, "say third");
    send(&mut h, false, "say fourth");
    let tab = &mut app(&mut h).tabs[0];
    assert!(tab.draft.is_empty() && tab.queue.len() == 3 && tab.queue.iter().all(|w| w.place == Place::Next));
    assert_eq!(own(tab), ["work in the garden"]);
    // One is taken out, and one is changed while something else is typed, which takes its place.
    app(&mut h).tabs[0].draft = "say typed".into();
    h.run_steps(3);
    h.get_all_by_label("Do not send this").nth(1).unwrap().click();
    h.run_steps(5);
    h.get_all_by_label("Change this").next().unwrap().click();
    h.run_steps(5);
    let tab = &app(&mut h).tabs[0];
    assert_eq!(tab.draft, "say second");
    assert_eq!(tab.queue.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["say typed", "say fourth"]);
    go(folder.path());
    wait(&mut h, "all of them", |a| !a.tabs[0].busy && a.tabs[0].queue.is_empty());
    let tab = &app(&mut h).tabs[0];
    assert_eq!(own(tab), ["work in the garden", "say typed", "say fourth"]);
    assert_eq!(last(tab), "fourth");
    assert_eq!(tab.draft, "say second", "what is in the box stays there");
    assert!(tab.messages.iter().all(|m| !m.added));
    assert_eq!(given(folder.path()).len(), 3);
}

#[test]
fn a_message_is_read_in_the_middle_of_the_work() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, false, "work in the garden");
    wait(&mut h, "the step", step_is_shown);
    send(&mut h, false, "use the blue can");
    click(&mut h, "Send now");
    wait(&mut h, "that it is read", |a| a.tabs[0].messages.iter().any(|m| m.text == "Also: use the blue can"));
    // The same with the keys, without a stop on the way.
    app(&mut h).tabs[0].draft = "and the small spade".into();
    h.run_steps(3);
    h.get_all_by_role(egui::Role::MultilineTextInput).next().unwrap().focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    wait(&mut h, "that it is read too", |a| a.tabs[0].messages.iter().any(|m| m.text == "Also: and the small spade"));
    let tab = &app(&mut h).tabs[0];
    assert!(tab.busy && tab.queue.is_empty() && tab.draft.is_empty());
    assert_eq!(own(tab), ["work in the garden", "use the blue can", "and the small spade"]);
    assert_eq!(tab.messages.iter().filter(|m| m.added).count(), 2);
    go(folder.path());
    wait(&mut h, "the end", |a| !a.tabs[0].busy);
    assert_eq!(last(&app(&mut h).tabs[0]), "All seeds are in the ground.");
    // The next agent reads it as one request, also after a restart.
    drop(h);
    let mut h = open(folder.path());
    let told = app(&mut h).tabs[0].handover();
    assert!(told.contains("User: work in the garden\nAdded by the user while you worked: use the blue can\nAdded by"), "{told}");
}

#[test]
fn a_message_that_comes_too_late_begins_the_next_turn() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, false, "write a poem");
    wait(&mut h, "the start", |a| a.tabs[0].busy);
    send(&mut h, false, "say more");
    click(&mut h, "Send now");
    assert_eq!(app(&mut h).tabs[0].queue[0].place, Place::Going);
    assert!(h.query_by_label("Do not send this").is_none(), "the agent has it already");
    send(&mut h, false, "say later");
    app(&mut h).tabs[0].draft = "typed".into();
    go(folder.path());
    wait(&mut h, "both", |a| !a.tabs[0].busy && a.tabs[0].queue.is_empty());
    let tab = &app(&mut h).tabs[0];
    assert_eq!(own(tab), ["write a poem", "say more", "say later"]);
    let said: Vec<&str> = tab.messages.iter().filter(|m| m.role == Role::Agent).map(|m| m.text.as_str()).collect();
    assert_eq!(said, ["A poem.", "more", "later"]);
    assert!(tab.messages.iter().all(|m| !m.added) && tab.draft == "typed");
}

#[test]
fn after_a_stop_or_a_limit_nothing_is_sent_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, false, "write a poem");
    send(&mut h, false, "say one");
    click(&mut h, "Send now");
    send(&mut h, false, "say two");
    let a = app(&mut h);
    a.tabs[0].stop(&a.store);
    wait(&mut h, "the stop", |a| !a.tabs[0].busy);
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let tab = &app(&mut h).tabs[0];
    // The one that the agent had not read is there too.
    assert!(!tab.busy && tab.queue.len() == 2 && tab.queue.iter().all(|w| w.place == Place::Held));
    assert_eq!((own(tab), tab.draft.as_str()), (vec!["write a poem"], "write a poem"));
    h.get_all_by_label("On hold").next().unwrap();
    h.get_all_by_label("Send").next().unwrap().click();
    h.run_steps(3);
    wait(&mut h, "the answer", |a| !a.tabs[0].busy && a.tabs[0].queue.len() == 1);
    assert_eq!(last(&app(&mut h).tabs[0]), "one");
    assert_eq!(app(&mut h).tabs[0].queue[0].place, Place::Held, "each one is sent by the user");
    let a = app(&mut h);
    a.tabs[0].hold();
    a.tabs[0].queue[0].place = Place::Next;
    a.tabs[0].queue[0].text = "limit".into();
    wait(&mut h, "the limit", |a| a.tabs[0].last_failed);
    send(&mut h, false, "say it");
    wait(&mut h, "the answer", |a| !a.tabs[0].busy);
    assert_eq!(last(&app(&mut h).tabs[0]), "it");
}

#[test]
fn what_is_typed_outlives_the_end_of_vriksh() {
    let folder = tempfile::tempdir().unwrap();
    let picture = folder.path().join("a.png");
    std::fs::write(&picture, "x").unwrap();
    let mut h = open(folder.path());
    app(&mut h).tabs[0].draft = "never sent".into();
    app(&mut h).tabs[0].images = vec![picture.clone(), folder.path().join("gone.png")];
    std::thread::sleep(Duration::from_millis(1100));
    h.run_steps(3);
    // As if the PC lost its power: nothing is asked and nothing can be done any more.
    std::mem::forget(h);
    let mut h = open(folder.path());
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.draft.as_str(), &tab.images), ("never sent", &vec![picture]));
    app(&mut h).tabs[0].images.clear();
    send(&mut h, false, "work in the garden");
    wait(&mut h, "the step", step_is_shown);
    send(&mut h, false, "say later");
    click(&mut h, "Open side chat");
    side(&mut h).draft = "typed beside".into();
    app(&mut h).tabs[0].draft = "the next idea".into();
    std::thread::sleep(Duration::from_millis(1100));
    h.run_steps(3);
    std::mem::forget(h);
    go(folder.path());
    let mut h = open(folder.path());
    h.run_steps(20);
    let tab = &app(&mut h).tabs[0];
    assert_eq!(tab.draft, "the next idea");
    assert!(tab.queue.len() == 1 && tab.queue[0].place == Place::Held && tab.queue[0].text == "say later" && !tab.busy);
    if app(&mut h).sides.is_empty() {
        click(&mut h, "Open side chat");
    }
    assert_eq!(side(&mut h).draft, "typed beside");
    // Nothing is kept of what was sent.
    send(&mut h, false, "say done");
    wait(&mut h, "the answer", |a| !a.tabs[0].busy && last(&a.tabs[0]) == "done");
    let a = app(&mut h);
    assert_eq!(a.store.draft(a.tabs[0].chat.id).unwrap(), None);
}

#[test]
fn a_chat_with_only_typed_words_is_kept_when_its_tab_closes() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let chat = app(&mut h).tabs[0].chat.id;
    app(&mut h).tabs[0].draft = "An idea for the garden".into();
    h.run_steps(3);
    h.get_all_by_label("Close tab").next().unwrap().click();
    h.run_steps(5);
    let kept = app(&mut h).store.chat(chat).unwrap().expect("the chat");
    assert_eq!((kept.title.as_str(), kept.open), ("An idea for the garden", false));
    // An empty one is not.
    let empty = app(&mut h).tabs[0].chat.id;
    assert_ne!(empty, chat);
    h.get_all_by_label("Close tab").next().unwrap().click();
    h.run_steps(5);
    assert!(app(&mut h).store.chat(empty).unwrap().is_none());
}

#[test]
fn a_message_that_was_sent_does_not_come_back_after_closing() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    send(&mut h, false, "work in the garden");
    wait(&mut h, "the step", step_is_shown);
    let a = app(&mut h);
    a.tabs[0].end(&a.store);
    drop(h);
    let mut h = open(folder.path());
    let tab = &app(&mut h).tabs[0];
    assert!(tab.draft.is_empty() && own(tab) == ["work in the garden"]);
}
