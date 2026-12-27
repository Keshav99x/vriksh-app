//! Draws the list of changed files in every state, in a made-up project.
//!
//! look_files <picture folder>

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::{fs, path::PathBuf, time::Duration};
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::agent::*;
    type Window = Harness<'static, Option<VrikshApp>>;

    fn app(h: &mut Window) -> &mut VrikshApp {
        h.state_mut().as_mut().unwrap()
    }
    let settle = |h: &mut Window| {
        app(h).snapshots.as_ref().unwrap().wait(Duration::from_secs(20));
        h.run_steps(6);
    };

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    fs::create_dir_all(&folder).unwrap();
    for (name, size, scale) in [("wide", [1180.0, 900.0], 1.5), ("narrow", [760.0, 560.0], 1.0)] {
        let place = tempfile::tempdir().unwrap();
        let project = place.path().join("garden-shop");
        fs::create_dir_all(project.join("src")).unwrap();
        let shop = "import { seeds } from \"./seeds\";\n\nexport function list() {\n    return seeds;\n}\n\nexport function price(seed) {\n    return seed.price;\n}\n";
        fs::write(project.join("src/shop.ts"), shop).unwrap();
        fs::write(project.join("src/old-filter.ts"), "export const filter = [];\n").unwrap();
        fs::write(project.join("photo.jpg"), [0, 1, 2]).unwrap();
        fs::write(project.join(".env"), "KEY=").unwrap();
        let programs = Programs { codex: Some("made-up/agent.exe".into()), data: Some(place.path().to_owned()), ..Programs::default() };
        let (chats, mut ready) = (place.path().join("chats.db"), false);
        let mut h: Window = Harness::builder().with_size(size).with_pixels_per_point(scale).allow_missing_glyphs().wgpu().build_ui_state(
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
        let shot = |h: &mut Window, what: &str| {
            h.run_steps(20);
            h.render().unwrap().save(folder.join(format!("files-{name}-{what}.png"))).unwrap();
        };
        let click = |h: &mut Window, label: &str| {
            h.get_by_label(label).click();
            h.run_steps(20);
        };
        let turn = |h: &mut Window, asked: &str, said: &str, act: &dyn Fn()| {
            std::thread::sleep(Duration::from_millis(80));
            let a = app(h);
            a.tabs[0].sent(&a.store, asked.into());
            settle(h);
            act();
            let a = app(h);
            let step = |status| Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "npm run build".into(), status };
            for event in [step(ToolStatus::Running), step(ToolStatus::Done), Event::Message { item: "m".into(), text: said.into() }, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }] {
                a.tabs[0].apply(&a.store, event);
            }
            settle(h);
            a_problem_free(h);
        };
        fn a_problem_free(h: &mut Window) {
            app(h).tabs[0].problem = None;
        }
        app(&mut h).tabs[0].chat.project = project.display().to_string();
        let write = |name: &str, text: &str| fs::write(project.join(name), text).unwrap();
        turn(&mut h, "Add a filter for sun and shade", "The shop has a filter now. It compares the light value of each seed with what the visitor chose.", &|| {
            write("src/shop.ts", &shop.replace("    return seeds;", "    return seeds.filter(fits);").replace("price(seed)", "price(seed, amount = 1)").replace("seed.price;", "seed.price * amount;"));
            write("src/filter.ts", "export function fits(seed) {\n    return seed.light === chosen();\n}\n");
            fs::remove_file(project.join("src/old-filter.ts")).unwrap();
            fs::write(project.join("photo.jpg"), [0, 1, 2, 3]).unwrap();
            write(".env", "KEY=1");
        });
        shot(&mut h, "1-closed");
        click(&mut h, "5 files changed");
        click(&mut h, "src/shop.ts");
        shot(&mut h, "2-open");
        click(&mut h, "Undo src/filter.ts");
        shot(&mut h, "3-one-undone");
        write("src/shop.ts", "mine");
        click(&mut h, "Undo all");
        shot(&mut h, "4-asks");
        click(&mut h, "Undo anyway");
        shot(&mut h, "5-all-undone");
        click(&mut h, "Settings");
        click(&mut h, "Files");
        shot(&mut h, "6-settings");
    }
}
