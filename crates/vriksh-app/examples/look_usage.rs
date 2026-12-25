//! Draws the usage ring and its box, the model menus, the box beside a chat and the scroll pointer, with made-up numbers.
//!
//! look_usage <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::{app::VrikshApp, look, programs::Programs, tab::now_seconds};
    use vriksh_core::agent::*;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let data = tempfile::tempdir().unwrap();
    let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
    let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), ..Programs::default() };
    let open = || {
        let (chats, programs, mut ready) = (data.path().join("chats.db"), programs.clone(), false);
        let mut h = Harness::builder().with_size([1180.0, 780.0]).with_pixels_per_point(scale).with_render_cursor(false).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                    VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    };
    let mut h = open();
    let percent = (scale * 100.0) as u32;
    let shot = |h: &mut Harness<'static, Option<VrikshApp>>, what: &str| h.render().unwrap().save(folder.join(format!("{what}-{percent}.png"))).unwrap();
    let names = ["Timer app: tray icon", "Storyboard for the rain film, with the street, the window and the roof"];
    for (n, name) in names.into_iter().enumerate() {
        if n > 0 {
            h.get_by_label("New tab").click();
            h.run_steps(3);
        }
        let a = h.state_mut().as_mut().unwrap();
        let tab = a.tabs.last_mut().unwrap();
        for line in 0..6 {
            tab.sent(&a.store, format!("Question {} about the film", line + 1));
            tab.apply(&a.store, Event::Text { item: "m".into(), delta: "The street is quiet, so the first drop has something to break.\n\nIt takes about two seconds.".into() });
            tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        }
        tab.chat.title = name.into();
        tab.problem = None;
        tab.save(&a.store);
        let model = |id: &str, name: &str, efforts: &[&str]| Model {
            id: id.into(), real: String::new(), name: name.into(), description: String::new(), is_default: false,
            efforts: efforts.iter().map(|e| e.to_string()).collect(), default_effort: None,
        };
        let four = ["low", "medium", "high", "max"];
        tab.apply(&a.store, Event::Models(vec![model("opus", "Opus 5.6", &four), model("sonnet", "Sonnet 5.6", &four), model("haiku", "Haiku 5.5", &[])]));
        tab.apply(&a.store, Event::UsualModel { id: "opus".into() });
        tab.apply(&a.store, Event::UsualEffort { id: "high".into() });
        h.run_steps(4);
    }
    h.run_steps(20);
    shot(&mut h, "ring-empty");
    h.get_by_label("Usage").click();
    h.run_steps(24);
    shot(&mut h, "box-without");
    let now = now_seconds();
    for (what, short, week) in [("low", 9.0, 4.0), ("high", 78.0, 41.0)] {
        let a = h.state_mut().as_mut().unwrap();
        let limit = |label: &str, used_percent, hours: i64| Usage { label: label.into(), used_percent, resets_at: Some(now + hours * 3600) };
        a.limits.entry("claude".into()).or_default().take(vec![limit("5-hour limit", short, 3), limit("Weekly · all models", week, 130)], now);
        a.tabs[1].apply(&a.store, Event::Tokens(Tokens { fresh: 4_100, again: 17_900, written: 600, partly: false }));
        h.run_steps(24);
        shot(&mut h, &format!("box-{what}"));
        h.key_press(egui::Key::Escape);
        h.run_steps(24);
        shot(&mut h, &format!("ring-{what}"));
        let ring = if what == "low" { "Usage, 9%" } else { "Usage, 78%" };
        h.get_by_label(ring).click();
        h.run_steps(4);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(24);
    for menu in ["Models", "Effort"] {
        h.get_by_label("Model").click();
        h.run_steps(8);
        h.get_by_label(menu).click();
        h.run_steps(24);
        shot(&mut h, &format!("menu-{}", menu.to_lowercase()));
        for _ in 0..2 {
            h.key_press(egui::Key::Escape);
            h.run_steps(12);
        }
    }
    // Opened again, so the chats are listed at the side.
    drop(h);
    let mut h = open();
    let a = h.state_mut().as_mut().unwrap();
    a.tabs.iter_mut().for_each(|t| t.problem = None);
    let row = h.get_all_by_label(names[1]).map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    h.hover_at(row.center());
    h.run_steps(60);
    shot(&mut h, "beside-a-chat");
    let from = egui::pos2(700., 330.);
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(20);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Middle, pressed, modifiers: Default::default() });
        h.step();
    }
    h.event(egui::Event::PointerMoved(from - egui::vec2(-6., 70.)));
    h.run_steps(3);
    shot(&mut h, "scroll-pointer");
}
