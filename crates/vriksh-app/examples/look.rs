//! Draws the window with a made-up project, without a screen and without any agent, and saves pictures of it.
//!
//! look <picture folder> [desktop picture, or ""] [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::backdrop::{sample, Area};
    use vriksh_app::{app::VrikshApp, glass::Glass, look, look::Strength, programs::Programs};
    use vriksh_core::agent::*;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::{Path, PathBuf};

    const SIZE: [f32; 2] = [1180.0, 780.0];
    let scale: f32 = std::env::args().nth(3).map_or(2.0, |n| n.parse().unwrap());
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let work = folder.join("made-up");
    let project = work.join("rain-film");
    std::fs::create_dir_all(&project).unwrap();
    let desk = |name: &str, colour: &dyn Fn(f32, f32) -> [f32; 3]| {
        let file = work.join(name);
        image::RgbImage::from_fn(640, 400, |x, y| image::Rgb(colour(x as f32 / 640.0, y as f32 / 400.0).map(|c| (c * 255.0) as u8))).save(&file).unwrap();
        file
    };
    let colourful = |x: f32, y: f32| {
        let mut c = [0.05, 0.08, 0.25];
        for (cx, cy, size, to) in [
            (0.1, 0.15, 0.2, [0.95, 0.25, 0.45]), (0.55, 0.1, 0.2, [1.0, 0.62, 0.2]), (0.95, 0.4, 0.22, [0.2, 0.6, 1.0]),
            (0.35, 0.9, 0.24, [0.5, 0.25, 0.95]), (0.8, 0.95, 0.18, [0.95, 0.35, 0.3]),
        ] {
            let near = (-((x - cx) * (x - cx) + (y - cy) * (y - cy) * 0.4) / (size * size)).exp();
            c = [0, 1, 2].map(|n| c[n] * (1.0 - near) + to[n] * near);
        }
        c
    };
    let colourful = std::env::args().nth(2).filter(|picture| !picture.is_empty()).map_or_else(|| desk("colourful.png", &colourful), PathBuf::from);
    let light = desk("light.png", &|x, y| [1.0 - 0.06 * x, 0.97, 1.0 - 0.1 * y]);

    // Nothing is there, so nothing can start.
    let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
    let programs = move || Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), ..Programs::default() };
    let open = |chats: &Path, strength: Strength, picture: &Path| {
        let (chats, picture, mut ready) = (chats.to_owned(), picture.to_owned(), false);
        let mut h = Harness::builder().with_size(SIZE).with_pixels_per_point(scale).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    let area = Area { x: 0.0, y: 0.0, w: SIZE[0] * scale, h: SIZE[1] * scale };
                    let mut glass = Glass::over(ui.ctx(), sample(&picture, area).unwrap(), area);
                    glass.strength = strength;
                    vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                    VrikshApp::new(ui.ctx(), &chats, programs(), glass).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    };
    let ended = || Event::TurnEnded { outcome: Outcome::Finished, message: String::new() };
    let chats = work.join(format!("{}.db", std::process::id()));
    let mut h = open(&chats, Strength::Normal, &colourful);
    h.run_steps(6);
    h.render().unwrap().save(folder.join("welcome.png")).unwrap();
    let all = [
        ("Storyboard for the rain film", "Three scenes: the street, the window, the first drop."),
        ("Timer app: tray icon", "The icon is in place and opens the timer."),
        ("Write the opening line", REPLY),
    ];
    for (at, (question, answer)) in all.into_iter().enumerate() {
        if at > 0 {
            h.get_by_label("New tab").click();
            h.run_steps(3);
        }
        let a = h.state_mut().as_mut().unwrap();
        let tab = a.tabs.last_mut().unwrap();
        tab.chat.project = project.display().to_string();
        tab.sent(&a.store, question.into());
        tab.apply(&a.store, Event::Text { item: "m".into(), delta: answer.into() });
        tab.apply(&a.store, ended());
        tab.chat.title = question.into();
        tab.chat.model = Some("opus".into());
        tab.save(&a.store);
        h.run_steps(3);
    }
    drop(h);
    // Opened again, so the chats are listed at the side.
    let make = |strength: Strength, picture: &Path| {
        let mut h = open(&chats, strength, picture);
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].chat.agent=AgentKind::Codex;
        a.tabs[0].chat.account="codex-1".into();
        a.tabs[1].chat.agent=AgentKind::OpenCode;
        a.tabs[1].chat.account="opencode".into();
        let tab = a.tabs.last_mut().unwrap();
        let model = |id: &str, name: &str| Model {
            id: id.into(), real: String::new(), name: name.into(), description: String::new(), is_default: false,
            efforts: ["low", "medium", "high"].map(String::from).into(), default_effort: Some("medium".into()),
        };
        tab.apply(&a.store, Event::Models(vec![model("opus", "Opus 5.6"), model("sonnet", "Sonnet 5.6"), model("haiku", "Haiku 5.5")]));
        let usage = |label: &str, used_percent| Usage { label: label.into(), used_percent, resets_at: None };
        let list = vec![usage("5-hour limit", 38.0), usage("Weekly · all models", 64.0)];
        a.limits.insert(tab.chat.account.clone(), vriksh_core::usage::Limits { list, at: vriksh_app::tab::now_seconds() });
        for (id, signed_in, who) in [
            ("claude", true, "maya@example.com"), ("codex-1", true, "maya@example.com"), ("codex-2", true, "studio@example.com"),
            ("codex-3", false, ""), ("opencode", true, "2 providers signed in"),
        ] {
            a.known.insert(id.into(), (signed_in, who.into()));
        }
        // No agent is there, which the tabs would say.
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.run_steps(3);
        for tab in &mut h.state_mut().as_mut().unwrap().tabs {
            tab.problem = None;
            tab.hidden.insert("sandbox", String::new());
        }
        h.run_steps(6);
        h
    };
    let shot = |h: &mut Harness<'static, Option<VrikshApp>>, name: &str| h.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();

    // The places that were not in line, each with the pointer on it.
    let part = |h: &mut Harness<'static, Option<VrikshApp>>, name: &str, area: [f32; 4]| {
        let [x, y, w, tall] = area.map(|n| (n * scale) as u32);
        let picture = image::imageops::crop_imm(&h.render().unwrap(), x, y, w, tall).to_image();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
    };
    let on = |h: &mut Harness<'static, Option<VrikshApp>>, label: &str| {
        let at = h.get_by_label(label).rect().center();
        h.hover_at(at);
        h.run_steps(8);
    };
    let mut h = make(Strength::Normal, &colourful);
    let foot = SIZE[1] - 150.0;
    for (label, name, area) in [
        ("Agent", "place-1-agent", [220., foot, 460., 150.]),
        ("Model", "place-2-model", [520., foot, 460., 150.]),
        ("New tab", "place-3-new-chat", [880., 0., 300., 150.]),
        ("Dictate", "place-4-message-bar", [220., foot, 760., 150.]),
        ("New chat", "place-5-side-row", [0., 0., 300., 200.]),
        ("Settings", "place-6-settings-row", [0., foot, 300., 150.]),
        ("Accounts", "place-6-accounts-row", [0., foot, 300., 150.]),
        ("Memory", "place-8-title-bar", [0., 0., 700., 100.]),
    ] {
        on(&mut h, label);
        part(&mut h, name, area);
    }
    h.get_by_label("Accounts").click();
    h.run_steps(18);
    shot(&mut h, "accounts-menu");
    h.get_by_label("Sign out of Codex 2").click();
    h.run_steps(18);
    shot(&mut h, "sign-out-dialog");
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.get_by_label("Settings").click();
    h.run_steps(18);
    shot(&mut h, "settings-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.get_by_label("Agent").click();
    h.run_steps(18);
    shot(&mut h, "agent-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].unsaved = Some("The file project.md is open in another program.".into());
    a.tabs[2].limit = Some("Your limit starts again at 18:00.".into());
    h.run_steps(12);
    let cross = h.query_all_by_label("Close this warning").next().unwrap().rect().center();
    h.hover_at(cross);
    h.run_steps(8);
    shot(&mut h, "warnings");
    h.get_by_label("New tab").click();
    h.run_steps(4);
    let a = h.state_mut().as_mut().unwrap();
    for id in ["codex-1", "codex-3"] {
        a.accounts.insert(id.into(), "maya@example.com".into());
    }
    let tab = a.tabs.last_mut().unwrap();
    (tab.chat.agent, tab.chat.account, tab.problem) = (AgentKind::Codex, "codex-1".into(), None);
    tab.hidden.insert("sandbox", String::new());
    h.run_steps(4);
    on(&mut h, "Close this warning");
    shot(&mut h, "place-7-same-account");
    h.query_all_by_label("Close tab").last().unwrap().click();
    h.run_steps(4);
    drop(h);
    let mut h = make(Strength::Normal, &colourful);
    h.state_mut().as_mut().unwrap().tabs[2].unsaved = Some("The file is open in another program.".into());
    h.run_steps(4);
    h.get_by_label("Close this warning").click();
    h.run_steps(4);
    on(&mut h, "project.md is not up to date");
    shot(&mut h, "notes-reminder");
    drop(h);

    let mut h = make(Strength::Normal, &colourful);
    h.set_size(egui::vec2(760., 480.));
    h.run_steps(24);
    shot(&mut h, "compact");
    let pos = egui::pos2(760. - 58. - 5., 435.);
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.hover_at(pos);
    h.event(button(true));
    h.run_steps(8);
    shot(&mut h, "scroll-grabbed");
    h.event(button(false));
    h.run_steps(3);
    h.set_size(egui::vec2(SIZE[0],SIZE[1]));
    h.run_steps(10);
    shot(&mut h, "look-main");
    h.get_by_label("Model").click();
    h.run_steps(4);
    h.get_by_label("Models").click();
    h.run_steps(18);
    shot(&mut h, "look-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.get_by_label("Memory").click();
    h.run_steps(4);
    shot(&mut h, "look-switch");

    let mut h = make(Strength::Normal, &colourful);
    let a = h.state_mut().as_mut().unwrap();
    let detail = "ffmpeg -i rain.wav -af loudnorm voiceover.wav".to_owned();
    let ask = Ask::Permission { title: "Run a command".into(), detail, reason: "It evens out the volume of the voiceover.".into(), can_remember: true };
    a.tabs[2].sent(&a.store, "Now even out its volume".into());
    a.tabs[2].apply(&a.store, Event::Ask { id: "1".into(), ask });
    h.run_steps(6);
    shot(&mut h, "look-approval");
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].apply(&a.store, ended());
    drop(h);

    let mut h = make(Strength::Normal, &colourful);
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].sent(&a.store, "Let Codex check the timing".into());
    // As `calls.rs` words it.
    let ask = Ask::Permission {
        title: "Let Claude Code ask Codex 1 for help".into(),
        detail: "Check that the opening line fits between 1.5 and 4 seconds in scene.py. Change nothing.".into(),
        reason: "With GPT-5.6-Luna, low effort. This uses Codex 1's limit.".into(),
        can_remember: true,
    };
    a.tabs[2].apply(&a.store, Event::Ask { id: "2".into(), ask });
    h.run_steps(6);
    shot(&mut h, "calls");
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].apply(&a.store, ended());
    drop(h);

    let mut h = make(Strength::Normal, &colourful);
    let a = h.state_mut().as_mut().unwrap();
    let key = vriksh_core::store::folder_key(&a.tabs[2].chat.project);
    let find = a.finding.get_mut(&key).unwrap();
    find.on = true;
    find.summary = Some(vriksh_core::search::Summary { files: 2, passages: 402, unreadable: vec![("docs/scanned-letter.pdf".into(), "It is a scan or a picture, with no text to search.".into())] });
    a.tabs[2].search = true;
    h.run_steps(3);
    h.get_by_label("Memory").click();
    h.run_steps(4);
    shot(&mut h, "search");
    drop(h);

    let mut h = make(Strength::Normal, &colourful);
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].sent(&a.store, "Now even out its volume".into());
    a.tabs[2].apply(&a.store, Event::Waiting("Cannot reach its server, trying again (7 of 10)".into()));
    let before = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(42));
    (a.tabs[2].since, a.tabs[2].heard) = (before, before);
    h.run_steps(6);
    shot(&mut h, "look-waiting");
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[2].apply(&a.store, ended());
    drop(h);

    for (strength, picture, name) in
        [(Strength::Solid, &colourful, "look-solid"), (Strength::Clear, &colourful, "look-clear"), (Strength::Normal, &light, "look-light"), (Strength::Clear, &light, "look-light-clear")]
    {
        shot(&mut make(strength, picture), name);
    }

    let mut h = make(Strength::Normal, &colourful);
    // Both sidebars at their least width.
    for (from, to) in [(226.0, 58.0), (SIZE[0] - 206.0, SIZE[0] - 58.0)] {
        let pos = |x| egui::pos2(x, 560.0);
        let press = |x, pressed| egui::Event::PointerButton { pos: pos(x), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        h.hover_at(pos(from));
        h.run_steps(2);
        h.event(press(from, true));
        h.run_steps(2);
        h.hover_at(pos(to));
        h.run_steps(2);
        h.event(press(to, false));
        h.run_steps(8);
    }
    on(&mut h, "Accounts");
    shot(&mut h, "narrow-sidebars");
}

#[cfg(windows)]
const REPLY: &str = "Here is a calm opening, about **eight seconds** long:\n\n> The city holds its breath. Then the first drop falls.\n\nIt starts as the camera reaches the window. I put the timing into the scene file:\n\n```python\n# Seconds from the start of the scene\nopening = Line(text=\"The city holds its breath.\", start=1.5)\nadd(opening, fade=0.4)\n```\n\n- Voice: low and slow, no music under the first line\n- Rain: begins at 4.2 seconds\n\nThe pacing follows the [storyboard](https://example.com/storyboard).";
