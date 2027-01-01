#![cfg(windows)]
//! One agent asks another, in the real window code, with a stand-in program instead of an agent.

use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::*;
use vriksh_core::store::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path) -> Window {
    let chats = folder.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs { claude: Some(env!("CARGO_BIN_EXE_fake-agent").into()), ..Programs::default() };
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            }).draw(ui);
        },
        None,
    );
    h.run_steps(4);
    app(&mut h).tabs[0].chat.project = folder.display().to_string();
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !done(h.state().as_ref().unwrap()) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn send(h: &mut Window, text: &str) {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    h.get_all_by_role(egui::Role::MultilineTextInput).last().unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

#[test]
fn shift_enter_adds_a_line_and_enter_sends_both_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    let field = h.get_by_role(egui::Role::MultilineTextInput);
    field.focus();
    field.type_text("First paragraph");
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(app(&mut h).tabs[0].draft, "First paragraph\n");
    assert!(!app(&mut h).tabs[0].started());
    h.get_by_role(egui::Role::MultilineTextInput).type_text("Second paragraph");
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let tab = &app(&mut h).tabs[0];
    assert!(tab.draft.is_empty());
    let messages: Vec<_> = tab.messages.iter().filter(|m| m.role == Role::User).map(|m| m.text.as_str()).collect();
    assert_eq!(messages, ["First paragraph\nSecond paragraph"]);
}

fn asked(h: &mut Window, text: &str) {
    send(h, text);
    wait(h, "a question", |a| !a.tabs[0].asks.is_empty());
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn finished(h: &mut Window) -> String {
    wait(h, "the end of the turn", |a| !a.tabs[0].busy);
    app(h).tabs[0].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

#[test]
fn the_user_is_asked_and_the_answer_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    asked(&mut h, "call claude look at it");
    h.get_by_label("Let Claude Code ask Claude Code for help?");
    assert!(app(&mut h).tabs[0].helping().is_none(), "nobody starts before the yes");
    click(&mut h, "Allow");
    // The helper starts with checks on, and has no way to call anyone itself.
    assert_eq!(finished(&mut h), "answer: did look at it with usual in default, can call: false");
    let row = app(&mut h).tabs[0].messages.iter().find(|m| m.role == Role::Tool).unwrap();
    assert!(row.text.starts_with("Asked Claude Code\nlook at it") && row.text.contains("Answer:") && row.status == Some(ToolStatus::Done));
    // The next call is asked again.
    asked(&mut h, "call claude again");
    click(&mut h, "Deny");
    assert!(finished(&mut h).starts_with("failed: The user said no"));
}

#[test]
fn an_agent_is_called_in_with_an_at() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    app(&mut h).tabs[0].draft = "Look at it with @cod".into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(5);
    h.get_by_label("Codex 2");
    assert!(h.query_by_label("Codex 1").is_some() && h.query_by_label("OpenCode").is_none());
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}call-in.png")).unwrap();
    }
    h.key_press(egui::Key::Tab);
    h.run_steps(5);
    h.event(egui::Event::Text("now".into()));
    h.run_steps(5);
    assert_eq!(app(&mut h).tabs[0].draft, "Look at it with @Codex 1 now", "the keyboard stays in the message box");
    assert!(h.query_by_label("Codex 2").is_none() && !app(&mut h).tabs[0].started());
    // Who writes the name has said yes, once.
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    send(&mut h, "call claude look at it @Claude Code");
    assert!(finished(&mut h).starts_with("answer: did look at it"));
    assert!(app(&mut h).tabs[0].called_in().is_empty());
    let said = given(folder.path());
    assert!(said[0].contains("the user calls Claude Code (\"claude\") into this. Ask with ask_another_agent"), "{said:?}");
    asked(&mut h, "call claude look at it, not at a@claude code");
    click(&mut h, "Deny");
}

#[test]
fn the_user_can_change_the_helpers_model_before_allowing() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    asked(&mut h, "call claude go");
    let field = h.get_by_role_and_label(egui::Role::TextInput, "Helper model");
    field.focus();
    field.type_text("small");
    h.run_steps(4);
    if let Ok(to) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{to}helper-model.png")).unwrap();
    }
    click(&mut h, "Allow");
    assert!(finished(&mut h).contains("did go with small"));
}

#[test]
fn automatic_is_a_choice_for_one_chat_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    click(&mut h, "Approvals");
    click(&mut h, "Agent collaboration");
    click(&mut h, "Calls: automatic");
    send(&mut h, "call claude model=small go");
    assert_eq!(finished(&mut h), "answer: did go with small in default, can call: false");
    let a = app(&mut h);
    let id = a.tabs[0].chat.id;
    assert_eq!(a.store.calls(id).unwrap().as_deref(), Some("auto"));
    click(&mut h, "New chat");
    assert!(!app(&mut h).tabs[1].auto_calls, "a new chat asks again");
}

#[test]
fn a_name_that_does_not_exist_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    send(&mut h, "call claude model=huge go");
    assert_eq!(finished(&mut h), "failed: Claude Code has no model “huge”. It has: default, small.");
    send(&mut h, "call gemini go");
    assert!(finished(&mut h).contains("There is no agent “gemini”"));
    send(&mut h, "call opencode go");
    assert!(finished(&mut h).contains("OpenCode was not found"));
}

#[test]
fn the_helpers_own_questions_are_shown_in_the_chat() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    for (button, said) in [("Allow", "answer: write was allow"), ("Deny", "answer: write was deny")] {
        asked(&mut h, "call claude write");
        h.get_by_label_contains("Claude Code: ");
        click(&mut h, button);
        assert_eq!(finished(&mut h), said);
    }
}

#[test]
fn stop_ends_the_helper_too() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    send(&mut h, "call claude wait");
    wait(&mut h, "the helper's step", |a| a.tabs[0].messages.iter().any(|m| m.text.contains("Steps:")));
    h.get_by_label_contains("Claude Code is helping");
    // A click right after sending counts as a double click on "Send".
    wait(&mut h, "a click that counts", |a| a.tabs[0].since.is_some_and(|since| since.elapsed() > Duration::from_millis(400)));
    click(&mut h, "Stop");
    assert!(app(&mut h).tabs[0].helping().is_none(), "it ends at once");
    finished(&mut h);
    let tab = &app(&mut h).tabs[0];
    assert!(!tab.connected() && tab.asks.is_empty());
    assert!(tab.messages.iter().any(|m| m.role == Role::Tool && m.status == Some(ToolStatus::Failed)));
}

#[test]
fn a_chat_that_only_plans_gets_a_helper_that_only_plans() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].chat.mode = "plan".into();
    a.tabs[0].set_auto_calls(&a.store, true);
    send(&mut h, "call claude look");
    assert!(finished(&mut h).contains(" in plan,"));
}

#[test]
fn a_helper_at_its_limit_is_told_and_nobody_else_is_tried() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    send(&mut h, "call claude limit");
    assert!(finished(&mut h).starts_with("failed: Claude Code has reached its limit: All used up."));
    // After a Codex account runs out, another one needs a yes, even when calls are automatic.
    let a = app(&mut h);
    let kind = std::mem::replace(&mut a.tabs[0].chat.agent, AgentKind::Codex);
    a.tabs[0].apply(&a.store, Event::LimitReached { message: "x".into(), resets_at: None });
    a.tabs[0].chat.agent = kind;
    asked(&mut h, "call codex-2 go on");
    h.get_by_label("Let Claude Code ask Codex 2 for help?");
    assert!(h.query_by_label("Allow in this chat").is_none());
    click(&mut h, "Deny");
    finished(&mut h);
}

#[test]
fn closing_the_tab_ends_the_helper() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    send(&mut h, "call claude wait");
    wait(&mut h, "the helper", |a| a.tabs[0].helping().is_some());
    click(&mut h, "Close tab");
    click(&mut h, "Stop and close");
    assert!(app(&mut h).tabs.iter().all(|t| t.helping().is_none() && !t.busy));
}

/// A chat with Codex that went on until the limit, and the user then chose Claude Code.
fn switched(folder: &Path) -> Window {
    let mut h = open(folder);
    let a = app(&mut h);
    a.tabs[0].chat.account = "codex-1".into();
    a.tabs[0].chat.agent = AgentKind::Codex;
    a.tabs[0].sent(&a.store, "Build the blue intro".into());
    a.tabs[0].apply(&a.store, Event::Message { item: "1".into(), text: "The intro is half done".into() });
    a.tabs[0].set_auto_calls(&a.store, true);
    a.tabs[0].apply(&a.store, Event::LimitReached { message: "All used up.".into(), resets_at: None });
    a.tabs[0].apply(&a.store, Event::TurnEnded { outcome: Outcome::Failed, message: String::new() });
    h.run_steps(4);
    h.get_by_label("Claude Code").click();
    h.run_steps(4);
    assert_eq!(app(&mut h).tabs[0].chat.account, "claude");
    h
}

fn last_reply(h: &mut Window) -> String {
    wait(h, "a reply", |a| !a.tabs[0].busy);
    app(h).tabs[0].messages.iter().rev().find(|m| m.role == Role::Agent).unwrap().text.clone()
}

#[test]
fn after_a_switch_agents_ask_before_they_call_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = switched(dir.path());
    let a = app(&mut h);
    assert!(!a.tabs[0].auto_calls);
    assert_eq!(a.store.calls(a.tabs[0].chat.id).unwrap().as_deref(), Some("ask"), "also after a restart");
}

#[test]
fn trying_again_after_a_switch_sends_the_earlier_chat_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = switched(dir.path());
    std::fs::write(dir.path().join("quiet.txt"), "").unwrap();
    send(&mut h, "Finish it");
    wait(&mut h, "the unanswered message", |_| !dir.path().join("quiet.txt").exists());
    let a = app(&mut h);
    assert!(a.tabs[0].may_try_again());
    a.tabs[0].heard = Instant::now().checked_sub(vriksh_app::tab::QUIET);
    h.run_steps(3);
    h.get_by_label("Try again").click();
    h.run_steps(3);
    let reply = last_reply(&mut h);
    assert!(reply.contains("The intro is half done") && reply.contains("Finish it"), "{reply}");
}

#[test]
fn a_command_right_after_a_switch_comes_first_and_the_next_message_brings_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = switched(dir.path());
    send(&mut h, "/review now");
    let reply = last_reply(&mut h);
    assert!(reply.starts_with("did /review now with"), "{reply}");
    assert!(app(&mut h).tabs[0].messages.iter().any(|m| m.role == Role::Note && m.text.contains("without the earlier chat")));
    send(&mut h, "Finish it");
    let reply = last_reply(&mut h);
    assert!(reply.contains("The intro is half done") && reply.contains("Finish it"), "{reply}");
    assert!(reply.contains("earlier_messages reads all of it"), "{reply}");
    send(&mut h, r#"browse earlier_messages {"words":"blue"}"#);
    assert!(last_reply(&mut h).contains("User: Build the blue intro"));
    send(&mut h, "Thanks");
    let reply = last_reply(&mut h);
    assert!(reply.starts_with("did Thanks with"), "it is told once: {reply}");
}

#[test]
fn a_codex_skill_right_after_a_switch_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = switched(dir.path());
    let tab = &mut app(&mut h).tabs[0];
    tab.chat.agent = AgentKind::Codex;
    let text = tab.continuation("$review now");
    assert!(text.starts_with("$review now\n") && text.contains("The intro is half done"), "{text}");
    tab.chat.agent = AgentKind::Claude;
    assert!(tab.continuation("/src/a.rs is wrong").contains("The intro is half done"), "a path is no command");
}

/// What the agent was really given, one message after the other.
fn given(folder: &Path) -> Vec<String> {
    let all = std::fs::read_to_string(folder.join("given.txt")).unwrap();
    all.split("\n----\n").filter(|m| !m.is_empty()).map(str::to_owned).collect()
}

#[test]
fn after_a_move_the_agent_is_asked_to_put_the_rules_back() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("given.txt"), "").unwrap();
    std::fs::write(work.join("project.md"), format!("{}<!-- vriksh:instructions -->\n- Short words\n<!-- /vriksh:instructions -->\n", "Never commit keys.\n".repeat(200))).unwrap();
    let mut h = open(dir.path());
    app(&mut h).tabs[0].chat.project.clear();
    app(&mut h).choose_folder(&work);
    send(&mut h, "One");
    last_reply(&mut h);
    vriksh_core::memory::move_own_text(&work).unwrap();
    send(&mut h, "Two");
    last_reply(&mut h);
    let said = given(&work);
    assert!(!said[0].contains("\"sorted\"") && said[1].starts_with("Two") && said[1].contains("in context.md. Read that section first") && said[1].contains("\"sorted\": true"), "{said:?}");
}

#[test]
fn an_agent_is_told_about_the_project_once_and_about_new_folders_in_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let (work, sound) = (dir.path().join("work"), dir.path().join("sound"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&sound).unwrap();
    std::fs::write(work.join("given.txt"), "").unwrap();
    std::fs::write(work.join("project.md"), "<!-- vriksh:preferences -->\n- Short words\n<!-- /vriksh:preferences -->\n").unwrap();
    let mut h = open(dir.path());
    app(&mut h).tabs[0].chat.project.clear();
    app(&mut h).choose_folder(&work);
    for text in ["One", "Two"] {
        send(&mut h, text);
        last_reply(&mut h);
    }
    let said = given(&work);
    assert!(said[0].starts_with("<project>\nwork. Work in ") && said[0].contains("- Short words") && said[0].ends_with(&format!("</project>\n\nOne{}", vriksh_core::naming::ASK)), "{said:?}");
    assert_eq!(said[1], "Two");
    // Also not after a restart.
    drop(h);
    let mut h = open(dir.path());
    app(&mut h).tabs[0].chat.project = work.display().to_string();
    send(&mut h, "Three");
    last_reply(&mut h);
    assert_eq!(given(&work)[2], "Three");
    let mut project = app(&mut h).projects[0].clone();
    project.folders.push(sound.display().to_string());
    app(&mut h).store.save_project(&project).unwrap();
    drop(h);
    let mut h = open(dir.path());
    app(&mut h).tabs[0].chat.project = work.display().to_string();
    for text in ["Four", "Five"] {
        send(&mut h, text);
        last_reply(&mut h);
    }
    let said = given(&work);
    assert!(said[3].starts_with("[Vriksh: the project's folders are now ") && said[3].contains("sound. Open those only when the user asks.]\n\nFour"), "{said:?}");
    assert_eq!(said[4], "Five");
}

#[test]
fn after_a_switch_the_next_agent_is_told_once_even_behind_a_command() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("given.txt"), "").unwrap();
    let mut h = switched(dir.path());
    let before = given(dir.path()).len();
    for text in ["/review now", "Finish it", "Thanks"] {
        send(&mut h, text);
        last_reply(&mut h);
    }
    let said = &given(dir.path())[before..];
    assert_eq!((said[0].as_str(), said[2].as_str()), ("/review now", "Thanks"));
    assert!(said[1].starts_with("<project>\n") && said[1].contains("The intro is half done") && said[1].contains("Current user request:\nFinish it\n\n[Vriksh: no notes of the last turn"), "{said:?}");
    assert_eq!(said[1].matches("Read project.md").count(), 0);
}

#[test]
fn a_helper_gets_the_restrictions_of_the_project() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("given.txt"), "").unwrap();
    std::fs::write(dir.path().join("project.md"), "<!-- vriksh:limits -->\n- Never touch art/\n<!-- /vriksh:limits -->\n<!-- vriksh:decisions -->\n- Use SQLite\n<!-- /vriksh:decisions -->\n").unwrap();
    let mut h = open(dir.path());
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    for (text, at) in [("call claude look at it", 1), ("call claude model=small look at it", 3)] {
        send(&mut h, text);
        assert!(finished(&mut h).starts_with("answer: did look at it"));
        let helper = &given(dir.path())[at];
        assert!(helper.contains("- Never touch art/") && !helper.contains("SQLite") && helper.ends_with("look at it"), "{helper}");
    }
}

#[test]
fn a_switch_shows_what_is_handed_over_and_says_when_nobody_asks_any_more() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project.md"), "<!-- vriksh:limits -->\n- Never touch art/\n<!-- /vriksh:limits -->\n").unwrap();
    let mut h = switched(dir.path());
    let notes = |h: &mut Window| app(h).tabs[0].messages.iter().filter(|m| m.role == Role::Note).map(|m| m.text.clone()).collect::<Vec<_>>();
    assert!(!notes(&mut h).iter().any(|n| n.contains("without asking")), "from Codex to Claude Code it only gets stricter");
    let line = |h: &Window| h.query_by_label_contains("Hands over about").is_some();
    assert!(line(&h));
    assert!(h.query_by_label_contains("The intro is half done\n").is_none());
    h.get_by_label_contains("Hands over about").click();
    h.run_steps(4);
    let shown = h.get_all_by_role(egui::Role::MultilineTextInput).filter_map(|field| field.value()).find(|text| text.contains("- Never touch art/")).expect("it can be read");
    assert!(!shown.contains("Current user request"));
    let all = app(&mut h).tabs[0].hands_over();
    assert!(all.contains("The intro is half done") && !all.contains("Current user request"), "{all}");
    send(&mut h, "Finish it");
    last_reply(&mut h);
    assert!(!line(&h), "it is handed over");
    // Back to Codex, which has no question before it changes a file.
    click(&mut h, "Agent");
    h.run_steps(6);
    click(&mut h, "Codex");
    h.run_steps(6);
    click(&mut h, "Codex 1");
    let said = notes(&mut h);
    assert!(said.last().unwrap().starts_with("Codex 1 changes files here without asking first, unlike Claude Code before."), "{said:?}");
    assert!(line(&h));
}

#[test]
fn the_working_style_is_kept_for_who_had_it_and_changes_with_the_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    let told = |h: &mut Window| {
        let before = app(h).tabs[0].messages.len();
        send(h, "args");
        wait(h, "the arguments", |a| !a.tabs[0].busy && a.tabs[0].messages[before..].iter().any(|m| m.role == Role::Agent && m.text.contains("--append-system-prompt")));
        app(h).tabs[0].messages[before..].iter().any(|m| m.text.contains("lazy senior developer") && m.text.contains("In short:"))
    };
    assert!(told(&mut h), "the agents were there before there was a choice");
    app(&mut h).settings = Some(vriksh_app::app::settings::Section::Agents);
    h.run_steps(4);
    h.get_by_label("The agent's own way").click();
    h.run_steps(4);
    app(&mut h).settings = None;
    h.run_steps(4);
    assert!(!told(&mut h));

    // Someone new has no agents and no chats yet.
    let new = dir.path().join("new.db");
    let style = |file: &Path| vriksh_core::store::Store::open(file).unwrap().setting("working style").unwrap();
    let _app = VrikshApp::new(&egui::Context::default(), &new, Programs::default(), Default::default()).unwrap();
    assert_eq!((style(&new).as_deref(), style(&dir.path().join("chats.db")).as_deref()), (Some("own"), Some("own")));
}
