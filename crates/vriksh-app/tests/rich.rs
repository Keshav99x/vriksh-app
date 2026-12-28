#![cfg(windows)]
//! Formulas, diagrams and pictures in a reply: what is taken for one, that nothing is loaded by itself, and how it looks.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use std::time::Duration;
use vriksh_app::app::VrikshApp;
use vriksh_app::rich::{local, prepare};
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 1100.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { own: Some(env!("CARGO_BIN_EXE_Vriksh").into()), ..Programs::default() };
            app.get_or_insert_with(|| {
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    let project = folder.display().to_string();
    h.state_mut().as_mut().unwrap().tabs[0].chat.project = project;
    h
}

fn answer(h: &mut Window, reply: &str) {
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[0].sent(&a.store, "Show me".into());
    for event in [Event::Text { item: "m".into(), delta: reply.into() }, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }] {
        a.tabs[0].apply(&a.store, event);
    }
}

/// Draws until the condition holds.
fn until(h: &mut Window, what: &str, holds: impl Fn(&Window) -> bool) {
    for _ in 0..400 {
        h.run_steps(2);
        if holds(h) {
            return h.run_steps(3);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("never happened: {what}");
}

fn shot(h: &mut Window, name: &str) {
    let Ok(place) = std::env::var("SHOTS") else { return };
    h.run_steps(6);
    h.render().unwrap().save(format!("{place}{name}.png")).unwrap();
}

#[test]
fn formulas_are_found_in_every_way_of_writing_them() {
    for (written, shown) in [
        ("so \\(x^2\\) is", "so $x^2$ is"),
        ("\\[ a = b \\]", "$$a = b$$"),
        ("text \\[\n a_1\n\\] text", "text $$a_1$$ text"),
        ("$$\nx\n$$", "$$\nx\n$$"),
        ("$E = mc^2$ and $n$", "$E = mc^2$ and $n$"),
        ("where \\(n\\) counts", "where $n$ counts"),
    ] {
        assert_eq!(prepare(written), shown);
    }
}

#[test]
fn prices_names_and_code_are_not_formulas() {
    for (written, shown) in [
        ("It costs $5 and $6.", "It costs \\$5 and \\$6."),
        ("$5-$10 a month", "\\$5-\\$10 a month"),
        ("from $5 and up to 10$ for all", "from \\$5 and up to 10\\$ for all"),
        ("$HOME/$USER", "\\$HOME/\\$USER"),
        ("only $5", "only $5"),
        ("`$a$ \\(b^2\\)` stays", "`$a$ \\(b^2\\)` stays"),
        ("```sh\necho $A$ \\(x^2\\)\n```\n", "```sh\necho $A$ \\(x^2\\)\n```\n"),
        ("~~~\n```\n$a$\n~~~\n", "~~~\n```\n$a$\n~~~\n"),
        ("\\(see the notes\\)", "\\(see the notes\\)"),
        ("not \\[a link\\]", "not \\[a link\\]"),
        ("open $$ only", "open \\$\\$ only"),
        ("a \\", "a \\"),
        ("", ""),
        ("äöü € ``` $", "äöü € ``` $"),
    ] {
        assert_eq!(prepare(written), shown, "{written}");
    }
}

#[test]
fn a_picture_alone_on_its_line_gets_a_place_and_others_stay_links() {
    assert_eq!(prepare("See\n![A cat](https://a.example/cat.png)\nnice"), "See\n```vriksh-picture\nhttps://a.example/cat.png\nA cat\n```\nnice");
    assert_eq!(prepare("- one\n  ![x](out/a.png \"T\")"), "- one\n  ```vriksh-picture\n  out/a.png\n  x\n  ```\n");
    assert_eq!(prepare("a ![x](https://a/b.png) b"), "a [x](https://a/b.png) b");
    assert_eq!(prepare("![x](http://a/b.png)"), "[x](http://a/b.png)");
    assert_eq!(prepare("![x](//other/share/b.png)"), "[x](//other/share/b.png)");
    assert_eq!(prepare("```\n![x](https://a/b.png)\n```"), "```\n![x](https://a/b.png)\n```");
}

#[test]
fn a_picture_of_another_computer_is_never_opened_as_a_file() {
    for bad in [r"\\server\share\a.png", "//server/share/a.png", "file://server/a.png", "file:////server/a.png", "http://a/b.png", "ftp:a.png", r"C:a.png", r"C:\a.png:b.png", "a.exe", r"\a.png", r"\\?\UNC\server\a.png"] {
        assert_eq!(local(bad, r"C:\work"), None, "{bad}");
    }
    assert_eq!(local("out/my%20plot.png", r"C:\work").unwrap(), Path::new(r"C:\work\out\my plot.png"));
    assert_eq!(local("file:///C:/x/a.PNG", "").unwrap(), Path::new(r"C:\x\a.PNG"));
    assert_eq!(local("a.png", ""), None);
    assert_eq!(local("a.png", r"\\server\work"), None);
}

#[test]
fn formulas_diagrams_and_pictures_are_drawn() {
    let folder = tempfile::tempdir().unwrap();
    image::RgbImage::from_fn(300, 160, |x, y| image::Rgb([x as u8, y as u8, 120])).save(folder.path().join("plot.png")).unwrap();
    let mut h = open(folder.path());
    let reply = "The energy is $E = mc^2$ and a root is \\(\\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}\\) in the text, for $5 and $6.\n\n\
        \\[ \\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2} \\]\n\nThis one is broken: $\\frac{1$ here.\n\n\
        ```mermaid\ngraph LR\n  A[Question] --> B{Known?}\n  B -->|yes| C[Answer]\n  B -->|no| D[Look it up]\n  D --> C\n```\n\n\
        ![The plot](plot.png)\n\n![A cat](https://pictures.invalid/cat.png)\n\nDone.";
    answer(&mut h, reply);
    until(&mut h, "all is drawn", |h| {
        h.query_by_label("$E = mc^2$").is_some() && h.query_by_label("Show its text").is_some() && h.query_by_role_and_label(egui::accesskit::Role::Image, "The plot").is_some()
    });
    shot(&mut h, "rich");
    // What is written stays as it was, and nothing was loaded by itself.
    assert_eq!(h.state_mut().as_mut().unwrap().tabs[0].messages.last().unwrap().text, reply);
    h.get_by_label("Load picture").click();
    until(&mut h, "the picture cannot be loaded", |h| h.query_by_label("Try again").is_some());
    h.get_by_label("Show its text").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("graph LR").is_some());
    shot(&mut h, "rich-text");
}

#[test]
fn a_diagram_that_cannot_be_drawn_shows_its_text() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    answer(&mut h, "```mermaid\nthis is no diagram at all }}}{{\n```\n\n$$\\undefinedthing{$$");
    until(&mut h, "the note", |h| h.query_by_label_contains("could not be drawn").is_some());
    assert!(h.query_by_label_contains("no diagram at all").is_some());
    assert!(h.query_by_label_contains("undefinedthing").is_some());
}
