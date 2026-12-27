#![cfg(windows)]
//! A newer public version is offered, loaded, checked and made ready. The "GitHub" of these tests is a file.

use egui_kittest::{kittest::Queryable, Harness};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vriksh_app::{app::settings::Section, app::VrikshApp, look, programs::Programs, update};
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn address(file: &Path) -> String {
    format!("file:///{}", file.display().to_string().replace('\\', "/"))
}

/// What GitHub says about a release with this file.
fn publish(folder: &Path, version: &str, sum: &str, size: u64) -> String {
    let answer = serde_json::json!({ "tag_name": format!("v{version}"), "assets": [{
        "name": "Vriksh.exe", "browser_download_url": address(&folder.join("new.exe")), "digest": format!("sha256:{sum}"), "size": size,
    }] });
    std::fs::write(folder.join("latest.json"), answer.to_string()).unwrap();
    address(&folder.join("latest.json"))
}

fn open(folder: &Path, releases: String) -> Window {
    let (chats, own, mut ready) = (folder.join("chats.db"), folder.join("Vriksh.exe"), false);
    Store::open(&chats).unwrap().add_first_five().unwrap();
    std::fs::write(&own, "old").unwrap();
    let programs = Programs { own: Some(own), releases: Some(releases), codex: Some("made-up/agent.exe".into()), ..Programs::default() };
    let mut h = Harness::builder().with_size([1180.0, 780.0]).build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                return;
            }
            let app = app.get_or_insert_with(|| VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap());
            let ctx = ui.ctx().clone();
            app.take_news(&ctx);
            app.look_for_update();
            app.draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

fn until(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let since = Instant::now();
    while !done(h) {
        assert!(since.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(5);
}

fn made(bytes: &[u8]) -> (tempfile::TempDir, String) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("new.exe"), bytes).unwrap();
    (folder, format!("{:x}", Sha256::digest(bytes)))
}

const LINE: &str = "Vriksh 99.0.0 is out.";

#[test]
fn a_newer_version_is_offered_and_made_ready_after_a_click() {
    let (folder, sum) = made(b"a newer Vriksh");
    let mut h = open(folder.path(), publish(folder.path(), "99.0.0", &sum, 14));
    let own: PathBuf = folder.path().join("Vriksh.exe");
    until(&mut h, "it is offered", |h| h.query_by_label(LINE).is_some());
    assert!(!own.with_file_name("update").exists(), "nothing is loaded before the click");
    click(&mut h, "Get it (1 MB)");
    until(&mut h, "it is ready", |h| h.query_by_label("Restart").is_some());
    assert!(update::waits(&own) && h.query_by_label(LINE).is_none());
    let waiting = folder.path().join("update");
    assert_eq!(std::fs::read(waiting.join("Vriksh.exe")).unwrap(), b"a newer Vriksh");
    assert_eq!(std::fs::read_to_string(waiting.join("Vriksh.sha256")).unwrap(), sum);
    assert!(!waiting.join("loading.exe").exists());
}

#[test]
fn a_file_that_is_not_the_published_one_is_never_used() {
    let (folder, _) = made(b"something else");
    let mut h = open(folder.path(), publish(folder.path(), "99.0.0", &"ab".repeat(32), 14));
    until(&mut h, "it is offered", |h| h.query_by_label(LINE).is_some());
    click(&mut h, "Get it (1 MB)");
    until(&mut h, "it is refused", |h| h.query_by_label_contains("not the file that was published").is_some());
    let own = folder.path().join("Vriksh.exe");
    assert!(!update::waits(&own) && !folder.path().join("update/loading.exe").exists());
    // Closed, it stays away also after a new start, but the settings still have it.
    click(&mut h, "Close this message");
    assert!(h.query_by_label(LINE).is_none());
    drop(h);
    let mut h = open(folder.path(), address(&folder.path().join("latest.json")));
    h.state_mut().as_mut().unwrap().settings = Some(Section::About);
    until(&mut h, "the settings have it", |h| h.query_by_label(LINE).is_some());
    h.state_mut().as_mut().unwrap().settings = None;
    h.run_steps(4);
    assert!(h.query_by_label(LINE).is_none());
}

#[test]
fn it_asks_only_when_it_may_and_says_when_there_is_nothing() {
    let (folder, sum) = made(b"a newer Vriksh");
    let page = publish(folder.path(), "0.0.1", &sum, 14);
    let mut h = open(folder.path(), page.clone());
    h.state_mut().as_mut().unwrap().settings = Some(Section::About);
    until(&mut h, "it is the newest", |h| h.query_by_label("This is the newest version.").is_some());
    click(&mut h, "Look for new versions by itself");
    drop(h);
    publish(folder.path(), "99.0.0", &sum, 14);
    let mut h = open(folder.path(), page);
    h.state_mut().as_mut().unwrap().settings = Some(Section::About);
    h.run_steps(20);
    h.get_by_label("Vriksh has not looked for a newer version yet.");
    std::fs::remove_file(folder.path().join("latest.json")).unwrap();
    click(&mut h, "Look now");
    until(&mut h, "a failure is said", |h| h.query_by_label_contains("GitHub could not be asked").is_some());
    publish(folder.path(), "99.0.0", &sum, 14);
    click(&mut h, "Look now");
    until(&mut h, "it is found", |h| h.query_by_label(LINE).is_some());
}

/// Asks the real GitHub: `cargo test -p vriksh-app --test updates -- --ignored`
#[test]
#[ignore = "uses the internet"]
fn the_real_page_gives_a_release_that_can_be_loaded() {
    let folder = tempfile::tempdir().unwrap();
    let said = vriksh_app::release::newer(vriksh_app::release::NEWEST).unwrap();
    assert_eq!(said, None, "this version is newer than what is published");
    let old = vriksh_app::release::newer_than(vriksh_app::release::NEWEST, "0.0.1").unwrap().expect("a release with its file");
    let own = folder.path().join("Vriksh.exe");
    vriksh_app::release::get(&old, &own, &Default::default()).unwrap();
    assert!(update::waits(&own));
}
