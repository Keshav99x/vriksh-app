//! What the steps of an agent are called, one by one and together. Nothing here draws.

use crate::tab::Shown;
use std::collections::BTreeSet;
use vriksh_core::agent::{first_line, Point, ToolStatus};

const COMMAND: &str = "Run a command";
/// The older ones stand in the chat above.
const MOST_POINTS: usize = 6;

/// Whether a step with this title is one that changes a file.
pub(crate) fn changes_files(title: &str) -> bool {
    let many = title.strip_prefix("Change ").and_then(|rest| rest.strip_suffix(" files")).is_some();
    many || ["Change a file", "Change files", "Write a file", "Delete a file", "Move a file"].contains(&title)
}

/// Where a run of steps ends that begins here. Empty words between two steps do not cut it.
pub(crate) fn run_end(messages: &[Shown], at: usize) -> usize {
    let (mut end, mut next) = (at + 1, at + 1);
    while let Some(shown) = messages.get(next).filter(|m| m.is_step() || m.is_nothing()) {
        next += 1;
        if shown.is_step() {
            end = next;
        }
    }
    end
}

pub(crate) fn run_start(messages: &[Shown], at: usize) -> usize {
    let before = messages[..at].iter().rposition(|m| !m.is_step() && !m.is_nothing()).map_or(0, |n| n + 1);
    (before..=at).find(|n| messages[*n].is_step()).unwrap_or(at)
}

/// The title of a step, and what it works on in a few words.
pub(crate) fn parts(shown: &Shown) -> (&str, String) {
    let (title, detail) = shown.text.split_once('\n').unwrap_or((&shown.text, ""));
    (title, about(title, detail))
}

/// What a step with this title works on, in a few words.
pub(crate) fn about(title: &str, detail: &str) -> String {
    let about = if title == COMMAND { inner(detail) } else { detail.trim().to_owned() };
    first_line(&about, 160)
}

/// "Ran 8 commands, edited 2 files", and how many failed.
pub(crate) fn summary(steps: &[Shown]) -> (String, usize) {
    let (mut ran, mut read, mut others, mut many) = (0, 0, 0, 0);
    let mut edited = BTreeSet::new();
    let mut failed = 0;
    for shown in steps.iter().filter(|m| m.is_step()) {
        let (title, detail) = shown.text.split_once('\n').unwrap_or((&shown.text, ""));
        failed += usize::from(shown.status == Some(ToolStatus::Failed));
        if title == COMMAND {
            ran += 1;
        } else if let Some(count) = title.strip_prefix("Change ").and_then(|rest| rest.strip_suffix(" files")).and_then(|n| n.parse::<usize>().ok()) {
            many += count;
        } else if changes_files(title) {
            edited.insert(detail.lines().next().unwrap_or_default());
        } else if title == "Read a file" {
            read += 1;
        } else {
            others += 1;
        }
    }
    let count = |n: usize, did: &str, what: &str| (n > 0).then(|| format!("{did} {n} {what}{}", if n == 1 { "" } else { "s" }));
    let all = [count(ran, "ran", "command"), count(edited.len() + many, "edited", "file"), count(read, "read", "file"), count(others, "used", "tool")];
    let mut said = all.into_iter().flatten().collect::<Vec<_>>().join(", ");
    if let Some(first) = said.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    (said, failed)
}

/// What an agent without a list of its own has done in this turn, in a few points: steps of one kind after each other are one.
pub(crate) fn as_points(turn: &[Shown]) -> Vec<Point> {
    let kind = |title: &str| if changes_files(title) { "Changed" } else if title == COMMAND { "Ran" } else if title == "Read a file" { "Read" } else { "" };
    let mut groups: Vec<Vec<&Shown>> = Vec::new();
    for shown in turn.iter().filter(|m| m.is_step()) {
        let title = |m: &Shown| m.text.lines().next().unwrap_or_default().to_owned();
        let (now, before) = (title(shown), groups.last().and_then(|group| group.last()).map(|m| title(m)));
        let same = before.is_some_and(|before| if kind(&now).is_empty() { now == before } else { kind(&now) == kind(&before) });
        match groups.last_mut().filter(|_| same) {
            Some(group) => group.push(shown),
            None => groups.push(vec![shown]),
        }
    }
    if groups.len() < 2 {
        return Vec::new();
    }
    let from = groups.len().saturating_sub(MOST_POINTS);
    let point = |group: &Vec<&Shown>| {
        let last = group[group.len() - 1];
        let (title, about) = parts(last);
        let did = kind(title);
        let name = about.rsplit(['/', '\\']).next().unwrap_or_default();
        let running = group.iter().any(|m| m.status == Some(ToolStatus::Running));
        let failed = group.iter().filter(|m| m.status == Some(ToolStatus::Failed)).count();
        let mut text = match (did, group.len()) {
            ("Ran", 1) if running => format!("Running {}", first_line(&about, 70)),
            ("Ran", many) if running => format!("Running {}, command {many}", first_line(&about, 70)),
            ("Changed", _) if running => format!("Changing {name}"),
            ("Read", _) if running => format!("Reading {name}"),
            ("", 1) if about.is_empty() => title.to_owned(),
            ("", 1) => format!("{title}: {}", first_line(&about, 70)),
            ("", many) => format!("{title}, {many} times"),
            ("Ran", 1) => format!("Ran {}", first_line(&about, 70)),
            ("Ran", many) => format!("Ran {many} commands"),
            // One step can change several files, and then says so in its title.
            (_, 1) if title.ends_with(" files") => title.replacen("Change ", "Changed ", 1),
            (_, 1) => format!("{did} {name}"),
            (_, many) => format!("{did} files in {many} steps"),
        };
        if failed > 0 {
            text.push_str(&format!(", {failed} failed"));
        }
        Point { text, status: Some(if running { ToolStatus::Running } else { ToolStatus::Done }) }
    };
    groups[from..].iter().map(point).collect()
}

/// The command itself, without the shell that runs it. What cannot be read for sure stays as it is.
fn inner(command: &str) -> String {
    let whole = || command.trim().to_owned();
    let Some(words) = words(command) else { return whole() };
    let shell = words.first().and_then(|w| w.rsplit(['\\', '/']).next()).unwrap_or_default().to_lowercase();
    if !["pwsh", "powershell", "bash", "sh", "zsh", "cmd"].contains(&shell.trim_end_matches(".exe")) {
        return whole();
    }
    let flag = |word: &String| ["-command", "-c", "-lc", "/c"].contains(&word.to_lowercase().as_str());
    match words.iter().position(flag).map(|at| &words[at + 1..]) {
        Some([only]) if !only.trim().is_empty() => only.trim().to_owned(),
        _ => whole(),
    }
}

/// Splits it the way a shell of Unix does, which is how Codex writes it down.
fn words(command: &str) -> Option<Vec<String>> {
    let (mut all, mut word, mut begun) = (Vec::new(), String::new(), false);
    let mut quote = None;
    let mut chars = command.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some('"'), '\\') if chars.peek().is_some_and(|n| "\\\"$`".contains(*n)) => word.extend(chars.next()),
            (Some(_), _) => word.push(c),
            // What the command said comes below it.
            (None, '\n') => break,
            (None, '\'' | '"') => (quote, begun) = (Some(c), true),
            (None, _) if c.is_whitespace() => {
                if std::mem::take(&mut begun) {
                    all.push(std::mem::take(&mut word));
                }
            }
            (None, _) => {
                begun = true;
                word.push(c);
            }
        }
    }
    if begun {
        all.push(word);
    }
    quote.is_none().then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_without_its_shell() {
        let shell = r#""C:\\Program Files\\PowerShell\\pwsh.exe" -Command "#;
        for (given, shown) in [
            (format!("{shell}'Get-Location; Get-ChildItem -Force'"), "Get-Location; Get-ChildItem -Force"),
            (format!(r#"{shell}"rg --files -g '"'! .git'"' | Select-Object -First 110""#), "rg --files -g '! .git' | Select-Object -First 110"),
            ("bash -lc 'ls -la'".into(), "ls -la"),
            ("bash -lc 'git status'\n\nfatal: it's not here".into(), "git status"),
            ("cargo test".into(), "cargo test"),
            ("pwsh -File a.ps1".into(), "pwsh -File a.ps1"),
            ("pwsh -Command 'not closed".into(), "pwsh -Command 'not closed"),
        ] {
            assert_eq!(inner(&given), shown);
        }
    }
}
