//! Draws the memory of all projects in all its states with made-up words, without a screen and without any agent.
//! It also prints what the memory adds to a conversation.
//!
//! look_memory <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::{Path, PathBuf};
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::agent::*;
    use vriksh_core::everywhere::{Everywhere, Kept, ABOUT_BRIEF, BRIEF, HINT};
    use vriksh_core::projects::Project;
    use vriksh_core::store::Store;
    type Window = Harness<'static, Option<VrikshApp>>;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    // Made and deleted here, with names that may be shown to anyone.
    let base = PathBuf::from(r"C:\Users\Public\Vriksh memory pictures");
    let _ = std::fs::remove_dir_all(&base);
    let place = |name: &str| {
        let folder = base.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder.display().to_string()
    };
    for (name, size) in [("wide", [1180.0, 780.0]), ("narrow", [760.0, 560.0])] {
        let data = tempfile::tempdir().unwrap();
        let (chats, memory) = (data.path().join("chats.db"), base.join(format!("user {name}")).join(".vriksh"));
        std::fs::create_dir_all(memory.parent().unwrap()).unwrap();
        let store = Store::open(&chats).unwrap();
        store.add_first_five().unwrap();
        for (title, path) in [("Pottery site", place("pottery-site")), ("Rain film", place("rain-film")), ("Seed shop", place("seed-shop"))] {
            store.add_project(&Project { id: 0, name: title.into(), primary: path.clone(), folders: vec![path], pinned: false }).unwrap();
        }
        drop(store);
        let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
        let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), memory: Some(memory.clone()), ..Programs::default() };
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
            h.render().unwrap().save(folder.join(format!("memory-{what}-{name}-{percent}.png"))).unwrap();
        };
        let click = |h: &mut Window, label: &str| {
            let found = h.get_all_by_label(label).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
            found.unwrap().click();
            h.run_steps(20);
        };
        let task = |h: &mut Window, notes: &str| {
            let a = h.state_mut().as_mut().unwrap();
            let tab = &mut a.tabs[0];
            tab.sent(&a.store, "Build the page where people pay".into());
            tab.apply(&a.store, Event::Text { item: "m".into(), delta: format!("The page is ready, and paying works with the test cards.\n```vriksh-notes\n{notes}\n```") });
            tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
            tab.problem = None;
        };
        h.run_steps(4);
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].chat.project = base.join("seed-shop").display().to_string();
        a.tabs[0].project = a.projects.iter().find(|p| p.name == "Seed shop").cloned();
        click(&mut h, "Settings");
        shot(&mut h, "settings");
        click(&mut h, "Memory");
        shot(&mut h, "page-empty");
        click(&mut h, "Back to chats");
        // A file where the folder should be: it cannot be written to.
        std::fs::write(&memory, "").unwrap();
        task(&mut h, r#"{"why": "learned", "changes": ["The page"], "summary": "A shop for seeds, with a page to pay on.", "elsewhere": ["Pay with test cards first"], "about_me": ["Explain in simple words, with the result first"]}"#);
        shot(&mut h, "blocked");
        std::fs::remove_file(&memory).unwrap();
        click(&mut h, "Try again");
        shot(&mut h, "card");
        click(&mut h, "Remember");
        shot(&mut h, "saved");
        let a = h.state_mut().as_mut().unwrap();
        let at = a.tabs[0].messages.iter().rposition(|m| m.undo.is_some()).unwrap();
        a.tabs[0].undo_saved(&a.store, at);
        shot(&mut h, "undone");
        // More of it, and one folder that is gone.
        let more = Everywhere::new(memory.clone(), []);
        let kept = |name: &str, path: &str, summary: &str| Kept { day: "2026-12-24".into(), name: name.into(), folder: path.into(), summary: summary.into(), worked: vec!["Small steps, each one tried in the browser".into()], ..Kept::default() };
        more.save(&Kept { about: vec!["Explain in simple words, with the result first".into(), "Ask before deleting anything".into()], ..kept("Rain film", &place("rain-film"), "A short film in three scenes.") }).unwrap();
        more.save(&kept("Holiday map", r"Q:\holiday-map", "A map of places to visit.")).unwrap();
        click(&mut h, "Settings");
        click(&mut h, "Memory");
        shot(&mut h, "page");
        h.state_mut().as_mut().unwrap().page.as_mut().unwrap().about.push_str("- Never use red\n");
        shot(&mut h, "page-typed");
        click(&mut h, "Clear everything");
        shot(&mut h, "clear");
        click(&mut h, "Cancel");
        click(&mut h, "Close without saving");
        let at = h.get_all_by_label("Rain film").map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
        h.hover_at(at);
        h.run_steps(20);
        click(&mut h, "Project settings");
        click(&mut h, "Keep out of Vriksh's memory");
        shot(&mut h, "project-switch");
        if name == "wide" {
            let here = Path::new(r"C:\nowhere");
            let about = more.about(here);
            let found = more.recall(here, "how did paying work in the shop").unwrap();
            let rough = |text: &str| text.len() * 10 / 35;
            println!("instructions: {} tokens, once in a conversation", rough(ABOUT_BRIEF) + rough(BRIEF));
            println!("the sentence about recall: {} tokens, once", rough(HINT));
            let tool = vriksh_core::everywhere::tool(std::sync::Arc::new(Everywhere::new(memory.clone(), [])));
            println!("the tool's own words: {} tokens, once", rough(&format!("{}{}{:?}", tool.name, tool.description, tool.takes)));
            println!("about-me with two lines: {} tokens, once\n{about}", rough(&about));
            println!("one look: {} tokens\n{found}", rough(&found));
            // All of it at its longest.
            more.save(&Kept { about: (0..200).map(|n| format!("Rule {n} says something of a usual length here")).collect(), ..kept("Seed shop", &place("seed-shop"), "Seeds") }).unwrap();
            for n in 0..40 {
                more.save(&kept(&format!("Shop {n}"), &place(&format!("shop {n}")), &"Another shop with a long summary. ".repeat(6))).unwrap();
            }
            println!("at most: about-me {}, one look {}", rough(&more.about(here)), rough(&more.recall(here, "shop").unwrap()));
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
