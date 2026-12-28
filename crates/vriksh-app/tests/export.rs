#![cfg(windows)]
//! A chat that is saved as a file: all of it is there, nothing in it runs, and nothing hidden is told.

use egui_kittest::Harness;
use vriksh_app::app::VrikshApp;
use vriksh_app::programs::Programs;
use vriksh_core::agent::*;
use vriksh_core::store::Store;

#[test]
fn a_chat_is_saved_whole_and_harmless() {
    let folder = tempfile::tempdir().unwrap();
    let chats = folder.path().join("chats.db");
    let mut h = Harness::builder().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            app.get_or_insert_with(|| {
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs::default(), Default::default()).unwrap()
            });
        },
        None,
    );
    h.run_steps(2);
    let picture = folder.path().join("a.png");
    image::RgbImage::new(4, 4).save(&picture).unwrap();
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[0].images.push(picture.clone());
    a.tabs[0].sent(&a.store, "Is 1 < 2 & <b>why</b>?".into());
    let reply = "**Yes**, see [this](https://example.com/a?b=1&c=2), [not this](javascript:alert(1)) and ![a cat](https://example.com/cat.png).\n\n\
        <script>alert(1)</script>\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet a = 1 < 2;\n```\n\n```vriksh-notes\nDecision: secret notes\n```";
    let events = [
        Event::Tool { item: "t".into(), title: "Read a file".into(), detail: "what is inside".into(), status: ToolStatus::Done },
        Event::Text { item: "m".into(), delta: reply.into() },
        Event::TurnEnded { outcome: Outcome::Finished, message: String::new() },
    ];
    for event in events {
        a.tabs[0].apply(&a.store, event);
    }
    let chat = a.tabs[0].chat.id;
    let save = |a: &VrikshApp, name: &str| {
        a.save_chat(chat, &folder.path().join(name)).unwrap();
        std::fs::read_to_string(folder.path().join(name)).unwrap()
    };
    let html = save(a, "chat.html");
    for there in [
        "Is 1 &lt; 2 &amp; &lt;b&gt;why&lt;/b&gt;?", "<strong>Yes</strong>", "<a href=\"https://example.com/a?b=1&amp;c=2\">this</a>", "not this", "<a href=\"https://example.com/cat.png\">a cat</a>",
        "&lt;script&gt;alert(1)&lt;/script&gt;", "<td>1</td>", "let a = 1 &lt; 2;", "Read a file", "data:image/png;base64,", "default-src 'none'",
    ] {
        assert!(html.contains(there), "{there} is missing in {html}");
    }
    for never in ["<script", "javascript:", "secret notes", "<img src=\"http", "what is inside"] {
        assert!(!html.contains(never), "{never} is in {html}");
    }
    let marks = save(a, "chat.MD");
    assert!(marks.contains("**You**") && marks.contains("| 1 | 2 |") && marks.contains("_Read a file_") && !marks.contains("secret notes"), "{marks}");
    assert!(a.save_chat(chat, &folder.path().join("no/such/chat.html")).is_err());
    assert!(a.save_chat(9999, &folder.path().join("x.html")).is_err());
}
