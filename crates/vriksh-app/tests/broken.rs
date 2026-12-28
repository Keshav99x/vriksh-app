#![cfg(windows)]
//! One message that cannot be drawn takes neither the others nor the window with it.

use egui::load::{ImageLoadResult, ImageLoader, SizeHint};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;

/// Stands in for whatever may go wrong while something is drawn.
struct Bad;

impl ImageLoader for Bad {
    fn id(&self) -> &str {
        "bad"
    }
    fn load(&self, _: &egui::Context, uri: &str, _: SizeHint) -> ImageLoadResult {
        if uri.contains("bad.png") {
            panic!("this picture cannot be shown");
        }
        Err(egui::load::LoadError::NotSupported)
    }
    fn forget(&self, _: &str) {}
    fn forget_all(&self) {}
    fn byte_size(&self) -> usize {
        0
    }
}

fn open(folder: &std::path::Path) -> Harness<'static, Option<VrikshApp>> {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                ui.ctx().add_image_loader(std::sync::Arc::new(Bad));
                return;
            }
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs::default(), Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

#[test]
fn a_message_that_cannot_be_drawn_stands_there_as_plain_words() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = h.state_mut().as_mut().unwrap();
    let tab = &mut a.tabs[0];
    tab.images = vec!["bad.png".into()];
    tab.sent(&a.store, "Look at this".into());
    tab.apply(&a.store, Event::Text { item: "x".into(), delta: "The answer below it".into() });
    tab.apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(5);
    h.get_by_label("Look at this");
    h.get_by_label("bad.png");
    h.get_by_label("The answer below it");
    let messages = &h.state().as_ref().unwrap().tabs[0].messages;
    assert_eq!(messages.iter().map(|m| m.plain).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn odd_text_from_an_agent_is_drawn() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let odd = [
        "| a | b |\n|---|\n| 1 | 2 | 3 |\n| |", "|||\n|-|-|\n", "[a](<b", "[a]: \n[a]", "![x](data:image/png;base64,AAAA)", "![](", "$$\\frac{1}{0$$",
        "```\u{0}\n\u{202e}right\n", "```rust\nfn a() { \"", "- \n  - \n    - \n1. \n> > > \n", "<table><tr><td>", "&#xFFFFFFFF; &bogus;", "\u{feff}\u{200d}\u{1f468}\u{200d}\u{1f469}",
        "a[^1]\n\n[^1]:", "---\n***\n___", "# \n## \n", "\t\t\n\t", "**a*b**c*", "[x](javascript:alert(1)) <http://[::bad>", "~~~\n~~", "- [ ] \n- [x]",
    ];
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[0].sent(&a.store, "Odd things".into());
    for (n, text) in odd.iter().enumerate() {
        a.tabs[0].apply(&a.store, Event::Text { item: format!("i{n}"), delta: (*text).into() });
    }
    let deep = format!("{}end", "> ".repeat(5000));
    a.tabs[0].apply(&a.store, Event::Text { item: "deep".into(), delta: deep });
    let list: String = (0..600).map(|n| format!("{}- x\n", "  ".repeat(n))).collect();
    a.tabs[0].apply(&a.store, Event::Text { item: "list".into(), delta: list });
    a.tabs[0].apply(&a.store, Event::Text { item: "marks".into(), delta: "*_[".repeat(4000) });
    a.tabs[0].apply(&a.store, Event::Text { item: "wide".into(), delta: format!("|{}\n|{}\n", "a|".repeat(300), "-|".repeat(300)) });
    a.tabs[0].apply(&a.store, Event::Text { item: "last".into(), delta: "The last words".into() });
    h.run_steps(8);
    h.get_by_label("The last words");
}
