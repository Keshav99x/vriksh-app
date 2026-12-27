#![cfg(windows)]
//! Pictures of every section of the settings, with made-up accounts and projects. No agent is started.
//!
//! `cargo run -p vriksh-app --example look_settings -- <folder for the pictures> [scale]`

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::PathBuf;
use vriksh_app::app::{settings::Section, VrikshApp};
use vriksh_app::{look, programs::Programs};
use vriksh_core::projects::Project;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    // Made and deleted here, with names that may be shown to anyone.
    let base = PathBuf::from(r"C:\Users\Public\Vriksh settings pictures");
    let _ = std::fs::remove_dir_all(&base);
    for (name, size) in [("wide", [1180.0, 780.0]), ("small", [640.0, 520.0])] {
        let data = base.join(name);
        std::fs::create_dir_all(&data).unwrap();
        let (chats, memory) = (data.join("chats.db"), data.join(".vriksh"));
        let store = Store::open(&chats).unwrap();
        store.add_first_five().unwrap();
        for title in ["Pottery site", "Rain film", "Seed shop"] {
            let path = data.join(title);
            std::fs::create_dir_all(&path).unwrap();
            let path = path.display().to_string();
            store.add_project(&Project { id: 0, name: title.into(), primary: path.clone(), folders: vec![path], pinned: false }).unwrap();
        }
        drop(store);
        let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
        let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), memory: Some(memory), data: Some(data), own: Some("made-up/Vriksh.exe".into()), releases: Some(String::new()), ..Programs::default() };
        let mut ready = false;
        let mut h: Window = Harness::builder().with_size(size).with_pixels_per_point(scale).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()).draw(ui);
            },
            None,
        );
        let click = |h: &mut Window, label: &str| {
            h.get_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
            h.run_steps(12);
        };
        let shot = |h: &mut Window, what: &str| {
            h.hover_at(egui::pos2(size[0] - 8.0, size[1] - 8.0));
            h.run_steps(20);
            h.render().unwrap().save(folder.join(format!("settings-{what}-{name}.png"))).unwrap();
        };
        h.run_steps(4);
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].problem = None;
        a.known.insert("claude".into(), (true, "maya@example.com".into()));
        a.known.insert("codex-1".into(), (true, "maya@example.com".into()));
        a.known.insert("codex-2".into(), (false, String::new()));
        click(&mut h, "Settings");
        for section in Section::ALL {
            let label = section.words().0;
            click(&mut h, label);
            if section == Section::Memory {
                click(&mut h, "Add the 3 projects from your list");
                h.state_mut().as_mut().unwrap().page.as_mut().unwrap().about.push_str("\n- Use simple words\n- Ask before you install anything\n");
            }
            shot(&mut h, &label.to_lowercase());
        }
        let row = h.get_by_label("Tools").rect().center();
        h.hover_at(row);
        h.run_steps(20);
        h.render().unwrap().save(folder.join(format!("settings-pointer-{name}.png"))).unwrap();
        click(&mut h, "Agents");
        click(&mut h, "Options for Codex 2");
        h.run_steps(20);
        h.render().unwrap().save(folder.join(format!("settings-agent-options-{name}.png"))).unwrap();
        h.key_press(egui::Key::Escape);
        h.run_steps(6);
        click(&mut h, "Tools");
        click(&mut h, "Add a server");
        shot(&mut h, "tools-form");
        h.state_mut().as_mut().unwrap().pretend_release("0.26.0", None);
        click(&mut h, "Cancel");
        click(&mut h, "About");
        shot(&mut h, "about-update");
        click(&mut h, "Back to chats");
        shot(&mut h, "update-line");
        h.state_mut().as_mut().unwrap().pretend_release("0.26.0", Some(12_000_000));
        h.run_steps(4);
        shot(&mut h, "update-loading");
    }
    let _ = std::fs::remove_dir_all(&base);
}
