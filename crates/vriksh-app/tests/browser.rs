#![cfg(windows)]
//! The browser in the real window code, with stand-ins for the agent and for the browser. Nothing goes online.

use vriksh_app::app::VrikshApp;
use vriksh_app::install::Source;
use vriksh_app::programs::Browsers;
use vriksh_app::{look, programs::Programs};
use vriksh_core::store::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

fn parts() -> Browsers {
    let fake = || Some(PathBuf::from(env!("CARGO_BIN_EXE_fake-browser")));
    Browsers { program: fake(), node: fake(), playwright: fake() }
}

fn open(folder: &Path, browsers: Browsers, browser_tool: Option<Source>) -> Window {
    let (data, downloads) = (folder.join("data"), folder.join("windows"));
    std::fs::create_dir_all(&data).unwrap();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(env!("CARGO_BIN_EXE_fake-agent").into());
            let programs = Programs { claude, data: Some(data.clone()), browsers: browsers.clone(), browser_tool: browser_tool.clone(), downloads: Some(downloads.clone()), ..Programs::default() };
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            }).draw(ui);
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
    h.run_steps(4);
}

/// The address above the page. The chat at the left names the same one in the steps of its agent.
fn in_the_bar(h: &Window, address: &str) {
    let page = h.get_by_label("The page").rect();
    assert!(h.query_all_by_label(address).any(|a| a.rect().left() > page.left() && a.rect().bottom() < page.top()), "{address}");
}

fn send(h: &mut Window, text: &str) {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    // The side chat beside it has one too.
    h.get_all_by_role(egui::Role::MultilineTextInput).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn asked(h: &mut Window, text: &str, question: &str) {
    send(h, text);
    wait(h, question, |a| !a.tabs[0].asks.is_empty());
    h.get_by_label(question);
}

fn finished(h: &mut Window) -> String {
    wait(h, "the end of the turn", |a| !a.tabs[0].busy);
    app(h).tabs[0].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

const SHOP: &str = r#"browse browser {"do":"open","url":"https://seeds.invalid/shop"}"#;
const AWAY: &str = r#"browse browser {"do":"open","url":"https://seeds.invalid/away"}"#;
const ASK_AWAY: &str = "Let Claude Code open 127.0.0.1:5173 in the browser?";

#[test]
fn each_agent_has_it_and_only_addresses_at_home_are_asked() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    assert!(h.query_by_label("Browser in this chat").is_none());
    // The browser starts with its first use, and the internet needs no question.
    assert!(!folder.path().join("data/browser").exists());
    send(&mut h, SHOP);
    let said = finished(&mut h);
    assert!(said.starts_with("answer: <web-page note=\"Not from the user.") && said.contains("Buy now") && said.contains("How the browser works"), "{said}");
    send(&mut h, SHOP);
    assert!(!finished(&mut h).contains("How the browser works"), "told once");
    asked(&mut h, AWAY, ASK_AWAY);
    click(&mut h, "Deny");
    assert!(finished(&mut h).starts_with("failed:"));
    asked(&mut h, AWAY, ASK_AWAY);
    click(&mut h, "Allow");
    finished(&mut h);
    send(&mut h, AWAY);
    assert!(finished(&mut h).starts_with("answer:"), "asked once in a chat");
}

#[test]
fn a_file_is_only_asked_about_for_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    let get = r#"browse browser {"do":"open","url":"https://seeds.invalid/seeds.pdf"}"#;
    let question = |h: &mut Window| wait(h, "the question", |a| a.browsing.asks(a.tabs[0].chat.id));
    send(&mut h, get);
    question(&mut h);
    h.get_by_label("Where should “seeds.pdf” go?");
    h.get_by_label("5 bytes · seeds.invalid");
    click(&mut h, "Save");
    let said = finished(&mut h);
    let place = folder.path().join("downloads").join("seeds.pdf");
    assert!(place.is_file() && said.contains(&format!("Saved: {}", place.display())), "{said}");
    h.get_by_label("Saved “seeds.pdf”");
    h.get_by_label("Show in folder");
    click(&mut h, "Close this message");
    assert!(h.query_by_label("Saved “seeds.pdf”").is_none());
    // Not wanted.
    send(&mut h, get);
    question(&mut h);
    click(&mut h, "Do not save");
    assert!(finished(&mut h).contains("did not want to save “seeds.pdf”"));
    // Another folder, and from now on for all files of this chat.
    send(&mut h, get);
    question(&mut h);
    click(&mut h, "Downloads");
    click(&mut h, "Use this folder for this chat");
    click(&mut h, "Save");
    finished(&mut h);
    send(&mut h, get);
    assert!(finished(&mut h).contains("seeds (1).pdf"));
    assert!(folder.path().join("windows/seeds.pdf").is_file() && folder.path().join("windows/seeds (1).pdf").is_file());
    // One that takes long can be stopped.
    send(&mut h, r#"browse browser {"do":"download","url":"https://seeds.invalid/slow.zip","folder":"docs"}"#);
    wait(&mut h, "the slow file", |a| a.browsing.downloads.iter().any(|d| d.name == "slow.zip" && d.got > 0));
    h.get_by_label("19.4 MB of 48.3 MB");
    click(&mut h, "Cancel this download");
    assert!(finished(&mut h).contains("did not want to save “slow.zip”"));
    // A folder that does not work is asked about again, with the reason.
    std::fs::write(folder.path().join("docs"), "not a folder").unwrap();
    send(&mut h, r#"browse browser {"do":"download","url":"https://seeds.invalid/b.pdf","folder":"docs"}"#);
    question(&mut h);
    h.get_by_label_contains("could not be saved in");
    click(&mut h, "In this project");
    click(&mut h, "Save");
    assert!(finished(&mut h).contains("b.pdf"));
    // Outside of the project the folder is only a proposal, and stopping the agent takes the question away.
    send(&mut h, r#"browse browser {"do":"download","url":"https://seeds.invalid/c.pdf","folder":"C:/Somewhere"}"#);
    question(&mut h);
    h.get_by_label("The folder you named");
    std::thread::sleep(Duration::from_millis(400));
    click(&mut h, "Stop");
    wait(&mut h, "the question to go", |a| !a.browsing.asks(a.tabs[0].chat.id) && !a.tabs[0].busy);
}

#[test]
fn all_tabs_can_be_seen_and_used() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    for site in ["seeds", "github", "vercel"] {
        send(&mut h, &format!(r#"browse browser {{"do":"open","url":"https://{site}.invalid/","new":true}}"#));
        let said = finished(&mut h);
        assert_eq!(said.contains("Tabs: 1"), site != "seeds", "{said}");
    }
    click(&mut h, "Open the browser picture");
    in_the_bar(&h, "https://vercel.invalid/");
    click(&mut h, "Tab 2: Github");
    wait(&mut h, "the other tab", |a| a.browsing.pages[&a.tabs[0].chat.id].seen == 1);
    in_the_bar(&h, "https://github.invalid/");
    assert!(h.query_by_label("Close tab 1").is_none() && h.query_by_label("New browser tab").is_none(), "only for who has taken over");
    // The agent is still in its own.
    click(&mut h, "Take over");
    click(&mut h, "New browser tab");
    wait(&mut h, "a new tab", |a| a.browsing.pages[&a.tabs[0].chat.id].tabs.len() == 4);
    click(&mut h, "Close tab 1");
    wait(&mut h, "one less", |a| a.browsing.pages[&a.tabs[0].chat.id].tabs.len() == 3);
    click(&mut h, "Tab 1: Github");
    click(&mut h, "Give back");
    // The agent goes on in the tab where the user was.
    click(&mut h, "Side chat");
    send(&mut h, r#"browse browser {"do":"tabs"}"#);
    let said = finished(&mut h);
    assert!(said.contains("1. Github https://github.invalid/ (open)"), "{said}");
}

#[test]
fn the_page_has_the_size_of_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    send(&mut h, SHOP);
    finished(&mut h);
    click(&mut h, "Open the browser picture");
    let views = folder.path().join("data/browser/profile/views.txt");
    let last = || std::fs::read_to_string(&views).unwrap_or_default().lines().last().unwrap_or_default().to_owned();
    let settle = |h: &mut Window| {
        for _ in 0..60 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    settle(&mut h);
    let page = h.get_by_label("The page").rect();
    let size: Vec<f32> = last().split(' ').map(|n| n.parse().unwrap()).collect();
    // Less than 1024 points wide, so the page is drawn with smaller points, and still with each pixel of the screen.
    assert!(size[0] == 1024. && (size[0] * size[2] - page.width()).abs() < 1.5 && (size[1] * size[2] - page.height()).abs() < 1.5, "{size:?} {page:?}");
    h.set_size(egui::vec2(2500., 900.));
    // The new picture takes the stand-in a moment.
    for _ in 0..10 {
        settle(&mut h);
        if h.get_by_label("The page").rect().width() > 1100. {
            break;
        }
    }
    let page = h.get_by_label("The page").rect();
    let size: Vec<f32> = last().split(' ').map(|n| n.parse().unwrap()).collect();
    assert!(size[2] == 1. && size[0] > 1100. && (size[0] - page.width()).abs() < 1.5 && page.min.x.fract() == 0., "{size:?} {page:?}");
}

#[test]
fn what_buys_is_asked_and_plan_mode_only_looks() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    send(&mut h, SHOP);
    finished(&mut h);
    send(&mut h, r#"browse browser {"do":"click","ref":"e2"}"#);
    assert!(finished(&mut h).starts_with("answer: Done."));
    asked(&mut h, r#"browse browser {"do":"click","ref":"e1"}"#, "Let Claude Code press “Buy now”?");
    click(&mut h, "Deny");
    assert!(finished(&mut h).starts_with("failed: The user said no"));
    send(&mut h, r#"browse browser {"do":"type","ref":"e3","text":"x"}"#);
    assert!(finished(&mut h).contains("only typed by the user"));
    // Even without checks, buying is the user's step.
    app(&mut h).tabs[0].chat.mode = "bypassPermissions".into();
    asked(&mut h, r#"browse browser {"do":"click","ref":"e1"}"#, "Let Claude Code press “Buy now”?");
    // Right after sending, a click counts as the second one of a double click.
    std::thread::sleep(Duration::from_millis(400));
    click(&mut h, "Stop");
    wait(&mut h, "the question to go", |a| a.tabs[0].asks.is_empty() && !a.tabs[0].busy);
    app(&mut h).tabs[0].chat.mode = "plan".into();
    send(&mut h, r#"browse browser {"do":"click","ref":"e2"}"#);
    assert!(finished(&mut h).contains("only looking is allowed"));
}

#[test]
fn marking_a_page_puts_the_picture_in_the_draft() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    send(&mut h, SHOP);
    finished(&mut h);
    click(&mut h, "Open the browser picture");
    let shot = |h: &mut Window, name: &str| {
        if let Some(shots) = std::env::var_os("SHOTS") {
            h.render().unwrap().save(std::path::PathBuf::from(shots).join(name)).unwrap();
        }
    };
    shot(&mut h, "browser-before-mark.png");
    let until = Instant::now() + Duration::from_secs(10);
    while h.query_all_by_label("Browser annotation canvas").next().is_none() {
        if let Some(button) = h.query_all_by_label("Mark area").next() { button.click(); }
        h.run_steps(6);
        assert!(Instant::now() < until, "browser frame never became available");
        std::thread::sleep(Duration::from_millis(30));
    }
    let canvas = h.get_by_label("Browser annotation canvas").rect();
    let from = canvas.min + canvas.size() * 0.2;
    let to = canvas.min + canvas.size() * 0.6;
    h.hover_at(from);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
    shot(&mut h, "browser-mark.png");
    click(&mut h, "Attach marked image");
    shot(&mut h, "browser-mark-draft.png");
    let tab = &app(&mut h).tabs[0];
    assert!(tab.draft.contains("marked area"));
    assert_eq!(tab.images.len(), 1);
}

#[test]
fn the_user_takes_over_and_gives_back() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), parts(), None);
    let hands = folder.path().join("data/browser/profile/hands.txt");
    let done = || std::fs::read_to_string(&hands).unwrap_or_default();
    send(&mut h, SHOP);
    finished(&mut h);
    click(&mut h, "Open the browser picture");
    in_the_bar(&h, "https://seeds.invalid/shop");
    let middle = h.get_by_label("The page").rect().center();
    let press = |h: &mut Window| {
        h.hover_at(middle);
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: middle, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.run_steps(2);
        }
    };
    press(&mut h);
    h.event(egui::Event::Text("nobody".into()));
    h.run_steps(5);
    assert_eq!(done(), "", "who only watches changes nothing");
    click(&mut h, "Take over");
    h.get_by_label_contains("The agent waits and sees nothing");
    press(&mut h);
    h.event(egui::Event::Text("made up".into()));
    h.key_press(egui::Key::Tab);
    h.run_steps(5);
    let end = Instant::now() + Duration::from_secs(10);
    while !done().contains("key Tab") {
        assert!(Instant::now() < end, "{}", done());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(done().contains("down ") && done().contains("up ") && done().contains("text made up"), "{}", done());

    // The agent waits meanwhile.
    let a = app(&mut h);
    a.browsing.big = Some(a.tabs[0].chat.id);
    assert!(a.browsing.taken.is_some());
    click(&mut h, "Give back");
    assert!(app(&mut h).browsing.taken.is_none());
    click(&mut h, "Take over");
    click(&mut h, "Side chat");
    let a = app(&mut h);
    assert!(a.browsing.taken.is_none() && a.browsing.big.is_none(), "closing the picture gives back");
    click(&mut h, "Open the browser picture");
    click(&mut h, "Take over");
    click(&mut h, "New chat");
    let a = app(&mut h);
    assert!(a.browsing.taken.is_none() && a.browsing.big.is_none(), "so does another chat");

    app(&mut h).active = 0;
    h.run_steps(4);
    click(&mut h, "Memory");
    click(&mut h, "Forget its sign-ins");
    assert!(hands.exists(), "it asks first");
    click(&mut h, "Forget them");
    assert!(!folder.path().join("data/browser/profile").exists());
    assert!(app(&mut h).browsing.pages.is_empty());
}

#[test]
fn the_tool_is_only_loaded_after_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    let there = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(there.path().join("package")).unwrap();
    std::fs::write(there.path().join("package/package.json"), r#"{"version":"1.2.3"}"#).unwrap();
    let file = there.path().join("tool.tgz");
    let tar = std::process::Command::new("C:/Windows/System32/tar.exe").arg("-czf").arg(&file).arg("-C").arg(there.path()).arg("package").status();
    assert!(tar.unwrap().success());
    let bytes = std::fs::read(&file).unwrap();
    let source = Source {
        kind: None,
        maker: "Nobody",
        place: "this test",
        version: "1.2.3".into(),
        url: format!("file:///{}", file.display().to_string().replace('\\', "/")),
        size: bytes.len() as u64,
        checksum: Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect(),
        program: "package/package.json",
    };
    let mut h = open(folder.path(), Browsers { playwright: None, ..parts() }, Some(source));
    let shown = |h: &mut Window| {
        for _ in 0..100 {
            h.step();
            if h.query_by_label("Get the browser tool?").is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no card");
    };
    // The card comes with the first use, and the agent waits for the answer.
    send(&mut h, SHOP);
    shown(&mut h);
    click(&mut h, "Cancel");
    assert!(finished(&mut h).contains("did not want the browser tool") && !folder.path().join("data/programs").exists());
    send(&mut h, SHOP);
    shown(&mut h);
    click(&mut h, "Get it");
    assert!(finished(&mut h).contains("Buy now"));

    let other = tempfile::tempdir().unwrap();
    let mut h = open(other.path(), Browsers { node: None, ..parts() }, None);
    send(&mut h, SHOP);
    assert!(finished(&mut h).contains("needs Node.js 20 or newer"));
    assert!(h.query_all_by_label_contains("needs Node.js 20 or newer").count() == 2, "in the answer and as a warning");
}

/// As it is written down. Nothing is loaded.
#[test]
fn the_tool_comes_from_its_maker() {
    let source = vriksh_app::install::browser_tool();
    assert!(source.url.starts_with("https://registry.npmjs.org/playwright-core/") && source.url.contains(&source.version) && source.checksum.len() == 128);
}
