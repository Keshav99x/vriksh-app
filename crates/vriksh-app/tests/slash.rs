#![cfg(windows)]
//! Skills by a slash, and making one out of a message, in the real window code. Stand-ins take the place of the agents.
//! With SHOTS set to the beginning of a file name there are pictures.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::store::{Role, Store};

type Window = Harness<'static, Option<VrikshApp>>;

const COMMANDS: &str = r#"[
    {"name": "docx", "description": "Makes and changes Word documents"},
    {"name": "tidy-tables", "description": "Puts the columns of a table in order"},
    {"name": "review", "description": "Looks at the changes of this branch", "builtin": true}
]"#;

fn open(folder: &Path) -> Window {
    let data = folder.join("data");
    for name in ["data", "user", "shop/usual", "garden"] {
        fs::create_dir_all(folder.join(name)).unwrap();
    }
    fs::write(folder.join("shop/commands.json"), COMMANDS).unwrap();
    fs::write(folder.join("shop/given.txt"), "").unwrap();
    fs::write(folder.join("shop/usual/account.txt"), "one@example.invalid").unwrap();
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
            let codex = Some(env!("CARGO_BIN_EXE_fake-codex").into());
            let programs = Programs { claude, codex, data: Some(data.clone()), user: Some(user.clone()), ..Programs::default() };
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
    app(&mut h).choose_folder(&folder.join("shop"));
    h.run_steps(4);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(4);
}

fn sees(h: &Window, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn click(h: &mut Window, label: &str) {
    h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(20);
}

fn press(h: &mut Window, key: egui::Key) {
    h.key_press(key);
    h.run_steps(5);
}

/// Types into the message box as a person does.
fn write(h: &mut Window, text: &str) {
    if h.ctx.memory(|m| m.focused()).is_none() {
        h.get_all_by_role(egui::Role::MultilineTextInput).last().unwrap().focus();
        h.run_steps(2);
    }
    h.event(egui::Event::Text(text.into()));
    h.run_steps(5);
}

fn draft(h: &mut Window) -> String {
    let app = app(h);
    app.tabs[app.active].draft.clone()
}

fn shot(h: &mut Window, name: &str) {
    if let Ok(place) = std::env::var("SHOTS") {
        h.run_steps(24);
        h.render().unwrap().save(format!("{place}{name}.png")).unwrap();
    }
}

fn add(h: &mut Window, folder: &Path, name: &str, about: &str) {
    let from = folder.join("from").join(name);
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("SKILL.md"), format!("---\nname: {name}\ndescription: {about}\n---\nText")).unwrap();
    app(h).add_skill(&from);
}

/// Waits until the agent has told what it knows.
fn ready(h: &mut Window) {
    wait(h, "the commands of the agent", |h| h.state().as_ref().is_some_and(|a| a.tabs[a.active].skills.len() > 2));
}

fn answered(h: &mut Window) {
    wait(h, "the end of the turn", |h| h.state().as_ref().is_some_and(|a| !a.tabs[a.active].busy && a.tabs[a.active].started()));
}

#[test]
fn a_slash_opens_the_skills_and_tab_completes_a_name() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    add(&mut h, all.path(), "small-reports", "Writes short reports");
    ready(&mut h);
    write(&mut h, "/");
    for name in ["/docx", "/tidy-tables", "/review", "/small-reports"] {
        assert!(sees(&h, name), "{name}");
    }
    shot(&mut h, "slash-1-all");
    write(&mut h, "ti");
    assert!(sees(&h, "/tidy-tables") && !sees(&h, "/docx"));
    shot(&mut h, "slash-2-narrow");
    press(&mut h, egui::Key::Tab);
    assert_eq!(draft(&mut h), "/tidy-tables ");
    assert!(!sees(&h, "/tidy-tables"), "the list is gone");
    write(&mut h, "of this month");
    assert_eq!(draft(&mut h), "/tidy-tables of this month", "one can write on at once");
    press(&mut h, egui::Key::Enter);
    answered(&mut h);
    assert_eq!(fs::read_to_string(all.path().join("shop/given.txt")).unwrap(), "/tidy-tables of this month\n----\n", "a command stands alone");
}

#[test]
fn arrows_enter_escape_and_the_mouse_work_in_the_list() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    ready(&mut h);
    write(&mut h, "/");
    press(&mut h, egui::Key::ArrowDown);
    press(&mut h, egui::Key::ArrowDown);
    press(&mut h, egui::Key::ArrowUp);
    press(&mut h, egui::Key::Enter);
    assert_eq!(draft(&mut h), "/tidy-tables ");
    assert!(!app(&mut h).tabs[0].started(), "Enter picks and does not send");
    app(&mut h).tabs[0].draft.clear();
    h.run_steps(4);
    write(&mut h, "/re");
    press(&mut h, egui::Key::Escape);
    assert!(!sees(&h, "/review"));
    write(&mut h, "v");
    assert_eq!(draft(&mut h), "/rev", "the keyboard stays in the message box");
    assert!(!sees(&h, "/review"), "it stays closed for this slash");
    app(&mut h).tabs[0].draft.clear();
    h.run_steps(4);
    write(&mut h, "/do");
    click(&mut h, "/docx");
    write(&mut h, "a letter");
    assert_eq!(draft(&mut h), "/docx a letter");
    // A path is no skill, and is sent as it is.
    app(&mut h).tabs[0].draft.clear();
    h.run_steps(4);
    write(&mut h, "/src/main.rs is broken");
    press(&mut h, egui::Key::Enter);
    assert!(app(&mut h).tabs[0].started());
}

#[test]
fn a_skill_that_is_off_is_switched_on_when_it_is_called() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    add(&mut h, all.path(), "small-reports", "Writes short reports");
    ready(&mut h);
    assert!(app(&mut h).tabs[0].kit.skills.is_empty());
    write(&mut h, "/small-reports");
    assert!(app(&mut h).tabs[0].kit.skills.is_empty(), "looking at it changes nothing");
    // The name is complete, so Enter sends it.
    press(&mut h, egui::Key::Enter);
    answered(&mut h);
    assert_eq!(app(&mut h).tabs[0].kit.skills[0].name, "small-reports");
    assert!(fs::read_to_string(all.path().join("shop/given.txt")).unwrap().starts_with("/small-reports\n"));
}

#[test]
fn codex_gets_its_own_sign_and_the_chat_shows_the_slash() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    click(&mut h, "Agent");
    click(&mut h, "Codex");
    click(&mut h, "Codex 1");
    wait(&mut h, "the skills of Codex", |h| h.state().as_ref().is_some_and(|a| !a.tabs[0].skills.is_empty()));
    write(&mut h, "/ti");
    press(&mut h, egui::Key::Tab);
    assert_eq!(draft(&mut h), "/tidy ");
    write(&mut h, "this table");
    press(&mut h, egui::Key::Enter);
    answered(&mut h);
    let kept = fs::read_to_string(all.path().join("shop/usual/kept.txt")).unwrap();
    assert!(kept.contains("[user] $tidy this table"), "{kept}");
    let own = app(&mut h).tabs[0].messages.iter().find(|m| m.role == Role::User).unwrap().text.clone();
    assert_eq!(own, "/tidy this table");
}

const PROMPT: &str = "Go through this video https://example.invalid/watch and analyse the cuts, the zooms and the script";
const DRAFT: &str = "NAME: video-editor-analysis\nWHEN: Use when I ask to analyse a video like a video editor.\nWHAT:\nAnalyse the video that the user gives. If there is none, ask for it.\n\n- The cuts and the zooms\n- The script";

/// Sends the long message, and gets its answer.
fn long_message(h: &mut Window) {
    write(h, PROMPT);
    press(h, egui::Key::Enter);
    answered(h);
}

#[test]
fn a_message_becomes_a_skill_for_every_project() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    let shop = all.path().join("shop");
    fs::write(shop.join("draft.txt"), DRAFT).unwrap();
    fs::write(shop.join("hold.txt"), "").unwrap();
    ready(&mut h);
    long_message(&mut h);
    // The one below the reply. That above the message comes with the pointer.
    click(&mut h, "Save as skill");
    assert!(sees(&h, "Use my exact words"));
    shot(&mut h, "save-1-writing");
    fs::remove_file(shop.join("hold.txt")).unwrap();
    wait(&mut h, "the draft", |h| sees(h, "You call it with /video-editor-analysis"));
    // The dialog grows from a progress message to the full form before Save can be clicked.
    h.run_steps(20);
    shot(&mut h, "save-2-draft");
    let given = fs::read_to_string(shop.join("given.txt")).unwrap();
    let asked = given.split("\n----\n").nth(1).unwrap();
    assert!(asked.contains(PROMPT) && asked.contains("<answer>"), "{asked}");
    click(&mut h, "Save");
    assert!(!sees(&h, "What it does"));
    shot(&mut h, "save-3-saved");
    let file = all.path().join("data/tools/skills/video-editor-analysis/skills/video-editor-analysis/SKILL.md");
    let text = fs::read_to_string(file).unwrap();
    assert!(text.starts_with("---\nname: video-editor-analysis\ndescription: \"Use when I ask") && text.contains("- The script"), "{text}");
    assert!(app(&mut h).tabs[0].messages.iter().any(|m| m.text.starts_with("Saved as the skill /video-editor-analysis.")));
    // It is on here, and in a new chat of another project.
    click(&mut h, "New chat");
    app(&mut h).choose_folder(&all.path().join("garden"));
    h.run_steps(4);
    assert!(app(&mut h).tabs.iter().all(|t| t.kit.skills.len() == 1));
    write(&mut h, "/video");
    press(&mut h, egui::Key::Tab);
    assert_eq!(draft(&mut h), "/video-editor-analysis ");
}

#[test]
fn the_exact_words_cost_nothing_and_a_name_that_is_there_is_asked_about() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    let shop = all.path().join("shop");
    ready(&mut h);
    add(&mut h, all.path(), "go-through-this-video", "An older one");
    long_message(&mut h);
    fs::write(shop.join("hold.txt"), "").unwrap();
    click(&mut h, "Save as skill");
    click(&mut h, "Use my exact words");
    assert!(sees(&h, "There is a skill called “go-through-this-video” already.") && !sees(&h, "Save"));
    shot(&mut h, "save-4-there");
    click(&mut h, "Only in this project");
    click(&mut h, "Keep both");
    let library = all.path().join("data/tools/skills");
    let text = fs::read_to_string(library.join("go-through-this-video-2/skills/go-through-this-video-2/SKILL.md")).unwrap();
    assert!(text.contains(PROMPT), "{text}");
    let store = &app(&mut h).store;
    assert!(store.everywhere_items().unwrap().is_empty());
    assert!(store.project_items(&shop.display().to_string()).unwrap().contains("skill go-through-this-video-2"));
    // An agent that cannot write one leaves the words of the user.
    fs::remove_file(shop.join("hold.txt")).unwrap();
    click(&mut h, "Save as skill");
    wait(&mut h, "the end of the draft", |h| sees(h, "Claude Code gave no usable draft. These are your exact words."));
    press(&mut h, egui::Key::Escape);
    assert!(!sees(&h, "What it does"));
}

#[test]
fn a_skill_is_changed_and_switched_on_everywhere_in_the_settings() {
    let all = tempfile::tempdir().unwrap();
    let mut h = open(all.path());
    add(&mut h, all.path(), "small-reports", "Writes short reports");
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    click(&mut h, "Skills");
    shot(&mut h, "save-5-settings");
    click(&mut h, "small-reports: everywhere");
    assert_eq!(app(&mut h).tabs[0].kit.skills.len(), 1);
    click(&mut h, "small-reports: on in this project");
    assert!(app(&mut h).tabs[0].kit.skills.is_empty(), "one project leaves it out");
    click(&mut h, "Change small-reports");
    shot(&mut h, "save-6-change");
    h.get_all_by_role(egui::Role::MultilineTextInput).last().unwrap().focus();
    h.run_steps(3);
    h.event(egui::Event::Text("New. ".into()));
    h.run_steps(5);
    click(&mut h, "Save");
    let text = fs::read_to_string(all.path().join("data/tools/skills/small-reports/skills/small-reports/SKILL.md")).unwrap();
    assert!(text.contains("TextNew.") && text.contains("description: \"Writes short reports\""), "{text}");
}
