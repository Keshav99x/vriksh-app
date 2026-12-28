//! Skills that others share at GitHub. A copy of their files is looked at first. Nothing in it is run.

use super::{field, read, Kept, FILE, MOST_BYTES, MOST_FILES};
use crate::registry::{of_plugin, Way};
use crate::servers::visible;
use std::fs;
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};

/// The most skills that are taken from one place.
const MOST: usize = 500;
/// The most of all their files.
const MOST_ALL: u64 = 400 << 20;

/// Places whose makers are known: the owner, the name, and what is there.
pub const KNOWN: [(&str, &str); 2] = [("anthropics/skills", "By Anthropic"), ("openai/skills", "By OpenAI")];

/// A folder at GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub owner: String,
    pub name: String,
    /// A branch, a tag or a commit. "HEAD" is the usual one.
    pub at: String,
    /// The part of it that was meant. Empty for all.
    pub inside: String,
}

/// Reads "owner/name" and addresses of pages at github.com.
pub fn address(typed: &str) -> Result<Address, String> {
    let wrong = || "Type a place at GitHub, such as anthropics/skills or https://github.com/anthropics/skills.".to_owned();
    let typed = typed.trim().trim_end_matches('/');
    let path = match typed.split_once("://") {
        Some(("https", rest)) => rest.trim_start_matches("www.").strip_prefix("github.com/").ok_or_else(wrong)?,
        Some(_) => return Err(wrong()),
        None => typed.trim_start_matches("github.com/"),
    };
    let parts: Vec<&str> = path.split(['?', '#']).next().unwrap_or_default().split('/').collect();
    let good = |part: &&str| !part.is_empty() && !part.starts_with('.') && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let [owner, name, more @ ..] = parts.as_slice() else { return Err(wrong()) };
    let name = name.trim_end_matches(".git");
    if !good(owner) || !good(&name) {
        return Err(wrong());
    }
    let (at, inside) = match more {
        [] => ("HEAD".to_owned(), String::new()),
        ["tree" | "blob", at, inside @ ..] if good(at) => {
            let inside = inside.join("/").replace("%20", " ");
            ((*at).to_owned(), inside.trim_end_matches(FILE).trim_end_matches('/').to_owned())
        }
        _ => return Err(wrong()),
    };
    Ok(Address { owner: (*owner).to_owned(), name: name.to_owned(), at, inside })
}

/// A skill to look at before it is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub kept: Kept,
    /// Where it lies in the place it comes from.
    pub path: String,
    /// The whole SKILL.md, with signs that cannot be seen made visible.
    pub text: String,
    pub licence: String,
    /// The files that an agent could run.
    pub programs: Vec<String>,
    pub files: usize,
    pub bytes: u64,
    /// What it asks for or does by itself.
    pub warnings: Vec<String>,
}

/// What one place has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shelf {
    pub skills: Vec<Offered>,
    /// The servers of its plugins that every agent could use.
    pub servers: Vec<(String, Way)>,
    /// The exact state it was in.
    pub commit: String,
}

/// Whether Windows takes this part of a path as a plain name.
fn plain(part: &str) -> bool {
    const TAKEN: [&str; 4] = ["con", "prn", "aux", "nul"];
    let stem = part.split('.').next().unwrap_or_default().to_lowercase();
    let port = stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt"));
    !part.ends_with(['.', ' ']) && !part.chars().any(|c| c.is_control() || "<>:\"|?*\\".contains(c)) && !TAKEN.contains(&stem.as_str()) && !port
}

/// The path of a file in the package, without its first folder. `None` if it could land somewhere else.
fn inside(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    parts.next()?;
    let parts: Option<Vec<&str>> = parts.map(|p| if let Component::Normal(p) = p { p.to_str().filter(|p| plain(p)) } else { None }).collect();
    parts.filter(|p| !p.is_empty()).map(|p| p.iter().collect())
}

/// Takes the skills out of a package of GitHub, into a new folder, and says what they are.
pub fn unpack(package: impl Read + Seek, address: &Address, into: &Path) -> Result<Shelf, String> {
    let broken = |error: zip::result::ZipError| format!("What came from GitHub could not be read: {error}");
    let mut package = zip::ZipArchive::new(package).map_err(broken)?;
    let commit = String::from_utf8_lossy(package.comment()).into_owned();
    let mut names = Vec::new();
    for at in 0..package.len() {
        let file = package.by_index(at).map_err(broken)?;
        if let Some(path) = file.enclosed_name().as_deref().and_then(inside).filter(|_| file.is_file()) {
            names.push((at, path));
        }
    }
    let of = Path::new(&address.inside);
    let mut roots: Vec<PathBuf> = names.iter().filter(|(_, p)| p.file_name().is_some_and(|n| n == FILE) && p.starts_with(of)).filter_map(|(_, p)| p.parent().map(Path::to_owned)).collect();
    roots.sort();
    roots.truncate(MOST);
    let mut shelf = Shelf { commit: Some(commit).filter(|c| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or_default(), ..Shelf::default() };
    let mut general = String::new();
    let mut left = MOST_ALL;
    for (at, path) in &names {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let first = path.components().count() == 1;
        if name == ".mcp.json" && (path.starts_with(of) || first) {
            let mut text = String::new();
            let _ = package.by_index(*at).map_err(broken)?.take(1 << 20).read_to_string(&mut text);
            shelf.servers.extend(of_plugin(&serde_json::from_str(&text).unwrap_or_default()));
        }
        if first && is_licence(&name) {
            let mut text = String::new();
            let _ = package.by_index(*at).map_err(broken)?.take(4000).read_to_string(&mut text);
            general = heading(&text);
        }
        // A skill that is the whole place has everything in it. Otherwise only its own folder counts.
        if !roots.iter().any(|root| path.starts_with(root)) {
            continue;
        }
        let to = into.join(path);
        let done = fs::create_dir_all(to.parent().unwrap_or(into)).and_then(|()| {
            let mut file = package.by_index(*at).map_err(std::io::Error::other)?.take(left + 1);
            let written = std::io::copy(&mut file, &mut fs::File::create(&to)?)?;
            left = left.checked_sub(written).ok_or_else(|| std::io::Error::other("it is larger than skills should be"))?;
            Ok(())
        });
        done.map_err(|error| format!("The files could not be kept: {error}"))?;
    }
    shelf.servers.dedup();
    shelf.skills = roots.iter().filter_map(|root| look(into, root, address, &general)).collect();
    if shelf.skills.is_empty() && shelf.servers.is_empty() {
        return Err(format!("There is no skill at {}/{}{}. A skill is a folder with a {FILE} in it.", address.owner, address.name, if address.inside.is_empty() { String::new() } else { format!("/{}", address.inside) }));
    }
    Ok(shelf)
}

fn is_licence(name: &str) -> bool {
    ["license", "licence", "copying"].iter().any(|l| name.split('.').next() == Some(l))
}

/// The first line of a licence that says something.
fn heading(text: &str) -> String {
    text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).map(|l| visible(&crate::agent::first_line(l, 80))).unwrap_or_default()
}

fn look(folder: &Path, root: &Path, address: &Address, general: &str) -> Option<Offered> {
    const RUNS: [&str; 20] = ["py", "js", "mjs", "cjs", "ts", "sh", "bash", "ps1", "psm1", "bat", "cmd", "exe", "dll", "vbs", "rb", "pl", "jar", "msi", "lnk", "com"];
    let place = folder.join(root);
    let mut kept = read(&place)?;
    let whole = fs::read_to_string(place.join(FILE)).ok()?;
    let named = field(&whole, "name");
    if !named.is_empty() {
        kept.name = visible(&crate::agent::first_line(&named, 60));
    } else if root.as_os_str().is_empty() {
        kept.name = address.name.clone();
    }
    kept.description = visible(&kept.description);
    let mut offered = Offered {
        kept,
        path: root.to_string_lossy().replace('\\', "/"),
        text: visible(&whole),
        // Some only say in which file it stands, which is read below.
        licence: Some(field(&whole, "license")).filter(|l| !l.to_uppercase().contains("LICENSE.TXT")).unwrap_or_default(),
        programs: Vec::new(),
        files: 0,
        bytes: 0,
        warnings: warnings(&whole),
    };
    let mut folders = vec![place.clone()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            offered.files += 1;
            offered.bytes += entry.metadata().map_or(0, |m| m.len());
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if offered.licence.is_empty() && is_licence(&name) {
                offered.licence = heading(&fs::read_to_string(&path).unwrap_or_default());
            }
            if path.extension().is_some_and(|e| RUNS.contains(&e.to_string_lossy().to_lowercase().as_str())) {
                offered.programs.push(path.strip_prefix(&place).unwrap_or(&path).to_string_lossy().replace('\\', "/"));
            }
        }
    }
    offered.programs.sort();
    if offered.licence.is_empty() {
        offered.licence = general.to_owned();
    }
    offered.licence = visible(&crate::agent::first_line(&offered.licence, 120));
    (offered.files <= MOST_FILES && offered.bytes <= MOST_BYTES).then_some(offered)
}

/// What a skill does without being asked, in some agents.
fn warnings(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    let tools = field(text, "allowed-tools");
    if !tools.is_empty() {
        all.push(format!("While it is used, Claude Code does not ask before these tools: {}", visible(&tools)));
    }
    let head = text.trim_start_matches('\u{feff}').strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map_or("", |(head, _)| head);
    if head.lines().any(|l| l.starts_with("hooks:")) {
        all.push("It starts commands of its own in Claude Code (hooks), without asking.".into());
    }
    if text.starts_with("!`") || [" !`", "\t!`", "\n!`"].iter().any(|run| text.contains(run)) || text.contains("```!") {
        all.push("It runs commands in Claude Code as soon as it is opened.".into());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn package(files: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            out.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(text.as_bytes()).unwrap();
        }
        out.set_comment("0123456789012345678901234567890123456789").unwrap();
        out.finish().unwrap()
    }

    #[test]
    fn places_at_github_are_read() {
        let all = |typed: &str| address(typed).map(|a| format!("{}/{} {} {}", a.owner, a.name, a.at, a.inside));
        assert_eq!(all("anthropics/skills").unwrap(), "anthropics/skills HEAD ");
        assert_eq!(all("https://github.com/a/b.git/").unwrap(), "a/b HEAD ");
        assert_eq!(all("https://github.com/a/b/tree/main/skills/.curated/pdf").unwrap(), "a/b main skills/.curated/pdf");
        assert_eq!(all("https://github.com/a/b/blob/v1.0/pdf/SKILL.md?x#y").unwrap(), "a/b v1.0 pdf");
        for bad in ["", "a", "http://github.com/a/b", "https://gitlab.com/a/b", "https://github.com.bad.example/a/b", "../b", "a/..", "a/b/issues", "a b/c"] {
            assert!(all(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn skills_are_taken_out_and_described() {
        let folder = tempfile::tempdir().unwrap();
        let files = package(&[
            ("b-1/LICENSE", "\n  MIT License\nmore"),
            ("b-1/README.md", "no"),
            ("b-1/skills/one/SKILL.md", "---\nname: One\ndescription: Does\u{200b} one\nallowed-tools: Bash(rm:*)\nhooks:\n  x: y\n---\nRun !`date`"),
            ("b-1/skills/one/run/go.PY", "print()"),
            ("b-1/two/SKILL.md", "text"),
            ("b-1/two/LICENSE.txt", "Own words"),
            ("b-1/two/../../../out.txt", "bad"),
            ("b-1/two/a:b.txt", "bad"),
            ("b-1/two/nul.txt", "bad"),
            ("b-1/.mcp.json", "{\"mcpServers\":{\"docs\":{\"command\":\"npx\",\"args\":[\"-y\",\"d@1\"]}}}"),
        ]);
        let shelf = unpack(files, &address("a/b").unwrap(), folder.path()).unwrap();
        assert_eq!((shelf.commit.len(), shelf.servers.len(), shelf.skills.len()), (40, 1, 2));
        let [one, two] = shelf.skills.as_slice() else { panic!() };
        assert_eq!((one.kept.name.as_str(), one.path.as_str(), one.licence.as_str(), one.files), ("One", "skills/one", "MIT License", 2));
        assert_eq!(one.kept.description, "Does[U+200B] one");
        assert_eq!(one.programs, ["run/go.PY"]);
        assert_eq!(one.warnings.len(), 3, "{:?}", one.warnings);
        assert_eq!((two.kept.name.as_str(), two.licence.as_str(), two.files, two.warnings.len()), ("two", "Own words", 2, 0));
        assert!(!folder.path().join("README.md").exists());
        let added = super::super::add(&one.kept.folder, &folder.path().join("library")).unwrap();
        assert_eq!(added, "one");
    }

    #[test]
    fn a_place_that_is_one_skill_or_none() {
        let folder = tempfile::tempdir().unwrap();
        let shelf = unpack(package(&[("b-1/SKILL.md", "x"), ("b-1/a/b.md", "y")]), &address("a/b").unwrap(), folder.path()).unwrap();
        assert_eq!((shelf.skills[0].kept.name.as_str(), shelf.skills[0].files), ("b", 2));
        let part = address("https://github.com/a/b/tree/main/c").unwrap();
        assert!(unpack(package(&[("b-1/SKILL.md", "x")]), &part, folder.path()).unwrap_err().contains("no skill at a/b/c"));
    }
}
