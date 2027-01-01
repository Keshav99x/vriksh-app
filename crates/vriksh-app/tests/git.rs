#![cfg(windows)]
//! Git and the terminal beside the chat, in the real window code. A folder stands in for GitHub.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::terminal::{Size, Terminal};
use vriksh_app::{look, programs::Programs};
use vriksh_core::git::Repo;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(data: &Path, project: &Path) -> Window {
    let data = data.to_owned();
    std::fs::create_dir_all(&data).unwrap();
    let mut ready = false;
    let mut h = Harness::builder().with_size([1280.0, 820.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let claude = Some(PathBuf::from(env!("CARGO_BIN_EXE_fake-agent")));
            let programs = Programs { claude, data: Some(data.clone()), ..Programs::default() };
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    let app = h.state_mut().as_mut().unwrap();
    app.tabs[0].chat.project = project.display().to_string();
    app.tabs[0].chat.title = "Paint the gate".into();
    h.run_steps(2);
    h
}

/// Until something with this name is there.
fn wait(h: &mut Window, label: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    while h.query_all_by_label_contains(label).next().is_none() {
        assert!(Instant::now() < end, "waited too long: {label}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn click(h: &mut Window, label: &str) {
    wait(h, label);
    h.get_by_label(label).click();
    h.run_steps(5);
}

fn picture(h: &mut Window, name: &str) {
    if let Some(folder) = std::env::var_os("SHOTS") {
        h.run_steps(30);
        h.render().unwrap().save(PathBuf::from(folder).join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn files_are_saved_and_put_aside_beside_the_chat() {
    let all = tempfile::tempdir().unwrap();
    let project = all.path().join("garden");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("gate.txt"), "red\nold\n").unwrap();
    let mut h = open(&all.path().join("data"), &project);
    h.state_mut().as_mut().unwrap().tabs[0].draft = "Next:".into();
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Backtick);
    h.run_steps(5);
    click(&mut h, "Git");
    click(&mut h, "Start using Git here");
    wait(&mut h, "Save 1 file");
    let repo = Repo::of(&project).unwrap();
    // Git on this PC may know somebody already. In this project it is nobody.
    repo.set_name("Test", "test@example.com").unwrap();
    click(&mut h, "Save 1 file");
    wait(&mut h, "1 file is saved on this PC.");
    assert_eq!(repo.state().unwrap().saves[0].title, "Paint the gate", "the name of the chat");

    std::fs::write(project.join("gate.txt"), "green\nold\n").unwrap();
    std::fs::write(project.join(".env"), "A=1\n").unwrap();
    wait(&mut h, "Save 2 files");
    click(&mut h, "gate.txt");
    wait(&mut h, "+ green");
    picture(&mut h, "git-files");
    click(&mut h, "Side by side");
    click(&mut h, "Comment on after line 1");
    assert!(h.state().as_ref().unwrap().tabs[0].draft.contains("gate.txt:1 (after"));
    picture(&mut h, "git-split-comment");
    click(&mut h, "Save 2 files");
    click(&mut h, "Leave them out");
    wait(&mut h, "Save 1 file");
    assert_eq!(repo.state().unwrap().saves.len(), 1, "nothing was saved with a key in it");
    click(&mut h, "Put aside");
    click(&mut h, "Bring back Paint the gate");
    wait(&mut h, "The changes are back.");
    assert!(std::fs::read_to_string(project.join("gate.txt")).unwrap().starts_with("green"));
    picture(&mut h, "git-saves");
}

#[test]
fn project_actions_run_a_cargo_test_in_the_terminal() {
    let all = tempfile::tempdir().unwrap();
    let project = all.path().join("garden");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = 'step-five-garden'\nversion = '0.1.0'\nedition = '2021'\n").unwrap();
    std::fs::write(project.join("src/main.rs"), "#[test] fn gate_test() {} fn main() {}").unwrap();
    let mut h = open(&all.path().join("data"), &project);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Backtick);
    h.run_steps(6);
    click(&mut h, "Terminal");
    wait(&mut h, "Start");
    wait(&mut h, "Build");
    picture(&mut h, "terminal-project-actions");
    click(&mut h, "Test");
    let app = h.state().as_ref().unwrap();
    until(app.terminals.shown(&project).unwrap(), "gate_test");
    picture(&mut h, "terminal-project-test");
}

fn until(terminal: &Terminal, words: &str) {
    let end = Instant::now() + Duration::from_secs(40);
    while !terminal.last(200).contains(words) {
        assert!(Instant::now() < end, "waited too long for {words}: {}", terminal.last(200));
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_terminal_runs_commands_and_ends_with_all_it_started() {
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path().join("a b");
    std::fs::create_dir_all(&place).unwrap();
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32\\cmd.exe");
    let mut terminal = Terminal::run(&shell, &["/q", "/k", "prompt $g"], &place, Size { columns: 60, lines: 12 }, 1, || {}).unwrap();
    terminal.write("cd\r");
    until(&terminal, "a b");
    terminal.write("echo one^&two\r");
    until(&terminal, "one&two");
    terminal.resize(Size { columns: 90, lines: 20 });
    terminal.write("ping -n 60 127.0.0.1\r");
    // The typed command holds the address too. Ctrl+C reaches ping only once it writes: its first line and its first answer.
    let end = Instant::now() + Duration::from_secs(40);
    while terminal.last(200).matches("127.0.0.1").count() < 3 {
        assert!(Instant::now() < end, "ping did not answer: {}", terminal.last(200));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(terminal.works());
    terminal.write([3]);
    terminal.write("exit\r");
    let end = Instant::now() + Duration::from_secs(20);
    while !terminal.ended() {
        assert!(Instant::now() < end, "it did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_terminal_stands_beside_the_chat_and_gives_its_lines_to_the_agent() {
    let all = tempfile::tempdir().unwrap();
    let project = all.path().join("garden");
    std::fs::create_dir_all(&project).unwrap();
    let mut h = open(&all.path().join("data"), &project);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Backtick);
    h.run_steps(5);
    click(&mut h, "Open a terminal");
    let shown = |h: &Window, words: &str| h.state().as_ref().unwrap().terminals.shown(&project).is_some_and(|t| t.last(200).contains(words));
    let wait_for = |h: &mut Window, words: &str| {
        let end = Instant::now() + Duration::from_secs(60);
        while !shown(h, words) {
            assert!(Instant::now() < end, "waited too long: {words}");
            h.step();
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait_for(&mut h, "garden");
    h.run_steps(5);
    h.event(egui::Event::Text("Write-Host ('gr' + 'een') -ForegroundColor Green".into()));
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "\ngreen");
    picture(&mut h, "terminal");
    click(&mut h, "Give to the agent");
    let app = h.state_mut().as_mut().unwrap();
    assert!(app.tabs[0].draft.starts_with("My terminal shows:\n```\n") && app.tabs[0].draft.contains("\ngreen"), "{}", app.tabs[0].draft);
    app.terminals.end();
}
