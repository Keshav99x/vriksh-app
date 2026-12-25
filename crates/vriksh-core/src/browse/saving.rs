//! Where a downloaded file goes, and how it gets there. A site chooses its name, so nothing of that name is trusted.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

/// Names that Windows keeps for devices.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
const LONGEST: usize = 120;

/// The name without anything that could lead elsewhere or hide what the file is.
pub fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let fine = |c: char| {
        let turns = matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
        !c.is_control() && !turns && !"<>:\"|?*".contains(c)
    };
    let name: String = last.chars().map(|c| if fine(c) { c } else { '_' }).collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    let (stem, end) = parts(name);
    let short: String = stem.chars().take(LONGEST.saturating_sub(end.chars().count())).collect();
    let first = short.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let numbered = ["com", "lpt"].iter().any(|d| first.strip_prefix(d).is_some_and(|n| n.chars().count() == 1));
    let guard = if DEVICES.contains(&first.as_str()) || numbered { "_" } else { "" };
    if short.is_empty() && end.is_empty() { "download".into() } else { format!("{guard}{short}{end}") }
}

/// The stem, and the ending with its dot. An ending that is too long is none.
fn parts(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && name[at..].chars().count() <= 12 => name.split_at(at),
        _ => (name, ""),
    }
}

/// A folder that an agent named, if it is inside the project and a normal one. Nothing is made here.
pub fn in_project(project: &Path, wish: &str) -> Option<PathBuf> {
    let whole = |path: &Path| path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let path = project.join(wish.trim());
    // Settings of programs and of Git are in such folders, and could run something.
    let wrong = |c: Component| match c {
        Component::Normal(name) => name.to_string_lossy().starts_with('.') || name.eq_ignore_ascii_case("node_modules") || name.to_string_lossy().contains(':'),
        Component::CurDir => false,
        _ => true,
    };
    let (root, all) = (whole(project), whole(&path));
    if root.is_empty() || !(all == root || all.starts_with(&format!("{root}\\"))) {
        return None;
    }
    if path.components().skip(project.components().count()).any(wrong) {
        return None;
    }
    // A link inside the project can lead out of it.
    let there = path.ancestors().find(|p| p.exists())?;
    fs::canonicalize(there).ok()?.starts_with(fs::canonicalize(project).ok()?).then_some(path)
}

/// Moves a finished file into the folder, under a free name. Nothing is ever replaced.
pub fn put(file: &Path, folder: &Path, name: &str, from: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let (stem, end) = parts(name);
    let mut number = 0;
    let (place, held) = loop {
        let name = if number == 0 { name.to_owned() } else { format!("{stem} ({number}){end}") };
        let place = folder.join(name);
        // This keeps the name until the file is there.
        match OpenOptions::new().write(true).create_new(true).open(&place) {
            Ok(held) => break (place, held),
            Err(error) if error.kind() == ErrorKind::AlreadyExists && number < 999 => number += 1,
            Err(error) => return Err(error),
        }
    };
    drop(held);
    let inside = || Ok::<_, io::Error>(fs::canonicalize(&place)?.parent() == Some(&*fs::canonicalize(folder)?));
    let part = PathBuf::from(format!("{}.vriksh-part", place.display()));
    let moved = inside().and_then(|inside| if inside { Ok(()) } else { Err(io::Error::other("the name leads out of the folder")) }).and_then(|()| {
        // To another drive it must be copied.
        fs::rename(file, &part).or_else(|_| fs::copy(file, &part).map(drop))?;
        mark(&part, from);
        fs::rename(&part, &place)
    });
    if let Err(error) = moved {
        let _ = fs::remove_file(&part);
        let _ = fs::remove_file(&place);
        return Err(error);
    }
    let _ = fs::remove_file(file);
    Ok(place)
}

/// Windows warns before it opens a program with this mark. A drive that cannot keep it goes without.
fn mark(file: &Path, from: &str) {
    // Only the site, because the rest of an address can hold a key.
    let from = if from.is_empty() { "about:internet".to_owned() } else { format!("https://{from}/") };
    let _ = fs::write(format!("{}:Zone.Identifier", file.display()), format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={from}\r\n"));
}

/// Why it did not work, for the user.
pub fn why(error: &io::Error, folder: &Path) -> String {
    let folder = folder.display();
    match (error.kind(), error.raw_os_error()) {
        (_, Some(112 | 39)) => format!("There is not enough space for it in {folder}."),
        // Protected folders are refused as if they were not there.
        (ErrorKind::PermissionDenied | ErrorKind::NotFound, _) => format!("Windows did not let Vriksh save in {folder}. Choose another folder."),
        _ => format!("It could not be saved in {folder}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_cannot_choose_the_place_by_the_name() {
        for (name, wanted) in [
            ("a.pdf", "a.pdf"),
            ("..\\..\\evil.bat", "evil.bat"),
            ("C:/Windows/x.dll", "x.dll"),
            ("a.txt:hidden", "a.txt_hidden"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("bill\u{202e}fdp.exe", "bill_fdp.exe"),
            ("...", "download"),
            ("", "download"),
            ("a. . ", "a"),
            (".htaccess", ".htaccess"),
        ] {
            assert_eq!(clean(name), wanted, "{name}");
        }
        let long = clean(&format!("{}.pdf", "ü".repeat(400)));
        assert!(long.chars().count() == LONGEST && long.ends_with(".pdf"));
    }

    #[test]
    fn only_normal_folders_of_the_project_need_no_question() {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop");
        fs::create_dir_all(project.join("docs")).unwrap();
        for wish in ["docs", "docs/new/pdfs", ".", &project.join("docs").display().to_string(), &project.display().to_string().to_uppercase()] {
            assert!(in_project(&project, wish).is_some(), "{wish}");
        }
        for wish in ["..", "docs/../..", ".git/hooks", "docs/.vriksh", "node_modules/x", "C:\\Windows", "\\\\server\\share", "/x", "a:b", &format!("{}2", project.display())] {
            assert!(in_project(&project, wish).is_none(), "{wish}");
        }
        assert!(in_project(Path::new(""), "docs").is_none());
    }

    #[test]
    fn nothing_is_replaced_and_the_file_is_marked() {
        let folder = tempfile::tempdir().unwrap();
        let (inbox, target) = (folder.path().join("in"), folder.path().join("new/target"));
        fs::create_dir_all(&inbox).unwrap();
        let mut placed = Vec::new();
        for text in ["one", "two", "three"] {
            fs::write(inbox.join("guid"), text).unwrap();
            placed.push(put(&inbox.join("guid"), &target, "a.tar.gz", "example.com").unwrap());
        }
        let names: Vec<_> = placed.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.tar.gz", "a.tar (1).gz", "a.tar (2).gz"]);
        assert_eq!(fs::read_to_string(&placed[0]).unwrap(), "one");
        assert_eq!(fs::read_dir(&target).unwrap().count(), 3, "no part is left");
        #[cfg(windows)]
        assert!(fs::read_to_string(format!("{}:Zone.Identifier", placed[2].display())).unwrap().contains("ZoneId=3"));
        // A folder that cannot be made.
        fs::write(folder.path().join("file"), "").unwrap();
        fs::write(inbox.join("guid"), "x").unwrap();
        assert!(put(&inbox.join("guid"), &folder.path().join("file"), "a", "").is_err());
        assert!(inbox.join("guid").exists(), "it can be saved somewhere else");
    }
}
