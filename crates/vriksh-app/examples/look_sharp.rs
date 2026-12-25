//! Shows a page with small text in the large view, with the real browser and a page that this program serves itself.
//!
//! look_sharp <picture folder> <folder of fake-agent.exe> <folder of Playwright>

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::io::{BufRead, BufReader, Write};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    type Window = Harness<'static, Option<VrikshApp>>;

    let arg = |at: usize| PathBuf::from(std::env::args().nth(at).expect("three folders"));
    let (folder, fakes, playwright) = (arg(1), arg(2), arg(3));
    std::fs::create_dir_all(&folder).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in server.incoming().flatten() {
            let mut first = String::new();
            let _ = BufReader::new(stream.try_clone().unwrap()).read_line(&mut first);
            let lines = "The quick brown fox reads small letters: illicit, minimum, 0O8B, rn or m. ".repeat(3);
            let page = if first.contains("/moving") {
                "<title>Moving</title><canvas id=c width=1280 height=720></canvas><script>const x=c.getContext('2d');let n=0;(function f(){n++;for(let i=0;i<240;i++){x.fillStyle=`hsl(${(n*3+i*7)%360} 70% 50%)`;x.fillRect((i%20)*64,(i/20|0)*60,64,60)}requestAnimationFrame(f)})()</script>".to_owned()
            } else {
                format!("<title>Small text</title><body style='font:13px Segoe UI;margin:24px;line-height:1.5'><h2>Order 1042</h2>{}", [11, 12, 13, 15].map(|size| format!("<p style='font-size:{size}px'>{size} px. {lines}</p>")).concat())
            };
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        }
    });
    for (name, scale) in [("150", 1.5), ("100", 1.0), ("125", 1.25)] {
        if std::env::args().nth(4).is_some_and(|only| only != name) {
            continue;
        }
        let place = tempfile::tempdir().unwrap();
        let mut programs = Programs { claude: Some(fakes.join("fake-agent.exe")), data: Some(place.path().to_owned()), browsers: Programs::find().browsers, ..Programs::default() };
        programs.browsers.playwright = Some(playwright.clone());
        let (chats, mut ready) = (place.path().join("chats.db"), false);
        let mut h: Window = Harness::builder().with_size([1500.0, 860.0]).with_pixels_per_point(scale).allow_missing_glyphs().wgpu().build_ui_state(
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
        let steps = |h: &mut Window, time: f32| {
            let end = Instant::now() + Duration::from_secs_f32(time);
            while Instant::now() < end {
                h.step();
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        h.run_steps(4);
        let project = place.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        h.state_mut().as_mut().unwrap().tabs[0].chat.project = project.display().to_string();
        let open = |h: &mut Window, path: &str| {
            let tab = &mut h.state_mut().as_mut().unwrap().tabs[0];
            tab.chat.mode = "bypassPermissions".into();
            tab.draft = format!(r#"browse browser {{"do":"open","url":"http://127.0.0.1:{port}/{path}"}}"#);
            h.run_steps(3);
            h.get_by_role(egui::Role::MultilineTextInput).focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
        };
        open(&mut h, "text");
        steps(&mut h, 6.0);
        h.get_by_label("Open the browser picture").click();
        steps(&mut h, 2.5);
        h.render().unwrap().save(folder.join(format!("sharp-after-{name}.png"))).unwrap();
        if name == "150" {
            h.get_by_label("Back to the chat").click();
            steps(&mut h, 0.5);
            open(&mut h, "moving");
            steps(&mut h, 2.0);
            h.get_by_label("Open the browser picture").click();
            steps(&mut h, 1.0);
            let seen = |h: &mut Window, name: &str| {
                let picture = h.render().unwrap();
                picture.save(folder.join(format!("moving-{name}.png"))).unwrap();
                (0..20).flat_map(|i| picture.get_pixel(700 + i * 40, 700).0).collect::<Vec<u8>>()
            };
            let first = seen(&mut h, "1");
            steps(&mut h, 0.3);
            println!("it moves: {}", first != seen(&mut h, "2"));
            println!("moving {}", std::process::id());
            steps(&mut h, 12.0);
        }
    }
}
