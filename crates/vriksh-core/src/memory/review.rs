//! Suggestions only. Recheck the evidence under the same lock as ordinary notes before applying one.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub source: String,
    pub line: String,
    pub reason: String,
    key: &'static str,
    chat: Option<i64>,
    replacement: Option<String>,
}

impl Suggestion {
    pub fn action(&self) -> &'static str {
        if self.key.is_empty() {
            "Share rule"
        } else if self.replacement.is_some() {
            "Update"
        } else {
            "Archive"
        }
    }
}

fn read_small(project: &Path, name: &str) -> Result<Option<String>, String> {
    let path = project.join(name);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name} · {e}")),
        Ok(m) if !m.is_file() || m.len() > 256 * 1024 => Err(format!("Skipped {name}. Choose a regular file up to 256 KB.")),
        Ok(_) => text_of(&path).map_err(|e| e.to_string()),
    }
}

fn version(project: &Path) -> Result<Option<String>, String> {
    if let Some(text) = read_small(project, "Cargo.toml")? {
        let manifest: toml::Table = text.parse().map_err(|_| "Could not read the version in Cargo.toml")?;
        let package = manifest.get("package").and_then(|p| p.get("version"));
        let workspace = manifest.get("workspace").and_then(|w| w.get("package")).and_then(|p| p.get("version"));
        if let Some(v) = package.and_then(toml::Value::as_str).or_else(|| workspace.and_then(toml::Value::as_str)) {
            return Ok(Some(v.into()));
        }
    }
    if let Some(text) = read_small(project, "package.json")? {
        let manifest: Value = serde_json::from_str(&text).map_err(|_| "Could not read the version in package.json")?;
        return Ok(manifest["version"].as_str().map(str::to_owned));
    }
    Ok(None)
}

fn missing(project: &Path, line: &str) -> Option<String> {
    for raw in line.split_whitespace() {
        let cleaned = raw.trim_matches(['`', '(', ')', ',', '"']).trim_end_matches('.').replace('\\', "/");
        let name = cleaned.as_str();
        let path = Path::new(name);
        if !name.contains('/')
            || name.contains(':')
            || path.extension().is_none()
            || !path.components().all(|p| matches!(p, std::path::Component::Normal(_)))
            || crate::snapshots::leads_away(project, name)
        {
            continue;
        }
        if matches!(project.join(path).try_exists(), Ok(false)) {
            return Some(format!("File missing · {name}"));
        }
    }
    None
}

fn related(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    let common = a.intersection(b).count();
    let longer = a.len().max(b.len());
    common > 0 && (common * 4 >= longer * 3 || common + 1 == longer && a.len() == b.len())
}

/// Keep a wrapped condition with its instruction. Skip fenced examples and includes.
fn instructions(text: &str) -> Vec<String> {
    let mut rules = Vec::new();
    let mut pending = String::new();
    let mut code = false;
    for raw in text.lines().map(str::trim).chain([""]) {
        let fence = raw.starts_with("```") || raw.starts_with("~~~");
        let bullet = raw.strip_prefix("- ").or_else(|| raw.strip_prefix("* "));
        let skip = raw.is_empty() || raw.starts_with(['#', '<', '@', '|']) || fence;
        if (skip || bullet.is_some()) && !pending.is_empty() {
            rules.push(std::mem::take(&mut pending));
        }
        if fence {
            code = !code
        }
        if code || skip {
            continue;
        }
        if !pending.is_empty() {
            pending.push(' ')
        }
        pending.push_str(bullet.unwrap_or(raw));
    }
    rules
}

pub fn scan(project: &Path) -> Result<Vec<Suggestion>, String> {
    chosen(project).map_err(|e| e.to_string())?;
    let pages = Pages::read(project).map_err(|e| e.to_string())?.upgraded();
    let page = &pages.project;
    let mut found = Vec::new();
    let current = version(project)?.filter(|v| !v.is_empty() && v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c)));
    let rules: Vec<_> = ["instructions", "limits", "decisions", "corrections"]
        .into_iter()
        .flat_map(|key| lines_of(page, key, None).into_iter().map(move |line| (key, line)))
        .collect();
    let terms: Vec<_> = rules.iter().map(|(_, r)| relevant::terms(r)).collect();
    let mut known: HashSet<_> = rules.iter().map(|(_, r)| plain(r)).collect();
    let history = [body(&pages.context, "done"), older(project, "done").join("\n")].join("\n");
    let done = [body(&pages.context, "changes"), body(page, "facts"), body(&pages.context, "done"), body(&pages.context, "how")].join("\n");
    let evidence: Vec<_> =
        done.lines().filter(|s| !s.starts_with("- No longer: ") && !s.starts_with("- In full: ")).map(|line| (line, relevant::terms(line))).collect();
    let mut rows = rules.clone();
    rows.extend(["facts", "later"].into_iter().flat_map(|key| lines_of(page, key, None).into_iter().map(move |l| (key, l))));
    for (i, (key, line)) in rows.iter().enumerate() {
        let Some(text) = line.strip_prefix("- ") else { continue };
        let mut row = Suggestion {
            source: SECTIONS.iter().find(|s| s.key == *key).unwrap().title.into(),
            key,
            chat: None,
            line: line.clone(),
            reason: String::new(),
            replacement: None,
        };
        if let Some(v) = current.as_ref().filter(|v| *key == "facts" && text.strip_prefix("Version: ").is_some_and(|old| old != *v)) {
            row.reason = format!("Project manifest · {v}");
            row.replacement = Some(format!("- Version: {v}"));
        } else if text.ends_with('…') {
            row.reason = "Possibly shortened in an earlier version".into();
            let mut matches = history.lines().filter_map(|s| s.strip_prefix("- In full: ")).filter(|s| s.starts_with(text.trim_end_matches('…')));
            if let Some(value) = matches.next().filter(|_| matches.next().is_none()) {
                let value = value.rsplit_once(" (").filter(|(_, end)| end.len() == 11 && end.ends_with(')')).map_or(value, |(v, _)| v);
                row.reason = format!("Full text · {value}");
                row.replacement = Some(format!("- {value}"));
            }
        } else if let Some(why) = missing(project, text) {
            row.reason = why;
        } else if *key == "later" {
            let Some(why) = completed(text, &evidence, current.as_deref()) else { continue };
            row.reason = why;
        } else if i < rules.len() {
            let Some((_, (_, other))) = rules.iter().enumerate().find(|(j, (_, other))| *j != i && (line == other || related(&terms[i], &terms[*j])))
            else {
                continue;
            };
            row.reason = format!("Compare with {}", other.trim_start_matches("- "));
        } else {
            continue;
        }
        found.push(row);
    }
    let mut chat = None;
    for line in body(page, "chats").lines() {
        if let Some(head) = chat_head(line) {
            chat = Some(head);
            continue;
        }
        let (Some((id, title)), Some(task)) = (chat, line.strip_prefix("- To do: ")) else { continue };
        if let Some(reason) = completed(task, &evidence, current.as_deref()) {
            found.push(Suggestion { source: format!("Task · {title}"), key: "chats", chat: Some(id), line: line.into(), reason, replacement: None });
        }
    }
    for file in ["AGENTS.md", "CLAUDE.md"] {
        let Some(text) = read_small(project, file)? else { continue };
        if text.contains("-----BEGIN ") {
            continue;
        }
        for line in instructions(&text) {
            if line.contains("<!--") || line.contains("-->") || crate::secrets::holds_one(&line) || !known.insert(plain(&line)) {
                continue;
            }
            let words = relevant::terms(&line);
            let reason = match terms.iter().position(|r| related(&words, r)) {
                Some(i) => format!("Compare with {}", rules[i].1.trim_start_matches("- ")),
                None => "Adds this instruction for every agent in this project.".into(),
            };
            found.push(Suggestion { source: file.into(), line, reason, key: "", chat: None, replacement: None });
        }
    }
    Ok(found)
}

fn release_number(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.trim_start_matches('v').split('.');
    let number = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(number)
}

fn completed(task: &str, done: &[(&str, HashSet<String>)], current: Option<&str>) -> Option<String> {
    if let Some(v) = current.filter(|_| task.to_lowercase().contains("release")) {
        if let Some(now) = release_number(v) {
            if task.split_whitespace().filter_map(|s| release_number(s.trim_matches([',', '(', ')', '.']))).any(|old| old < now) {
                return Some(format!("Earlier release · the project is now at {v}"));
            }
        }
    }
    let mut terms = relevant::terms(task);
    terms.retain(|s| !matches!(s.as_str(), "add" | "implement" | "build" | "creat"));
    if terms.len() < 2 {
        return None;
    }
    let (evidence, _) = done.iter().find(|(_, found)| terms.intersection(found).count() * 4 >= terms.len() * 3)?;
    Some(format!("Possibly done · {}", evidence.trim_start_matches("- ")))
}

pub fn apply(project: &Path, item: &Suggestion) -> Result<(), String> {
    let _lock = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    if !scan(project)?.contains(item) {
        return Err("The notes or files changed. Review them again.".into());
    }
    let mut old = Pages::read(project).map_err(|e| e.to_string())?;
    if old.project.is_empty() {
        old.project = HEAD.into()
    }
    let mut pages = old.clone().upgraded();
    if !nothing_lost(&old.project, &pages) {
        return Err(lost(project).to_string());
    }
    if item.key.is_empty() {
        add_to(&mut pages.project, "instructions", &[rule(&item.line)], End::Bottom);
    } else {
        let mut lines = lines_of(&pages.project, item.key, item.chat);
        let at = lines.iter().position(|s| s == &item.line).ok_or("This line changed.")?;
        lines.remove(at);
        if let Some(new) = &item.replacement {
            lines.insert(at, new.clone())
        }
        set_lines(&mut pages.project, item.key, item.chat, "", &lines);
        if pages.context.is_empty() {
            pages.context = CONTEXT_HEAD.into()
        }
        add_to(&mut pages.context, "done", &[format!("No longer: {}", item.line.trim_start_matches("- "))], End::Top);
    }
    keep_copy(project, &old).map_err(|e| e.to_string())?;
    if pages.context != old.context {
        write_context(project, &pages.context).map_err(|e| e.to_string())?
    }
    replace(&home(project).join(FILE), &pages.project).map_err(|e| e.to_string())
}
