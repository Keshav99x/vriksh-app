//! The Git of a project, with a real Git and a second folder in place of GitHub.
use std::path::{Path, PathBuf};
use std::process::Command;
use vriksh_core::git::{Kind, Repo, State, Trouble};
use vriksh_core::snapshots::Sign;

struct Place {
    _all: tempfile::TempDir,
    project: PathBuf,
    web: PathBuf,
}

fn git(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(folder).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(place: &Path, name: &str, text: &str) {
    let file = place.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn named(repo: &Repo) {
    repo.set_name("Test", "test@example.com").unwrap();
}

/// A project with one save that is on the "web", which is a folder here.
fn place() -> (Place, Repo) {
    let all = tempfile::tempdir().unwrap();
    let (project, web) = (all.path().join("my project"), all.path().join("web.git"));
    std::fs::create_dir_all(&project).unwrap();
    git(all.path(), &["init", "-q", "--bare", "-b", "main", "web.git"]);
    let repo = Repo::start(&project).unwrap();
    named(&repo);
    write(&project, "read me.txt", "one\ntwo\nthree\n");
    write(&project, "src/été.rs", "fn main() {}\n");
    repo.save(&files(&repo.state().unwrap()), "First").unwrap();
    git(&project, &["remote", "add", "origin", web.to_str().unwrap()]);
    repo.send().unwrap();
    (Place { _all: all, project, web }, repo)
}

fn files(state: &State) -> Vec<String> {
    state.files.iter().map(|f| f.path.clone()).collect()
}

fn kinds(state: &State) -> Vec<(&str, Kind)> {
    state.files.iter().map(|f| (f.path.as_str(), f.kind)).collect()
}

#[test]
fn a_folder_without_git_says_so_and_can_begin() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(Repo::of(folder.path()), Err(Trouble::NotYet));
    let repo = Repo::start(folder.path()).unwrap();
    let state = repo.state().unwrap();
    assert_eq!((state.branch.as_str(), state.saves.len(), state.can_send()), ("main", 0, false));
}

#[test]
fn only_the_chosen_files_are_saved_and_sent() {
    let (place, repo) = place();
    let state = repo.state().unwrap();
    assert!(state.files.is_empty() && state.sent && !state.can_send() && !state.saves[0].here);
    write(&place.project, "read me.txt", "one\r\n2\r\nthree\r\n");
    write(&place.project, "a new one.txt", "new\n");
    std::fs::remove_file(place.project.join("src/été.rs")).unwrap();
    // The user prepared this one themselves.
    write(&place.project, "prepared.txt", "p\n");
    git(&place.project, &["add", "prepared.txt"]);
    let state = repo.state().unwrap();
    assert_eq!(kinds(&state), [("a new one.txt", Kind::New), ("prepared.txt", Kind::New), ("read me.txt", Kind::Changed), ("src/été.rs", Kind::Deleted)]);
    let (lines, _) = repo.lines("read me.txt").unwrap();
    let changed: Vec<_> = lines.iter().filter(|l| l.sign != Sign::Same).map(|l| (l.sign, l.text.as_str())).collect();
    assert_eq!(changed, [(Sign::Removed, "two"), (Sign::Added, "2")], "other ends of the lines are no change");

    repo.save(&["a new one.txt".into(), "src/été.rs".into()], "-m \"Second\"").unwrap();
    let state = repo.state().unwrap();
    assert_eq!(kinds(&state), [("prepared.txt", Kind::New), ("read me.txt", Kind::Changed)]);
    assert_eq!((state.saves[0].title.as_str(), state.saves[0].here, state.ahead, state.can_send()), ("-m \"Second\"", true, 1, true));
    let of = repo.files_of(&state.saves[0].id).unwrap();
    assert_eq!(of.iter().map(|f| (f.path.as_str(), f.kind)).collect::<Vec<_>>(), [("a new one.txt", Kind::New), ("src/été.rs", Kind::Deleted)]);
    assert_eq!(repo.lines_of(&state.saves[0].id, "a new one.txt").unwrap().0[0].text, "new");

    repo.send().unwrap();
    let state = repo.state().unwrap();
    assert!(!state.can_send() && state.saves.iter().all(|save| !save.here));
    assert_eq!(git(&place.web, &["rev-parse", "main"]), state.saves[0].id);
}

#[test]
fn a_save_that_was_not_sent_can_be_taken_back() {
    let (place, repo) = place();
    write(&place.project, "a.txt", "a\n");
    repo.save(&["a.txt".into()], "Too early").unwrap();
    let (new, old) = { let state = repo.state().unwrap(); (state.saves[0].id.clone(), state.saves[1].id.clone()) };
    assert!(repo.take_back(&old).is_err());
    repo.take_back(&new).unwrap();
    let state = repo.state().unwrap();
    assert_eq!((state.saves.len(), files(&state)), (1, vec!["a.txt".to_owned()]));
    assert!(repo.take_back(&old).is_err(), "it was sent");
}

#[test]
fn what_is_put_aside_comes_back() {
    let (place, repo) = place();
    write(&place.project, "read me.txt", "changed\n");
    write(&place.project, "new.txt", "new\n");
    write(&place.project, "stays.txt", "stays\n");
    repo.put_aside(&["read me.txt".into(), "new.txt".into()], "Two files").unwrap();
    let state = repo.state().unwrap();
    assert_eq!((files(&state), state.aside[0].title.as_str()), (vec!["stays.txt".to_owned()], "Two files"));
    assert!(std::fs::read_to_string(place.project.join("read me.txt")).unwrap().starts_with("one"));
    // The same file is there again, so nothing is overwritten and nothing is lost.
    write(&place.project, "new.txt", "another\n");
    assert!(repo.bring_back(&state.aside[0].id).is_err());
    assert_eq!(std::fs::read_to_string(place.project.join("new.txt")).unwrap(), "another\n");
    std::fs::remove_file(place.project.join("new.txt")).unwrap();
    git(&place.project, &["checkout", "-q", "--", "."]);
    repo.bring_back(&state.aside[0].id).unwrap();
    let state = repo.state().unwrap();
    assert_eq!((files(&state).len(), state.aside.len()), (3, 0));
}

#[test]
fn news_from_the_web_come_and_two_sides_are_never_overwritten() {
    let (place, repo) = place();
    let other = place.project.with_file_name("other");
    git(place.project.parent().unwrap(), &["clone", "-q", place.web.to_str().unwrap(), "other"]);
    let there = Repo::of(&other).unwrap();
    named(&there);
    write(&other, "theirs.txt", "t\n");
    there.save(&["theirs.txt".into()], "Theirs").unwrap();
    there.send().unwrap();
    assert_eq!(repo.get(), Ok(1));
    assert_eq!(repo.get(), Ok(0));
    assert!(place.project.join("theirs.txt").is_file());
    write(&other, "theirs.txt", "t2\n");
    there.save(&["theirs.txt".into()], "Theirs again").unwrap();
    there.send().unwrap();
    write(&place.project, "mine.txt", "m\n");
    repo.save(&["mine.txt".into()], "Mine").unwrap();
    assert_eq!(repo.send(), Err(Trouble::Apart));
    assert_eq!(repo.get(), Err(Trouble::Apart));
    let state = repo.state().unwrap();
    assert_eq!((state.ahead, state.behind), (1, 1));
}

#[test]
fn keys_are_seen_before_they_are_saved_or_sent() {
    let (place, repo) = place();
    write(&place.project, ".env", "NAME=x\n");
    write(&place.project, ".env.example", "NAME=\n");
    // Put together here, so that this file holds none itself.
    write(&place.project, "code.js", &format!("const k = '{}{}';\n", "ghp_", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4"));
    write(&place.project, "plain.js", "const password = ask();\n");
    let all = files(&repo.state().unwrap());
    assert_eq!(repo.worries(&all), [".env", "code.js"]);
    assert!(repo.worries_to_send().unwrap().is_empty());
    repo.save(&all, "With keys").unwrap();
    std::fs::remove_file(place.project.join(".env")).unwrap();
    write(&place.project, "code.js", "const k = '';\n");
    repo.save(&[".env".into(), "code.js".into()], "Without them").unwrap();
    assert_eq!(repo.worries_to_send().unwrap(), [".env", "code.js"], "they are still in the save before");
}

#[test]
fn branches_and_names() {
    let (place, repo) = place();
    repo.go_to("try-it", true).unwrap();
    write(&place.project, "b.txt", "b\n");
    repo.save(&["b.txt".into()], "On a branch").unwrap();
    let state = repo.state().unwrap();
    assert!(!state.sent && state.ahead == 1 && state.can_send() && state.branches.contains(&"main".to_owned()));
    repo.send().unwrap();
    assert!(repo.state().unwrap().sent);
    for name in ["-f", "a b", "", "a..b"] {
        assert!(repo.go_to(name, true).is_err(), "{name}");
    }
    repo.go_to("main", false).unwrap();
    assert!(!place.project.join("b.txt").exists());
    assert!(repo.connect("https://github.com/a/b").is_err(), "there is one already");
}

/// The project is a folder in a larger repository.
#[test]
fn a_part_of_a_repository_shows_only_its_own() {
    let (place, _) = place();
    let part = place.project.join("src");
    let repo = Repo::of(&part).unwrap();
    write(&place.project, "outside.txt", "o\n");
    write(&place.project, "src/inside.txt", "i\n");
    let state = repo.state().unwrap();
    assert_eq!(files(&state), ["src/inside.txt"]);
    repo.save(&files(&state), "Inside").unwrap();
    assert_eq!(repo.state().unwrap().saves[0].title, "Inside");
}

#[test]
fn a_merge_ends_only_when_the_lines_are_joined() {
    let (place, repo) = place();
    repo.go_to("other", true).unwrap();
    write(&place.project, "read me.txt", "one\nA\nthree\n");
    repo.save(&["read me.txt".into()], "A").unwrap();
    repo.go_to("main", false).unwrap();
    write(&place.project, "read me.txt", "one\nB\nthree\n");
    repo.save(&["read me.txt".into()], "B").unwrap();
    let merge = Command::new("git").arg("-C").arg(&place.project).args(["merge", "-q", "other"]).output().unwrap();
    assert!(!merge.status.success());
    let state = repo.state().unwrap();
    assert_eq!((state.amid, kinds(&state)), (Some("merge"), vec![("read me.txt", Kind::Conflict)]));
    assert!(repo.save(&files(&state), "Too early").is_err());
    write(&place.project, "read me.txt", "one\nA and B\nthree\n");
    repo.save(&files(&state), "Joined").unwrap();
    let state = repo.state().unwrap();
    assert_eq!((state.amid, state.saves[0].title.as_str(), state.files.len()), (None, "Joined", 0));
}
