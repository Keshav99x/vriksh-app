//! Whether anything in a project was changed since a moment. Commands change files too, and no agent tells about that.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// What programs make for themselves, and what the app writes.
const NOT_WORK: [&str; 26] = [
    ".git", ".vriksh", ".combiagent", ".claude", ".codex", ".opencode", ".grok", ".idea", ".vs", ".cache", ".next", ".venv", "venv", "node_modules",
    "target", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".gradle", "pasted-images", "recipes", "project.md", "project.md.new", "context.md", "context.md.new",
];
/// Longer than this is not worth waiting for.
const PATIENCE: Duration = Duration::from_millis(250);
/// The clock for files may be a little behind.
const BEHIND: Duration = Duration::from_millis(40);

/// `None` when there are too many files to say.
pub fn since(folders: &[PathBuf], begun: SystemTime) -> Option<bool> {
    let (from, end) = (begun.checked_sub(BEHIND).unwrap_or(begun), Instant::now() + PATIENCE);
    let new = |about: &fs::Metadata| [about.modified(), about.created()].into_iter().flatten().any(|at| at >= from);
    let mut open: Vec<PathBuf> = folders.to_vec();
    while let Some(folder) = open.pop() {
        // A folder changes when something in it comes, goes or gets another name.
        let mut unexplained = fs::metadata(&folder).is_ok_and(|about| new(&about));
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            if Instant::now() > end {
                return None;
            }
            let Ok(about) = entry.metadata() else { continue };
            if NOT_WORK.iter().any(|name| entry.file_name().eq_ignore_ascii_case(name)) {
                unexplained &= !new(&about);
            } else if about.is_dir() {
                open.push(entry.path());
            } else if new(&about) {
                return Some(true);
            }
        }
        if unexplained {
            return Some(true);
        }
    }
    Some(false)
}

/// Whether a path that an agent told is in one of the folders. One without a drive is.
pub fn inside(folders: &[PathBuf], path: &str) -> bool {
    let key = |path: &Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
    let path = Path::new(path.trim());
    !path.is_absolute() || folders.iter().any(|folder| key(path).starts_with(&format!("{}\\", key(folder).trim_end_matches('\\'))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_work_counts_as_a_change() {
        let project = tempfile::tempdir().unwrap();
        let at = |name: &str| project.path().join(name);
        fs::create_dir_all(at("src")).unwrap();
        fs::write(at("src/a.txt"), "a").unwrap();
        fs::write(at("src/b.txt"), "b").unwrap();
        let folders = [project.path().to_owned()];
        let look = |act: &dyn Fn()| {
            std::thread::sleep(Duration::from_millis(80));
            let begun = SystemTime::now();
            act();
            since(&folders, begun)
        };
        assert_eq!(look(&|| _ = fs::read(at("src/a.txt"))), Some(false));
        assert_eq!(look(&|| fs::create_dir(at("__pycache__")).unwrap()), Some(false));
        assert_eq!(look(&|| fs::write(at("project.md"), "x").unwrap()), Some(false));
        assert_eq!(look(&|| fs::write(at("src/a.txt"), "c").unwrap()), Some(true));
        assert_eq!(look(&|| fs::remove_file(at("src/b.txt")).unwrap()), Some(true));
        assert_eq!(look(&|| fs::rename(at("src/a.txt"), at("src/c.txt")).unwrap()), Some(true));
        assert!(inside(&folders, "src/a.txt") && inside(&folders, &at("src/a.txt").display().to_string().to_uppercase()));
        assert!(!inside(&folders, r"Q:\elsewhere\a.txt"));
    }
}
