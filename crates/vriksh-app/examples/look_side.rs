//! Draws the panel beside the chat in every state, with stand-ins for the agent and the browser.
//!
//! look_side <picture folder> <folder of fake-agent.exe and fake-browser.exe> [part of a name]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    use vriksh_app::{app::VrikshApp, look, programs::{Browsers, Programs}, tab::Tab};
    use vriksh_core::agent::*;
    use vriksh_core::store::Role;
    type Window = Harness<'static, Option<VrikshApp>>;

    fn app(h: &mut Window) -> &mut VrikshApp {
        h.state_mut().as_mut().unwrap()
    }

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let fakes = PathBuf::from(std::env::args().nth(2).expect("the folder of the stand-ins"));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, size, scale) in [("wide", [1180.0, 780.0], 1.5), ("narrow", [760.0, 480.0], 1.5), ("large", [1600.0, 900.0], 1.0)] {
        if std::env::args().nth(3).is_some_and(|only| only != name) {
            continue;
        }
        let place = tempfile::tempdir_in(&fakes).unwrap();
        let project = place.path().join("garden-shop");
        std::fs::create_dir_all(&project).unwrap();
        let fake = || Some(fakes.join("fake-browser.exe"));
        let programs = Programs {
            claude: Some(fakes.join("fake-agent.exe")),
            data: Some(place.path().to_owned()),
            browsers: Browsers { program: fake(), node: fake(), playwright: fake() },
            ..Programs::default()
        };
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
        let steps = |h: &mut Window, n: usize| (0..n).for_each(|_| { h.step(); std::thread::sleep(std::time::Duration::from_millis(8)); });
        let shot = |h: &mut Window, what: &str| {
            h.run_steps(4);
            h.render().unwrap().save(folder.join(format!("side-{name}-{what}.png"))).unwrap();
        };
        let click = |h: &mut Window, label: &str| {
            h.get_by_label(label).click();
            steps(h, 40);
        };
        let ended = |h: &mut Window| {
            for _ in 0..400 {
                h.step();
                let a = h.state().as_ref().unwrap();
                if a.tabs.iter().chain(a.sides.values()).all(|t| !t.busy) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            steps(h, 10);
        };
        h.run_steps(4);
        let a = app(&mut h);
        a.tabs[0].chat.project = project.display().to_string();
        steps(&mut h, 20);
        click(&mut h, "Open side chat");
        shot(&mut h, "1-new-chat");

        // The main chat has some work behind it and some before it.
        let a = app(&mut h);
        let (store, tab) = (&a.store, &mut a.tabs[0]);
        tab.sent(store, "Build the page for the balcony seeds, with a filter for sun and shade".into());
        tab.apply(store, Event::Text { item: "a".into(), delta: "I will read how the shop is built first, then add the page.\n".into() });
        let step = |tab: &mut Tab, n: usize, title: &str, detail: &str, status| {
            tab.apply(store, Event::Tool { item: format!("t{n}"), title: title.into(), detail: detail.into(), status });
        };
        step(tab, 1, "Read a file", "src/shop.ts", ToolStatus::Done);
        step(tab, 2, "Change a file", "src/balcony.ts", ToolStatus::Done);
        tab.apply(store, Event::Text { item: "b".into(), delta: "The page is there. The filter compares the **light value** of each seed with what the visitor chose, and it debounces the slider so that the list does not flicker.\n\n- Sun: more than 6 hours\n- Shade: up to 3 hours\n".into() });
        tab.busy = false;
        steps(&mut h, 20);
        shot(&mut h, "2-offers");

        // Something is selected.
        let words = h.get_all_by_label_contains("debounces the slider").next().map(|n| n.rect());
        if let Some(rect) = words {
            let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let (from, to) = (rect.left_top() + egui::vec2(20., 10.), rect.left_top() + egui::vec2(rect.width() * 0.7, 32.));
            h.hover_at(from);
            h.run_steps(2);
            h.event(button(from, true));
            h.run_steps(2);
            h.hover_at(to);
            h.run_steps(3);
            h.event(button(to, false));
            h.run_steps(4);
            shot(&mut h, "3-selected");
            click(&mut h, "Ask about this");
            shot(&mut h, "4-quote");
            let main = app(&mut h).tabs[0].chat.id;
            app(&mut h).sides.get_mut(&main).unwrap().draft = "what is this".into();
            h.run_steps(3);
            h.key_press(egui::Key::Enter);
            ended(&mut h);
            let side = app(&mut h).sides.get_mut(&main).unwrap();
            if let Some(m) = side.messages.iter_mut().rfind(|m| m.role == Role::Agent) {
                m.text = "**Debouncing** means: wait until the slider rests for a moment, and only then filter the list (#6).\n\nWithout it, the list would be drawn again with every small move, which looks like flickering.".into();
                m.drawn = None;
            }
            shot(&mut h, "5-answer");
        }

        // The main agent works, and the side chat is asked meanwhile.
        app(&mut h).tabs[0].draft = "work on the tests".into();
        h.run_steps(3);
        h.get_all_by_role(egui::Role::MultilineTextInput).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        steps(&mut h, 60);
        let main = app(&mut h).tabs[0].chat.id;
        if app(&mut h).sides.contains_key(&main) {
            let a = app(&mut h);
            a.sides.get_mut(&main).unwrap().sent(&a.store, "How far is it, and how long will it still take?".into());
            shot(&mut h, "6-asked-while-working");
            let a = app(&mut h);
            let side = a.sides.get_mut(&main).unwrap();
            side.apply(&a.store, Event::Text { item: "z".into(), delta: "**1 of 3 points is done.** It has worked for 4 min 10 s and runs `plant --all` right now.\n\nLeft are the seeds and the watering. My estimate is 5 to 8 minutes more. It rests on its earlier turns here, which took 3 to 6 minutes.".into() });
            side.busy = false;
            side.problem = Some("This is how a warning looks in the narrow panel, with a longer text that needs two lines.".into());
            shot(&mut h, "7-warning");
            app(&mut h).sides.get_mut(&main).unwrap().problem = None;
            click(&mut h, "New side chat");
            shot(&mut h, "8-offers-while-working");
        }
        std::fs::write(project.join("go.txt"), "").unwrap();
        ended(&mut h);

        // The browser.
        shot(&mut h, "9a-list-done");
        app(&mut h).tabs[0].draft = r#"browse browser {"do":"open","url":"https://seeds.invalid/shop"}"#.into();
        h.run_steps(3);
        h.get_all_by_role(egui::Role::MultilineTextInput).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        steps(&mut h, 150);
        if h.query_by_label("Open the browser picture").is_some() {
            shot(&mut h, "9-browser-card");
            click(&mut h, "Open the browser picture");
            steps(&mut h, 100);
            shot(&mut h, "10-browser-large");
            click(&mut h, "Take over");
            steps(&mut h, 60);
            shot(&mut h, "11-browser-taken");
            click(&mut h, "Give back");
            click(&mut h, "Side chat");
        }
        click(&mut h, "Close the panel");
        shot(&mut h, "12-closed");
    }
}
