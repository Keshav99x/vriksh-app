#![cfg(windows)]
//! Every screen, one after the other. With SHOTS set to the beginning of a file name there is a picture of each, for a person to look at.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let folder = folder.to_owned();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                let chats = folder.join("chats.db");
                let programs = Programs { data: Some(folder.clone()), memory: Some(folder.join(".vriksh")), ..Programs::default() };
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(24);
}

fn close(h: &mut Window) {
    h.key_press(egui::Key::Escape);
    h.run_steps(24);
}

fn shot(h: &mut Window, name: &str) {
    h.run_steps(24);
    if let Ok(place) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{place}{name}.png")).unwrap();
    }
}

fn say(h: &mut Window, events: Vec<Event>) {
    let a = app(h);
    for event in events {
        a.tabs[0].apply(&a.store, event);
    }
    a.tabs[0].problem = None;
    h.run_steps(4);
}

const REPLY: &str = "## A plan for the garden\n\nHere is **what comes first**, with a [link](https://example.com) and `some code`.\n\n\
    1. Loosen the soil\n2. Sow the *carrots*\n\n> Water them in the evening.\n\n| Plant | Weeks |\n|---|---|\n| Carrot | 12 |\n| Bean | 9 |\n\n\
    ```rust\n// Counts the days.\nfn days(weeks: u32) -> u32 {\n    let name = \"carrot\";\n    weeks * 7\n}\n```\n";

fn walk(prefix: &str, prepare: impl Fn(&mut Window)) {
    let folder = std::env::temp_dir().join(format!("vriksh-screens-{prefix}"));
    let _ = std::fs::remove_dir_all(&folder);
    let garden = folder.join("garden");
    std::fs::create_dir_all(&garden).unwrap();
    let mut h = open(&folder);
    prepare(&mut h);
    let shoot = |h: &mut Window, name: &str| shot(h, &format!("{prefix}-{name}"));
    app(&mut h).tabs[0].problem = None;
    shoot(&mut h, "01-start");
    let a = app(&mut h);
    a.tabs[0].chat.project = garden.display().to_string();
    a.tabs[0].sent(&a.store, "How do I start a small garden? I have two square metres and some time in the evening.".into());
    say(&mut h, vec![
        Event::Plan(vec![
            Point { text: "Look at the soil".into(), status: Some(ToolStatus::Done) },
            Point { text: "Make the plan".into(), status: Some(ToolStatus::Running) },
            Point { text: "Write the list".into(), status: None },
        ]),
        Event::Tool { item: "t".into(), title: "Read a file".into(), detail: "soil.txt".into(), status: ToolStatus::Done },
        Event::Tool { item: "u".into(), title: "Ran a command".into(), detail: "dir plants".into(), status: ToolStatus::Failed },
        Event::Text { item: "m".into(), delta: REPLY.into() },
    ]);
    shoot(&mut h, "02-working");
    let ask = Ask::Permission { title: "Run a command".into(), detail: "ping example.com".into(), reason: "To see whether it answers".into(), can_remember: true };
    say(&mut h, vec![Event::Ask { id: "1".into(), ask }]);
    shoot(&mut h, "03-question");
    click(&mut h, "Deny");
    say(&mut h, vec![Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }]);
    app(&mut h).tabs[0].draft = "And what about beans?".into();
    shoot(&mut h, "04-chat");
    app(&mut h).tabs[0].draft.clear();
    for (n, label) in ["Add", "Approvals", "Agent", "Model", "Usage"].into_iter().enumerate() {
        click(&mut h, label);
        shoot(&mut h, &format!("{:02}-menu-{}", 5 + n, label.to_lowercase()));
        close(&mut h);
    }
    click(&mut h, "Approvals");
    click(&mut h, "No checks");
    shoot(&mut h, "10-dialog");
    click(&mut h, "Cancel");
    click(&mut h, "Search");
    shoot(&mut h, "11-search");
    close(&mut h);
    click(&mut h, "New tab");
    app(&mut h).tabs[1].problem = Some("This is a problem that has to be read.".into());
    app(&mut h).set_side_tabs(true);
    shoot(&mut h, "12-tabs-at-the-side");
    app(&mut h).set_side_tabs(false);
    app(&mut h).active = 0;
    h.run_steps(24);
    click(&mut h, "Open side chat");
    shoot(&mut h, "13-side-chat");
    click(&mut h, "Close side chat");
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go on".into());
    say(&mut h, vec![Event::LimitReached { message: "The weekly limit is used up.".into(), resets_at: None }, Event::TurnEnded { outcome: Outcome::Failed, message: String::new() }]);
    shoot(&mut h, "14-limit");
    click(&mut h, "Settings");
    for (n, section) in Section::ALL.into_iter().enumerate() {
        // Some are only there if this PC has what they are about.
        let Some(line) = h.query_all_by_label(section.words().0).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())) else { continue };
        line.click();
        h.run_steps(24);
        shoot(&mut h, &format!("{}-settings-{}", 20 + n, section.words().0.to_lowercase()));
    }
    app(&mut h).settings = Some(Section::Agents);
    h.run_steps(24);
    click(&mut h, "Add agent");
    shoot(&mut h, "30-add-agent");
    drop(h);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn every_screen_is_drawn_dark() {
    walk("dark", |_| ());
}

#[test]
fn every_screen_is_drawn_light() {
    walk("light", |h| {
        app(h).set_theme(vriksh_app::app::Theme::Light);
        h.run_steps(4);
        assert!(look::is_light());
    });
}

/// With the largest zoom in a usual window everything still has its place, and the choice is there after a restart.
#[test]
fn light_and_zoom_are_kept_and_the_keys_work() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    click(&mut h, "Settings");
    click(&mut h, "Light");
    click(&mut h, "125 %");
    let size = h.ctx.content_rect().size();
    assert!((size.x - 1180.0 / 1.25).abs() < 1.0, "{size:?}");
    shot(&mut h, "zoom-125");
    for _ in 0..9 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Plus);
        h.run_steps(3);
    }
    assert_eq!((h.ctx.zoom_factor() * 100.0).round(), 160.0, "it goes no further");
    shot(&mut h, "zoom-160");
    drop(h);
    let mut h = open(folder.path());
    assert!(look::is_light());
    assert_eq!((h.ctx.zoom_factor() * 100.0).round(), 160.0);
    app(&mut h).tabs[0].problem = None;
    shot(&mut h, "zoom-160-chat");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num0);
    h.run_steps(4);
    assert_eq!(h.ctx.zoom_factor(), 1.0);
    click(&mut h, "Settings");
    click(&mut h, "Dark");
    assert!(!look::is_light());
}
