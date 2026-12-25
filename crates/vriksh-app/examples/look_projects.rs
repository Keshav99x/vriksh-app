//! Draws the projects in the sidebar and their boxes in all states, with made-up names, without a screen.
//!
//! look_projects <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::{agent::AgentKind, projects::Project, store::{Chat, Role, Store}};
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    type Window = Harness<'static, Option<VrikshApp>>;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let percent = (scale * 100.0) as u32;
    // Made and deleted here, with names that may be shown to anyone.
    let base = PathBuf::from(r"C:\Users\Public\Vriksh pictures");
    let _ = std::fs::remove_dir_all(&base);
    let place = |name: &str| {
        let folder = base.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    };
    for (name, size) in [("wide", [1180.0, 780.0]), ("narrow", [760.0, 560.0])] {
        for filled in [false, true] {
            let data = tempfile::tempdir().unwrap();
            let chats = data.path().join("chats.db");
            let store = Store::open(&chats).unwrap();
            store.add_first_five().unwrap();
            if filled {
                let path = |n: &str| place(n).display().to_string();
                for (n, (title, folders, pinned)) in [
                    ("Birthday clip", vec![path("birthday")], false),
                    ("An old one with its drive unplugged", vec![r"Q:\holiday".into()], false),
                    ("Website for the pottery studio in the old town", vec![path("pottery-site"), path("pottery-photos")], false),
                    ("Rain film", vec![path("rain-film"), path("sound"), path("references"), path("a folder with quite a long name for a list"), path("exports"), path("voice")], true),
                ]
                .into_iter()
                .enumerate()
                {
                    let id = store.add_project(&Project { id: 0, name: title.into(), primary: folders[0].clone(), folders: folders.clone(), pinned }).unwrap();
                    let titles: &[&str] = if n == 3 { &["Name the three scenes", "Make the second scene slower, and keep the sound"] } else { &["First ideas"] };
                    for t in titles {
                        let chat = Chat {
                            id: 0, title: t.to_string(), project: folders[0].clone(), agent: AgentKind::Claude, account: "claude".into(),
                            model: None, effort: None, mode: "default".into(), conversation: None, open: n == 3 && t.starts_with("Name"),
                        };
                        let chat = store.add_chat(&chat).unwrap();
                        store.add_message(chat, Role::User, t, &[]).unwrap();
                        store.add_message(chat, Role::Agent, "The street, the window and the roof.", &[]).unwrap();
                        store.set_chat_project(chat, id).unwrap();
                    }
                }
            }
            drop(store);
            let mut ready = false;
            let mut h: Window = Harness::builder().with_size(size).with_pixels_per_point(scale).with_step_dt(1.0 / 60.0).allow_missing_glyphs().wgpu().build_ui_state(
                move |ui, app: &mut Option<VrikshApp>| {
                    if !std::mem::replace(&mut ready, true) {
                        look::apply(ui.ctx());
                        egui_extras::install_image_loaders(ui.ctx());
                        return;
                    }
                    app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, Programs::default(), Default::default()).unwrap()).draw(ui);
                },
                None,
            );
            h.run_steps(30);
            std::thread::sleep(std::time::Duration::from_millis(300));
            h.run_steps(30);
            // No agent is there, which the chats would say.
            h.state_mut().as_mut().unwrap().tabs.iter_mut().for_each(|t| t.problem = None);
            let shot = |h: &mut Window, what: &str| h.render().unwrap().save(folder.join(format!("projects-{what}-{name}-{percent}.png"))).unwrap();
            let point = |h: &mut Window, label: &str| {
                let at = h.get_all_by_label(label).map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
                h.hover_at(at);
                h.run_steps(20);
            };
            if !filled {
                shot(&mut h, "none");
                h.get_by_label("New project").click();
                h.run_steps(6);
                shot(&mut h, "new-growing");
                h.run_steps(30);
                shot(&mut h, "new");
                let folders = vec![place("rain-film"), place("sound"), place("references")];
                h.state_mut().as_mut().unwrap().add_folders(folders);
                h.run_steps(30);
                shot(&mut h, "new-folders");
                h.get_by_label("Create").click();
                h.run_steps(40);
                shot(&mut h, "made");
                continue;
            }
            h.get_all_by_label("Rain film").min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
            h.run_steps(30);
            h.hover_at(egui::pos2(size[0] / 2.0, 200.0));
            h.run_steps(10);
            shot(&mut h, "list");
            point(&mut h, "Website for the pottery studio in the old town");
            shot(&mut h, "hover-long");
            point(&mut h, "Rain film");
            shot(&mut h, "hover-pinned");
            h.get_by_label("Project settings").click();
            h.run_steps(5);
            shot(&mut h, "settings-growing");
            h.run_steps(30);
            shot(&mut h, "settings");
            point(&mut h, "sound, Make primary");
            shot(&mut h, "settings-folder");
            h.key_press(egui::Key::Escape);
            h.run_steps(30);
            point(&mut h, "Projects");
            shot(&mut h, "hover-title");
            h.get_by_label("Projects").click();
            h.run_steps(30);
            shot(&mut h, "closed");
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
