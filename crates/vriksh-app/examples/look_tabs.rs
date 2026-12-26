#![cfg(windows)]
//! Pictures of the tabs in the title bar and of the projects while they slide open. No agent is started.
//!
//! `cargo run -p vriksh-app --example look_tabs -- <folder for the pictures> [scale]`

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::PathBuf;
use vriksh_app::app::{settings::Section, VrikshApp};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::projects::Project;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    // Made and deleted here, with names that may be shown to anyone.
    let base = PathBuf::from(r"C:\Users\Public\Vriksh tabs pictures");
    let _ = std::fs::remove_dir_all(&base);
    for (name, size) in [("wide", [1180.0, 780.0]), ("small", [760.0, 480.0])] {
        let data = base.join(name);
        std::fs::create_dir_all(&data).unwrap();
        let chats = data.join("chats.db");
        let store = Store::open(&chats).unwrap();
        store.add_first_five().unwrap();
        for title in ["Pottery site", "Rain film", "Seed shop"] {
            let path = data.join(title);
            std::fs::create_dir_all(&path).unwrap();
            let path = path.display().to_string();
            store.add_project(&Project { id: 0, name: title.into(), primary: path.clone(), folders: vec![path], pinned: false }).unwrap();
        }
        drop(store);
        let programs = Programs { data: Some(data.clone()), ..Programs::default() };
        let mut ready = false;
        let mut h: Window = Harness::builder().with_size(size).with_pixels_per_point(scale).with_step_dt(1.0 / 60.0).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    look::set_calm(ui.ctx(), false);
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()).draw(ui);
            },
            None,
        );
        let shot = |h: &mut Window, what: &str| h.render().unwrap().save(folder.join(format!("tabs-{what}-{name}.png"))).unwrap();
        h.run_steps(4);
        let begin = |h: &mut Window, at: usize, title: &str| {
            if at > 0 {
                h.get_by_label("New tab").click();
                h.run_steps(4);
            }
            let a = h.state_mut().as_mut().unwrap();
            if at < 2 {
                a.choose_folder(&data.join("Pottery site"));
            }
            let tab = &mut a.tabs[at];
            tab.sent(&a.store, format!("Please help me with this: {title}"));
            tab.apply(&a.store, Event::Text { item: "m".into(), delta: format!("<chat-name>{title}</chat-name>\n\nI looked at it. The first part is ready.") });
            tab.chat.title = title.into();
            tab.save(&a.store);
            tab.problem = None;
            h.run_steps(2);
        };
        for (at, title) in ["Glaze colours", "Shop checkout", "Opening scene", "Seed photos"].into_iter().enumerate() {
            begin(&mut h, at, title);
        }
        let a = h.state_mut().as_mut().unwrap();
        for at in [0, 3] {
            a.tabs[at].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
        }
        let ask = Ask::Permission { title: "Run a command".into(), detail: "npm test".into(), reason: String::new(), can_remember: true };
        a.tabs[2].apply(&a.store, Event::Ask { id: "1".into(), ask });
        a.active = 1;
        h.run_steps(60);
        shot(&mut h, "top");
        let inactive = h.get_by_label("Tab Glaze colours").rect().center();
        h.hover_at(inactive);
        h.run_steps(60);
        shot(&mut h, "pointer");
        h.hover_at(egui::pos2(size[0] / 2.0, size[1] / 2.0));
        h.run_steps(20);
        for (step, frames) in [("closing", 6), ("closed", 40)] {
            if step == "closing" {
                h.get_by_label("Projects").click();
            }
            h.run_steps(frames);
            shot(&mut h, step);
        }
        h.get_by_label("Projects").click();
        h.run_steps(8);
        shot(&mut h, "opening");
        h.run_steps(40);
        for at in 4..12 {
            begin(&mut h, at, "Another long name of a chat");
        }
        h.run_steps(60);
        shot(&mut h, "many");
        h.state_mut().as_mut().unwrap().settings = Some(Section::Look);
        h.run_steps(30);
        shot(&mut h, "settings");
        h.state_mut().as_mut().unwrap().settings = None;
        h.state_mut().as_mut().unwrap().set_side_tabs(true);
        h.run_steps(60);
        shot(&mut h, "side");
    }
    let _ = std::fs::remove_dir_all(&base);
}
