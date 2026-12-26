//! Draws the page about tools and its questions with made-up names, without a screen, an agent or a real server.
//!
//! look_tools <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use serde_json::json;
    use std::path::PathBuf;
    use vriksh_app::{app::VrikshApp, look, programs::Programs, tab::Asking};
    use vriksh_core::agent::Ask;
    use vriksh_core::projects::Project;
    use vriksh_core::servers::{self, Tool};
    use vriksh_core::store::Store;
    type Window = Harness<'static, Option<VrikshApp>>;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    // Made and deleted here, with names that may be shown to anyone.
    let base = PathBuf::from(r"C:\Users\Public\Vriksh tools pictures");
    let _ = std::fs::remove_dir_all(&base);
    for (name, size) in [("wide", [1180.0, 780.0]), ("narrow", [760.0, 560.0])] {
        let (data, user, shop) = (base.join(name), base.join(format!("user {name}")), base.join("seed-shop"));
        for place in [&data, &shop, &user.join(".codex")] {
            std::fs::create_dir_all(place).unwrap();
        }
        std::fs::write(user.join(".codex/config.toml"), "[mcp_servers.blender]\n[mcp_servers.notes]\n[plugins.\"pdf@example\"]\n[plugins.\"slides@example\"]\n").unwrap();
        for (skill, about) in [("small-reports", "Writes short reports from a table of numbers"), ("release-notes", "Turns a list of changes into notes that anyone can read")] {
            let place = base.join("from").join(skill);
            std::fs::create_dir_all(&place).unwrap();
            std::fs::write(place.join("SKILL.md"), format!("---\nname: {skill}\ndescription: {about}\n---\n")).unwrap();
        }
        let chats = data.join("chats.db");
        let store = Store::open(&chats).unwrap();
        store.add_first_five().unwrap();
        let path = shop.display().to_string();
        store.add_project(&Project { id: 0, name: "Seed shop".into(), primary: path.clone(), folders: vec![path.clone()], pinned: false }).unwrap();
        let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
        drop(store);
        let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), data: Some(data), user: Some(user), ..Programs::default() };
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
        let percent = (scale * 100.0) as u32;
        let shot = |h: &mut Window, what: &str| {
            h.run_steps(30);
            h.render().unwrap().save(folder.join(format!("tools-{what}-{name}-{percent}.png"))).unwrap();
        };
        let click = |h: &mut Window, label: &str| {
            let found = h.get_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
            found.unwrap().click_accesskit();
            h.run_steps(20);
        };
        let write = |h: &mut Window, label: &str, text: &str| {
            h.get_all_by_label(label).last().unwrap().focus();
            h.run_steps(2);
            h.event(egui::Event::Text(text.into()));
            h.run_steps(2);
        };
        h.run_steps(4);
        h.state_mut().as_mut().unwrap().choose_folder(&shop);
        h.run_steps(4);
        click(&mut h, "Settings");
        click(&mut h, "Tools");
        shot(&mut h, "empty");
        click(&mut h, "Add a server");
        write(&mut h, "Name", "weather");
        write(&mut h, "Command", "npx -y made-up-weather-server@1.2.3");
        click(&mut h, "Add a key");
        write(&mut h, "Name of key 1", "WEATHER_KEY");
        write(&mut h, "Value of key 1", "not a real one");
        shot(&mut h, "adding");
        click(&mut h, "Save");
        click(&mut h, "Run for the first time");
        shot(&mut h, "first-run");
        click(&mut h, "Cancel");
        click(&mut h, "Back to all");
        click(&mut h, "Add Blender");
        shot(&mut h, "blender-new");
        click(&mut h, "Run for the first time");
        shot(&mut h, "blender-first-run");
        click(&mut h, "Cancel");
        // What the real one would say, written by hand. It is never started here.
        let tool = |name: &str, about: &str, takes: serde_json::Value, only_reads| Tool {
            name: name.into(),
            description: about.into(),
            takes: json!({ "type": "object", "properties": takes }),
            only_reads,
        };
        let word = json!({ "type": "string" });
        let tools = vec![
            tool("execute_blender_code", "Runs Python code in Blender. Made-up description.", json!({ "code": word }), false),
            tool("look", "A picture of the 3D view. Made-up description.", json!({}), true),
            tool("get_scene_info", "The objects in the scene. Made-up description.", json!({}), true),
            tool("generate_3d", "Makes a model with an online service. Made-up description.", json!({ "text": word }), false),
        ];
        let a = h.state_mut().as_mut().unwrap();
        let server = a.added.servers.iter_mut().find(|s| servers::is_blender(s)).unwrap();
        server.agree();
        server.look_again(tools);
        servers::first_ticks(server);
        a.store.save_server(server).unwrap();
        shot(&mut h, "blender-top");
        let tick = h.get_by_label("blender: this chat");
        tick.click_accesskit();
        h.run_steps(5);
        h.get_all_by_label_contains("Codex 1 also has").next().unwrap().scroll_to_me();
        shot(&mut h, "blender-steps");
        click(&mut h, "Back to all");
        shot(&mut h, "servers");
        for skill in ["small-reports", "release-notes"] {
            h.state_mut().as_mut().unwrap().add_skill(&base.join("from").join(skill));
        }
        click(&mut h, "Skills");
        click(&mut h, "small-reports: on in this project");
        shot(&mut h, "skills");
        click(&mut h, "Plugins");
        shot(&mut h, "plugins");
        click(&mut h, "Back to chats");
        click(&mut h, "Memory");
        shot(&mut h, "chat-menu");
        h.key_press(egui::Key::Escape);
        h.run_steps(20);
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].sent(&a.store, "Make the pot on the table blue".into());
        let server = a.added.servers.iter().find(|s| servers::is_blender(s)).unwrap();
        let code = "import bpy\n\npot = bpy.data.objects[\"Pot\"]\nblue = bpy.data.materials.new(\"Blue\")\nblue.diffuse_color = (0.1, 0.2, 0.8, 1.0)\npot.data.materials.clear()\npot.data.materials.append(blue)\n\nfor name in (\"Lid\", \"Handle\"):\n    part = bpy.data.objects.get(name)\n    if part:\n        part.data.materials.clear()\n        part.data.materials.append(blue)\n";
        let warning = "The chat “Table lamp” may be running the Blender server from Codex 1's own settings. Two at once can get in each other's way: close that chat first, or go on only if it is not using Blender.";
        let ask: Ask = servers::question(server, &server.tools[0], &json!({ "code": code }), "Claude Code", warning);
        a.tabs[0].asks.push(Asking::new("picture".into(), ask));
        a.tabs[0].problem = None;
        shot(&mut h, "call");
    }
    std::fs::remove_dir_all(&base).unwrap();
}
