#![cfg(windows)]
//! The menu of everything, the shortcuts, what helps while a message is written, the usage page and reading aloud. Stand-ins take
//! the place of the agents and of the voice. With SHOTS set to the beginning of a file name there are pictures.

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::speak::{Speaks, Voice};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::{Chat, Role, Store};
use vriksh_core::usage::Limits;

type Window = Harness<'static, Option<VrikshApp>>;

/// The window with the chats that `fill` makes. The same folder again is the next start.
fn open(folder: &Path, fill: impl FnOnce(&Store)) -> Window {
    let data = folder.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let chats = data.join("chats.db");
    let store = Store::open(&chats).unwrap();
    store.add_first_five().unwrap();
    fill(&store);
    drop(store);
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
            app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()).draw(ui);
        },
        None,
    );
    h.run_steps(6);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn chat(store: &Store, title: &str, project: &Path, open: bool) -> i64 {
    std::fs::create_dir_all(project).unwrap();
    let project = project.display().to_string();
    let id = store.add_chat(&Chat { id: 0, title: title.into(), project: project.clone(), agent: AgentKind::Claude, account: "claude".into(), model: None, effort: None, mode: "default".into(), conversation: None, open }).unwrap();
    let project = store.project_for(&project).unwrap();
    store.set_chat_project(id, project.id).unwrap();
    id
}

fn say(store: &Store, chat: i64, all: &[(Role, &str)]) {
    for (role, text) in all {
        store.add_message(chat, *role, text, &[]).unwrap();
    }
}

fn keys(h: &mut Window, held: Modifiers, key: Key) {
    h.key_press_modifiers(held, key);
    h.run_steps(12);
}

const CTRL: Modifiers = Modifiers::COMMAND;
const NONE: Modifiers = Modifiers::NONE;

fn write(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(8);
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(20);
}

fn sees(h: &Window, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn until(h: &mut Window, what: &str, done: impl Fn(&mut Window) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(4);
}

fn picture(h: &mut Window, name: &str) {
    if let Ok(to) = std::env::var("SHOTS") {
        h.run_steps(20);
        h.render().unwrap().save(format!("{to}{name}.png")).unwrap();
    }
}

fn title(h: &mut Window) -> String {
    let a = app(h);
    a.tabs[a.active].chat.title.clone()
}

#[test]
fn auto_compact_from_the_warning_shows_changes_and_restores_both_files() {
    use std::fs;
    use vriksh_core::memory::{self, Notes, Task};
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("garden");
    fs::create_dir(&project).unwrap();
    memory::record(&project, &Task { when: "2026-12-31", agent: "Stand-in", asked: "", outcome: "Finished", chat: 1, title: "Garden" },
        &Notes { instructions: (0..120).map(|i| format!("Rule {i}. {}", "Keep the original order of beds. ".repeat(5))).collect(),
            facts: vec![("Done 0.3".into(), "Built the garden path".into())], ..Notes::default() }).unwrap();
    fs::write(project.join("hold.txt"), "").unwrap();
    fs::write(project.join("compact-selection.json"), "[1]").unwrap();
    let read = |file| fs::read_to_string(project.join(file)).unwrap();
    let before = (read(memory::FILE), read(memory::CONTEXT));
    let mut h = open(dir.path(), |store| { chat(store, "Garden", &project, true); });
    until(&mut h, "the long memory warning", |h| sees(h, "Auto compact"));
    picture(&mut h, "compact-warning");
    click(&mut h, "Auto compact");
    until(&mut h, "the review", |h| sees(h, "The agent is reviewing historical notes."));
    picture(&mut h, "compact-reviewing");
    fs::remove_file(project.join("hold.txt")).unwrap();
    until(&mut h, "the completed review", |h| sees(h, "See changes"));
    assert!(!read(memory::FILE).contains("Built the garden path") && read(memory::CONTEXT).contains("Built the garden path"));
    picture(&mut h, "compact-done");
    click(&mut h, "See changes");
    assert!(sees(&h, "Done 0.3: Built the garden path"));
    picture(&mut h, "compact-changes");
    click(&mut h, "Undo compact");
    assert!(sees(&h, "Project memory restored."));
    assert_eq!((read(memory::FILE), read(memory::CONTEXT)), before);
    picture(&mut h, "compact-undone");
    click(&mut h, "Close");

    fs::write(project.join("hold.txt"), "").unwrap();
    click(&mut h, "Auto compact");
    until(&mut h, "the cancellable review", |h| sees(h, "Cancel"));
    click(&mut h, "Cancel");
    fs::remove_file(project.join("hold.txt")).unwrap();
    assert_eq!((read(memory::FILE), read(memory::CONTEXT)), before);

    for (reply, label, shot) in [
        ("[2]", "The agent selected a note outside the list.", "compact-invalid"),
        ("[]", "No changes made the handover shorter. Project memory is unchanged.", "compact-empty"),
    ] {
        fs::write(project.join("compact-selection.json"), reply).unwrap();
        click(&mut h, "Auto compact");
        until(&mut h, label, |h| sees(h, label));
        picture(&mut h, shot);
        click(&mut h, "Close");
        assert_eq!((read(memory::FILE), read(memory::CONTEXT)), before);
    }
}

fn draft(h: &mut Window) -> &mut String {
    let a = app(h);
    let at = a.active;
    &mut a.tabs[at].draft
}

/// Two projects with some chats, of which two are open.
fn some(store: &Store, folder: &Path) {
    let (shop, garden) = (folder.join("shop"), folder.join("garden"));
    for (name, project, open) in [("Plan the beds", &garden, false), ("Fix the login page", &shop, false), ("Prices in rupees", &shop, true), ("Water in summer", &garden, true)] {
        let id = chat(store, name, project, open);
        say(store, id, &[(Role::User, "The first question"), (Role::Agent, "The **first** answer."), (Role::User, "And another one\nwith two lines"), (Role::Agent, "The second answer.")]);
    }
}

#[test]
fn the_menu_finds_chats_projects_settings_and_actions() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    keys(&mut h, CTRL, Key::K);
    assert!(sees(&h, "Newest chats") && sees(&h, "What you can do"));
    picture(&mut h, "menu");
    write(&mut h, "login");
    picture(&mut h, "menu-login");
    keys(&mut h, NONE, Key::Enter);
    assert_eq!(title(&mut h), "Fix the login page");
    // The words now go into the message of that chat, and not anywhere else.
    write(&mut h, "Hello");
    assert_eq!(draft(&mut h), "Hello");
    draft(&mut h).clear();

    // By the name of its project, with the arrows, and back again without a choice.
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "garden");
    assert!(sees(&h, "Search \u{201c}garden\u{201d} in all messages"));
    keys(&mut h, NONE, Key::ArrowDown);
    keys(&mut h, NONE, Key::Escape);
    assert!(!sees(&h, "Search \u{201c}garden\u{201d} in all messages"));
    assert_eq!(title(&mut h), "Fix the login page");

    // A setting, and from there an action that needs the chats.
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "keyboard");
    keys(&mut h, NONE, Key::Enter);
    assert_eq!(app(&mut h).settings, Some(Section::Keyboard));
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "new chat with claude");
    let before = app(&mut h).tabs.len();
    keys(&mut h, NONE, Key::Enter);
    assert_eq!((app(&mut h).settings, app(&mut h).tabs.len()), (None, before + 1));

    // What is in the messages is one line further.
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "second answer");
    keys(&mut h, NONE, Key::Enter);
    until(&mut h, "the search", |h| sees(h, "Results"));

    keys(&mut h, CTRL, Key::K);
    write(&mut h, "new project");
    keys(&mut h, NONE, Key::Enter);
    assert!(sees(&h, "Create"), "the box for a new project");
}

#[test]
fn shortcuts_work_and_can_be_changed() {
    let folder = tempfile::tempdir().unwrap();
    let shift = CTRL | Modifiers::SHIFT;
    {
        let mut h = open(folder.path(), |store| some(store, folder.path()));
        let first = title(&mut h);
        keys(&mut h, CTRL, Key::Num1);
        let second = title(&mut h);
        assert_ne!(first, second);
        keys(&mut h, CTRL, Key::W);
        assert_eq!(app(&mut h).tabs.len(), 1);
        keys(&mut h, shift, Key::T);
        assert_eq!((app(&mut h).tabs.len(), title(&mut h)), (2, second));
        assert!(sees(&h, "Hide chat list"));
        keys(&mut h, CTRL, Key::B);
        assert!(sees(&h, "Show chat list"));
        keys(&mut h, CTRL, Key::B);
        keys(&mut h, CTRL, Key::F);
        write(&mut h, "answer");
        assert!(sees(&h, "1 of 2"));
        keys(&mut h, NONE, Key::Escape);
        keys(&mut h, CTRL, Key::N);
        assert_eq!((app(&mut h).tabs.len(), title(&mut h).as_str()), (3, "New chat"));
        keys(&mut h, CTRL, Key::Slash);
        assert_eq!(app(&mut h).settings, Some(Section::Keyboard));
        h.set_size([1180., 1500.].into());
        picture(&mut h, "keyboard");
        // Keys that something else has are refused, and so are those for writing.
        click(&mut h, "New chat: Ctrl+N");
        keys(&mut h, CTRL, Key::K);
        assert!(sees(&h, "Ctrl+K are taken: \u{201c}Find anything and do anything\u{201d}. Change or remove those first."));
        keys(&mut h, NONE, Key::A);
        assert!(h.query_all_by_label_contains("All others are for writing").next().is_some());
        picture(&mut h, "keyboard-refused");
        keys(&mut h, Modifiers::ALT, Key::N);
        assert!(sees(&h, "New chat: Alt+N"));
        click(&mut h, "Stop the agent: Ctrl+.");
        click(&mut h, "Remove");
        assert!(sees(&h, "Stop the agent: None"));
    }
    let mut h = open(folder.path(), |_| {});
    let before = app(&mut h).tabs.len();
    keys(&mut h, CTRL, Key::N);
    assert_eq!(app(&mut h).tabs.len(), before, "the old keys do nothing any more");
    keys(&mut h, Modifiers::ALT, Key::N);
    assert_eq!(app(&mut h).tabs.len(), before + 1);
    keys(&mut h, CTRL, Key::Comma);
    keys(&mut h, NONE, Key::Escape);
    assert_eq!(app(&mut h).settings, None);
}

#[test]
fn earlier_messages_come_back_and_one_can_wait_aside() {
    let folder = tempfile::tempdir().unwrap();
    {
        let mut h = open(folder.path(), |store| some(store, folder.path()));
        keys(&mut h, CTRL, Key::L);
        keys(&mut h, NONE, Key::ArrowUp);
        assert_eq!(draft(&mut h), "And another one\nwith two lines");
        keys(&mut h, NONE, Key::ArrowUp);
        assert_eq!(draft(&mut h), "The first question");
        keys(&mut h, NONE, Key::ArrowUp);
        assert_eq!(draft(&mut h), "The first question", "there is no earlier one");
        keys(&mut h, NONE, Key::ArrowDown);
        keys(&mut h, NONE, Key::ArrowDown);
        assert_eq!(draft(&mut h), "");
        keys(&mut h, NONE, Key::ArrowUp);
        write(&mut h, "!");
        keys(&mut h, NONE, Key::ArrowDown);
        assert_eq!(draft(&mut h), "And another one\nwith two lines!", "what was changed is not lost");
        draft(&mut h).clear();

        write(&mut h, "A long thought");
        keys(&mut h, NONE, Key::ArrowUp);
        assert_eq!(draft(&mut h), "A long thought");
        keys(&mut h, CTRL, Key::S);
        assert_eq!(draft(&mut h), "");
        assert!(sees(&h, "Put aside") && sees(&h, "A long thought"));
        write(&mut h, "Something quick");
        picture(&mut h, "aside");
        click(&mut h, "Take back");
        assert_eq!(draft(&mut h), "A long thought");
        assert!(sees(&h, "Something quick"), "what was in the box waits in its place");
        keys(&mut h, CTRL, Key::S);
        assert_eq!(draft(&mut h), "");
    }
    let mut h = open(folder.path(), |_| {});
    assert!(sees(&h, "Something quick") && sees(&h, "A long thought"), "they are still there at the next start");
    // From the menu it comes into any chat.
    keys(&mut h, CTRL, Key::Num2);
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "quick");
    keys(&mut h, NONE, Key::Enter);
    assert_eq!(draft(&mut h), "Something quick");
}

#[test]
fn long_pastes_folders_and_names() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    keys(&mut h, CTRL, Key::L);
    let short = "A short text\n".repeat(20);
    h.event(Event::Paste(short.clone()));
    h.run_steps(6);
    assert_eq!(*draft(&mut h), short);
    draft(&mut h).clear();
    let long = "A line of a log with many words\n".repeat(900);
    write(&mut h, "What is wrong here?");
    h.event(Event::Paste(long.clone()));
    h.run_steps(6);
    let said = draft(&mut h).clone();
    let file = said.strip_prefix("What is wrong here?\nPasted text, 900 lines: \"").and_then(|rest| rest.strip_suffix("\"\n")).unwrap_or_else(|| panic!("{said}"));
    assert_eq!(std::fs::read_to_string(file).unwrap(), long);
    write(&mut h, "Thanks");
    assert!(draft(&mut h).ends_with("\"\nThanks"), "the cursor is behind it");
    picture(&mut h, "paste");
    draft(&mut h).clear();

    let place = { let a = app(&mut h); PathBuf::from(&a.tabs[a.active].chat.project) };
    std::fs::create_dir_all(place.join("src/pages")).unwrap();
    std::fs::write(place.join("src/pages/login.rs"), "").unwrap();
    std::fs::write(place.join("src/main.rs"), "").unwrap();
    write(&mut h, "Look at @lo");
    until(&mut h, "the files", |h| sees(h, "login.rs"));
    picture(&mut h, "names");
    keys(&mut h, NONE, Key::Tab);
    assert_eq!(draft(&mut h), "Look at `src/pages/login.rs` ");
    draft(&mut h).clear();
    // An agent by its name goes first, as always.
    write(&mut h, "@codex");
    assert!(sees(&h, "Ask for help"));
    keys(&mut h, NONE, Key::Tab);
    assert!(draft(&mut h).starts_with("@Codex"), "{}", draft(&mut h));
    draft(&mut h).clear();
    // A chat of the same project, chosen with the arrow and Enter.
    let other = if title(&mut h) == "Prices in rupees" { ("fix", "Fix the login page") } else { ("plan", "Plan the beds") };
    write(&mut h, &format!("As in @{}", other.0));
    until(&mut h, "the chat", |h| sees(h, "Earlier chat") || h.query_all_by_label(other.1).count() > 0);
    keys(&mut h, NONE, Key::ArrowDown);
    keys(&mut h, NONE, Key::Enter);
    assert!(draft(&mut h).starts_with(&format!("As in the earlier chat \u{201c}{}\u{201d} (chat ", other.1)), "{}", draft(&mut h));
    draft(&mut h).clear();
    // Without a choice, Enter sends as before.
    write(&mut h, "npm i @main");
    until(&mut h, "the file", |h| sees(h, "main.rs"));
    keys(&mut h, NONE, Key::Enter);
    let a = app(&mut h);
    assert!(a.tabs[a.active].messages.iter().any(|m| m.text == "npm i @main"));
}

#[test]
fn the_usage_page_shows_all_accounts() {
    let folder = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let mut h = open(folder.path(), |store| {
        some(store, folder.path());
        let used = |fresh, again, written, partly| Tokens { fresh, again, written, partly };
        store.add_used("claude", AgentKind::Claude, "claude-opus-5-6", used(120_000, 2_400_000, 38_000, false)).unwrap();
        store.add_used("claude", AgentKind::Claude, "claude-opus-5-6", used(1_000, 0, 0, false)).unwrap();
        store.add_used("claude", AgentKind::Claude, "claude-haiku-5-5", used(9_000, 0, 1_000, false)).unwrap();
        store.add_used("codex-1", AgentKind::Codex, "gpt-5.6-luna", used(50_000, 100_000, 5_000, false)).unwrap();
        store.add_used("away", AgentKind::OpenCode, "", used(500, 0, 5, true)).unwrap();
        let limit = |label: &str, used_percent, resets_at| Usage { label: label.into(), used_percent, resets_at: Some(resets_at) };
        store.set_limits("claude", &Limits { list: vec![limit("5 hours", 42., now + 7200), limit("Week", 81., now + 300_000)], at: now - 4000 }).unwrap();
    });
    keys(&mut h, CTRL, Key::K);
    write(&mut h, "usage");
    keys(&mut h, NONE, Key::Enter);
    assert_eq!(app(&mut h).settings, Some(Section::Usage));
    for label in ["42%", "81%", "At least 2,720,000 tokens", "2,570,000 tokens", "2,560,000 tokens", "10,000 tokens", "Haiku 5.5", "OpenCode, removed", "Model not told"] {
        assert!(sees(&h, label), "{label}");
    }
    h.set_size([1180., 1300.].into());
    picture(&mut h, "usage");
}

type Heard = Rc<RefCell<Vec<(String, Voice)>>>;

struct Listens(Heard, Rc<Cell<bool>>);

impl Speaks for Listens {
    fn say(&self, text: String, voice: Voice) {
        self.0.borrow_mut().push((text, voice));
        self.1.set(true);
    }
    fn stop(&self) {
        self.1.set(false);
    }
    fn speaks(&self) -> bool {
        self.1.get()
    }
    fn problem(&self) -> Option<String> {
        None
    }
    fn voices(&self) -> Vec<String> {
        vec!["Microsoft Heera".into(), "Microsoft Ravi".into()]
    }
}

#[test]
fn a_reply_is_read_aloud_and_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    let (heard, speaks) = (Heard::default(), Rc::new(Cell::new(false)));
    app(&mut h).aloud.speaker = Some(Box::new(Listens(heard.clone(), speaks.clone())));
    h.get_all_by_label("Read aloud").next().unwrap().click();
    h.run_steps(6);
    assert_eq!(heard.borrow()[0], ("The first answer.".to_owned(), Voice { name: None, speed: 1. }));
    picture(&mut h, "aloud");
    click(&mut h, "Stop reading");
    assert!(!speaks.get() && !sees(&h, "Stop reading"));
    keys(&mut h, CTRL | Modifiers::SHIFT, Key::R);
    assert_eq!(heard.borrow()[1].0, "The second answer.");
    // The voice is done by itself.
    speaks.set(false);
    h.run_steps(3);
    assert!(!sees(&h, "Stop reading"));
}

#[test]
fn colours_for_the_window() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    for (tint, name) in look::Tint::ALL {
        app(&mut h).set_tint(tint);
        h.run_steps(8);
        picture(&mut h, &format!("tint-{}", name.to_lowercase().replace(' ', "-")));
    }
    app(&mut h).set_theme(vriksh_app::app::Theme::Light);
    for tint in [look::Tint::Ocean, look::Tint::Sand, look::Tint::Strong] {
        app(&mut h).set_tint(tint);
        h.run_steps(8);
        picture(&mut h, &format!("tint-light-{tint:?}").to_lowercase());
    }
    app(&mut h).set_theme(vriksh_app::app::Theme::Dark);
    app(&mut h).set_tint(look::Tint::None);
    h.run_steps(3);
}

#[test]
fn things_move_unless_less_is_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    assert!(!look::calm(&h.ctx), "whatever Windows says");
    h.set_size([1180., 1500.].into());
    app(&mut h).settings = Some(Section::Look);
    h.run_steps(8);
    h.get_by_label("Less animations").click();
    h.run_steps(8);
    assert!(look::calm(&h.ctx));
    picture(&mut h, "look");
    // Another colour makes the style anew, and it stays.
    app(&mut h).set_tint(look::Tint::Ocean);
    h.run_steps(8);
    assert!(look::calm(&h.ctx) && h.ctx.global_style().animation_time == 0.);
    drop(h);
    let mut h = open(folder.path(), |_| {});
    assert!(look::calm(&h.ctx), "it is kept");
    app(&mut h).set_less_animations(false);
    h.run_steps(8);
    assert!(!look::calm(&h.ctx) && h.ctx.global_style().animation_time > 0.);
}

/// What a screen reader reads: everything that can be pressed or filled in has a name.
#[test]
fn everything_that_can_be_used_has_a_name() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), |store| some(store, folder.path()));
    let check = |h: &Window, place: &str| {
        for node in h.root().children_recursive() {
            let node = node.accesskit_node();
            use egui::accesskit::Role as R;
            let used = matches!(node.role(), R::Button | R::CheckBox | R::ComboBox | R::Tab | R::TextInput | R::MultilineTextInput | R::RadioButton | R::Link | R::Slider);
            let named = [node.label(), node.value(), node.placeholder().map(str::to_owned)].into_iter().flatten().any(|name| !name.trim().is_empty());
            assert!(!used || named, "{place}: a {:?} at {:?} has no name", node.role(), node.raw_bounds());
        }
    };
    check(&h, "chat");
    for section in Section::ALL {
        app(&mut h).settings = Some(section);
        h.run_steps(4);
        check(&h, section.words().0);
    }
    app(&mut h).settings = None;
    h.run_steps(4);
    for label in ["Add", "Approvals", "Accounts", "Memory"] {
        click(&mut h, label);
        check(&h, label);
        keys(&mut h, NONE, Key::Escape);
    }
    keys(&mut h, CTRL, Key::K);
    check(&h, "menu");
}
