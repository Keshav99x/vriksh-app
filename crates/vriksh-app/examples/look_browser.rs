//! Draws the browser in a chat, with a made-up page and stand-ins for the agent and the browser.
//!
//! look_browser <picture folder> <folder of fake-agent.exe and fake-browser.exe>

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::{app::VrikshApp, look, programs::{Browsers, Programs}};
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    use vriksh_core::store::Role;
    type Window = Harness<'static, Option<VrikshApp>>;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let fakes = PathBuf::from(std::env::args().nth(2).expect("the folder of the stand-ins"));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, size, scale) in [("wide-150", [1180.0, 780.0], 1.5), ("wide-100", [1180.0, 780.0], 1.0), ("narrow-150", [760.0, 560.0], 1.5)] {
        if std::env::args().nth(3).is_some_and(|only| only != name) {
            continue;
        }
        let place = tempfile::tempdir_in(&fakes).unwrap();
        let project = place.path().join("garden-shop");
        std::fs::create_dir_all(&project).unwrap();
        let fake = || Some(fakes.join("fake-browser.exe"));
        let browsers = Browsers { program: fake(), node: fake(), playwright: None };
        let programs = Programs {
            claude: Some(fakes.join("fake-agent.exe")),
            data: Some(place.path().to_owned()),
            browsers,
            browser_tool: Some(vriksh_app::install::browser_tool()),
            downloads: Some(PathBuf::from(r"C:\Projects\Downloads")),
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
        let save = |h: &mut Window, what: &str| h.render().unwrap().save(folder.join(format!("browser-{what}-{name}.png"))).unwrap();
        let steps = |h: &mut Window, n: usize| (0..n).for_each(|_| { h.step(); std::thread::sleep(std::time::Duration::from_millis(15)); });
        let shot = |h: &mut Window, what: &str| {
            // The stand-in needs commands. A person would write this instead.
            let tab = &mut h.state_mut().as_mut().unwrap().tabs[0];
            tab.chat.title = "Seeds for the balcony".into();
            tab.messages.retain(|m| m.role != Role::Note);
            // The last question and what came of it are enough.
            let last = tab.messages.iter().rposition(|m| m.role == Role::User).unwrap_or_default();
            tab.messages.drain(..last);
            for message in &mut tab.messages {
                if message.text.starts_with("browse browser {\"do\":\"open\"") {
                    message.text = "Look in this shop for seeds that grow on a balcony".into();
                } else if message.text.starts_with("browse browser") {
                    message.text = "Save the photos too".into();
                } else if message.text.starts_with("answer:") {
                    message.text = "The shop has three kinds for balconies. The first one needs the least sun.".into();
                } else if message.text.starts_with("failed:") {
                    message.text = "I could not open the shop.".into();
                }
            }
            h.run_steps(3);
            // Paths and sizes as another PC would have them. Nothing is written there.
            let app = h.state_mut().as_mut().unwrap();
            let real = std::mem::replace(&mut app.tabs[0].chat.project, r"C:\Projects\garden-shop".into());
            app.browsing.places.clear();
            for file in &mut app.browsing.downloads {
                file.total = 48_300_000;
                if let vriksh_core::browse::Stage::Saved(place) = &mut file.stage {
                    *place = PathBuf::from(r"C:\Projects\garden-shop\downloads").join(&file.name);
                }
            }
            h.run_steps(2);
            save(h, what);
            h.state_mut().as_mut().unwrap().tabs[0].chat.project = real;
        };
        let send = |h: &mut Window, text: &str| {
            h.state_mut().as_mut().unwrap().tabs[0].draft = text.into();
            h.run_steps(3);
            // The message box of the main chat; the side chat has its own at the right.
            h.get_all_by_role(egui::Role::MultilineTextInput).min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
        };
        h.run_steps(4);
        h.state_mut().as_mut().unwrap().tabs[0].chat.project = project.display().to_string();
        steps(&mut h, 30);
        let click = |h: &mut Window, label: &str, n: usize| {
            h.get_by_label(label).click();
            steps(h, n);
        };
        // The first use shows the card for the tool.
        send(&mut h, r#"browse browser {"do":"open","url":"https://seeds.invalid/shop"}"#);
        steps(&mut h, 60);
        shot(&mut h, "get");
        click(&mut h, "Cancel", 40);
        h.state_mut().as_mut().unwrap().pretend_browser(fakes.clone());
        for site in ["seeds.invalid/shop", "github.invalid/"] {
            send(&mut h, &format!(r#"browse browser {{"do":"open","url":"https://{site}","new":true}}"#));
            steps(&mut h, 60);
        }
        shot(&mut h, "small");
        send(&mut h, r#"browse browser {"do":"open","url":"https://seeds.invalid/balcony-seeds.pdf"}"#);
        steps(&mut h, 60);
        shot(&mut h, "file-asked");
        click(&mut h, "Save", 60);
        shot(&mut h, "file-saved");
        click(&mut h, "Close this message", 10);
        send(&mut h, r#"browse browser {"do":"download","url":"https://seeds.invalid/slow-photos.zip","folder":"photos"}"#);
        steps(&mut h, 60);
        shot(&mut h, "file-loading");
        click(&mut h, "Cancel this download", 60);
        click(&mut h, "Open the browser picture", 120);
        click(&mut h, "Tab 1: The Seed Shop", 100);
        shot(&mut h, "tabs-2-watching");
        click(&mut h, "Take over", 100);
        shot(&mut h, "tabs-2-taken");
        click(&mut h, "Give back", 20);
        click(&mut h, "Side chat", 20);
        for site in ["vercel", "wikipedia", "weather", "library", "museum", "trains", "recipes"] {
            send(&mut h, &format!(r#"browse browser {{"do":"open","url":"https://{site}.invalid/","new":true}}"#));
            steps(&mut h, 40);
        }
        click(&mut h, "Open the browser picture", 120);
        shot(&mut h, "tabs-9-watching");
        click(&mut h, "Take over", 100);
        shot(&mut h, "tabs-9-taken");
    }
}
