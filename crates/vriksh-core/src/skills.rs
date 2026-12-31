//! Skills that the user keeps in Vriksh for all agents, and the names of what the agents have of their own.
//!
//! Each skill lies in `<name>/skills/<name>/SKILL.md`. For Claude Code the first of these folders is a plugin, and for
//! Codex and OpenCode the second one is a folder of skills. So nothing is copied for a chat.

use crate::agent::{first_line, AgentKind};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub mod servers;
pub mod shared;
pub mod written;

const FILE: &str = "SKILL.md";
const INSIDE: &str = "skills";
const MOST_FILES: usize = 1000;
const MOST_BYTES: u64 = 50 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The name of its folder.
    pub name: String,
    pub description: String,
    pub folder: PathBuf,
}

/// The skills that the user keeps in Vriksh, by name.
pub fn own(library: &Path) -> Vec<Kept> {
    let entries = fs::read_dir(library).into_iter().flatten().flatten();
    let mut all: Vec<Kept> = entries.filter_map(|e| read(&e.path().join(INSIDE).join(e.file_name()))).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

impl Kept {
    /// What Codex and OpenCode take: a folder with skills in it.
    pub fn root(&self) -> PathBuf {
        self.folder.parent().map(Path::to_owned).unwrap_or_default()
    }

    /// What Claude Code takes.
    pub fn plugin(&self) -> PathBuf {
        self.root().parent().map(Path::to_owned).unwrap_or_default()
    }
}

/// The skills in a folder, by name.
pub fn list(folder: &Path) -> Vec<Kept> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<Kept> = entries.filter_map(|e| read(&e.path())).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

fn read(folder: &Path) -> Option<Kept> {
    let text = fs::read_to_string(folder.join(FILE)).ok()?;
    let name = folder.file_name()?.to_str()?.to_owned();
    Some(Kept { name, description: first_line(&field(&text, "description"), 300), folder: folder.to_owned() })
}

/// The lines between the first two "---", and what comes after them.
fn header(text: &str) -> (Vec<&str>, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let mut parts = text.split_inclusive('\n');
    if parts.next().map(str::trim) != Some("---") {
        return (Vec::new(), text);
    }
    let head: Vec<&str> = parts.by_ref().take_while(|line| line.trim() != "---").map(str::trim_end).collect();
    let rest = parts.map(str::len).sum::<usize>();
    (head, &text[text.len() - rest..])
}

/// One value from the lines at the top. It may go on in the lines below it.
fn field(text: &str, name: &str) -> String {
    let mut found: Option<Vec<&str>> = None;
    for line in header(text).0 {
        match &mut found {
            Some(more) if line.starts_with([' ', '\t']) => more.push(line.trim()),
            Some(_) => break,
            None => found = line.strip_prefix(name).and_then(|rest| rest.strip_prefix(':')).map(|rest| vec![rest.trim()]),
        }
    }
    let mut parts = found.unwrap_or_default();
    parts.retain(|part| !matches!(*part, "" | ">" | "|" | ">-" | "|-"));
    let value = parts.join(" ");
    // One that Vriksh wrote has its own quotes marked.
    serde_json::from_str::<String>(&value).unwrap_or_else(|_| value.trim_matches(['"', '\'']).to_owned())
}

/// Copies a skill into Vriksh's folder. The one that the user chose stays as it is.
pub fn add(from: &Path, into: &Path) -> Result<String, String> {
    if !from.join(FILE).is_file() {
        return Err(format!("This folder has no {FILE}, so it is not a skill."));
    }
    let text = fs::read_to_string(from.join(FILE)).map_err(|error| format!("{FILE} could not be read: {error}"))?;
    let named = field(&text, "name");
    let named = if named.is_empty() { from.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { named };
    let name = written::slug(&named);
    if name.is_empty() {
        return Err("This skill has no name with plain letters.".into());
    }
    let to = into.join(&name);
    if to.exists() {
        return Err(format!("There is a skill called “{name}” already."));
    }
    let new = into.join(format!("{name}.new"));
    let _ = fs::remove_dir_all(&new);
    let (mut files, mut bytes) = (0, 0);
    let copied = copy(from, &new.join(INSIDE).join(&name), &mut files, &mut bytes).and_then(|()| fs::rename(&new, &to));
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&new);
        return Err(format!("The skill could not be copied: {error}"));
    }
    Ok(name)
}

fn copy(from: &Path, to: &Path, files: &mut usize, bytes: &mut u64) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (kind, name) = (entry.file_type()?, entry.file_name());
        if kind.is_symlink() || name == ".git" {
            continue;
        }
        if kind.is_dir() {
            copy(&entry.path(), &to.join(name), files, bytes)?;
            continue;
        }
        *files += 1;
        *bytes += entry.metadata()?.len();
        if *files > MOST_FILES || *bytes > MOST_BYTES {
            return Err(io::Error::other("it is larger than a skill should be"));
        }
        fs::copy(entry.path(), to.join(name))?;
    }
    Ok(())
}

/// Takes a skill off the list. Its folder is only moved, so it can be brought back by hand.
pub fn remove(folder: &Path, name: &str, aside: &Path) -> io::Result<()> {
    fs::create_dir_all(aside)?;
    let free = (1..).map(|n| aside.join(if n == 1 { name.to_owned() } else { format!("{name}-{n}") })).find(|p| !p.exists());
    fs::rename(folder.join(name), free.unwrap_or_default())
}

/// What an agent that cannot be given a folder is told, once.
pub fn lines(skills: &[Kept]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let one = |s: &Kept| format!("- {}: {} ({})", s.name, s.description, s.folder.join(FILE).display());
    format!("<skills>\nRead the file of a skill when the task fits it, and follow it:\n{}\n</skills>", skills.iter().map(one).collect::<Vec<_>>().join("\n"))
}

/// What an agent has by its own settings. Only names are read out of them, because the rest may hold keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theirs {
    pub servers: Vec<String>,
    pub plugins: Vec<String>,
    pub skills: Vec<String>,
}

/// A settings file in JSON, which may have lines that are comments. Nothing if it cannot be read.
fn settings(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_default();
    let text: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    serde_json::from_str(&text).unwrap_or_default()
}

/// `user` is the folder of the Windows user, and `own` the folder of an account that has its own.
pub fn theirs(kind: AgentKind, user: &Path, own: Option<&Path>) -> Theirs {
    let json = |path: PathBuf| settings(&path);
    let names = |value: &Value| -> Vec<String> { value.as_object().into_iter().flatten().filter(|(_, v)| !matches!(v, Value::Bool(false))).map(|(n, _)| n.clone()).collect() };
    let skills = |folders: &[PathBuf]| {
        let mut all: Vec<String> = folders.iter().flat_map(|f| list(f)).map(|s| s.name).collect();
        all.sort();
        all.dedup();
        all
    };
    let shared = user.join(".agents").join("skills");
    match kind {
        AgentKind::Claude => {
            let home = own.map_or(user.join(".claude"), Path::to_owned);
            let list = own.map_or(user.join(".claude.json"), |own| own.join(".claude.json"));
            Theirs { servers: names(&json(list)["mcpServers"]), plugins: names(&json(home.join("settings.json"))["enabledPlugins"]), skills: skills(&[home.join("skills")]) }
        }
        AgentKind::Codex | AgentKind::Grok => {
            let home = own.map_or(user.join(if kind == AgentKind::Codex { ".codex" } else { ".grok" }), Path::to_owned);
            let text = fs::read_to_string(home.join("config.toml")).unwrap_or_default();
            Theirs { servers: sections(&text, "mcp_servers"), plugins: sections(&text, "plugins"), skills: skills(&[home.join("skills"), shared]) }
        }
        AgentKind::OpenCode => {
            let home = user.join(".config").join("opencode");
            let mut servers: Vec<String> = ["opencode.json", "opencode.jsonc"].iter().flat_map(|f| names(&json(home.join(f))["mcp"])).collect();
            servers.dedup();
            Theirs { servers, plugins: Vec::new(), skills: skills(&[home.join("skills"), user.join(".claude").join("skills"), shared]) }
        }
    }
}

/// The names in headings such as `[mcp_servers.blender]`, without those that are switched off. No other line is looked at.
fn sections(text: &str, table: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            let inside = line.trim_start_matches('[').split(']').next().unwrap_or_default();
            current = inside.strip_prefix(table).and_then(|rest| rest.strip_prefix('.')).and_then(|rest| match rest.strip_prefix('"') {
                Some(quoted) => quoted.strip_suffix('"').map(str::to_owned),
                None => (!rest.contains('.')).then(|| rest.to_owned()),
            });
            if let Some(name) = current.as_ref().filter(|n| !all.contains(n)) {
                all.push(name.clone());
            }
        } else if let (Some(name), true) = (&current, line.split('#').next().unwrap_or_default().replace(' ', "").trim() == "enabled=false") {
            all.retain(|n| n != name);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_are_read_from_settings() {
        let text = "model = \"x\"\n[mcp_servers.blender]\ncommand = \"uvx\"\n[mcp_servers.blender.env]\nKEY = \"made-up\"\n[mcp_servers.off]\nenabled = false # not now\n[plugins.\"pdf@shop\"]\nenabled = true\n";
        assert_eq!(sections(text, "mcp_servers"), ["blender"]);
        assert_eq!(sections(text, "plugins"), ["pdf@shop"]);
    }

    #[test]
    fn a_description_may_have_several_lines() {
        assert_eq!(field("---\nname: a\ndescription: >\n  One\n  two\nmore: x\n---\ndescription: no", "description"), "One two");
        assert_eq!(field("no head\ndescription: x", "description"), "");
    }
}
