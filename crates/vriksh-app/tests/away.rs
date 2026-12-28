#![cfg(windows)]
//! What Vriksh does without its window: the icon, the notices and the sleep of the PC. Windows itself is a stand-in here,
//! so nothing appears on the screen of whoever runs this.

use egui::{ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::background::{Heard, Outside};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::{Ask, Event, Outcome};
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

#[derive(Default)]
struct Told {
    icon: Option<(String, String)>,
    no_icon: bool,
    notices: Vec<(i64, String, String)>,
    taken_back: Vec<i64>,
    awake: bool,
    clicks: Vec<Heard>,
}

struct Fake(Rc<RefCell<Told>>);

impl Outside for Fake {
    fn icon(&mut self, words: Option<(&str, &str)>) -> bool {
        let mut told = self.0.borrow_mut();
        told.icon = words.filter(|_| !told.no_icon).map(|(words, quit)| (words.into(), quit.into()));
        !told.no_icon
    }
    fn notice(&mut self, chat: i64, title: &str, text: &str) {
        self.0.borrow_mut().notices.push((chat, title.into(), text.into()));
    }
    fn take_back(&mut self, chat: i64) {
        self.0.borrow_mut().taken_back.push(chat);
    }
    fn stay_awake(&mut self, on: bool) {
        self.0.borrow_mut().awake = on;
    }
    fn heard(&mut self) -> Option<Heard> {
        self.0.borrow_mut().clicks.pop()
    }
}

fn open(folder: &Path) -> (Window, Rc<RefCell<Told>>) {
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
    in_front(&mut h, true);
    h.run_steps(4);
    let told = Rc::new(RefCell::new(Told::default()));
    app(&mut h).outside = Some(Box::new(Fake(told.clone())));
    app(&mut h).tabs[0].chat.project = folder.display().to_string();
    h.run_steps(2);
    (h, told)
}

fn in_front(h: &mut Window, on: bool) {
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().focused = Some(on);
    h.run_steps(2);
}

/// The user clicks the cross. Returns what the window is told.
fn close(h: &mut Window) -> Vec<ViewportCommand> {
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    let said = told_window(h);
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.clear();
    said
}

fn told_window(h: &mut Window) -> Vec<ViewportCommand> {
    h.step();
    h.output().viewport_output[&ViewportId::ROOT].commands.clone()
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

fn send(h: &mut Window, text: &str) {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    h.get_all_by_role(egui::Role::MultilineTextInput).next().unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

/// The agent begins something that goes on until the test ends it.
fn work(h: &mut Window) {
    let steps = |a: &VrikshApp| a.tabs[0].messages.iter().filter(|m| m.text.contains("plant --all")).count();
    let before = steps(app(h));
    send(h, "work in the garden");
    wait(h, "the step", |a| steps(a) > before);
}

fn happens(h: &mut Window, event: Event) {
    let a = app(h);
    a.tabs[0].apply(&a.store, event);
    h.run_steps(2);
}

fn say(h: &mut Window, text: &str) {
    send(h, text);
    wait(h, text, |a| !a.tabs[0].busy);
}

#[test]
fn a_notice_comes_only_for_a_chat_that_nobody_looks_at() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, told) = open(folder.path());
    say(&mut h, "say secret one");
    assert!(told.borrow().notices.is_empty(), "the user sees it");
    in_front(&mut h, false);
    say(&mut h, "say secret two");
    let id = app(&mut h).tabs[0].chat.id;
    {
        let told = told.borrow();
        let [(chat, title, text)] = told.notices.as_slice() else { panic!("{:?}", told.notices) };
        assert_eq!(*chat, id);
        assert!(title.ends_with(" is done"), "{title}");
        assert!(!format!("{title}{text}").contains("secret"), "{title} {text}");
    }
    // It goes when the user comes back to it by themselves.
    in_front(&mut h, true);
    assert_eq!(told.borrow().taken_back, [id]);
    // In the settings the chat cannot be seen.
    app(&mut h).settings = Some(Section::Background);
    h.run_steps(5);
    click(&mut h, "Show words of the chat in them");
    app(&mut h).settings = None;
    in_front(&mut h, false);
    say(&mut h, "say secret three");
    let text = told.borrow().notices.last().unwrap().2.clone();
    assert!(text.ends_with(": secret three"), "{text}");
    app(&mut h).settings = Some(Section::Background);
    h.run_steps(5);
    click(&mut h, "Show notices");
    app(&mut h).settings = None;
    say(&mut h, "say secret four");
    assert_eq!(told.borrow().notices.len(), 2, "they are off");
}

#[test]
fn a_question_is_told_and_the_pc_may_sleep_until_it_is_answered() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, told) = open(folder.path());
    in_front(&mut h, false);
    work(&mut h);
    assert!(told.borrow().awake);
    let ask = Ask::Permission { title: "Run a command".into(), detail: "dir".into(), reason: String::new(), can_remember: false };
    happens(&mut h, Event::Ask { id: "1".into(), ask });
    assert!(!told.borrow().awake, "it waits for the user");
    assert!(told.borrow().notices.last().unwrap().1.ends_with(" has a question"));
    let id = app(&mut h).tabs[0].chat.id;
    // A click on it opens the chat, whatever is on the screen.
    app(&mut h).settings = Some(Section::Look);
    told.borrow_mut().clicks.push(Heard::Chat(id));
    assert!(told_window(&mut h).contains(&ViewportCommand::Focus));
    h.run_steps(5);
    assert!(app(&mut h).settings.is_none());
    in_front(&mut h, true);
    assert_eq!(told.borrow().taken_back, [id]);
    click(&mut h, "Allow");
    assert!(told.borrow().awake, "it works again");
    // One that was answered elsewhere, or went with its turn, is not left on the screen.
    in_front(&mut h, false);
    happens(&mut h, Event::Ask { id: "2".into(), ask: Ask::Questions(Vec::new()) });
    assert_eq!(told.borrow().notices.len(), 2);
    app(&mut h).tabs[0].asks.clear();
    h.run_steps(2);
    assert_eq!(told.borrow().taken_back.len(), 2);
}

#[test]
fn the_window_goes_and_the_agent_works_on() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, told) = open(folder.path());
    let went = |said: &[ViewportCommand]| said.contains(&ViewportCommand::Visible(false));
    let kept = |said: &[ViewportCommand]| said.contains(&ViewportCommand::CancelClose);
    let said = close(&mut h);
    assert!(!kept(&said) && !went(&said), "nobody works, so it ends as always");
    work(&mut h);
    let said = close(&mut h);
    assert!(kept(&said) && !went(&said), "it asks first");
    h.run_steps(3);
    click(&mut h, "Cancel");
    assert!(told.borrow().icon.is_none() && app(&mut h).tabs[0].busy);
    close(&mut h);
    h.run_steps(3);
    h.get_by_label("Keep working").click();
    let mut said = Vec::new();
    for _ in 0..5 {
        said.extend(told_window(&mut h));
    }
    assert!(went(&said));
    in_front(&mut h, false);
    let icon = told.borrow().icon.clone().unwrap();
    assert_eq!(icon, ("Vriksh: 1 chat is working".into(), "Stop the agents and quit".into()));
    assert!(told.borrow().awake);
    std::fs::write(folder.path().join("go.txt"), "").unwrap();
    wait(&mut h, "the end", |a| !a.tabs[0].busy);
    assert_eq!(told.borrow().icon.clone().unwrap(), ("Vriksh: all chats are done".into(), "Quit".into()));
    assert!(told.borrow().notices.last().unwrap().1.ends_with(" is done"));
    assert!(!told.borrow().awake);
    told.borrow_mut().clicks.push(Heard::Open);
    let said = told_window(&mut h);
    assert!(said.contains(&ViewportCommand::Visible(true)) && said.contains(&ViewportCommand::Focus), "{said:?}");
    assert!(told.borrow().icon.is_none());
    // The next time it does not ask, also after a start.
    work(&mut h);
    let said = close(&mut h);
    assert!(kept(&said) && went(&said));
    let saved = app(&mut h).store.setting("workspace").unwrap().unwrap();
    assert!(saved.contains("\"keep_working\":true"), "{saved}");
    // Quitting really quits, also while an agent works.
    told.borrow_mut().clicks.push(Heard::Quit);
    assert!(told_window(&mut h).contains(&ViewportCommand::Close));
    assert!(!kept(&close(&mut h)));
}

#[test]
fn without_an_icon_there_is_always_a_way_back() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, told) = open(folder.path());
    told.borrow_mut().no_icon = true;
    app(&mut h).settings = Some(Section::Background);
    h.run_steps(5);
    click(&mut h, "Keep them working");
    app(&mut h).settings = None;
    send(&mut h, "work in the garden");
    let said = close(&mut h);
    assert!(said.contains(&ViewportCommand::CancelClose) && said.contains(&ViewportCommand::Minimized(true)));
    assert!(!said.contains(&ViewportCommand::Visible(false)));
}

#[test]
fn stopping_an_agent_is_no_news_and_an_error_lets_the_pc_sleep() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, told) = open(folder.path());
    in_front(&mut h, false);
    work(&mut h);
    assert!(told.borrow().awake);
    // A click right after sending counts as a double click on "Send".
    std::thread::sleep(Duration::from_millis(500));
    click(&mut h, "Stop");
    wait(&mut h, "the stop", |a| !a.tabs[0].busy);
    assert!(told.borrow().notices.is_empty() && !told.borrow().awake);
    app(&mut h).tabs[0].draft.clear();
    work(&mut h);
    assert!(told.borrow().awake);
    happens(&mut h, Event::TurnEnded { outcome: Outcome::Failed, message: "The line is dead.".into() });
    assert!(told.borrow().notices.last().unwrap().1.ends_with(" could not finish"), "{:?}", told.borrow().notices);
    assert!(!told.borrow().awake);
}
