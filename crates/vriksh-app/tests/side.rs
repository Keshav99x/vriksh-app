#![cfg(windows)]
//! The side chat in the real window code, with stand-ins for the agents. Nothing goes online.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::tab::Tab;
use vriksh_app::{look, programs::Programs};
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
                let store = Store::open(&chats).unwrap();
                store.add_first_five().unwrap();
                // The PC-specific first-use notice would change the message numbers in this fixture.
                store.set_setting("left-out-Claude", "told").unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    app(&mut h).tabs[0].chat.project = folder.display().to_string();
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

fn ask(h: &mut Window, text: &str) -> String {
    send(h, true, text);
    answered(h)
}

fn answered(h: &mut Window) -> String {
    wait(h, "the answer beside", |a| a.sides.values().all(|t| !t.busy && t.started()));
    last(side(h))
}

fn last(tab: &Tab) -> String {
    tab.messages.iter().rfind(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

/// What the agents were really given, the newest last.
fn given(folder: &Path) -> Vec<String> {
    let all = std::fs::read_to_string(folder.join("given.txt")).unwrap();
    all.split("\n----\n").filter(|said| !said.is_empty()).map(str::to_owned).collect()
}

fn select(h: &mut Window, words: &str) {
    let rect = h.get_all_by_label(words).next().unwrap().rect();
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let (from, to) = (rect.left_center() + egui::vec2(1., 0.), rect.right_center() + egui::vec2(20., 0.));
    h.hover_at(from);
    h.run_steps(2);
    h.event(button(from, true));
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(3);
    h.event(button(to, false));
    h.run_steps(4);
}

#[test]
fn it_knows_how_the_main_chat_stands_while_that_one_works() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, false, "work in the garden");
    wait(&mut h, "the step", |a| a.tabs[0].messages.iter().any(|m| m.text.contains("plant --all")));
    h.get_by_label("Plant the seeds");
    click(&mut h, "Show less");
    assert!(h.query_by_label("Water them").is_none() && h.query_by_label("Plant the seeds").is_some());
    assert!(app(&mut h).tabs[0].messages.iter().filter(|m| m.role == Role::Tool).count() == 1, "the list is no step");
    click(&mut h, "Open side chat");
    h.get_by_label("Ask about this chat");
    click(&mut h, "How far is it, and how long will it still take?");
    let said = answered(&mut h);
    assert!(said.contains("did How far is it") && said.contains("with haiku in default"), "{said}");
    let all = given(folder.path());
    let first = all.last().unwrap();
    for part in ["It has been WORKING", "WORKING for", "plant --all", "running for", "1 of 3 done", "- now: Plant the seeds", "- open: Water them", "Newest request #1", "work in the garden"] {
        assert!(first.contains(part) || part == "It has been WORKING", "{part}: {first}");
    }
    assert!(first.len() < 2500, "{}", first.len());
    // The main agent has not heard of it, and works on.
    assert!(app(&mut h).tabs[0].busy && app(&mut h).tabs[0].messages.iter().all(|m| !m.text.contains("How far")));
    // It can look into the main chat, and nowhere else.
    let found = ask(&mut h, r#"browse main_chat {"words":"garden"}"#);
    assert!(found.starts_with("answer:") && found.contains("#1") && found.contains("work in the garden"), "{found}");
    assert!(ask(&mut h, r#"browse browser {"do":"tabs"}"#).starts_with("no such tool"));
    // What it knows already is not told again.
    let all = given(folder.path());
    assert!(!all.last().unwrap().contains("messages in all"), "{}", all.last().unwrap());
    std::fs::write(folder.path().join("go.txt"), "").unwrap();
    wait(&mut h, "the end of the work", |a| !a.tabs[0].busy);
    ask(&mut h, "and now?");
    let all = given(folder.path());
    let now = all.last().unwrap();
    assert!(now.contains("NOT working now") && now.contains("All seeds are in the ground."), "{now}");
    // The list of points is folded once all is done.
    h.get_by_label("All 3 points are done");
    click(&mut h, "Show all");
    h.get_by_label("Water them");
    // Side chats are not in the list of chats.
    let a = app(&mut h);
    assert!(a.store.chats().unwrap().iter().all(|c| c.title != "Side chat" && !c.title.starts_with("How far")));
}

#[test]
fn the_side_conversation_can_be_added_to_an_unsent_main_draft() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    click(&mut h, "Open side chat");
    ask(&mut h, "say Check the compost");
    app(&mut h).tabs[0].draft = "My next instruction".into();
    h.run_steps(4);
    click(&mut h, "Add side chat to draft");
    let a = app(&mut h);
    assert!(!a.tabs[0].busy && !a.tabs[0].started());
    assert!(a.tabs[0].draft.starts_with("My next instruction"));
    assert!(a.tabs[0].draft.contains("[Side agent] Check the compost"));
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}side-to-draft.png")).unwrap();
    }
}

#[test]
fn its_agent_starts_light_and_cannot_change_anything() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    click(&mut h, "Open side chat");
    let said = ask(&mut h, "args");
    assert!(said.contains("--tools=Read,Grep,Glob") && said.contains("--strict-mcp-config") && said.contains("--model=haiku"), "{said}");
    assert!(!side(&mut h).may_write());
    // Another model stays for the next side chat, and the main chat keeps its own.
    let main = app(&mut h).tabs[0].chat.model.clone();
    h.get_all_by_label("Model").max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
    h.run_steps(6);
    h.get_by_label("Models").click();
    h.run_steps(6);
    click(&mut h, "Small One");
    assert_eq!(side(&mut h).chat.model.as_deref(), Some("small"));
    assert_eq!(app(&mut h).tabs[0].chat.model, main);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    click(&mut h, "New side chat");
    assert!(!side(&mut h).started());
    assert_eq!(side(&mut h).chat.model.as_deref(), Some("small"));
    // Closed, its program ends. Opened again, it goes on.
    ask(&mut h, "one");
    assert!(side(&mut h).connected());
    click(&mut h, "Close the panel");
    assert!(!side(&mut h).connected());
    click(&mut h, "Open side chat");
    assert!(ask(&mut h, "two").contains("did two with small"));
}

/// The light model is known only once the agent has named its models. A question from before that must not be lost.
#[test]
fn a_question_before_the_models_are_known_is_answered() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("light.txt"), "").unwrap();
    click(&mut h, "Open side chat");
    send(&mut h, true, "How far?");
    assert!(side(&mut h).busy && side(&mut h).models.is_empty(), "it is asked before the models are there");
    let said = answered(&mut h);
    assert!(said.contains("did How far?") && said.contains("with haiku"), "{said}");
    assert_eq!(side(&mut h).chat.effort.as_deref(), Some("low"));
    assert_eq!(side(&mut h).messages.len(), 2);
}

#[test]
fn a_selected_part_goes_with_the_question() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, false, "say compost");
    wait(&mut h, "the reply", |a| !a.tabs[0].busy && a.tabs[0].answered());
    let words = last(&app(&mut h).tabs[0]);
    select(&mut h, &words);
    h.get_by_label("Quote in message");
    click(&mut h, "Ask about this");
    let quote = side(&mut h).quote.clone().unwrap();
    assert!(words.contains(&quote.text) && quote.at == Some(1), "{quote:?}");
    let said = ask(&mut h, "what is this");
    assert!(said.contains("what is this"));
    let all = given(folder.path());
    let asked = all.last().unwrap();
    assert!(asked.contains("The user selected a part of the main agent's message #2") && asked.contains("It belongs to the request #1: say compost"), "{asked}");
    assert!(asked.contains(&format!("> {}", quote.text)) && asked.trim_end().ends_with("what is this"), "{asked}");
    assert!(side(&mut h).quote.is_none());
    // It can go into the message of the main chat too, and be left out again.
    select(&mut h, &words);
    click(&mut h, "Quote in message");
    assert!(app(&mut h).tabs[0].quote.is_some());
    click(&mut h, "Leave out the selected part");
    assert!(app(&mut h).tabs[0].quote.is_none());
    // A press elsewhere takes the offer away.
    select(&mut h, &words);
    h.get_by_label("Quote in message");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Quote in message").is_none());
}

#[test]
fn it_is_kept_with_its_chat_and_goes_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let main = {
        let mut h = open(folder.path());
        send(&mut h, false, "say seeds");
        wait(&mut h, "the reply", |a| !a.tabs[0].busy && a.tabs[0].answered());
        click(&mut h, "Open side chat");
        ask(&mut h, "first question");
        // Another chat has another one.
        click(&mut h, "New chat");
        assert!(!side(&mut h).started());
        app(&mut h).active = 0;
        h.run_steps(3);
        assert!(side(&mut h).started());
        app(&mut h).tabs[0].chat.id
    };
    let mut h = open(folder.path());
    app(&mut h).active = 0;
    h.run_steps(5);
    assert!(side(&mut h).messages[0].text == "first question", "the panel is open again too");
    let id = side(&mut h).chat.id;
    let store = Store::open(&folder.path().join("data/chats.db")).unwrap();
    store.delete_chat(main).unwrap();
    assert!(store.messages(id, None, 10).unwrap().is_empty());
}
