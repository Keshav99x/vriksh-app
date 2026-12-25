#![cfg(windows)]
//! The move from CombiAgent's folder, on made-up folders only.

use rusqlite::Connection;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use vriksh_core::{moving::move_in, store::Store};

struct Place {
    _folder: tempfile::TempDir,
    old: PathBuf,
    new: PathBuf,
}

const LIST: &str = "accounts/codex-2/state_5.sqlite";

/// An old folder with a chat, a made-up sign-in and Codex's list of conversations.
fn place() -> Place {
    let folder = tempfile::tempdir().unwrap();
    let (old, new) = (folder.path().join("CombiAgent"), folder.path().join("Vriksh"));
    let home = old.join("accounts/codex-2");
    fs::create_dir_all(&home).unwrap();
    drop(Store::open(&old.join("chats.db")).unwrap());
    fs::write(home.join("auth.json"), "made up").unwrap();
    let list = Connection::open(old.join(LIST)).unwrap();
    list.execute_batch("CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)").unwrap();
    let paths = [format!(r"\\?\{}\accounts\codex-2\sessions\a.jsonl", old.display()), format!(r"{}\b.jsonl", old.display()), format!(r"{}-2\c.jsonl", old.display())];
    for (id, path) in paths.iter().enumerate() {
        list.execute("INSERT INTO threads VALUES (?1, ?2)", (id.to_string(), path)).unwrap();
    }
    Place { _folder: folder, old, new }
}

fn paths(home: &Path) -> Vec<String> {
    let list = Connection::open(home.join(LIST)).unwrap();
    let mut query = list.prepare("SELECT rollout_path FROM threads ORDER BY id").unwrap();
    let all = query.query_map([], |row| row.get(0)).unwrap();
    all.map(Result::unwrap).collect()
}

fn stayed(place: &Place) {
    assert!(place.old.join("chats.db").is_file() && !place.new.exists());
    assert_eq!(fs::read_to_string(place.old.join("accounts/codex-2/auth.json")).unwrap(), "made up");
}

#[test]
fn the_folder_moves_once_with_everything_in_it() {
    let place = place();
    let made = |folder: &Path| fs::metadata(folder.join("accounts/codex-2/auth.json")).unwrap().created().unwrap();
    let before = made(&place.old);
    assert_eq!(move_in(&place.old, &place.new), Ok(None));
    assert!(!place.old.exists());
    assert_eq!(made(&place.new), before, "It is the same file and not a copy.");
    let moved = [
        format!(r"\\?\{}\accounts\codex-2\sessions\a.jsonl", place.new.display()),
        format!(r"{}\b.jsonl", place.new.display()),
        format!(r"{}-2\c.jsonl", place.old.display()),
    ];
    assert_eq!(paths(&place.new), moved);
    // The second start.
    assert_eq!(move_in(&place.old, &place.new), Ok(None));
    assert_eq!(paths(&place.new), moved);
}

#[test]
fn a_start_that_was_cut_short_is_finished_by_the_next() {
    let place = place();
    fs::rename(&place.old, &place.new).unwrap();
    assert_eq!(move_in(&place.old, &place.new), Ok(None));
    assert!(paths(&place.new)[1].starts_with(place.new.to_str().unwrap()));
}

#[test]
fn nothing_to_move_on_a_new_pc() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(move_in(&folder.path().join("CombiAgent"), &folder.path().join("Vriksh")), Ok(None));
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn two_folders_are_left_as_they_are() {
    let place = place();
    fs::create_dir(&place.new).unwrap();
    let problem = move_in(&place.old, &place.new).unwrap_err();
    assert!(problem.contains("CombiAgent") && problem.contains(place.new.to_str().unwrap()));
    assert_eq!(fs::read_dir(&place.new).unwrap().count(), 0);
    fs::remove_dir(&place.new).unwrap();
    stayed(&place);
    // With chats of its own, Vriksh starts and says that there is another folder.
    fs::create_dir(&place.new).unwrap();
    drop(Store::open(&place.new.join("chats.db")).unwrap());
    let note = move_in(&place.old, &place.new).unwrap().unwrap();
    assert!(note.contains("leaves that folder alone"));
    assert!(place.old.join("chats.db").is_file());
}

#[test]
fn it_waits_until_the_old_app_is_closed() {
    let place = place();
    let open = Store::open(&place.old.join("chats.db")).unwrap();
    assert!(move_in(&place.old, &place.new).unwrap_err().contains("still open"));
    stayed(&place);
    drop(open);
    assert_eq!(move_in(&place.old, &place.new), Ok(None));
}

#[test]
fn a_folder_in_use_stays_whole() {
    let place = place();
    let held = OpenOptions::new().read(true).share_mode(1).open(place.old.join("accounts/codex-2/auth.json")).unwrap();
    assert!(move_in(&place.old, &place.new).unwrap_err().contains("could not be moved"));
    drop(held);
    stayed(&place);
}
