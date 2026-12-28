//! Copies of a project for several agents, only in made-up folders.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use vriksh_core::copies::*;
use vriksh_core::snapshots::{Sign, Snapshots, FILE};

struct Place {
    all: tempfile::TempDir,
}

fn write(at: &Path, name: &str, text: impl AsRef<[u8]>) {
    let file = at.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn read(at: &Path, name: &str) -> Option<String> {
    fs::read_to_string(at.join(name)).ok()
}

fn place() -> Place {
    let place = Place { all: tempfile::tempdir().unwrap() };
    let garden = place.garden();
    for (name, text) in [
        ("roses.txt", "red\nwhite\n"), ("beds/tulips.txt", "yellow\n"), ("beds/old.txt", "weeds\n"), (".gitignore", "built/\n"), ("built/out.txt", "made"),
        ("node_modules/a/a.js", "1"), (".env", "KEY=1"), ("project.md", "rules"), ("context.md", "more"), (".git/HEAD", "ref: refs/heads/main"), (".git/index.lock", ""),
    ] {
        write(&garden, name, text);
    }
    fs::create_dir_all(garden.join("empty")).unwrap();
    place
}

impl Place {
    fn garden(&self) -> PathBuf {
        self.all.path().join("garden")
    }

    fn make(&self, chat: i64) -> (Copy, PathBuf) {
        let copy = Copy::make(&vriksh_core::copies::place(self.all.path(), chat), &[self.garden().display().to_string()], &|_, _| {}, &AtomicBool::new(false)).unwrap();
        let at = PathBuf::from(&copy.folders()[0]);
        (copy, at)
    }

    fn snapshots(&self) -> Arc<Snapshots> {
        Snapshots::open(&self.all.path().join(FILE), true, |_| {}).unwrap()
    }
}

fn told(copy: &Copy) -> Vec<(String, Kind, Stands)> {
    copy.offers().unwrap().into_iter().map(|o| (o.path, o.kind, o.stands)).collect()
}

#[test]
fn a_copy_has_the_project_and_its_history_but_nothing_that_is_made_again_and_no_keys() {
    let p = place();
    let mut fixed = fs::metadata(p.garden().join("roses.txt")).unwrap().permissions();
    fixed.set_readonly(true);
    fs::set_permissions(p.garden().join("roses.txt"), fixed).unwrap();
    let (copy, at) = p.make(4);
    assert!(at.starts_with(p.all.path().join("copies/4")) && at.ends_with("garden") && copy.git);
    for name in ["roses.txt", "beds/tulips.txt", ".gitignore", "project.md", "context.md", ".git/HEAD", "empty"] {
        assert!(at.join(name).exists(), "{name}");
    }
    for name in ["built", "node_modules", ".env", ".git/index.lock"] {
        assert!(!at.join(name).exists(), "{name}");
    }
    assert_eq!(told(&copy), []);
    // It is known again after a restart, and one that was never finished is not.
    write(&at, "roses.txt", "blue\n");
    assert_eq!(told(&Copy::open(&vriksh_core::copies::place(p.all.path(), 4)).unwrap()).len(), 1);
    fs::remove_file(p.all.path().join("copies/4/about.json")).unwrap();
    assert!(Copy::open(&vriksh_core::copies::place(p.all.path(), 4)).is_none());
    // Copies of chats that are gone go too.
    p.make(5);
    tidy(p.all.path(), &[4]);
    assert!(p.all.path().join("copies/4").exists() && !p.all.path().join("copies/5").exists());
    assert_eq!(read(&p.garden(), "roses.txt").unwrap(), "red\nwhite\n");
}

#[test]
fn what_was_changed_in_the_copy_is_offered_and_a_conflict_is_told() {
    let p = place();
    let (copy, at) = p.make(1);
    write(&at, "roses.txt", "red\npink\n");
    write(&at, "beds/new/oak.txt", "tall\n");
    write(&at, ".env", "KEY=2");
    write(&at, "project.md", "other rules");
    write(&at, "built/out.txt", "again");
    fs::remove_file(at.join("beds/old.txt")).unwrap();
    use {Kind::*, Stands::*};
    let keys = Not("It holds keys, so Vriksh keeps no copy of it and does not take it.");
    let name = |n: &str| n.to_owned();
    assert_eq!(told(&copy), [(name(".env"), New, keys), (name("beds/new/oak.txt"), New, Free), (name("beds/old.txt"), Deleted, Free), (name("roses.txt"), Changed, Free)]);
    let roses = copy.offers().unwrap().pop().unwrap();
    assert_eq!(roses.lines, Some((1, 1)));
    assert!(copy.lines(&roses).unwrap().0.iter().any(|l| l.sign == Sign::Added && l.text == "pink"));

    // The user changes the same files meanwhile: one to something else, and one to the same.
    write(&p.garden(), "roses.txt", "red\nwhite\nmine\n");
    write(&p.garden(), "beds/new/oak.txt", "tall\n");
    write(&p.garden(), "beds/old.txt", "mine\n");
    assert_eq!(told(&copy)[1..], [(name("beds/new/oak.txt"), New, There), (name("beds/old.txt"), Deleted, Conflict), (name("roses.txt"), Changed, Conflict)]);
    // A file that Git ignores since then is not gone.
    write(&at, ".gitignore", "built/\ntulips.txt\n");
    assert!(told(&copy).iter().all(|o| o.0 != "beds/tulips.txt"));
}

#[test]
fn files_are_taken_one_by_one_and_can_be_undone() {
    let p = place();
    let (copy, at) = p.make(1);
    write(&at, "roses.txt", "pink\n");
    write(&at, "beds/new/oak.txt", "tall\n");
    fs::remove_file(at.join("beds/old.txt")).unwrap();
    let offers = copy.offers().unwrap();
    let snapshots = p.snapshots();
    let take = |which: &[&str]| {
        let chosen: Vec<Offer> = offers.iter().filter(|o| which.contains(&o.path.as_str())).cloned().collect();
        let (folder, files) = copy.to_take(0, &chosen);
        snapshots.take(1, 7, &folder, &files)
    };
    let garden = p.garden();
    let (changes, wrong) = take(&["beds/new/oak.txt", "beds/old.txt"]);
    assert_eq!((wrong, read(&garden, "roses.txt").unwrap().as_str()), (Vec::<String>::new(), "red\nwhite\n"));
    assert_eq!((read(&garden, "beds/new/oak.txt").as_deref(), read(&garden, "beds/old.txt")), (Some("tall\n"), None));
    assert_eq!(snapshots.of(1).unwrap(), [changes.clone().unwrap()]);
    assert_eq!(snapshots.news(1).unwrap(), "");
    let mut changes = changes.unwrap();
    assert_eq!(snapshots.undo(&mut changes, None), Vec::<String>::new());
    assert_eq!((garden.join("beds/new").exists(), read(&garden, "beds/old.txt").as_deref()), (false, Some("weeds\n")));

    // Something else was written after the user looked. It stays.
    write(&garden, "roses.txt", "mine\n");
    let (changes, wrong) = take(&["roses.txt"]);
    assert!(changes.is_none() && wrong[0].contains("changed just now"), "{wrong:?}");
    assert_eq!(read(&garden, "roses.txt").unwrap(), "mine\n");
    // Looked at again, the user may take it all the same, and gets their own back.
    let again = copy.offers().unwrap();
    let roses: Vec<Offer> = again.into_iter().filter(|o| o.path == "roses.txt").collect();
    assert_eq!(roses[0].stands, Stands::Conflict);
    let (folder, files) = copy.to_take(0, &roses);
    let mut changes = snapshots.take(1, 8, &folder, &files).0.unwrap();
    assert!(read(&garden, "roses.txt").unwrap() == "pink\n" && copy.is_there(&roses[0]));
    snapshots.undo(&mut changes, None);
    assert_eq!(read(&garden, "roses.txt").unwrap(), "mine\n");
    assert_eq!(snapshots.of(1).unwrap().len(), 2);
}

#[test]
fn nothing_is_left_of_a_copy_that_was_stopped_or_has_no_project() {
    let p = place();
    let at = vriksh_core::copies::place(p.all.path(), 2);
    assert_eq!(Copy::make(&at, &[p.garden().display().to_string()], &|_, _| {}, &AtomicBool::new(true)).unwrap_err(), "Stopped");
    assert!(Copy::make(&at, &["made-up/nowhere".into()], &|_, _| {}, &AtomicBool::new(false)).unwrap_err().contains("not found"));
    assert!(!at.exists());
    // A work tree of Git leads to a history elsewhere. The copy gets none, so a commit there cannot reach it.
    fs::remove_dir_all(p.garden().join(".git")).unwrap();
    write(&p.garden(), ".git", "gitdir: ../other/.git/worktrees/garden");
    let (copy, at) = p.make(2);
    assert!(!copy.git && !at.join(".git").exists());
}
