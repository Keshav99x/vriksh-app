//! Exercises the memory review and reply details in a temporary project.
//!
//! look_review <picture folder> [scale]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::agent::*;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    for (name, size) in [("wide", [1180.0, 780.0]), ("narrow", [760.0, 560.0])] {
        let data = tempfile::tempdir().unwrap();
        let project = data.path().join("rain-film");
        std::fs::create_dir_all(&project).unwrap();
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
        let shot = |h: &mut Harness<'static, Option<VrikshApp>>, what: &str| {
            h.render().unwrap().save(folder.join(format!("chat-{what}-{name}-{percent}.png"))).unwrap()
        };

        let a = h.state_mut().as_mut().unwrap();
        let tab = &mut a.tabs[0];
        tab.chat.project = project.display().to_string();
        tab.sent(&a.store, "How should the film open?".into());
        tab.apply(&a.store, Event::Text { item: "m".into(), delta: "Open on the street just before the rain.".into() });
        tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        tab.problem = None;
        let reply = tab.messages.iter_mut().find(|m| m.role == vriksh_core::store::Role::Agent).unwrap();
        reply.sent_memory = Some(vec![
            ("Project and shared rules".into(), "Active instructions:\n- Show the first drop on a window.".into()),
            ("Matching notes".into(), "[How it works now] The opening lasts five seconds.".into()),
        ]);
        let click = |h: &mut Harness<'static, Option<VrikshApp>>, label: &str| {
            h.get_all_by_label(label).next().unwrap_or_else(|| panic!("Missing {label}")).click();
            h.run_steps(12);
        };
        h.run_steps(14);
        shot(&mut h, "closed");
        click(&mut h, "Memory sent");
        shot(&mut h, "open");
        click(&mut h, "Memory");
        shot(&mut h, "menu");
        click(&mut h, "Review memory");
        shot(&mut h, "empty");
        h.key_press(egui::Key::Escape);
        h.run_steps(10);
        std::fs::write(project.join("AGENTS.md"), "# Rules\n- Show the first drop on a window.\n- Keep the opening under five seconds.").unwrap();
        std::fs::write(project.join("Cargo.toml"), "[package]\nversion='2.1.0'").unwrap();
        use vriksh_core::memory::{record, Notes, Task};
        record(
            &project,
            &Task { when: "2026-12-30", chat: 1, title: "Rain", agent: "Demo", asked: "Go", outcome: "Finished" },
            &Notes { facts: vec![("Version".into(), "2.0.0".into())], ..Notes::default() },
        )
        .unwrap();
        click(&mut h, "Memory");
        click(&mut h, "Review memory");
        shot(&mut h, "review");
        click(&mut h, "Update");
        shot(&mut h, "saved");
        click(&mut h, "Share rule");
        shot(&mut h, "shared");
        assert!(vriksh_core::memory::for_helper(&project).contains("first drop"));
        h.key_press(egui::Key::Escape);
        h.run_steps(10);
        let a = h.state_mut().as_mut().unwrap();
        let reply = a.tabs[0].messages.iter_mut().find(|m| m.sent_memory.is_some()).unwrap();
        reply.sent_memory = Some(Vec::new());
        reply.drawn = None;
        h.run_steps(10);
        shot(&mut h, "no-new");
        record(
            &project,
            &Task { when: "2026-12-30", chat: 1, title: "Rain", agent: "Demo", asked: "Go", outcome: "Finished" },
            &Notes { decisions: vec!["Read src/old.rs".into()], ..Notes::default() },
        )
        .unwrap();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
        h.run_steps(12);
        h.event(egui::Event::Text("Review memory".into()));
        h.run_steps(10);
        shot(&mut h, "command");
        h.key_press(egui::Key::Enter);
        h.run_steps(10);
        shot(&mut h, "archive");
        click(&mut h, "Archive");
        assert!(!vriksh_core::memory::review::scan(&project).unwrap().iter().any(|s| s.line.contains("old.rs")));
    }
}
