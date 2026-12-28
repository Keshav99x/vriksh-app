#![cfg(windows)]
//! A new version is taken at a start, and the one before comes back if the new one does not start. A small stand-in
//! plays the new version, in a throwaway folder.

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vriksh_app::update::{hold, take, waits, Taken};
use vriksh_core::store::Store;

struct Place {
    all: tempfile::TempDir,
    app: PathBuf,
    data: PathBuf,
}

/// The app in use is a file with other content, because it is never started here.
fn place(how: &str) -> Place {
    let all = tempfile::tempdir().unwrap();
    let (app, data) = (all.path().join("Vriksh.exe"), all.path().join("data"));
    fs::write(&app, "the old version").unwrap();
    fs::write(all.path().join("Vriksh.new"), how).unwrap();
    fs::create_dir(&data).unwrap();
    let store = Store::open(&data.join("chats.db")).unwrap();
    store.set_setting("mine", "yes").unwrap();
    Place { all, app, data }
}

impl Place {
    fn ready(&self) {
        let folder = self.all.path().join("update");
        fs::create_dir_all(&folder).unwrap();
        let bytes = fs::read(env!("CARGO_BIN_EXE_fake-agent")).unwrap();
        fs::write(folder.join("Vriksh.exe"), &bytes).unwrap();
        assert!(!waits(&self.app), "not before its sum is there");
        fs::write(folder.join("Vriksh.sha256"), format!("{:X}\r\n", Sha256::digest(&bytes))).unwrap();
        assert!(waits(&self.app));
    }
    fn is_old(&self) -> bool {
        fs::read(&self.app).unwrap() == b"the old version"
    }
    fn chats_are_fine(&self) -> bool {
        Store::open(&self.data.join("chats.db")).unwrap().setting("mine").unwrap().as_deref() == Some("yes")
    }
}

fn copies(data: &Path) -> Vec<String> {
    let names = fs::read_dir(data).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    names.filter(|n| n.starts_with("chats.before-update-")).collect()
}

const SOON: Duration = Duration::from_secs(20);

#[test]
fn a_good_version_goes_in_and_the_chats_are_copied_first() {
    let p = place("good");
    assert_eq!(take(&p.app, &p.data, SOON), Taken::Nothing);
    p.ready();
    // An open window is never touched.
    let open = hold(&p.data).unwrap();
    assert_eq!(take(&p.app, &p.data, SOON), Taken::Nothing);
    assert!(p.is_old() && waits(&p.app));
    drop(open);
    assert_eq!(take(&p.app, &p.data, SOON), Taken::Runs);
    assert!(!p.is_old() && !waits(&p.app) && !p.data.join("started").exists());
    assert_eq!(fs::read(p.all.path().join("update/previous.exe")).unwrap(), b"the old version");
    let kept = copies(&p.data);
    assert_eq!(kept.len(), 1);
    assert_eq!(Store::open(&p.data.join(&kept[0])).unwrap().setting("mine").unwrap().as_deref(), Some("yes"));
}

#[test]
fn a_version_that_does_not_start_is_put_away_and_everything_is_as_before() {
    for (how, patience) in [("ends", SOON), ("hangs", Duration::from_millis(1500))] {
        let p = place(how);
        p.ready();
        let Taken::Not(why) = take(&p.app, &p.data, patience) else { panic!("{how}") };
        assert!(why.contains("did not start") && why.contains("your chats are as they were"), "{why}");
        assert!(p.is_old() && p.chats_are_fine(), "{how}");
        assert!(p.all.path().join("update/did-not-start.exe").is_file());
        assert_eq!(take(&p.app, &p.data, SOON), Taken::Nothing, "it is not tried again");
    }
}

#[test]
fn a_file_that_is_not_the_one_made_ready_is_never_started() {
    let p = place("good");
    p.ready();
    fs::write(p.all.path().join("update/Vriksh.exe"), "something else").unwrap();
    let Taken::Not(why) = take(&p.app, &p.data, SOON) else { panic!() };
    assert!(why.contains("not the one that was made ready"), "{why}");
    assert!(p.is_old() && p.chats_are_fine() && copies(&p.data).is_empty());
    assert_eq!(take(&p.app, &p.data, SOON), Taken::Nothing);
}

#[test]
fn only_the_last_copies_for_updates_stay() {
    let p = place("good");
    for n in 1..8 {
        fs::write(p.data.join(format!("chats.before-update-{n:011}.db")), "").unwrap();
    }
    fs::write(p.data.join("chats.before-steps-2026-12-25.db"), "").unwrap();
    let copy = vriksh_core::store::copy_for_update(&p.data.join("chats.db")).unwrap();
    let kept = copies(&p.data);
    assert!(kept.len() == 5 && copy.is_file() && kept.contains(&"chats.before-update-00000000007.db".into()), "{kept:?}");
    assert!(p.data.join("chats.before-steps-2026-12-25.db").is_file(), "others are never touched");
}

#[test]
fn a_second_start_waits_for_the_first_and_never_opens_beside_it() {
    use std::cell::Cell;
    use vriksh_app::update::{alone, Alone};
    let p = place("good");
    let moment = Duration::from_millis(300);
    let Alone::Yes(Some(held)) = alone(&p.data, false, moment, || false) else { panic!("it is the first") };
    assert!(matches!(alone(&p.data, false, moment, || true), Alone::Shown));
    assert!(matches!(alone(&p.data, false, moment, || false), Alone::Silent));
    // The first is just ending.
    let ends = std::thread::spawn(move || {
        std::thread::sleep(moment);
        drop(held);
    });
    assert!(matches!(alone(&p.data, false, SOON, || false), Alone::Yes(Some(_))));
    ends.join().unwrap();
    // While a new version is put in place, a start in between must not take the folder from it.
    let exchange = fs::File::create(p.data.join("exchange.lock")).unwrap();
    drop(exchange);
    use std::os::windows::fs::OpenOptionsExt;
    let exchange = fs::File::options().write(true).share_mode(0).open(p.data.join("exchange.lock")).unwrap();
    assert!(matches!(alone(&p.data, false, moment, || false), Alone::Silent));
    p.ready();
    assert_eq!(take(&p.app, &p.data, SOON), Taken::Nothing);
    let Alone::Yes(Some(new)) = alone(&p.data, true, moment, || panic!("it is the new one itself")) else { panic!("the new version goes on") };
    let looks = Cell::new(0);
    let shown = || looks.replace(looks.get() + 1) > 2;
    assert!(matches!(alone(&p.data, false, SOON, shown), Alone::Shown), "it answers once its window is there");
    drop((exchange, new));
}
