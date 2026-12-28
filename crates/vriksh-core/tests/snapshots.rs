//! Copies of a project from before and after a turn, only in made-up folders.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use vriksh_core::snapshots::*;

const LONG: Duration = Duration::from_secs(60);

struct Place {
    all: tempfile::TempDir,
    snapshots: Arc<Snapshots>,
    news: Receiver<Told>,
}

fn place() -> Place {
    let all = tempfile::tempdir().unwrap();
    fs::create_dir_all(all.path().join("shop/src")).unwrap();
    let (tell, news) = channel();
    let snapshots = Snapshots::open(&all.path().join(FILE), true, move |told| _ = tell.send(told)).unwrap();
    Place { all, snapshots, news }
}

impl Place {
    fn folder(&self) -> PathBuf {
        self.all.path().join("shop")
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let file = self.folder().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn begin(&self, chat: i64) -> Turn {
        // The clock of files may be a little behind.
        std::thread::sleep(Duration::from_millis(60));
        let turn = self.snapshots.begin(chat, &[self.folder()], SystemTime::now()).unwrap();
        assert!(self.snapshots.wait(LONG));
        turn
    }

    fn end(&self, turn: Turn) -> Option<Changes> {
        turn.end(7);
        assert!(self.snapshots.wait(LONG));
        self.news.try_iter().last().map(|told| match told {
            Told::Changes(changes) => changes,
            other => panic!("{other:?}"),
        })
    }

    fn turn(&self, act: impl FnOnce()) -> Option<Changes> {
        let turn = self.begin(1);
        act();
        self.end(turn)
    }

    /// Everything in the folder, with its bytes. Folders have none.
    fn all(&self) -> Vec<(String, Option<Vec<u8>>)> {
        fn add(folder: &Path, root: &Path, all: &mut Vec<(String, Option<Vec<u8>>)>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                let (path, dir) = (entry.path(), entry.file_type().unwrap().is_dir());
                all.push((path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), (!dir).then(|| fs::read(&path).unwrap())));
                if dir {
                    add(&path, root, all);
                }
            }
        }
        let mut all = Vec::new();
        add(&self.folder(), &self.folder(), &mut all);
        all.sort();
        all
    }
}

fn said(changes: &Changes) -> Vec<String> {
    changes.all.iter().map(|c| format!("{}{}{}", if c.is_new() { "new " } else if c.is_deleted() { "deleted " } else { "" }, c.path, c.lines.map_or(String::new(), |(a, r)| format!(" +{a} -{r}")))).collect()
}

#[test]
fn undo_brings_back_every_kind_of_file_exactly_and_can_be_taken_back() {
    let p = place();
    // The user has not put any of this into Git, and one file has Windows line ends and no last one.
    p.write("src/a.txt", "one\r\ntwo\r\nthree");
    p.write("gone.bin", [0, 159, 146, 150, 0, 255]);
    p.write("becomes", "a file");
    p.write("mine.txt", "the user's own work");
    p.write("empty.txt", "");
    fs::create_dir(p.folder().join("kept")).unwrap();
    let before = p.all();
    let mut changes = p
        .turn(|| {
            p.write("src/a.txt", "one\r\n2\r\nthree\r\nfour");
            fs::remove_file(p.folder().join("gone.bin")).unwrap();
            fs::remove_file(p.folder().join("becomes")).unwrap();
            p.write("becomes/a/folder.txt", "x");
            p.write("kept/new.txt", "a\nb\n");
            p.write("empty.txt", "no more");
        })
        .unwrap();
    assert_eq!(said(&changes), ["deleted becomes +0 -1", "new becomes/a/folder.txt +1 -0", "empty.txt +1 -0", "deleted gone.bin", "new kept/new.txt +2 -0", "src/a.txt +3 -2"]);
    let after = p.all();
    assert!(p.snapshots.changed_since(&changes, None).is_empty());
    assert_eq!(p.snapshots.undo(&mut changes, None), [""; 0]);
    assert_eq!(p.all(), before);
    assert!(changes.all.iter().all(|c| c.undone));
    // It is known after a restart, and can be put back.
    assert_eq!(p.snapshots.of(1).unwrap(), [changes.clone()]);
    assert!(p.snapshots.of(2).unwrap().is_empty());
    assert_eq!(p.snapshots.redo(&mut changes, None), [""; 0]);
    assert_eq!(p.all(), after);
    // One file alone.
    let one = changes.all.iter().find(|c| c.path == "src/a.txt").unwrap().id;
    assert_eq!(p.snapshots.undo(&mut changes, Some(one)), [""; 0]);
    assert_eq!(fs::read(p.folder().join("src/a.txt")).unwrap(), b"one\r\ntwo\r\nthree");
    assert!(p.folder().join("kept/new.txt").is_file());
}

#[test]
fn what_was_written_later_is_told_and_never_lost() {
    let p = place();
    p.write("a.txt", "first");
    let mut changes = p.turn(|| p.write("a.txt", "agent")).unwrap();
    p.write("a.txt", "agent and user");
    assert_eq!(p.snapshots.changed_since(&changes, None), ["a.txt"]);
    p.snapshots.undo(&mut changes, None);
    assert_eq!(fs::read_to_string(p.folder().join("a.txt")).unwrap(), "first");
    p.snapshots.redo(&mut changes, None);
    assert_eq!(fs::read_to_string(p.folder().join("a.txt")).unwrap(), "agent and user");
    // Putting back never goes over something newer.
    p.snapshots.undo(&mut changes, None);
    p.write("a.txt", "newer");
    let wrong = p.snapshots.redo(&mut changes, None);
    assert!(wrong[0].contains("changed again"), "{wrong:?}");
    assert_eq!(fs::read_to_string(p.folder().join("a.txt")).unwrap(), "newer");
}

#[test]
fn only_changes_of_work_count() {
    let p = place();
    p.write(".gitignore", "out/\n");
    p.write("a.txt", "a");
    let changes = p.turn(|| {
        for name in ["out/x", "node_modules/x", "target/x", ".git/x", ".vriksh/x", "project.md", "context.md", "pasted-images/x.png"] {
            p.write(name, "x");
        }
        // The same again is no change.
        p.write("a.txt", "a");
    });
    assert_eq!(changes, None);
    // Deeper in the project the names of Vriksh's own files mean nothing.
    assert_eq!(said(&p.turn(|| p.write("docs/project.md", "x")).unwrap()), ["new docs/project.md +1 -0"]);
}

#[test]
fn a_file_without_a_copy_is_told_but_left_alone() {
    let p = place();
    p.write(".env", "KEY=1");
    p.write("film.mp4", vec![1; 11 << 20]);
    let mut changes = p.turn(|| {
        p.write(".env", "KEY=22");
        p.write("film.mp4", vec![2; 12 << 20]);
    }).unwrap();
    assert_eq!(said(&changes), [".env", "film.mp4"]);
    assert!(changes.all.iter().all(|c| !c.can_undo() && p.snapshots.lines(c).is_err()));
    assert!(p.snapshots.undo(&mut changes, None).is_empty());
    assert_eq!(fs::read_to_string(p.folder().join(".env")).unwrap(), "KEY=22");
    let stored = [FILE, "snapshots.db-wal"].map(|name| fs::read(p.all.path().join(name)).unwrap_or_default()).concat();
    assert!(!stored.windows(5).any(|w| w == b"KEY=1"));
}

#[test]
fn a_change_before_the_first_look_is_not_mistaken_for_the_original() {
    let p = place();
    p.write("a.txt", "original");
    std::thread::sleep(Duration::from_millis(60));
    let begun = SystemTime::now();
    std::thread::sleep(Duration::from_millis(60));
    p.write("a.txt", "changed!");
    let turn = p.snapshots.begin(1, &[p.folder()], begun).unwrap();
    assert!(p.snapshots.wait(LONG));
    let changes = p.end(turn).unwrap();
    assert_eq!(said(&changes), ["a.txt"]);
    assert!(!changes.all[0].can_undo());
}

#[test]
fn two_turns_in_one_folder_know_of_each_other() {
    let p = place();
    let first = p.begin(1);
    let inside = p.snapshots.begin(2, &[p.folder().join("src")], SystemTime::now()).unwrap();
    // An agent does not write in the same moment either.
    assert!(p.snapshots.wait(LONG));
    p.write("src/a.txt", "a");
    assert!(p.snapshots.is_working_in(&[p.folder()]));
    assert!(p.end(inside).unwrap().shared && p.end(first).unwrap().shared);
    assert!(!p.snapshots.is_working_in(&[p.folder()]));
    assert!(!p.turn(|| p.write("src/a.txt", "b")).unwrap().shared);
    // One that ends without a word is forgotten.
    drop(p.begin(3));
    assert!(!p.snapshots.is_working_in(&[p.folder()]));
}

#[test]
fn the_agent_is_told_once() {
    let p = place();
    let mut changes = p.turn(|| p.write("a.txt", "a")).unwrap();
    assert_eq!(p.snapshots.news(1).unwrap(), "");
    p.snapshots.undo(&mut changes, None);
    assert!(p.snapshots.news(1).unwrap().contains("undid your changes to a.txt."));
    p.snapshots.redo(&mut changes, None);
    assert_eq!(p.snapshots.news(1).unwrap(), "", "nothing is different from what it knows");
    p.snapshots.undo(&mut changes, None);
    p.snapshots.told(1).unwrap();
    assert_eq!(p.snapshots.news(1).unwrap(), "");
    p.snapshots.redo(&mut changes, None);
    assert!(p.snapshots.news(1).unwrap().contains("put back your changes to a.txt."));
}

#[test]
fn the_lines_show_what_came_and_went() {
    let p = place();
    let text: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    p.write("a.txt", text.join("\n"));
    let changes = p.turn(|| p.write("a.txt", text.join("\n").replace("line 10\n", "").replace("line 30", "line thirty"))).unwrap();
    let (lines, more) = p.snapshots.lines(&changes.all[0]).unwrap();
    let said: Vec<String> = lines.iter().map(|l| format!("{}{}", match l.sign { Sign::Same => " ", Sign::Added => "+", Sign::Removed => "-", Sign::Gap => "~" }, l.text)).collect();
    assert_eq!(said, [" line 8", " line 9", "-line 10", " line 11", " line 12", "~", " line 28", " line 29", "-line 30", "+line thirty", " line 31", " line 32"]);
    assert_eq!(more, 0);
}

#[test]
fn copies_go_with_their_chat_or_when_the_user_says_so() {
    let p = place();
    p.write("a.txt", "a");
    p.turn(|| p.write("a.txt", "b")).unwrap();
    p.snapshots.forget(1).unwrap();
    assert!(p.snapshots.of(1).unwrap().is_empty());
    let mut changes = p.turn(|| p.write("a.txt", "c")).unwrap();
    p.snapshots.clear().unwrap();
    let wrong = p.snapshots.undo(&mut changes, None);
    assert!(wrong[0].contains("copy of it is gone"), "{wrong:?}");
    assert_eq!(fs::read_to_string(p.folder().join("a.txt")).unwrap(), "c");
    p.snapshots.set_on(false);
    assert!(p.snapshots.begin(1, &[p.folder()], SystemTime::now()).is_none());
}
