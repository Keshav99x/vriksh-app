#![cfg(windows)]
//! The real window code, clicked and typed into without a screen.

use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

fn open(folder: &std::path::Path) -> Harness<'static, Option<VrikshApp>> {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut harness = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            // Fonts take effect in the frame after they are set.
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs::default(), Default::default()).unwrap()
            }).draw(ui);
        },
        None,
    );
    harness.run_steps(4);
    harness
}

/// With the open chats in a column at the right, as somebody may have chosen.
fn open_with_column(folder: &std::path::Path) -> Harness<'static, Option<VrikshApp>> {
    let mut h = open(folder);
    app(&mut h).set_side_tabs(true);
    h.run_steps(24);
    h
}

fn app<'a>(harness: &'a mut Harness<'static, Option<VrikshApp>>) -> &'a mut VrikshApp {
    harness.state_mut().as_mut().unwrap()
}

#[test]
fn chat_scrollbar_keeps_its_width_and_leaves_the_divider_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_with_column(dir.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Show a long answer".into());
    a.tabs[0].apply(&a.store, Event::Text { item: "answer".into(), delta: "Sample paragraph.\n\n".repeat(80) });
    a.tabs[0].busy = false;
    h.run_steps(30);
    let thumb = |h: &Harness<'static, Option<VrikshApp>>, fill| {
        h.output().shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == fill && r.rect.height() > 12. => Some(r.rect),
            _ => None,
        }).expect("visible scrollbar thumb")
    };
    let idle = egui::Color32::from_gray(94);
    let rect = thumb(&h, idle);
    assert_eq!(rect.width(), 6.);
    assert_eq!(rect.right(), 1180. - 206. - 2.);
    let start = rect.center();
    h.hover_at(start);
    h.run_steps(20);
    assert_eq!(thumb(&h, idle), rect);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(button(start, true));
    h.run_steps(3);
    let end = start - egui::vec2(0., 90.);
    h.hover_at(end);
    h.run_steps(6);
    let held = thumb(&h, egui::Color32::from_rgb(192, 192, 193));
    assert_eq!(held.x_range(), rect.x_range());
    assert!(held.top() < rect.top());
    h.event(button(end, false));
    h.run_steps(4);
    assert_eq!(thumb(&h, idle).x_range(), rect.x_range());
}

#[test]
fn dragging_to_icons_keeps_chats_reachable_after_restarting() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open_with_column(folder.path());
    let start = egui::pos2(1180.0 - 206.0, 260.0);
    let end = egui::pos2(1170.0, 260.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(egui::Event::PointerMoved(start));
    h.event(button(start, true));
    h.run_steps(3);
    h.event(egui::Event::PointerMoved(end));
    h.run_steps(4);
    h.event(button(end, false));
    h.run_steps(4);
    drop(h);
    let mut h = open(folder.path());
    assert!(h.query_by_label("Close tab").is_none());
    h.get_by_label("New tab").click();
    h.run_steps(4);
    assert_eq!(app(&mut h).tabs.len(), 2);
}

#[test]
fn both_sidebars_remember_visibility_and_leave_the_composer_usable() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_with_column(dir.path());
    h.set_size(egui::vec2(760.0, 480.0));
    h.run_steps(6);
    for label in ["Hide chat list", "Hide active chats"] {
        h.get_by_label(label).click();
        h.run_steps(24);
    }
    drop(h);
    let mut h = open(dir.path());
    assert!(h.query_by_label("New tab").is_none());
    assert!(h.query_by_label("Settings").is_none());
    h.get_by_label("Add").click();
    h.run_steps(5);
    h.get_by_label("Add photos and files");
    h.get_by_label("Slash commands");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    h.get_by_label("Show active chats").click();
    h.run_steps(24);
    h.get_by_label("New tab");
}

#[test]
fn a_manual_switch_preserves_the_draft_and_history_until_the_next_reply() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Use 24 fps".into());
    a.tabs[0].apply(&a.store, Event::Text { item: "first".into(), delta: "Saved the settings".into() });
    a.tabs[0].busy = false;
    a.tabs[0].draft = "Continue".into();
    let id = a.tabs[0].chat.id;
    h.run_steps(22);
    h.get_by_label("Agent").click();
    h.run_steps(6);
    h.get_by_label("OpenCode").click();
    h.run_steps(6);
    let a = app(&mut h);
    let t = &mut a.tabs[0];
    assert_eq!(t.chat.id, id);
    assert_eq!(t.draft, "Continue");
    assert_eq!(t.chat.agent, AgentKind::OpenCode);
    assert!(t.continuation(&t.draft).contains("Claude Code: Saved the settings"));
    assert!(a.store.history("24 fps").unwrap().contains(&id));
    t.sent(&a.store, "Continue".into());
    t.apply(&a.store, Event::Text { item: "next".into(), delta: "Done".into() });
    assert_eq!(t.continuation("Again"), "Again");
}

#[test]
fn tabs_open_and_close() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    h.get_by_label("What should we work on?");
    h.get_by_label("New tab").click();
    h.run_steps(3);
    assert_eq!(app(&mut h).tabs.len(), 2);
    h.get_all_by_label("Close tab").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(app(&mut h).tabs.len(), 1);
}

#[test]
fn an_approval_is_shown_and_answered() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    let ask = Ask::Permission { title: "Run a command".into(), detail: "ping".into(), reason: String::new(), can_remember: true };
    a.tabs[0].sent(&a.store, "Go".into());
    a.tabs[0].apply(&a.store, Event::Ask { id: "1".into(), ask });
    h.run_steps(3);
    h.get_by_label("Run a command?");
    h.get_by_label("Deny").click();
    h.run_steps(3);
    assert!(app(&mut h).tabs[0].asks.is_empty());
    h.get_by_label("Stop");
}

#[test]
fn turning_off_checks_needs_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    h.get_by_label("Approvals").click();
    h.run_steps(3);
    h.get_by_label("No checks").click();
    h.run_steps(3);
    h.get_by_label("Turn off all checks?");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!app(&mut h).tabs[0].mode().unsafe_mode);
}

#[test]
fn a_long_chat_with_odd_text_is_drawn_quickly() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    let odd = "# Title\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n- नमस्ते\n- 你好 \u{0} \u{202e}\n\n[x][y] ``` **";
    for n in 0..300 {
        a.tabs[0].sent(&a.store, format!("Question {n}"));
        a.tabs[0].apply(&a.store, Event::Text { item: "m".into(), delta: odd.into() });
        a.tabs[0].busy = false;
    }
    h.run_steps(3);
    let start = std::time::Instant::now();
    h.run_steps(30);
    let each = start.elapsed().as_secs_f64() * 1000.0 / 30.0;
    println!("600 messages: {each:.1} ms for each frame");
    assert!(each < 100.0, "{each} ms");
}

fn model(id: &str, efforts: &[&str]) -> Model {
    Model {
        id: id.into(), real: String::new(), name: format!("Model {id}"), description: String::new(), is_default: id == "big",
        efforts: efforts.iter().map(|e| e.to_string()).collect(), default_effort: None,
    }
}

#[test]
fn the_picked_model_and_effort_are_used() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].apply(&a.store, Event::Models(vec![model("big", &["low", "high"]), model("small", &["low", "high"])]));
    h.run_steps(3);
    h.get_by_label("Model").click();
    h.run_steps(4);
    h.get_by_label("Models").hover();
    h.run_steps(4);
    h.get_by_label("Model small").click();
    h.run_steps(4);
    assert_eq!(app(&mut h).tabs[0].chat.model.as_deref(), Some("small"));
    h.get_by_label("Model").click();
    h.run_steps(4);
    h.get_by_label("Effort").click();
    h.run_steps(4);
    h.get_by_label("low").click();
    h.run_steps(4);
    assert_eq!(app(&mut h).tabs[0].chat.effort.as_deref(), Some("low"));
}

#[test]
fn a_pasted_picture_is_shown() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    let project = folder.path().join("a folder with spaces");
    std::fs::create_dir(&project).unwrap();
    a.tabs[0].chat.project = project.display().to_string();
    let red = egui::ColorImage::filled([48, 48], egui::Color32::RED);
    h.event(egui::Event::PasteImage(std::sync::Arc::new(red)));
    h.run_steps(4);
    let path = app(&mut h).tabs[0].images[0].display().to_string();
    let uri = vriksh_app::app::picture_uri(&path);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match h.ctx.try_load_image(&uri, egui::SizeHint::default()) {
            Ok(egui::load::ImagePoll::Ready { .. }) => break,
            Ok(_) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(20)),
            Ok(_) => panic!("still loading"),
            Err(error) => panic!("{uri}: {error}"),
        }
    }
}

/// As long as the list Codex gives, each with a description. Every one can be picked.
#[test]
fn each_of_many_models_can_be_picked() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    let mut models = vec![model("big", &["low"])];
    models.extend((1..9).map(|n| model(&format!("m{n}"), &["low"])));
    for m in &mut models {
        m.description = "A model for everyday work, with a rather long description that takes two lines.".into();
    }
    a.tabs[0].apply(&a.store, Event::Models(models));
    h.run_steps(3);
    let mut missed = Vec::new();
    for n in (1..9).rev() {
        h.get_by_label("Model").click();
        h.run_steps(4);
        h.get_by_label("Models").click();
        h.run_steps(4);
        h.get_by_label(&format!("Model m{n}")).click();
        h.run_steps(4);
        let got = app(&mut h).tabs[0].chat.model.clone();
        if got.as_deref() != Some(&format!("m{n}")) {
            missed.push((n, got));
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn text_is_selected_and_copied_across_messages() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    for (asked, said) in [("First question", "First **bold** answer"), ("Second question", "Second answer")] {
        a.tabs[0].sent(&a.store, asked.into());
        a.tabs[0].apply(&a.store, Event::Text { item: "m".into(), delta: said.into() });
        a.tabs[0].busy = false;
    }
    h.run_steps(4);
    // The chat's title in the side bar has the same words, so take the one furthest right.
    let from = h.get_all_by_label("First question").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    let to = h.get_by_label("Second question").rect();
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(egui::Event::PointerMoved(from.left_center() + egui::vec2(1.0, 0.0)));
    h.event(button(from.left_center() + egui::vec2(1.0, 0.0), true));
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(to.right_center()));
    h.run_steps(2);
    h.event(button(to.right_center(), false));
    h.run_steps(2);
    h.event(egui::Event::Copy);
    h.step();
    let copied = h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let copied = copied.expect("something is copied");
    println!("{copied:?}");
    for part in ["First question", "bold", "answer", "Second question"] {
        assert!(copied.contains(part), "{part} is missing in {copied:?}");
    }
}

#[test]
fn quitting_while_an_agent_works_asks_first() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go".into());
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.step();
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.clear();
    h.run_steps(3);
    h.get_by_label("Quit while an agent is working?");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(app(&mut h).tabs[0].busy);
}

#[test]
fn at_a_limit_the_user_chooses_who_carries_on() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let project = folder.path().display().to_string();
    let a = app(&mut h);
    a.tabs[0].chat.project = project.clone();
    a.tabs[0].chat.account = "codex-1".into();
    a.tabs[0].chat.agent = AgentKind::Codex;
    a.tabs[0].sent(&a.store, "Build the intro scene".into());
    a.tabs[0].apply(&a.store, Event::LimitReached { message: "The weekly limit is used up.".into(), resets_at: None });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Failed, message: String::new() });
    h.run_steps(4);
    h.get_by_label("Codex 1 has reached its limit");
    assert_eq!(app(&mut h).tabs.len(), 1, "nothing switches by itself");
    h.get_by_label("Codex 2").click();
    h.run_steps(4);
    let a = app(&mut h);
    assert_eq!((a.tabs.len(), a.active), (1, 0));
    assert_eq!(a.tabs[0].chat.account, "codex-2");
    assert_eq!(a.tabs[0].chat.project, project);
    assert!(a.tabs[0].continuation("Continue").contains("Build the intro scene"));
    assert!(a.tabs[0].messages.last().unwrap().text.contains("Switched from Codex 1 to Codex 2"));
    assert!(!a.tabs[0].busy && a.tabs[0].draft.is_empty(), "no prompt is sent on switch");
}

#[test]
fn a_missing_codex_sandbox_is_told_and_the_user_chooses() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].chat.account = "codex-1".into();
    a.tabs[0].chat.agent = AgentKind::Codex;
    a.codex_sandbox = Some(false);
    h.run_steps(3);
    h.get_by_label("Codex cannot run commands safely yet");
    assert!(!app(&mut h).tabs[0].usual_sandbox);
    h.get_by_label("Use the sandbox from my Codex settings").click();
    h.run_steps(3);
    assert!(app(&mut h).tabs[0].usual_sandbox);
    assert!(h.query_by_label("Codex cannot run commands safely yet").is_none());
}

/// What Claude Code 2.1.212 said about its models, and about which one its settings pick.
#[test]
fn the_list_shows_only_real_models_and_a_chat_keeps_what_it_uses() {
    use vriksh_core::claude::Claude;
    let model = |value: &str, real: &str, name: &str, about: &str| serde_json::json!({ "value": value, "resolvedModel": real, "displayName": name, "description": about });
    let models = serde_json::json!([
        model("default", "claude-sonnet-5", "Default (recommended)", "Sonnet 5 · Efficient for routine tasks"),
        model("sonnet", "claude-sonnet-5", "Sonnet", "Sonnet 5 · Efficient for routine tasks"),
        model("claude-fable-5[1m]", "claude-fable-5", "Fable", "Fable 5 · Most capable for your hardest and longest-running tasks"),
        model("opus", "claude-opus-4-8", "Opus", "Opus 4.8 · Best for everyday, complex tasks"),
        model("haiku", "claude-haiku-4-5-20251001", "Haiku", "Haiku 4.5 · Fastest for quick answers"),
        model("new", "claude-new-9", "New", "Without a number here"),
        model("plain", "", "Plain", ""),
    ]);
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let mut claude = Claude::new(Launch::default());
    let mut hear = |h: &mut Harness<'static, Option<VrikshApp>>, message: serde_json::Value| {
        let a = app(h);
        for event in claude.line(&message.to_string()) {
            a.tabs[0].apply(&a.store, event);
        }
        h.run_steps(3);
    };
    let answer = |id: &str, response: serde_json::Value| serde_json::json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": response } });
    hear(&mut h, answer("app-1", serde_json::json!({ "models": models })));
    assert_eq!(app(&mut h).tabs[0].model_shown(), "Model", "not known yet, so nothing is claimed");
    hear(&mut h, answer("app-settings", serde_json::json!({ "applied": { "model": "claude-haiku-4-5-20251001", "effort": "medium" }, "effective": { "model": "haiku" } })));
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.model_shown(), tab.chat.model.as_deref(), tab.chat.effort.as_deref()), ("Haiku 4.5".into(), Some("haiku"), Some("medium")));
    assert_eq!(tab.effort_shown(), None, "this model has no efforts to choose from");
    let id = tab.chat.id;
    assert_eq!(app(&mut h).store.chat(id).unwrap().unwrap().model.as_deref(), Some("haiku"));
    h.get_by_label("Model").click();
    h.run_steps(4);
    h.get_by_label("Models").click();
    h.run_steps(4);
    for name in ["Sonnet 5", "Fable 5", "Opus 4.8", "Haiku 4.5", "New (claude-new-9)", "Plain"] {
        h.get_by_label(name);
    }
    for gone in ["Usual: Haiku 4.5", "Sonnet 5 (recommended)", "Effort"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    h.get_by_label("Opus 4.8").click();
    h.run_steps(4);
    let tab = &app(&mut h).tabs[0];
    assert_eq!((tab.chat.model.as_deref(), tab.model_shown()), (Some("opus"), "Opus 4.8".into()));
    // The answer came from another model than the one that was picked.
    let said = |model: &str| serde_json::json!({ "type": "assistant", "message": { "model": model, "content": [] } });
    hear(&mut h, said("claude-opus-4-7"));
    hear(&mut h, said("<synthetic>"));
    assert_eq!(app(&mut h).tabs[0].model_shown(), "Opus 4.7");
    hear(&mut h, serde_json::json!({ "type": "system", "subtype": "init", "session_id": "s", "model": "claude-opus-4-8" }));
    assert_eq!(app(&mut h).tabs[0].model_shown(), "Opus 4.8");

    // The next new chat with this agent begins with it.
    let a = app(&mut h);
    assert_eq!(a.store.last_model("claude").unwrap().0.as_deref(), Some("opus"));
    // A chat from before, in which "default" was picked, goes on with the same model under its own name.
    a.tabs[0].chat.model = Some("default".into());
    a.tabs[0].using = None;
    let models = a.tabs[0].models.clone();
    a.tabs[0].apply(&a.store, Event::Models(models));
    assert_eq!((a.tabs[0].chat.model.as_deref(), a.tabs[0].model_shown()), (Some("sonnet"), "Sonnet 5".into()));
    // Opened again without its agent, it still has the name and not the id.
    drop(h);
    let mut h = open(folder.path());
    let tab = &mut app(&mut h).tabs[0];
    assert!(tab.models.is_empty());
    for (id, name) in [("opus", "Opus 4.8"), ("claude-fable-5[1m]", "Fable 5"), ("gpt-6", "GPT-6")] {
        tab.chat.model = Some(id.into());
        assert_eq!(tab.model_shown(), name);
    }
}

/// The ring shows the fuller limit, and the box all of them, with the tokens of the chat.
#[test]
fn the_ring_beside_the_model_shows_what_is_used() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    h.get_by_label("Usage").click();
    h.run_steps(20);
    h.get_by_label("Claude Code has not said yet how much of its limits is used.");
    h.get_by_label("This chat has not used any tokens yet.");
    let soon = vriksh_app::tab::now_seconds() + 3600;
    let a = app(&mut h);
    let limit = |label: &str, used_percent, resets_at| Usage { label: label.into(), used_percent, resets_at: Some(resets_at) };
    let limits = a.limits.entry("claude".into()).or_default();
    limits.take(vec![limit("5-hour limit", 97.0, soon - 3601), limit("Weekly · all models", 12.0, soon)], soon - 3600);
    a.tabs[0].sent(&a.store, "Hi".into());
    for _ in 0..2 {
        a.tabs[0].apply(&a.store, Event::Tokens(Tokens { fresh: 1_000, again: 20_000, written: 100, partly: false }));
    }
    let id = a.tabs[0].chat.id;
    assert_eq!(a.store.tokens(id).unwrap(), a.tabs[0].tokens);
    h.run_steps(20);
    // The other limit has been reset since.
    h.get_by_label("Usage, 12%");
    assert!(h.query_by_label("5-hour limit").is_none());
    h.get_by_label("Weekly · all models");
    h.get_by_label("This chat has used about 42,200 tokens, 40,000 of them re-read from the cache.");
}

/// The bar above the user's own message stays while the pointer goes to it, and lies on no words.
#[test]
fn the_users_message_is_copied_and_changed_from_a_bar_above_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Hi".into());
    a.tabs[0].apply(&a.store, Event::Text { item: "m".into(), delta: "Hello.".into() });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    a.tabs[0].problem = None;
    h.run_steps(24);
    assert!(h.query_by_label("Edit").is_none());
    let words = h.get_all_by_label("Hi").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    h.hover_at(words.center());
    h.run_steps(12);
    let edit = h.get_by_label("Edit").rect();
    assert!(edit.bottom() < words.top());
    for part in 0..=20 {
        h.hover_at(words.center() + (edit.center() - words.center()) * (part as f32 / 20.0));
        h.run_steps(8);
        assert!(h.query_by_role_and_label(egui::Role::Button, "Edit").is_some(), "it vanished on the way");
    }
    h.get_by_role_and_label(egui::Role::Button, "Edit").click();
    h.run_steps(6);
    h.event(egui::Event::Text(" there".into()));
    h.run_steps(3);
    assert_eq!(app(&mut h).tabs[0].editing.as_ref().unwrap().text, "Hi there");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    let tab = &app(&mut h).tabs[0];
    assert!(tab.editing.is_none() && tab.messages[0].text == "Hi");
}

#[test]
fn one_button_sends_and_then_stops() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let send = h.get_by_label("Send").rect();
    app(&mut h).tabs[0].draft = "Go".into();
    h.run_steps(3);
    h.get_by_label("Send").click();
    h.run_steps(3);
    assert!(app(&mut h).tabs[0].problem.is_some(), "it was pressed, and there is no folder");
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Go".into());
    h.step();
    assert!(h.query_by_label("Send").is_none());
    h.run_steps(24);
    assert_eq!(h.get_by_label("Stop").rect().size(), send.size());
    let a = app(&mut h);
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Stopped, message: String::new() });
    h.run_steps(4);
    h.get_by_label("Send");
    h.get_by_label("Stopped");
    assert_eq!(app(&mut h).tabs[0].draft, "Go");
}

#[test]
fn a_chat_that_cannot_be_read_is_never_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Keep this".into());
    a.tabs[0].busy = false;
    let id = a.tabs[0].chat.id;
    drop(h);
    let db = rusqlite::Connection::open(folder.path().join("chats.db")).unwrap();
    db.execute("UPDATE messages SET text = x'ff' WHERE chat = ?1", [id]).unwrap();
    let kept = || db.query_row("SELECT count(*), max(title) FROM chats JOIN messages ON chat = chats.id WHERE chats.id = ?1", [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).unwrap();
    // Once by leaving the app, and once by closing the tab.
    for close in [false, true] {
        let mut h = open(folder.path());
        h.get_by_label_contains("could not be read");
        let a = app(&mut h);
        assert_eq!(a.tabs[0].chat.id, id);
        a.tabs[0].draft = "Go on".into();
        h.run_steps(3);
        h.get_by_role(egui::Role::MultilineTextInput).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(app(&mut h).tabs[0].draft, "Go on", "nothing is sent");
        if close {
            h.get_by_label("Close tab").click();
            h.run_steps(4);
            assert!(app(&mut h).tabs.iter().all(|t| t.chat.id != id));
        }
        eframe::App::on_exit(app(&mut h), None);
        drop(h);
        assert_eq!(kept(), (1, "Keep this".into()));
    }
}

/// Pressed in the chat, the middle button scrolls as long as the pointer is away from that point.
#[test]
fn the_middle_button_scrolls_the_chat() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Tell me a lot".into());
    for n in 0..60 {
        a.tabs[0].apply(&a.store, Event::Text { item: format!("m{n}"), delta: format!("Line {n}.") });
    }
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(30);
    let place = |h: &Harness<'static, Option<VrikshApp>>| h.get_by_label("Line 59.").rect().top();
    let bottom = place(&h);
    let area = h.ctx.content_rect();
    let middle = egui::pos2(area.center().x, area.top() + area.height() * 0.4);
    let button = |h: &mut Harness<'static, Option<VrikshApp>>, button, pressed, pos| {
        h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
        h.step();
    };
    let press = |h: &mut Harness<'static, Option<VrikshApp>>, pos| {
        h.event(egui::Event::PointerMoved(pos));
        h.step();
        button(h, egui::PointerButton::Middle, true, pos);
        button(h, egui::PointerButton::Middle, false, pos);
    };
    press(&mut h, middle);
    h.run_steps(10);
    assert_eq!(place(&h), bottom, "it is still where it was pressed");
    h.event(egui::Event::PointerMoved(middle - egui::vec2(0., 40.)));
    h.run_steps(3);
    let slow = place(&h) - bottom;
    h.event(egui::Event::PointerMoved(middle - egui::vec2(0., 100.)));
    h.run_steps(3);
    let fast = place(&h) - bottom - slow;
    assert!(slow > 10. && fast > 2. * slow, "{slow} {fast}");
    // What comes in now does not take it back to the newest message.
    let at = place(&h);
    h.event(egui::Event::PointerMoved(middle));
    h.run_steps(2);
    let still = place(&h);
    let a = app(&mut h);
    a.tabs[0].apply(&a.store, Event::Text { item: "later".into(), delta: "One more.".into() });
    h.run_steps(5);
    assert!(place(&h) == still && still >= at);
    // A click ends it, and does nothing else.
    h.event(egui::Event::PointerMoved(middle - egui::vec2(0., 100.)));
    h.step();
    button(&mut h, egui::PointerButton::Primary, true, middle);
    button(&mut h, egui::PointerButton::Primary, false, middle);
    let ended = place(&h);
    h.event(egui::Event::PointerMoved(middle + egui::vec2(0., 80.)));
    h.run_steps(10);
    assert_eq!(place(&h), ended);
    // So does Escape, and letting go after a move with the button down.
    press(&mut h, middle);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(middle));
    button(&mut h, egui::PointerButton::Middle, true, middle);
    h.event(egui::Event::PointerMoved(middle + egui::vec2(0., 60.)));
    h.run_steps(5);
    let down = place(&h);
    assert!(down < ended);
    button(&mut h, egui::PointerButton::Middle, false, middle + egui::vec2(0., 60.));
    // The last move is seen one frame later.
    h.step();
    let ended = place(&h);
    h.run_steps(10);
    assert_eq!(place(&h), ended);
}

/// The rows have no dates any more. A box beside the row has the whole name and the day.
#[test]
fn a_box_beside_a_chat_tells_its_name_and_day() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let long = "A chat with a name that is much too long for the list on the left";
    let a = app(&mut h);
    a.tabs[0].sent(&a.store, "Hi".into());
    a.tabs[0].chat.title = long.into();
    let tab = &mut a.tabs[0];
    tab.save(&a.store);
    drop(h);
    let mut h = open(folder.path());
    h.run_steps(5);
    let today = vriksh_app::app::message::day(vriksh_app::tab::now_seconds(), vriksh_app::tab::now_seconds());
    assert!(h.query_by_label(&today).is_none());
    let row = h.get_all_by_label(long).map(|n| n.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    h.event(egui::Event::PointerMoved(row.center()));
    h.run_steps(60);
    let day = h.get_by_label(&today).rect();
    assert!(day.left() > row.right() && (day.center().y - row.center().y).abs() < 60.);
}
