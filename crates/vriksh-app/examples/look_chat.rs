//! Draws the chat in all its states with made-up words, without a screen and without any agent.
//!
//! look_chat <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::agent::*;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    for (name, size) in [("wide", [1180.0, 780.0]), ("narrow", [760.0, 560.0])] {
        let data = tempfile::tempdir().unwrap();
        let project = data.path().join("rain-film");
        std::fs::create_dir_all(&project).unwrap();
        let sketch = project.join("sketch.png");
        image::RgbImage::from_fn(320, 180, |x, y| image::Rgb([(60 + x / 3) as u8, (70 + y / 2) as u8, 120])).save(&sketch).unwrap();
        let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
        let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), ..Programs::default() };
        let (chats, mut ready) = (data.path().join("chats.db"), false);
        let mut h = Harness::builder().with_size(size).with_pixels_per_point(scale).allow_missing_glyphs().wgpu().build_ui_state(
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
        let percent = (scale * 100.0) as u32;
        let shot = |h: &mut Harness<'static, Option<VrikshApp>>, what: &str| h.render().unwrap().save(folder.join(format!("chat-{what}-{name}-{percent}.png"))).unwrap();
        let a = h.state_mut().as_mut().unwrap();
        let tab = &mut a.tabs[0];
        tab.chat.project = project.display().to_string();
        let ended = |outcome| Event::TurnEnded { outcome, message: String::new() };
        for (asked, said) in [
            ("Name the three scenes of the rain film", "1. The street, before the rain\n2. The window, with the first drop\n3. The roof, when it stops"),
            ("Which one should open the film? Keep in mind that the voice starts early, and that the second scene is the one everybody will remember.", "The **street**. It is quiet, so the first drop in the second scene has something to break."),
            ("Write one line for it", "> The city holds its breath.\n\nIt takes about two seconds to say."),
        ] {
            tab.sent(&a.store, asked.into());
            tab.apply(&a.store, Event::Text { item: "m".into(), delta: said.into() });
            tab.apply(&a.store, ended(Outcome::Finished));
        }
        tab.problem = None;
        tab.messages.iter_mut().enumerate().for_each(|(n, m)| m.at -= 60 * (33 - 5 * n as i64));
        tab.like(&a.store, 3, true);
        h.run_steps(24);
        shot(&mut h, "rest");
        let own = |h: &Harness<'static, Option<VrikshApp>>| h.get_all_by_label("Write one line for it").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
        let at = own(&h);
        h.hover_at(at);
        h.run_steps(12);
        shot(&mut h, "own-message");
        h.get_by_label("Edit").click();
        h.run_steps(8);
        shot(&mut h, "changing");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].draft = "Now draw it like this sketch".into();
        a.tabs[0].images = vec![sketch];
        h.run_steps(8);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let at = h.get_by_label("Send").rect().center();
        shot(&mut h, "ready");
        h.hover_at(at);
        h.run_steps(8);
        shot(&mut h, "ready-hover");
        h.hover_at(egui::pos2(size[0] / 2.0, 200.0));
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].sent(&a.store, "Now draw it like this sketch".into());
        h.run_steps(30);
        shot(&mut h, "working");
        h.hover_at(at);
        h.run_steps(8);
        shot(&mut h, "working-hover");
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].stopping = Some(std::time::Instant::now());
        h.run_steps(12);
        shot(&mut h, "stopping");
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].apply(&a.store, ended(Outcome::Stopped));
        h.hover_at(egui::pos2(size[0] / 2.0, 200.0));
        h.run_steps(16);
        shot(&mut h, "stopped");
        std::fs::write(project.join("project.md"), "<!-- vriksh:instructions -->\n- One shot for each line\n<!-- /vriksh:instructions -->\n<!-- vriksh:limits -->\n- No people in the film\n<!-- /vriksh:limits -->\n").unwrap();
        h.get_by_label("Agent").click();
        h.run_steps(6);
        h.get_by_label("Codex").click();
        h.run_steps(6);
        h.get_by_label("Codex 1").click();
        h.run_steps(16);
        shot(&mut h, "switched");
        h.get_by_label_contains("Hands over about").click();
        h.run_steps(16);
        shot(&mut h, "handed-over");
        h.get_by_label("Approvals").click();
        h.run_steps(12);
        shot(&mut h, "approvals");
    }
}
