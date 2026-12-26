//! Keeps the notes of a project out of its Git repository. They belong to the user and not to those who read the code.

use crate::find::run;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use vriksh_core::memory;

const PATIENCE: Duration = Duration::from_secs(10);

/// A warning for the user, once there is one.
pub type Warning = Arc<Mutex<Option<String>>>;

/// What was looked at since the start, and what of it was there.
static DONE: Mutex<Option<HashSet<(PathBuf, usize)>>> = Mutex::new(None);

/// What Vriksh has made in this project beside its own folder, which has a list for Git of its own.
fn notes(project: &Path) -> Vec<&'static str> {
    let mut all = Vec::new();
    let page = std::fs::read_to_string(project.join(memory::FILE)).unwrap_or_default();
    if !page.is_empty() && memory::home(project) == project && !memory::is_the_users(project) {
        all.push(memory::FILE);
        // A folder with this name can also be the user's own.
        if page.contains(&format!("]({}/", memory::RECIPES)) {
            all.push("recipes/");
        }
    }
    // One of the user's own has no marks of Vriksh.
    if std::fs::read_to_string(project.join(memory::CONTEXT)).is_ok_and(|text| text.contains("<!-- vriksh:")) {
        all.push(memory::CONTEXT);
    }
    if project.join(vriksh_core::images::FOLDER).is_dir() {
        all.push("pasted-images/");
    }
    all
}

/// Looks after the notes on a thread of its own, once for each state of a project.
pub fn look_after(project: &Path, warning: &Warning) {
    let found = notes(project);
    let state = (project.to_owned(), found.len());
    let new = !found.is_empty() && DONE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(state);
    if new {
        let (project, warning) = (project.to_owned(), warning.clone());
        std::thread::spawn(move || {
            if let Some(words) = keep_out(&project, &found) {
                *warning.lock().unwrap_or_else(PoisonError::into_inner) = Some(words);
            }
        });
    }
}

/// Writes them into the list that Git keeps only on this PC. No file of the project changes.
fn keep_out(project: &Path, found: &[&str]) -> Option<String> {
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        command.arg("-C").arg(project).args(args);
        run(&mut command, PATIENCE, &AtomicBool::new(false), |_| {}).ok().map(|said| said.trim().to_owned())
    };
    // Where the project is in the repository. Without one there is nothing to do.
    let place = git(&["rev-parse", "--show-prefix"])?;
    let list = project.join(git(&["rev-parse", "--git-path", "info/exclude"]).filter(|path| !path.is_empty())?);
    let (tracked, new): (Vec<&str>, Vec<&str>) = found.iter().partition(|name| git(&["ls-files", "--", name]).is_none_or(|files| !files.is_empty()));
    let old = std::fs::read_to_string(&list).unwrap_or_default();
    // A line is a pattern, so what could mean more than itself is written with a sign before it.
    let line = |name: &&str| format!("/{place}{name}").chars().flat_map(|c| "\\*?[]".contains(c).then_some('\\').into_iter().chain([c])).collect::<String>();
    let lines: Vec<String> = new.iter().map(line).filter(|line| old.lines().all(|l| l.trim() != line)).collect();
    if !lines.is_empty() {
        let before = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
        let text = format!("{before}# Private notes of Vriksh\n{}\n", lines.join("\n"));
        let written = list.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::OpenOptions::new().append(true).create(true).open(&list)?.write_all(text.as_bytes()));
        if let Err(error) = written {
            return Some(format!("Vriksh could not tell Git to leave out {}: {error}", new.join(" and ")));
        }
    }
    let names: Vec<_> = tracked.iter().map(|name| name.trim_end_matches('/')).collect();
    (!names.is_empty()).then(|| format!("Git keeps {}, so whoever can see the repository can read it. Ask an agent to take it out of Git and to leave the file on this PC.", names.join(" and ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_stay_out_of_git_without_changing_the_project() {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop [1]");
        std::fs::create_dir_all(project.join("pasted-images")).unwrap();
        let git = |args: &[&str]| {
            let done = Command::new("git").arg("-C").arg(folder.path()).args(["-c", "user.name=T", "-c", "user.email=t@example.com"]).args(args).output().unwrap();
            String::from_utf8_lossy(&done.stdout).into_owned()
        };
        git(&["init", "-q"]);
        std::fs::write(project.join("pasted-images/a.png"), "x").unwrap();
        std::fs::write(project.join("project.md"), "# My own page\nHello").unwrap();
        assert_eq!(notes(&project), ["pasted-images/"], "the user's own page is theirs");
        std::fs::remove_file(project.join("project.md")).unwrap();
        let task = memory::Task { when: "2026-12-25 10:00", agent: "A", asked: "Blue", outcome: "Finished", chat: 1, title: "T" };
        memory::record(&project, &task, &memory::Notes { why: "decision".into(), preferences: vec!["Blue".into()], ..Default::default() }).unwrap();
        assert_eq!(notes(&project), ["project.md", "context.md", "pasted-images/"]);
        for _ in 0..2 {
            assert_eq!(keep_out(&project, &notes(&project)), None);
        }
        assert_eq!(git(&["status", "--porcelain", "--untracked-files=all"]), "");
        let list = std::fs::read_to_string(folder.path().join(".git/info/exclude")).unwrap();
        assert_eq!(list.matches("project.md").count(), 1, "{list}");
        // Once Git keeps it, the user decides.
        git(&["add", "-f", "."]);
        let words = keep_out(&project, &notes(&project)).unwrap();
        assert!(words.contains("Git keeps project.md and context.md and pasted-images"), "{words}");
        assert!(git(&["ls-files"]).contains("project.md"), "nothing is taken out");
        // No repository, no question.
        let other = tempfile::tempdir().unwrap();
        assert_eq!(keep_out(other.path(), &["project.md"]), None);
    }
}
