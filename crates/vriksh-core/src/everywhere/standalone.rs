//! The index and short notes for chats without a project folder.

use super::{first_line, field, has, is_private, list, lock, read, sections, words, Everywhere, Pages, Trouble};
use crate::memory::{self, Entry};
use crate::trouble::at;
use std::{fs, path::PathBuf};

pub(super) const FOLDER: &str = "standalone";
const INDEX: &str = "standalone/index.md";
const HEAD: &str = "# Standalone chats\n\n";
pub const STANDALONE_QUEUE: &str = "standalone:";
pub const STANDALONE_BRIEF: &str = "You are in a standalone Vriksh chat with its own working folder. At the end of a useful reply, \
    add a hidden ```vriksh-notes block with a JSON object and a closing fence. Include summary (up to two short lines on the topic \
    and current result) the first time and whenever it changes. Keep only useful new details, one short point per line, with names, \
    numbers and reasons. Available fields include objective, state, facts (name to value), instructions, limits, decisions, \
    corrections, rejected, worked, errors, and chat (todo and done). Use done and outdated for the beginnings of points that \
    no longer apply. Never include secrets or copy the transcript. Say why as decision, learned, or asked. Vriksh writes the notes.\n";

/// The lines about a chat, and the points in its notes.
type Found = (Vec<String>, Vec<String>);

/// Only generated names can be opened through the editable index.
fn chat_file(name: &str) -> Option<i64> {
    let (slug, id) = name.strip_suffix(".md")?.rsplit_once('-')?;
    if slug.is_empty() || slug.len() > 32 || !slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let id = id.parse::<i64>().ok()?;
    (id > 0).then_some(id)
}

fn linked(section: &str) -> Option<(&str, i64)> {
    let name = field(section, "Notes")?.strip_prefix("[Open notes](")?.strip_suffix(')')?;
    Some((name, chat_file(name)?))
}

fn safe(text: &str, max: usize) -> String {
    if is_private(text) { String::new() } else { first_line(text, max) }
}

/// Remove private lines before they reach the retry queue as well as the Markdown files.
pub fn standalone_entry(entry: &mut Entry) {
    let notes = &mut entry.notes;
    let chat = &mut notes.chat;
    for text in [&mut entry.title, &mut notes.summary, &mut notes.objective, &mut chat.objective, &mut notes.state, &mut notes.why] {
        if is_private(text) { text.clear(); }
    }
    for lines in [&mut notes.instructions, &mut notes.preferences, &mut notes.limits, &mut notes.decisions,
        &mut chat.decisions, &mut notes.corrections, &mut chat.corrections, &mut notes.rejected, &mut chat.rejected,
        &mut chat.todo, &mut chat.done, &mut notes.later, &mut notes.worked, &mut notes.good, &mut notes.failed,
        &mut notes.how, &mut notes.changes, &mut notes.outdated]
    {
        lines.retain(|line| !is_private(line));
    }
    notes.facts.retain(|(name, value)| !is_private(&format!("{name}: {value}")));
    if let Some(recipe) = &mut notes.recipe {
        for text in [&mut recipe.title, &mut recipe.goal] {
            if is_private(text) { text.clear(); }
        }
        for lines in [&mut recipe.sample, &mut recipe.settings, &mut recipe.steps, &mut recipe.style, &mut recipe.rejected] {
            lines.retain(|line| !is_private(line));
        }
    }
}

fn slug(title: &str) -> String {
    let name: String = title.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty())
        .collect::<Vec<_>>().join("-").to_ascii_lowercase().chars().take(32).collect();
    let name = name.trim_end_matches('-');
    if name.is_empty() { "chat".into() } else { name.to_owned() }
}

impl Everywhere {
    pub fn standalone_file(&self, id: i64) -> Result<Option<PathBuf>, Trouble> {
        let page = read(&self.folder.join(INDEX))?.unwrap_or_default();
        Ok(sections(&page).into_iter().filter_map(|range| linked(&page[range])).find(|(_, chat)| *chat == id)
            .map(|(name, _)| self.folder.join(FOLDER).join(name)))
    }

    pub fn save_standalone(&self, entry: &Entry) -> Result<(), Trouble> {
        let _one_at_a_time = lock(&self.writing);
        let mut pages = Pages { folder: &self.folder, open: Vec::new() };
        let index = pages.page(INDEX, HEAD)?;
        let old = sections(index).into_iter().find(|range| linked(&index[range.clone()]).is_some_and(|(_, id)| id == entry.chat));
        let previous = old.as_ref().map(|range| &index[range.clone()]).unwrap_or_default();
        let mut title = safe(&entry.title, 200);
        if title.is_empty() {
            title = format!("Chat {}", entry.chat);
        }
        let name = linked(previous).map_or_else(|| format!("{}-{}.md", slug(&title), entry.chat), |(name, _)| name.to_owned());
        let summary = safe(&entry.notes.summary.split_whitespace().collect::<Vec<_>>().join(" "), 240);
        let summary = if summary.is_empty() { field(previous, "Summary").unwrap_or(&title) } else { &summary };
        let section = format!("\n## {title}\n- Updated: {}\n- Summary: {summary}\n- Notes: [Open notes]({name})\n", entry.when);
        if let Some(range) = old {
            index.replace_range(range, "");
        }
        let at = sections(index).first().map_or(index.len(), |range| range.start);
        index.insert_str(at, &format!("{}\n", section.trim_start_matches('\n')));
        let file = format!("{FOLDER}/{name}");
        let note = pages.page(&file, "")?;
        let mut parts: Vec<(String, Vec<String>)> = sections(note).into_iter().filter_map(|range| {
            let (head, body) = note[range].split_once('\n')?;
            Some((head.trim_start_matches("## ").to_owned(), body.lines().filter(|line| !line.trim().is_empty()).map(str::to_owned).collect()))
        }).collect();
        let notes = &entry.notes;
        let chat = &notes.chat;
        let lists: &[(&str, &[String])] = &[
            ("Goal", &[notes.objective.clone(), chat.objective.clone()]), ("Status", std::slice::from_ref(&notes.state)),
            ("Instructions", &notes.instructions), ("Instructions", &notes.preferences), ("Limits", &notes.limits),
            ("Decisions", &notes.decisions), ("Decisions", &chat.decisions), ("Corrections", &notes.corrections),
            ("Corrections", &chat.corrections), ("Rejected", &notes.rejected), ("Rejected", &chat.rejected),
            ("Open tasks", &chat.todo), ("Finished tasks", &chat.done), ("Later", &notes.later),
            ("What worked", &notes.worked), ("What worked", &notes.good), ("Errors", &notes.failed),
            ("How it works", &notes.how), ("Changes", &notes.changes),
        ];
        notes.outdated.iter().for_each(|start| take_line(&mut parts, start, |_| true));
        chat.done.iter().for_each(|start| take_line(&mut parts, start, |head| head == "Open tasks"));
        *note = format!("# {title}\n");
        let facts: Vec<_> = notes.facts.iter().map(|(name, value)| format!("{name}: {value}")).collect();
        let recipe: Vec<_> = notes.recipe.iter().flat_map(|r| [&r.title, &r.goal].into_iter()
            .chain(&r.sample).chain(&r.settings).chain(&r.steps).chain(&r.style).chain(&r.rejected)).cloned().collect();
        for &(head, lines) in lists.iter().chain([("Facts", facts.as_slice()), ("Recipe", recipe.as_slice())].iter()) {
            for line in lines.iter().map(|line| safe(line, super::LONGEST_LINE)).filter(|line| !line.is_empty()) {
                let at = parts.iter().position(|(known, _)| known == head).unwrap_or_else(|| {
                    parts.push((head.to_owned(), Vec::new()));
                    parts.len() - 1
                });
                let body = &mut parts[at].1;
                if head == "Status" {
                    body.clear();
                } else if head == "Facts" {
                    if let Some((key, _)) = line.split_once(": ") {
                        body.retain(|old| !old.trim_start_matches("- ").split_once(": ").is_some_and(|(name, _)| name == key));
                    }
                }
                if !body.iter().any(|old| old.strip_prefix("- ") == Some(&line)) {
                    body.push(format!("- {line}"));
                }
            }
        }
        for (head, lines) in parts.into_iter().filter(|(_, lines)| !lines.is_empty()) {
            note.push_str(&format!("\n## {head}\n{}\n", lines.join("\n")));
        }
        pages.write().map(drop)
    }

    pub fn forget_standalone(&self, id: i64) -> Result<(), Trouble> {
        let _one_at_a_time = lock(&self.writing);
        let index = self.folder.join(INDEX);
        let Some(mut page) = read(&index)? else { return Ok(()) };
        if let Some(range) = sections(&page).into_iter().find(|range| linked(&page[range.clone()]).is_some_and(|(_, chat)| chat == id)) {
            let (name, _) = linked(&page[range.clone()]).unwrap();
            let note = self.folder.join(FOLDER).join(name);
            if note.exists() {
                at("remove", &note, fs::remove_file(&note))?;
            }
            page.replace_range(range, "");
            memory::replace(&index, &page)?;
        }
        Ok(())
    }

    pub(super) fn standalone_files(&self) -> Result<Vec<PathBuf>, Trouble> {
        Ok(list(&self.folder.join(FOLDER))?.into_iter().filter(|file| file.file_name().and_then(|name| name.to_str())
            .is_some_and(|name| name == "index.md" || chat_file(name).is_some())).collect())
    }

    pub(super) fn recall_standalone(&self, asked: &[String]) -> Result<Vec<Found>, Trouble> {
        let _one_at_a_time = lock(&self.writing);
        let page = read(&self.folder.join(INDEX))?.unwrap_or_default();
        let folder = self.folder.join(FOLDER);
        let mut results = Vec::new();
        let entries = sections(&page).into_iter().filter_map(|range| {
            let section = &page[range];
            let (name, _) = linked(section)?;
            let title = safe(section.lines().next().unwrap_or_default().trim_start_matches("## "), 200);
            let summary = safe(field(section, "Summary").unwrap_or_default(), 240);
            let head = words(&format!("{title} {summary}"));
            Some((section, name, title, summary, asked.iter().any(|word| has(&head, word))))
        }).collect::<Vec<_>>();
        let fits = |line: &str| asked.iter().any(|word| has(&words(line), word));
        for (section, name, title, summary, matched) in entries {
            let path = folder.join(name);
            if !path.canonicalize().ok().zip(folder.canonicalize().ok()).is_some_and(|(file, folder)| file.parent() == Some(&folder)) {
                continue;
            }
            let Some(note) = read(&path)? else { continue };
            let mut head = vec![format!("## Standalone chat: {title}")];
            add_line_to(&mut head, "Updated", &safe(field(section, "Updated").unwrap_or_default(), 24));
            add_line_to(&mut head, "Summary", &summary);
            let lines: Vec<_> = note.lines().filter_map(|line| line.strip_prefix("- ")).map(|line| safe(line, super::LONGEST_LINE))
                .filter(|line| !line.is_empty()).collect();
            if !lines.iter().any(|line| fits(line)) {
                if !matched {
                    continue;
                }
                for line in lines.iter().take(3) {
                    head.push(format!("- {line}"));
                }
            }
            results.push((head, lines));
        }
        Ok(results)
    }
}

/// Takes out the one line that begins with these words, by the same rule as in `project.md`: two that begin the same,
/// or a single word, could mean the wrong one.
fn take_line(parts: &mut [(String, Vec<String>)], start: &str, may: impl Fn(&str) -> bool) {
    let start = memory::plain(start);
    if !start.contains(' ') {
        return;
    }
    let mut fits = Vec::new();
    for (part, (_, lines)) in parts.iter().enumerate().filter(|(_, (head, _))| may(head)) {
        fits.extend(lines.iter().enumerate().filter(|(_, line)| memory::plain(line).starts_with(&start)).map(|(at, _)| (part, at)));
    }
    if let [(part, at)] = fits[..] {
        parts[part].1.remove(at);
    }
}

fn add_line_to(head: &mut Vec<String>, label: &str, value: &str) {
    if !value.is_empty() {
        head.push(format!("- {label}: {value}"));
    }
}
