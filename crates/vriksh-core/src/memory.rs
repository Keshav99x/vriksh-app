//! `project.md`: what every agent must know about a project, whichever one is chosen. An agent gets all of it, but of
//! the chats only its own. `context.md`: everything else worth keeping, of which an agent gets what fits its task.
//!
//! The app writes only between its own markers. Everything else in the files is the user's.

use crate::agent::first_line;
use crate::relevant::{self, Piece};
use crate::trouble::{at, Trouble};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub mod compact;
pub mod review;

pub const FILE: &str = "project.md";
pub const CONTEXT: &str = "context.md";
/// Where the app keeps what it makes for itself.
const FOLDER: &str = ".vriksh";
/// The same, from when the app was called CombiAgent.
const OLD_FOLDER: &str = ".combiagent";
/// Where recipes are, inside the project.
pub const RECIPES: &str = "recipes";
const KEPT_COPIES: usize = 20;
/// Two tabs may finish at the same moment.
static WRITING: Mutex<()> = Mutex::new(());

struct Section {
    key: &'static str,
    title: &'static str,
    about: &'static str,
}

const fn section(key: &'static str, title: &'static str, about: &'static str) -> Section {
    Section { key, title, about }
}

/// Those of `project.md` first, and then those of `context.md`.
const SECTIONS: [Section; 19] = [
    section("goal", "Original objective", "What the user wanted at the very beginning. It stays as it is."),
    section("turns", "Changes in objective", "Newest last."),
    section("instructions", "Active instructions", "The rules and wishes that every agent follows."),
    section("limits", "Restrictions and permissions", "What must not be done, and what the user allowed. An agent still asks for approval."),
    section("decisions", "Important decisions", "What the user chose, and why."),
    section("corrections", "User corrections", "Where the user put an agent right."),
    section("rejected", "Rejected approaches", "Turned down by the user. Not to be proposed again."),
    section("later", "Future tasks", "Wanted, but not now."),
    section("failed", "Errors and resolutions", "What went wrong and what helped, newest first."),
    section("recipes", "What the user said is good", "Results the user liked. A link leads to how it was made: open it only for a similar task."),
    section("facts", "Key facts", "Links, versions, places and exact values. A line changes only when the same thing gets a new value."),
    section("chats", "Chats", "What matters only in one chat. An agent gets the part of its own chat, by itself."),
    section("how", "How it works now", "Newest first."),
    section("changes", "Changes", "What was changed, newest first."),
    section("worked", "What worked", "Approaches and settings that gave good results."),
    section("done", "Finished and replaced", "Tasks that are done, and lines of project.md that no longer hold, newest first."),
    section("log", "Log", "One line for each task, newest first."),
    section("old", "Earlier text", "Longer text that stood in project.md, word for word."),
    section("compacted", "Compacted notes", "Historical notes moved from project.md, word for word."),
];

/// Where those of `context.md` begin.
const FIRST_OF_CONTEXT: usize = 12;

fn in_context(key: &str) -> bool {
    SECTIONS[FIRST_OF_CONTEXT..].iter().any(|section| section.key == key)
}

/// The sections of `project.md` up to version 0.17, when there was no `context.md`.
const BEFORE: [(&str, &str); 8] = [
    ("instructions", "Instructions"), ("preferences", "Preferences"), ("state", "Current state"), ("changes", "Changes"),
    ("worked", "What worked"), ("recipes", "Recipes"), ("failed", "What did not work"), ("log", "Log"),
];

/// What matters only in the chat where it was said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatNotes {
    pub objective: String,
    pub decisions: Vec<String>,
    pub corrections: Vec<String>,
    pub rejected: Vec<String>,
    pub todo: Vec<String>,
    pub done: Vec<String>,
}

/// What an agent reports at the end of a task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// Why it is worth keeping, when no file was changed: `decision`, `learned` or `asked`.
    pub why: String,
    pub chat: ChatNotes,
    pub objective: String,
    pub limits: Vec<String>,
    pub decisions: Vec<String>,
    pub corrections: Vec<String>,
    pub rejected: Vec<String>,
    pub later: Vec<String>,
    pub good: Vec<String>,
    pub how: Vec<String>,
    pub instructions: Vec<String>,
    pub preferences: Vec<String>,
    /// Name and value.
    pub facts: Vec<(String, String)>,
    pub state: String,
    pub changes: Vec<String>,
    pub worked: Vec<String>,
    pub failed: Vec<String>,
    /// How lines begin that are no longer true.
    pub outdated: Vec<String>,
    /// The rules of a moved text are back in `project.md`, see [`unsorted`].
    pub sorted: bool,
    pub recipe: Option<Recipe>,
    /// For the memory of all projects, see `everywhere.rs`: what this project is, and what holds for all of them.
    pub summary: String,
    pub elsewhere: Vec<String>,
    pub about_me: Vec<String>,
}

impl Notes {
    /// Whether the user said something that must not be lost, also when the agent forgot to say why it is kept.
    pub fn must_stay(&self) -> bool {
        let lists = [&self.instructions, &self.preferences, &self.limits, &self.decisions, &self.corrections, &self.rejected, &self.later, &self.good];
        self.sorted || self.chat != ChatNotes::default() || !self.objective.is_empty() || !self.facts.is_empty() || lists.iter().any(|list| !list.is_empty())
    }
}

/// How a result that the user liked was made, so that it can be made again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub title: String,
    pub goal: String,
    /// Samples or references that were used.
    pub sample: Vec<String>,
    pub settings: Vec<String>,
    pub steps: Vec<String>,
    pub style: Vec<String>,
    /// What was tried and turned down, and why.
    pub rejected: Vec<String>,
}

impl Recipe {
    /// Without secrets, and without what would end a section of the page.
    fn tidied(&self) -> Self {
        let list = |items: &[String]| items.iter().map(|item| tidy(item, 600)).filter(|item| !item.is_empty()).collect();
        Self {
            title: tidy(&self.title, 80),
            goal: tidy(&self.goal, 400),
            sample: list(&self.sample),
            settings: list(&self.settings),
            steps: list(&self.steps),
            style: list(&self.style),
            rejected: list(&self.rejected),
        }
    }
}

pub struct Task<'a> {
    /// Shown as is, for example `2026-12-24 13:44`.
    pub when: &'a str,
    pub agent: &'a str,
    pub asked: &'a str,
    pub outcome: &'a str,
    /// The chat that it was in. Each has its own line about where its work stands.
    pub chat: i64,
    pub title: &'a str,
}

/// What one task added to the page, so that it can be shown and taken back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub why: String,
    /// There was no page before.
    made: bool,
    /// There was no `context.md` before.
    made_context: bool,
    pub parts: Vec<Part>,
    recipe: Option<String>,
    /// The recipe that this one took the place of, and the name that it has now in the folder `removed`.
    replaced: Option<(String, String)>,
    /// The message of the user that began the task.
    pub message: Option<i64>,
    /// What went out of the pages again, because the user undid the files that it is about.
    pub out: Vec<Out>,
}

/// One line that went out together with the files, and those that came back in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Out {
    key: String,
    chat: Option<i64>,
    /// Without one, only older lines came back.
    line: Option<String>,
    back: Vec<String>,
    /// How many lines stood below it.
    below: usize,
    /// It still stood there. If not, somebody changed it since.
    there: bool,
}

impl Out {
    /// The line, if it was the files' undo that took it out.
    pub fn line(&self) -> Option<&str> {
        self.line.as_deref().filter(|_| self.there)
    }

    fn is(&self, other: &Self) -> bool {
        self.key == other.key && self.chat == other.chat && self.line == other.line && (self.line.is_some() || self.back == other.back)
    }
}

/// The lines of one section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    key: String,
    /// The part of this chat, when it is not for all of them.
    chat: Option<i64>,
    /// The section came with them.
    made: bool,
    pub added: Vec<String>,
    /// What stood there instead.
    pub gone: Vec<String>,
}

impl Saved {
    /// The file that the user finds it in. The log alone is not worth a word.
    pub fn file(&self) -> &'static str {
        if self.parts.iter().all(|part| in_context(&part.key)) { CONTEXT } else { FILE }
    }
}

impl Part {
    pub fn title(&self) -> &'static str {
        let old = || BEFORE.iter().find(|(key, _)| *key == self.key).map_or("", |(_, title)| title);
        if self.chat.is_some() { "This chat" } else { SECTIONS.iter().find(|s| s.key == self.key).map_or_else(old, |s| s.title) }
    }
}

/// A finished task that waits to be written to `project.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub when: String,
    pub agent: String,
    pub asked: String,
    pub outcome: String,
    pub notes: Notes,
    pub chat: i64,
    pub title: String,
    /// The message of the user that began the task.
    pub message: Option<i64>,
}

/// Tells whether a line names one of these files.
fn about(files: &[String], others: &[String]) -> impl Fn(&str) -> bool {
    let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let names: Vec<String> = files.iter().map(|path| path.to_lowercase())
        // The name alone is enough, unless one of the other files has the same.
        .chain(files.iter().map(|path| last(path)).filter(|name| !others.iter().any(|path| last(path) == *name))).collect();
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
    move |line| {
        let line = line.replace('\\', "/").to_lowercase();
        names.iter().any(|name| line.match_indices(name.as_str()).any(|(at, _)| !part(line[..at].chars().next_back()) && !part(line[at + name.len()..].chars().next())))
    }
}

impl Entry {
    /// Of what an agent did in a copy only some files were `taken`. Parts it: what is true of the project, and what waits because
    /// it is about a file that was `left`. What the user decided is true in any case.
    pub fn part(mut self, taken: &[String], left: &[String]) -> (Self, Option<Self>) {
        if left.is_empty() {
            return (self, None);
        }
        let about_left = about(left, taken);
        let mut rest = Self { notes: Notes { why: self.notes.why.clone(), ..Notes::default() }, ..self.clone() };
        let (from, to) = (&mut self.notes, &mut rest.notes);
        for (from, to) in [(&mut from.changes, &mut to.changes), (&mut from.worked, &mut to.worked), (&mut from.how, &mut to.how), (&mut from.chat.done, &mut to.chat.done)] {
            (*to, *from) = std::mem::take(from).into_iter().partition(|line| about_left(line));
        }
        (to.facts, from.facts) = std::mem::take(&mut from.facts).into_iter().partition(|(name, value)| about_left(name) || about_left(value));
        if !from.state.is_empty() {
            to.state = std::mem::replace(&mut from.state, format!("The agent worked in a copy. Of its files the user took only: {}", taken.join(", ")));
        }
        let waits = rest.notes != Notes { why: rest.notes.why.clone(), ..Notes::default() };
        (self, waits.then_some(rest))
    }

    pub fn write(&self, project: &Path) -> Result<Saved, Trouble> {
        let Self { when, agent, asked, outcome, notes, chat, title, message } = self;
        let saved = record(project, &Task { when, agent, asked, outcome, chat: *chat, title }, notes)?;
        Ok(Saved { message: *message, ..saved })
    }
}

/// Only a folder that the user chose is written to. Without one, a path would mean wherever this program was started.
pub(crate) fn chosen(project: &Path) -> Result<(), Trouble> {
    let none = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "no project folder was chosen");
    at("write into the project", project, if project.is_absolute() { Ok(()) } else { Err(none()) })
}

/// Added to each agent's instructions. It is the same for every project and chat, so agents can keep it ready.
pub const BRIEF: &str = "\
You work in Vriksh, where several AI agents share one project and its memory. project.md holds what every agent must \
know: the next agent gets all of it. context.md holds the rest. Vriksh writes both from the block below. Never edit \
them: if the user asks you to, use the block and say that Vriksh saves it.\n\
Most replies need no block: never for a plain question, an explanation or reading. End your reply with it when you changed \
project files, or with \"why\": \"decision\" (the user decided, corrected, forbade, allowed, turned down or wished \
something, or the tasks changed), \"learned\" (the next agent must know it) or \"asked\" (to save). Only what is new. One \
point a line, in the fewest words that keep names, numbers and reasons, no secrets. Leave out empty parts. Vriksh hides it \
from the user.\n\
```vriksh-notes\n\
{\"why\": \"\", \"chat\": {\"objective\": \"\", \"decisions\": [], \"corrections\": [], \"rejected\": [], \"todo\": [], \"done\": []}, \
\"state\": \"\", \"objective\": \"\", \"instructions\": [], \"limits\": [], \"decisions\": [], \"corrections\": [], \"rejected\": [], \
\"later\": [], \"errors\": [], \"good\": [], \"facts\": {\"name\": \"value\"}, \"how\": [], \"changes\": [], \"worked\": [], \
\"outdated\": []}\n\
```\n\
chat: what matters only for this chat's task. todo and done: its open tasks, and how the lines begin that are finished. \
Everything else is for the whole project. state: where this chat's work stands, two sentences at most. objective: only the \
first one, or a new one. instructions: every lasting wish, also said in passing (\"at least 3 of each\"). limits: what is \
forbidden or allowed; none replaces asking for approval. rejected: what and why. later: wanted, but not now. errors: what \
went wrong and what fixed it, or \"not fixed\". good: what the user praised. facts: links, versions, exact values; the same \
name changes one. how: how a part works now. outdated: how lines begin that are no longer true, always when a new line \
replaces one. Two lines that disagree: the lower one counts, and the upper one goes there.\n\
When the user likes a result, add \"recipe\": {\"title\": \"\", \"goal\": \"\", \"sample\": [files used], \"settings\": \
[exact final values], \"steps\": [], \"style\": [], \"rejected\": [what and why]}. A changed recipe keeps its title.";

/// Added to a message that may hold a lasting wish, because agents tend to miss one that is said in passing.
pub const WISH: &str = "\n\n[Vriksh: if the user's message states a lasting wish for the project, add it to instructions in the block.]";

/// Added to the next message when the last turn left no notes that could be saved.
pub const NOTES_AGAIN: &str = "\n\n[Vriksh: no notes of the last turn here could be saved, because it was cut off or its block was no valid JSON. If the user decided, \
    corrected or wished something in it, or files were changed, put that into the block of this reply too.]";

/// In `context.md` after a move, until an agent has put the rules of the moved text back into `project.md`.
const UNSORTED: &str = "<!-- vriksh-unsorted -->";

/// What to ask of an agent as long as rules may lie in a moved text, where no agent is sure to see them.
pub fn unsorted(project: &Path) -> Option<String> {
    chosen(project).ok()?;
    let file = context_file(project);
    legible(&file).ok().flatten().filter(|text| text.contains(UNSORTED))?;
    Some(format!(
        "\n\n[Vriksh: long text was moved from project.md to \"Earlier text\" in {}. Read that section first. Then, in the block of this reply, put each rule, \
        decision and open task there that still holds and is not in project.md yet into limits, instructions, decisions or later, one short line each, \
        and add \"sorted\": true. Leave out what is finished or out of date. Tell the user in one line, and do their request as usual.]",
        name_in(project, &file)
    ))
}

fn name_in(project: &Path, file: &Path) -> String {
    file.strip_prefix(project).unwrap_or(file).display().to_string().replace('\\', "/")
}

/// Whether the user's words sound like a rule and not only like a task.
pub fn may_be_wish(text: &str) -> bool {
    const SIGNS: [&str; 20] = [
        "always", "never", "from now on", "at least", "at most", "only use", "use only", "only real", "every time", "each time", "no need to", "dont ask", "don't ask", "do not ask",
        "dont use", "don't use", "do not use", "i want all", "i prefer", "remember",
    ];
    let text = text.to_lowercase().replace('\u{2019}', "'");
    SIGNS.iter().any(|sign| text.match_indices(sign).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric) && !text[at + sign.len()..].starts_with(char::is_alphanumeric)))
}

/// More than this of `project.md` in one handover is worth a word to the user, in bytes: about 4,000 tokens.
pub const MUCH: usize = 14_000;
/// Text of the user's own in `project.md` goes along up to this length.
const MOST_OWN: usize = 3_000;

/// So many errors go along at the start of a conversation.
const MOST_FAILED: usize = 12;

/// What an agent gets once, in front of the first message of a conversation: the project, and all of `project.md` but
/// the parts of other chats. `context.md` is only named here.
pub fn opening(name: &str, primary: &str, others: &[&str], chat: i64) -> String {
    let mut said = format!("<project>\n{}. Work in {primary}.", name.trim_end_matches('.'));
    if !others.is_empty() {
        said.push_str(&format!(" Other folders: {}. Open those only when the user asks.", others.join("; ")));
    }
    let primary = Path::new(primary);
    let (pages, unread) = Pages::to_tell(primary);
    for trouble in &unread {
        said.push_str(&format!("\n{trouble} Its rules are missing here. Say so to the user before you change anything."));
    }
    said.push_str(&handed(&pages, chat, &page_name(primary)));
    let there: Vec<&str> = SECTIONS[FIRST_OF_CONTEXT..].iter().filter(|s| !body(&pages.context, s.key).is_empty()).map(|s| s.title).collect();
    if !there.is_empty() {
        let file = name_in(primary, &context_file(primary));
        said.push_str(&format!("\nMore is in {file}, to open only when a task needs it: {}.", there.join(", ")));
    }
    if home(primary) != primary && primary.join(FILE).is_file() {
        said.push_str("\nThe project.md there is the user's own.");
    }
    said.push_str("\n</project>");
    said
}

/// The user's rules and wishes for this project.
pub(crate) fn rules(page: &str) -> String {
    ["instructions", "preferences", "limits"].map(|key| body(page, key)).join("\n")
}

/// All of the page, because an agent that knows only a part of it does the wrong thing. Only of the errors the older
/// ones are left out: they come when they fit a message.
fn handed(pages: &Pages, chat: i64, name: &str) -> String {
    let page = &pages.project;
    let mut said = String::new();
    let own = own_text(page);
    if own.len() > MOST_OWN {
        said.push_str(&format!("\nNot sent, because it is long: {} line(s) in {name} that are not from Vriksh. Open it when a task may touch them.", lines_in(&own)));
    } else if !own.is_empty() {
        said.push_str(&format!("\n{OWN} in {name}:\n{own}"));
    }
    for section in SECTIONS[..FIRST_OF_CONTEXT].iter().filter(|s| s.key != "chats") {
        let text = body(page, section.key);
        let lines: Vec<&str> = text.lines().filter(|line| !line.starts_with(OLDER)).collect();
        if section.key == "failed" && lines.len() > MOST_FAILED {
            said.push_str(&format!("\n{} (the newest {MOST_FAILED} of {}):\n{}", section.title, lines.len(), lines[..MOST_FAILED].join("\n")));
        } else if !text.is_empty() {
            said.push_str(&format!("\n{}:\n{text}", section.title));
        }
    }
    let lines = chat_lines(page, chat);
    if !lines.is_empty() {
        said.push_str(&format!("\nThis chat:\n{}", lines.join("\n")));
    }
    let chats = body(page, "chats");
    let others: Vec<&str> = chats.lines().filter_map(chat_head).filter(|(id, _)| *id != chat).map(|(_, title)| title).take(8).collect();
    if !others.is_empty() {
        said.push_str(&format!("\nOther chats have their own parts there: {}.", others.join("; ")));
    }
    said
}

/// What an agent that helps has to keep to in this project: the user's own text, rules, restrictions and corrections.
/// Empty if there are none.
pub fn for_helper(project: &Path) -> String {
    if chosen(project).is_err() {
        return String::new();
    }
    let (pages, unread) = Pages::to_tell(project);
    let mut said: Vec<String> = unread.iter().map(|trouble| format!("{trouble} Its rules are missing here. Say so in your answer.")).collect();
    let own = own_text(&pages.project);
    if own.len() > MOST_OWN {
        said.push(format!("Not sent, because it is long: {} line(s) in {} that are not from Vriksh. Open it before you change files.", lines_in(&own), page_name(project)));
    } else if !own.is_empty() {
        said.push(format!("{OWN}:\n{own}"));
    }
    for section in SECTIONS.iter().filter(|s| matches!(s.key, "instructions" | "limits" | "corrections")) {
        let text = body(&pages.project, section.key);
        if !text.is_empty() {
            said.push(format!("{}:\n{text}", section.title));
        }
    }
    if said.is_empty() { String::new() } else { format!("<project>\nThe user's rules here. Keep to them. Two lines that disagree: the lower one counts.\n{}\n</project>", said.join("\n")) }
}

const OWN: &str = "Written by the user";
const ABOUT_ME: &str = "The user's rules for all projects";

/// The lines of the memory that an agent was given, so that it is told later only what changed. Each has the title of
/// its section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told(Vec<(String, String)>);

impl Told {
    /// What an agent would be given now, without the part of its own chat, which it wrote itself. `about` is
    /// `about-me.md`. `None` if a file cannot be read, because that says nothing about its lines.
    pub fn now(project: &Path, about: Option<Vec<String>>) -> Option<Self> {
        let mut lines: Vec<(String, String)> = about?.into_iter().map(|line| (ABOUT_ME.to_owned(), line)).collect();
        if chosen(project).is_ok() {
            let (pages, unread) = Pages::to_tell(project);
            if !unread.is_empty() {
                return None;
            }
            let own = own_text(&pages.project);
            if own.len() <= MOST_OWN {
                lines.extend(own.lines().map(|line| (OWN.to_owned(), line.to_owned())));
            }
            for section in SECTIONS[..FIRST_OF_CONTEXT].iter().filter(|s| s.key != "chats") {
                lines.extend(body(&pages.project, section.key).lines().map(|line| (section.title.to_owned(), line.to_owned())));
            }
        }
        lines.retain_mut(|(_, line)| {
            *line = line.trim().to_owned();
            !line.is_empty() && !line.starts_with(OLDER)
        });
        Some(Self(lines))
    }

    fn has(&self, line: &str) -> bool {
        self.0.iter().any(|(_, known)| known == line)
    }

    /// The agent wrote these itself, so it knows them.
    pub fn wrote(&mut self, saved: &Saved) {
        for part in saved.parts.iter().filter(|part| part.chat.is_none() && !in_context(&part.key)) {
            self.0.retain(|(_, line)| !part.gone.contains(line));
            self.0.extend(part.added.iter().map(|line| (part.title().to_owned(), line.trim().to_owned())));
        }
    }

    /// The same for `about-me.md`.
    pub fn wrote_about(&mut self, lines: &[&str]) {
        self.0.extend(lines.iter().map(|line| (ABOUT_ME.to_owned(), line.trim().to_owned())));
    }

    /// What changed until `now`, in the words for an agent. Empty if nothing did.
    pub fn news(&self, now: &Self, project: &Path) -> String {
        let mut said = String::new();
        let mut title = "";
        for (section, line) in now.0.iter().filter(|(_, line)| !self.has(line)) {
            if section != title {
                said.push_str(&format!("\n{section}:"));
                title = section;
            }
            said.push_str(&format!("\n{line}"));
        }
        // A line that only moved still holds. Of errors, recipes and later tasks the old ones make room without being wrong.
        let pages = if chosen(project).is_ok() { Pages::to_tell(project).0 } else { Pages::default() };
        let moved = body(&pages.context, "old");
        let compacted = body(&pages.context, "compacted");
        let makes_room = |section: &str| SECTIONS.iter().any(|s| s.title == section && matches!(s.key, "failed" | "recipes" | "later"));
        let gone: Vec<&str> = self.0.iter()
            // A page that is not there, as in another branch of Git, takes nothing back.
            .filter(|(section, _)| section == ABOUT_ME || !pages.project.trim().is_empty())
            .filter(|(section, line)| !makes_room(section) && !now.has(line) && !pages.project.contains(line.as_str())
                && !moved.contains(line.as_str()) && !compacted.lines().any(|old| old == line))
            .map(|(_, line)| line.as_str()).collect();
        if !gone.is_empty() {
            said.push_str(&format!("\nNo longer holds:\n{}", gone.join("\n")));
        }
        if said.is_empty() { said } else { format!("[Vriksh: the memory changed since your last message, in another chat or by the user. This counts from now on, also against what was said here before.{said}]") }
    }
}

/// Why the user should look at `project.md`: it costs much each time an agent begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooLong {
    /// So many lines that are not from Vriksh are not even sent.
    Own(usize),
    /// About so many tokens are sent.
    Sent(usize),
}

pub fn too_long(project: &Path, chat: i64) -> Option<TooLong> {
    let pages = Pages::to_tell(project).0;
    let own = own_text(&pages.project);
    if own.len() > MOST_OWN {
        return Some(TooLong::Own(lines_in(&own)));
    }
    let sent = handed(&pages, chat, FILE).len();
    (sent > MUCH).then_some(TooLong::Sent(sent * 2 / 7))
}

/// So much of each file with older lines is looked at, in bytes. The newest are at its top.
const MOST_OLDER: usize = 200_000;

/// The older lines of a section, which went out of the pages.
fn older(project: &Path, key: &str) -> Vec<String> {
    let text = fs::read_to_string(project.join(folder_name(project)).join(format!("{key}-archive.md"))).unwrap_or_default();
    text[..text.floor_char_boundary(MOST_OLDER)].lines().filter(|line| line.starts_with("- ") && !line.starts_with("- No longer: ")).map(str::to_owned).collect()
}

/// What an agent does not get at the start: the parts of `context.md`, older lines and older errors. For choosing those that fit a task.
pub fn context_pieces(project: &Path) -> Vec<Piece> {
    let pages = Pages::to_tell(project).0;
    // What no longer holds would only mislead, and the log repeats what the user asked. The newest stand first in a list, and the last of equals is chosen.
    let errors: Vec<String> = body(&pages.project, "failed").lines().filter(|l| !l.starts_with(OLDER)).skip(MOST_FAILED).map(str::to_owned).collect();
    let failed = SECTIONS.iter().find(|s| s.key == "failed").map_or("", |s| s.title);
    let errors = errors.into_iter().rev().map(|text| Piece { place: failed.into(), text, weight: 1.0 });
    let gone = SECTIONS.iter().filter(|s| s.key != "log" && KEPT.iter().any(|(key, _)| *key == s.key)).flat_map(|section| {
        let weight = if section.key == "done" { 0.5 } else { 0.9 };
        older(project, section.key).into_iter().rev().map(move |text| Piece { place: format!("{}, older", section.title), text, weight })
    });
    let now = SECTIONS[FIRST_OF_CONTEXT..].iter().filter(|s| s.key != "log").flat_map(|section| {
        let text = body(&pages.context, section.key);
        let mut parts = if section.key == "old" { relevant::split(&text) } else { text.lines().filter(|l| !l.starts_with(OLDER) && !l.starts_with("- No longer: ")).map(str::to_owned).collect() };
        if section.key != "old" {
            parts.reverse();
        }
        parts.into_iter().map(|text| Piece { place: section.title.into(), text, weight: if section.key == "done" { 0.6 } else { 1.0 } }).collect::<Vec<_>>()
    });
    gone.chain(errors).chain(now).collect()
}

/// The open tasks of a chat, to look for when a message says nearly nothing.
pub fn open_tasks(project: &Path, chat: i64) -> String {
    let page = Pages::to_tell(project).0.project;
    chat_lines(&page, chat).into_iter().filter(|line| line.starts_with("- To do: ") || line.starts_with("- Now (")).collect::<Vec<_>>().join("\n")
}

fn recipe_title(line: &str) -> Option<&str> {
    line.strip_prefix("- [")?.split_once("](").map(|(title, _)| title)
}

fn recipe_file(line: &str) -> Option<&str> {
    line.split_once("](")?.1.split_once(')')?.0.rsplit('/').next()
}

/// A line without the mark that says which chat it is from.
pub fn readable(line: &str) -> &str {
    line.split_once(" <!-- chat ").map_or(line, |(text, _)| text)
}

/// As many whole lines as there is room for. The newest are at the bottom of a list, and at the top of anything else.
pub(crate) fn fitting(text: &str, most: usize, newest_last: bool, cut: &str) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let room = most.saturating_sub(cut.len() + 1);
    let mut lines: Vec<&str> = text.lines().collect();
    if newest_last {
        lines.reverse();
    }
    let mut size = 0;
    let mut kept: Vec<&str> = lines.iter().copied().take_while(|line| {
        size += line.len() + 1;
        size <= room
    }).collect();
    if kept.is_empty() {
        // One line that is longer than all the room: its beginning is better than nothing.
        kept.extend(lines.first().map(|line| &line[..line.floor_char_boundary(room)]));
    }
    if newest_last {
        kept.push(cut);
        kept.reverse();
    } else {
        kept.push(cut);
    }
    kept.join("\n")
}

/// Where a section begins, with its heading and the line that says what it is for.
fn beginning(page: &str, Section { key, title, .. }: &Section) -> Option<usize> {
    let (start, _) = find(page, key)?;
    let open = page[..start].rfind("<!--").unwrap_or(start);
    let mut before = page[..open].trim_end();
    if let Some((rest, last)) = before.rsplit_once('\n').filter(|(_, last)| last.starts_with('_') && last.ends_with('_')) {
        before = if last.is_empty() { before } else { rest.trim_end() };
    }
    Some(before.strip_suffix(&format!("## {title}")).unwrap_or(before).len())
}

/// Takes a whole section out.
fn cut(page: &mut String, section: &Section) {
    if let (Some(from), Some((_, end))) = (beginning(page, section), find(page, section.key)) {
        let close = page[end..].find("-->").map_or(page.len(), |at| end + at + 3);
        // No more empty lines than there were before the section came.
        let close = page.len() - page[close..].trim_start_matches('\n').len();
        page.replace_range(from..close, if page[..from].ends_with("\n\n") { "" } else { "\n" });
    }
}

/// What stands in an upgraded `project.md` outside the sections of Vriksh.
fn own_text(page: &str) -> String {
    let mut page = page.to_owned();
    SECTIONS.iter().for_each(|section| cut(&mut page, section));
    let page = page.trim();
    page.strip_prefix(HEAD.trim()).filter(|rest| rest.is_empty() || rest.starts_with(['\n', '\r'])).unwrap_or(page).trim().to_owned()
}

fn lines_in(text: &str) -> usize {
    text.lines().filter(|line| !line.trim().is_empty()).count()
}

/// Both files, as they are and as they will be.
#[derive(Debug, Clone, Default)]
struct Pages {
    project: String,
    context: String,
}

impl Pages {
    fn read(project: &Path) -> Result<Self, Trouble> {
        Ok(Self { project: text_of(&home(project).join(FILE))?.unwrap_or_default(), context: text_of(&context_file(project))?.unwrap_or_default() })
    }

    /// For telling an agent, never for writing back. One file that cannot be read does not hide the other.
    fn to_tell(project: &Path) -> (Self, Vec<Trouble>) {
        let mut unread = Vec::new();
        let mut text = |file: &Path| legible(file).unwrap_or_else(|trouble| {
            unread.push(trouble);
            None
        }).unwrap_or_default();
        let pages = Self { project: text(&home(project).join(FILE)), context: text(&context_file(project)) }.upgraded();
        (pages, unread)
    }

    fn of(&mut self, key: &str) -> &mut String {
        if in_context(key) { &mut self.context } else { &mut self.project }
    }

    /// The same in the sections of today. Pages from before `context.md` give it what does not have to be told each time.
    fn upgraded(mut self) -> Self {
        let page = &self.project;
        let old: Vec<(Section, String)> = BEFORE.iter().filter_map(|(key, title)| {
            let gone = in_context(key) || matches!(*key, "preferences" | "state");
            let was = section(key, title, "");
            let there = beginning(page, &was)?;
            (gone || page[there..].trim_start().starts_with(&format!("## {title}"))).then(|| (was, body(page, key)))
        }).collect();
        for (section, _) in &old {
            cut(&mut self.project, section);
        }
        for (Section { key, .. }, text) in old {
            // The way to older lines moves along with the lists that have some.
            let to = match key {
                "preferences" => "instructions",
                "state" => {
                    self.take_states(&text);
                    continue;
                }
                key => key,
            };
            if text.is_empty() {
                continue;
            }
            let page = self.of(to);
            if page.is_empty() {
                page.push_str(CONTEXT_HEAD);
            }
            ensure(page, to);
            let now = body(page, to);
            set(page, to, &if now.is_empty() { text } else { format!("{now}\n{text}") });
        }
        self
    }

    /// Each chat had one line about where its work stands.
    fn take_states(&mut self, text: &str) {
        for line in text.lines().rev().filter(|line| !line.trim().is_empty()) {
            let of_chat = line.rsplit_once(" <!-- chat ").and_then(|(said, id)| {
                let (title, rest) = said.strip_prefix("- **")?.split_once("** (")?;
                Some((id.strip_suffix(" -->")?.parse::<i64>().ok()?, title, format!("- Now ({rest}")))
            });
            if let Some((id, title, now)) = of_chat {
                set_chat(&mut self.project, id, title, &[now]);
            } else {
                if self.context.is_empty() {
                    self.context.push_str(CONTEXT_HEAD);
                }
                let line = readable(line).trim_start_matches("- ").to_owned();
                add_to(&mut self.context, "done", &[line], End::Top);
            }
        }
    }
}

/// Every line with words of the old page is in one of the new ones. If not, nothing is written.
fn nothing_lost(old: &str, new: &Pages) -> bool {
    let all: std::collections::HashSet<&str> = new.project.lines().chain(new.context.lines()).map(str::trim).collect();
    old.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("<!--")).all(|line| {
        let head = |title: &str| line == format!("## {title}");
        let about = line.starts_with('_') && line.ends_with('_');
        let said = readable(line).trim_start_matches("- ");
        let said = said.strip_prefix("**").and_then(|s| s.split_once("** (")).map_or(said, |(_, rest)| rest);
        all.contains(line) || about || BEFORE.iter().any(|(_, title)| head(title)) || new.project.contains(said) || new.context.contains(said)
    })
}

fn text_of(path: &Path) -> Result<Option<String>, Trouble> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Trouble::reading(path, error)),
    }
}

/// A text as well as it can be read, also when some letters are not UTF-8. Only for reading: written back, it would
/// change what the user has.
pub(crate) fn legible(path: &Path) -> Result<Option<String>, Trouble> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(decoded(&bytes))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Trouble::reading(path, error)),
    }
}

fn decoded(bytes: &[u8]) -> String {
    let wide = |to: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].as_chunks::<2>().0.iter().map(|two| to(*two)).collect::<Vec<_>>());
    match bytes {
        // Notepad calls these "UTF-16 LE" and "UTF-16 BE".
        [0xff, 0xfe, ..] => return wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        // What Notepad calls "ANSI".
        text.extend(chunk.invalid().iter().map(|byte| match byte {
            0x80 => '\u{20ac}',
            0x85 => '\u{2026}',
            0x91 | 0x92 => '\'',
            0x93 | 0x94 => '"',
            0x96 | 0x97 => '-',
            0x81..=0x9f => char::REPLACEMENT_CHARACTER,
            byte => char::from(*byte),
        }));
    }
    text
}

/// Why the rules of this project cannot be read at all, so that no agent begins without them unnoticed.
pub fn unreadable(project: &Path) -> Option<String> {
    chosen(project).ok()?;
    let unread = Pages::to_tell(project).1;
    (!unread.is_empty()).then(|| unread.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n\n"))
}

/// Where `context.md` is: beside `project.md`, or in the app's own folder if the user has a file of that name.
pub fn context_file(project: &Path) -> PathBuf {
    let beside = home(project).join(CONTEXT);
    let theirs = legible(&beside).ok().flatten().is_some_and(|text| !text.trim().is_empty() && !text.contains("<!-- vriksh:"));
    if theirs { project.join(folder_name(project)).join(CONTEXT) } else { beside }
}

/// Moves what stands outside the sections of Vriksh to `context.md`, word for word. A copy of both stays, and
/// [`undo`] brings them back. Returns how many lines moved.
pub fn move_own_text(project: &Path) -> Result<usize, Trouble> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    chosen(project)?;
    let old = Pages::read(project)?;
    let mut new = old.clone().upgraded();
    let own = own_text(&new.project);
    if own.is_empty() {
        return Ok(0);
    }
    let mut page = HEAD.to_owned();
    for section in &SECTIONS[..FIRST_OF_CONTEXT] {
        let text = body(&new.project, section.key);
        if !text.is_empty() {
            ensure(&mut page, section.key);
            set(&mut page, section.key, &text);
        }
    }
    new.project = page;
    if new.context.is_empty() {
        new.context.push_str(CONTEXT_HEAD);
    }
    ensure(&mut new.context, "old");
    let before = body(&new.context, "old");
    set(&mut new.context, "old", &if before.is_empty() { own.clone() } else { format!("{own}\n\n{before}") });
    // Text that speaks about the markers themselves could end a section too early.
    if !nothing_lost(&old.project, &new) || !body(&new.context, "old").starts_with(&own) {
        return Err(lost(project));
    }
    if !new.context.contains(UNSORTED) {
        new.context.push_str(&format!("\n{UNSORTED}\n"));
    }
    keep_copy(project, &old)?;
    write_context(project, &new.context)?;
    replace(&home(project).join(FILE), &new.project)?;
    Ok(lines_in(&own))
}

fn lost(project: &Path) -> Trouble {
    Trouble::new("rearrange", &home(project).join(FILE), io::Error::new(io::ErrorKind::InvalidData, "a line would have been lost, so nothing was changed"))
}

fn write_context(project: &Path, text: &str) -> Result<(), Trouble> {
    let file = context_file(project);
    if file.parent() != Some(project) {
        private_folder(project)?;
    }
    replace(&file, text)
}

/// How the notes begin. An agent that goes on with an old conversation may still write the old name.
pub const FENCES: [&str; 2] = ["```vriksh-notes", "```combiagent-notes"];
/// Some models write a tag in place of the backticks that they were asked for.
pub const TAG: &str = "<vriksh-notes>";
const TAG_END: &str = "</vriksh-notes>";
/// Or a comment of HTML.
pub const COMMENT: &str = "<!-- vriksh-notes";
const COMMENT_END: &str = "-->";

/// Where the notes begin, and where their text does. A tag or a comment counts only as a block of its own, because a reply can also be about it.
fn notes_at(reply: &str) -> Option<(usize, usize)> {
    let fence = FENCES.iter().filter_map(|fence| reply.rfind(fence).map(|at| (at, at + fence.len()))).max();
    let own = |mark: &'static str| {
        let block = |(at, _): &(usize, &str)| {
            let after = reply[at + mark.len()..].trim_start();
            (*at == 0 || reply[..*at].ends_with('\n')) && (after.is_empty() || after.starts_with(['{', '`']))
        };
        reply.rmatch_indices(mark).find(block).map(|(at, _)| (at, at + mark.len()))
    };
    let tag = own(TAG).max(own(COMMENT));
    // Backticks inside of the tag belong to it.
    match (fence, tag) {
        (Some(fence), Some(tag)) if fence.0 > tag.0 && reply[tag.1..fence.0].trim().is_empty() => Some((tag.0, fence.1)),
        _ => fence.max(tag),
    }
}

/// The name of the app's own folder in this project. A project that has one with the old name keeps it.
pub fn folder_name(project: &Path) -> &'static str {
    if project.join(OLD_FOLDER).is_dir() { OLD_FOLDER } else { FOLDER }
}

/// Where the page of this project is: beside its files, or in the app's own folder if the user wants it apart.
pub fn home(project: &Path) -> PathBuf {
    let own = project.join(folder_name(project));
    if own.join(FILE).is_file() { own } else { project.to_owned() }
}

/// The page as seen from the project.
fn page_name(project: &Path) -> String {
    if home(project) == project { FILE.into() } else { format!("{}/{FILE}", folder_name(project)) }
}

/// Whether this folder has a `project.md` that Vriksh did not make and has not added to.
pub fn is_the_users(project: &Path) -> bool {
    let part = |page: &str| SECTIONS.iter().map(|s| s.key).chain(BEFORE.map(|(key, _)| key)).any(|key| find(page, key).is_some());
    home(project) == project && legible(&project.join(FILE)).ok().flatten().is_some_and(|page| !page.trim().is_empty() && !part(&page))
}

/// From now on the page is in the app's own folder, and the user's `project.md` is left alone.
pub fn keep_apart(project: &Path) -> Result<(), Trouble> {
    let file = private_folder(project)?.join(FILE);
    if file.is_file() { Ok(()) } else { replace(&file, HEAD) }
}

const HEAD: &str = "# Project memory\n";
const CONTEXT_HEAD: &str = "# Project context\n";

/// Splits a reply into what the user should see and the notes for `project.md`. A block that is no proper JSON is
/// hidden too, see [`broken_notes`].
pub fn split_notes(reply: &str) -> (String, Option<Notes>) {
    let Some((start, from)) = notes_at(reply) else { return (reply.to_owned(), None) };
    let shown = reply[..start].trim_end().to_owned();
    let body = &reply[from..];
    let close = match &reply[start..] {
        block if block.starts_with(TAG) => TAG_END,
        block if block.starts_with(COMMENT) => COMMENT_END,
        _ => "```",
    };
    // While the reply is still arriving, the block has no end yet: hide it, and save nothing.
    let Some(end) = body.rfind(close) else { return (shown, None) };
    let after = body[end + close.len()..].trim();
    let shown = if after.is_empty() { shown } else { format!("{shown}\n\n{after}") };
    let json = body[..end].trim();
    let json = if close != "```" { json.trim_start_matches("```json").trim_matches('`').trim() } else { json };
    let Some(value) = serde_json::from_str::<Value>(json).or_else(|_| serde_json::from_str(&mended(json))).ok().filter(Value::is_object) else { return (shown, None) };
    // Agents sometimes give one text where a list was asked for.
    let list_in = |value: &Value, key: &str| -> Vec<String> {
        let one = std::slice::from_ref(&value[key]);
        let items = value[key].as_array().map_or(one, Vec::as_slice).iter();
        items.filter_map(Value::as_str).map(one_line).filter(|item| !item.is_empty()).collect()
    };
    let list = |key: &str| list_in(&value, key);
    let word = |value: &Value| one_line(value.as_str().unwrap_or_default());
    let chat = &value["chat"];
    let notes = Notes {
        why: one_line(value["why"].as_str().unwrap_or_default()).to_lowercase(),
        chat: ChatNotes {
            objective: word(&chat["objective"]),
            decisions: list_in(chat, "decisions"),
            corrections: list_in(chat, "corrections"),
            rejected: list_in(chat, "rejected"),
            todo: list_in(chat, "todo"),
            done: list_in(chat, "done"),
        },
        objective: word(&value["objective"]),
        limits: list("limits"),
        decisions: list("decisions"),
        corrections: list("corrections"),
        rejected: list("rejected"),
        later: list("later"),
        good: list("good"),
        how: list("how"),
        instructions: list("instructions"),
        preferences: list("preferences"),
        facts: read_facts(&value["facts"]),
        state: one_line(value["state"].as_str().unwrap_or_default()),
        changes: list("changes"),
        worked: list("worked"),
        // An old conversation still says it with the old word.
        failed: [list("errors"), list("failed")].concat(),
        outdated: list("outdated"),
        sorted: value["sorted"] == true,
        recipe: read_recipe(&value["recipe"]),
        summary: one_line(value["summary"].as_str().unwrap_or_default()),
        elsewhere: list("elsewhere"),
        about_me: list("about_me"),
    };
    (shown, Some(notes))
}

/// What agents most often get wrong in JSON: words around it, a comma after the last item, and text with real line breaks.
fn mended(json: &str) -> String {
    let inside = json.find('{').zip(json.rfind('}')).filter(|(from, to)| from < to).map_or("", |(from, to)| &json[from..=to]);
    let (mut out, mut quoted, mut escaped) = (String::with_capacity(inside.len()), false, false);
    for c in inside.chars() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            out.push(if c.is_control() { ' ' } else { c });
            continue;
        }
        if matches!(c, '}' | ']') && out.trim_end().ends_with(',') {
            out.truncate(out.trim_end().len() - 1);
        }
        quoted = c == '"';
        out.push(c);
    }
    out
}

/// Whether a whole reply has a notes block that cannot be read, so that nothing of it was saved.
pub fn broken_notes(reply: &str) -> bool {
    notes_at(reply).is_some() && split_notes(reply).1.is_none()
}

/// Names and values, also when an agent writes a list of "name: value".
fn read_facts(value: &Value) -> Vec<(String, String)> {
    let one = |name: &str, value: &str| Some((one_line(name), one_line(value))).filter(|(name, value)| !name.is_empty() && !value.is_empty());
    if let Some(all) = value.as_object() {
        let text = |value: &Value| match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(on) => if *on { "yes" } else { "no" }.to_owned(),
            _ => String::new(),
        };
        return all.iter().filter_map(|(name, value)| one(name, &text(value))).collect();
    }
    let lines = value.as_array().into_iter().flatten().filter_map(Value::as_str);
    lines.filter_map(|line| line.split_once(": ")).filter_map(|(name, value)| one(name, value)).collect()
}

fn read_recipe(value: &Value) -> Option<Recipe> {
    let word = |key: &str| one_line(value[key].as_str().unwrap_or_default());
    // Agents sometimes give one text where a list was asked for.
    let list = |key: &str| -> Vec<String> {
        let one = std::slice::from_ref(&value[key]);
        let items = value[key].as_array().map_or(one, Vec::as_slice);
        items.iter().filter_map(Value::as_str).map(one_line).filter(|item| !item.is_empty()).collect()
    };
    let recipe = Recipe {
        title: word("title"),
        goal: word("goal"),
        sample: list("sample"),
        settings: list("settings"),
        steps: list("steps"),
        style: list("style"),
        rejected: list("rejected"),
    };
    (!recipe.title.is_empty() || !recipe.goal.is_empty()).then_some(recipe)
}

/// Writes the recipe to a file of its own and returns the file's name.
fn save_recipe(project: &Path, task: &Task, recipe: &Recipe) -> Result<String, Trouble> {
    let title = first_line(if recipe.title.is_empty() { &recipe.goal } else { &recipe.title }, 80);
    let mut text = format!("# {title}\n\nSaved {} · {}\n\n## Goal\n\n{}\n", task.when, task.agent, recipe.goal);
    let parts = [
        ("Sample or reference", &recipe.sample),
        ("Final settings", &recipe.settings),
        ("Steps", &recipe.steps),
        ("Style", &recipe.style),
        ("Turned down, and why", &recipe.rejected),
    ];
    for (heading, items) in parts {
        text.push_str(&format!("\n## {heading}\n\n"));
        for (at, item) in items.iter().enumerate() {
            let mark = if heading == "Steps" { format!("{}.", at + 1) } else { "-".to_owned() };
            text.push_str(&format!("{mark} {item}\n"));
        }
        if items.is_empty() {
            text.push_str("Not noted.\n");
        }
    }
    let folder = home(project).join(RECIPES);
    at("make the folder", &folder, fs::create_dir_all(&folder))?;
    let base = file_name(&title);
    for number in 1.. {
        let name = if number == 1 { format!("{base}.md") } else { format!("{base}-{number}.md") };
        // Only a new file: a recipe of the same name is never written over.
        let path = folder.join(&name);
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                at("write", &path, io::Write::write_all(&mut file, text.as_bytes()))?;
                return Ok(name);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(Trouble::new("make", &path, error)),
        }
    }
    unreachable!()
}

fn file_name(title: &str) -> String {
    let words = title.to_lowercase();
    let words: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let name: String = words.join("-").chars().take(50).collect();
    // The word in front also keeps clear of names Windows reserves, such as "con".
    format!("recipe-{}", if name.is_empty() { "result" } else { name.trim_end_matches('-') })
}

/// Adds a finished task to the project's `project.md`, creating the file if needed. It can be tried
/// again after it failed.
pub fn record(project: &Path, task: &Task, notes: &Notes) -> Result<Saved, Trouble> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut recipe = None;
    let done = write_page(project, task, notes, &mut recipe);
    if let (Err(_), Some(name)) = (&done, recipe) {
        // The next try makes it again.
        let _ = fs::remove_file(home(project).join(RECIPES).join(name));
    }
    done
}

/// At most this many lines of one kind from one task, and this long.
const MOST_LINES: usize = 3;
const LONGEST: usize = 220;
/// A condition at the end of a rule can reverse its meaning.
fn rule(text: &str) -> String {
    tidy(&one_line(text), usize::MAX)
}
const LONGEST_FACT: usize = 200;
const LONG_VALUE: usize = 12;
const LONGEST_STATE: usize = 320;
/// All key facts together, in bytes: about 1,000 tokens.
const MOST_FACTS: usize = 3500;

/// Whole words only, without a secret and without what would end a section.
fn tidy(text: &str, most: usize) -> String {
    let text = crate::secrets::hide(&text.replace("<!--", "").replace("-->", ""));
    let text = text.trim();
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut said = String::new();
    for word in text.split(' ') {
        // An address is not cut, because half of one leads nowhere.
        if said.chars().count() + word.chars().count() > most && !(said.is_empty() || word.contains("://") && word.len() < 200) {
            break;
        }
        said.push_str(if said.is_empty() { "" } else { " " });
        said.push_str(word);
    }
    format!("{}\u{2026}", said.trim_end_matches([',', ';', ':', '.', '\u{2026}']))
}

/// The words of a line, for telling whether two say the same. The day in brackets does not count.
pub(crate) fn plain(line: &str) -> String {
    let line = readable(line).trim();
    let line = line.rsplit_once(" (").filter(|(_, day)| day.len() == 11 && day.starts_with("20") && day.ends_with(')')).map_or(line, |(text, _)| text);
    let words = line.to_lowercase();
    words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Puts new values into the key facts. Returns what came and what went. What there is no room for comes back as the third.
fn put_facts(page: &mut String, facts: &[(String, String)]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut added, mut gone, mut left) = (Vec::new(), Vec::new(), Vec::new());
    let now = body(page, "facts");
    let mut lines: Vec<String> = now.lines().map(str::to_owned).collect();
    let name_of = |line: &str| line.trim_start_matches("- ").split_once(": ").map(|(name, value)| (plain(name), value.trim().to_owned()));
    // A long value, such as an address, under another name is the same fact again. A short one, such as a port, need not be.
    let said = |lines: &[String], key: &str, value: &str| {
        let known: Vec<_> = lines.iter().filter_map(|line| name_of(line)).collect();
        match known.iter().find(|(name, _)| name == key) {
            Some((_, now)) => now == value,
            None => value.len() >= LONG_VALUE && known.iter().any(|(_, now)| now == value),
        }
    };
    for (name, value) in facts {
        let name = tidy(&name.replace(':', " "), 40);
        let (value, key) = (tidy(value, LONGEST_FACT), plain(&name));
        if key.is_empty() || value.is_empty() || said(&lines, &key, &value) {
            continue;
        }
        let line = format!("- {name}: {value}");
        if let Some(old) = lines.iter_mut().find(|l| name_of(l).is_some_and(|(known, _)| known == key)) {
            gone.push(std::mem::replace(old, line.clone()));
        } else if lines.iter().map(|l| l.len() + 1).sum::<usize>() + line.len() > MOST_FACTS {
            left.push(format!("{name}: {value}"));
            continue;
        } else if key == "goal" {
            lines.insert(0, line.clone());
        } else {
            lines.push(line.clone());
        }
        added.push(line);
    }
    if !added.is_empty() {
        ensure(page, "facts");
        set(page, "facts", &lines.join("\n"));
    }
    (added, gone, left)
}

/// The number and the title of a chat, in the line where its part begins.
fn chat_head(line: &str) -> Option<(i64, &str)> {
    let (title, id) = line.strip_prefix("### ")?.rsplit_once(" <!-- chat ")?;
    Some((id.trim_end().strip_suffix(" -->")?.parse().ok()?, title))
}

fn chat_lines(page: &str, chat: i64) -> Vec<String> {
    let all = body(page, "chats");
    let own = all.lines().skip_while(|line| chat_head(line).is_none_or(|(id, _)| id != chat)).skip(1).take_while(|line| chat_head(line).is_none());
    own.filter(|line| !line.trim().is_empty()).map(str::to_owned).collect()
}

/// Writes the part of one chat, which then stands first. Without a line it goes.
fn set_chat(page: &mut String, chat: i64, title: &str, lines: &[String]) {
    let all = body(page, "chats");
    let mut mine = false;
    let others: Vec<&str> = all.lines().filter(|line| {
        mine = chat_head(line).map_or(mine, |(id, _)| id == chat);
        !mine && !line.trim().is_empty()
    }).collect();
    let title = tidy(&title.replace('*', ""), 48);
    let title = if title.is_empty() { "Work" } else { &title };
    let mut now: Vec<String> = Vec::new();
    if !lines.is_empty() {
        now.push(format!("### {title} <!-- chat {chat} -->"));
        now.extend(lines.iter().cloned());
    }
    now.extend(others.iter().map(|line| (*line).to_owned()));
    ensure(page, "chats");
    set(page, "chats", &now.join("\n"));
}

/// What a line of a chat's part is, in the order in which they stand there.
const LABELS: [&str; 7] = ["Objective: ", "Objective now: ", "Decision: ", "Correction: ", "Rejected: ", "To do: ", "Now ("];

/// The words of such a line without what it is.
fn unlabelled(line: &str) -> &str {
    let line = line.trim_start_matches("- ");
    LABELS[..6].iter().find_map(|label| line.strip_prefix(label)).unwrap_or(line)
}

fn in_order(lines: &mut [String]) {
    lines.sort_by_key(|line| LABELS.iter().position(|label| line.get(2..).is_some_and(|line| line.starts_with(label))).unwrap_or(LABELS.len()));
}

/// Brings the part of this chat up to date. Returns what came and went there, and what is finished.
fn put_chat(page: &mut String, task: &Task, day: &str, notes: &Notes) -> (Part, Vec<String>) {
    let ChatNotes { objective, decisions, corrections, rejected, todo, done } = &notes.chat;
    let before = chat_lines(page, task.chat);
    let mut lines = before.clone();
    let mut finished = Vec::new();
    let one = |lines: &[String], start: &str, label: &str, both: bool| -> Option<usize> {
        let start = plain(start);
        let fits = |line: &String| {
            let words = plain(unlabelled(line));
            line.starts_with(&format!("- {label}")) && (words.starts_with(&start) || both && start.starts_with(&words))
        };
        let mut found = lines.iter().enumerate().filter(|(_, line)| fits(line)).map(|(at, _)| at);
        found.next().filter(|_| start.contains(' ') && found.next().is_none())
    };
    for start in done {
        let known = one(&lines, start, "To do: ", true).map(|at| lines.remove(at));
        finished.push(format!("Done: {}", known.as_deref().map_or(start.as_str(), unlabelled)));
    }
    for start in &notes.outdated {
        if let Some(at) = one(&lines, start, "", false).filter(|at| !lines[*at].starts_with("- Objective: ")) {
            finished.push(format!("No longer: {}", lines.remove(at).trim_start_matches("- ")));
        }
    }
    if !objective.is_empty() {
        let words = rule(objective);
        let first = lines.iter().any(|line| line.starts_with("- Objective: "));
        if !first {
            lines.push(format!("- Objective: {words}"));
        } else if !lines.iter().any(|line| line.starts_with("- Objective") && plain(unlabelled(line)) == plain(&words)) {
            lines.push(format!("- Objective now: {words}"));
        }
    }
    for (label, items) in [("Decision", decisions), ("Correction", corrections), ("Rejected", rejected), ("To do", todo)] {
        for item in items.iter().map(|item| rule(item)).filter(|item| !item.is_empty()) {
            if !lines.iter().any(|line| plain(unlabelled(line)) == plain(&item)) {
                lines.push(format!("- {label}: {item}"));
            }
        }
    }
    let state = tidy(&notes.state, LONGEST_STATE);
    // The same words again are nothing new, also on another day.
    let same = lines.iter().any(|line| line.starts_with("- Now (") && line.split_once("): ").is_some_and(|(_, known)| known == state));
    if !state.is_empty() && !same {
        lines.retain(|line| !line.starts_with("- Now ("));
        lines.push(format!("- Now ({day}): {state}"));
    }
    in_order(&mut lines);
    let new = |all: &[String], other: &[String]| all.iter().filter(|line| !other.contains(line)).cloned().collect::<Vec<_>>();
    let part = Part { key: "chats".into(), chat: Some(task.chat), made: find(page, "chats").is_none(), added: new(&lines, &before), gone: new(&before, &lines) };
    if !part.added.is_empty() || !part.gone.is_empty() {
        set_chat(page, task.chat, task.title, &lines);
    }
    (part, finished)
}

/// Takes out the one line of a section that begins with these words.
fn take_line(page: &mut String, key: &str, start: &str) -> Option<String> {
    let start = plain(start);
    let now = body(page, key);
    let mut fits = now.lines().filter(|line| plain(line).starts_with(&start));
    // Two that begin the same, or a single word, could mean the wrong one.
    let line = fits.next().filter(|_| start.contains(' ') && fits.next().is_none())?.to_owned();
    set(page, key, &now.lines().filter(|l| *l != line).collect::<Vec<_>>().join("\n"));
    Some(line)
}

fn write_page(project: &Path, task: &Task, notes: &Notes, recipe_file: &mut Option<String>) -> Result<Saved, Trouble> {
    chosen(project)?;
    let path = home(project).join(FILE);
    let there = text_of(&path)?;
    let old = Pages { project: there.clone().unwrap_or_default(), context: text_of(&context_file(project))?.unwrap_or_default() };
    let mut pages = old.clone().upgraded();
    if !nothing_lost(&old.project, &pages) {
        return Err(lost(project));
    }
    let mut saved = Saved { why: notes.why.clone(), made: there.is_none(), made_context: old.context.is_empty(), ..Saved::default() };
    if pages.project.is_empty() {
        pages.project.push_str(HEAD);
    }
    if pages.context.is_empty() {
        pages.context.push_str(CONTEXT_HEAD);
    }
    if notes.sorted {
        pages.context = pages.context.replace(UNSORTED, "");
    }
    let day = task.when.split(' ').next().unwrap_or_default();
    // What leaves project.md, and what is too long for it.
    let mut aside: Vec<String> = Vec::new();
    let mut away: Vec<(&str, Vec<String>)> = Vec::new();

    let (chat, finished) = put_chat(&mut pages.project, task, day, notes);
    aside.extend(finished);
    if !chat.added.is_empty() || !chat.gone.is_empty() {
        saved.parts.push(chat);
    }
    let made = find(&pages.project, "facts").is_none();
    let mut went: Vec<String> = notes.outdated.iter().filter_map(|start| take_line(&mut pages.project, "facts", start)).collect();
    let (came, replaced, mut no_room) = put_facts(&mut pages.project, &notes.facts);
    went.extend(replaced);
    if !came.is_empty() || !went.is_empty() {
        aside.extend(went.iter().map(|line| format!("No longer: {}", line.trim_start_matches("- "))));
        saved.parts.push(Part { key: "facts".into(), chat: None, made, added: came, gone: went });
    }
    // A choice that has no place among the facts is still kept.
    no_room.extend(notes.changes.iter().cloned());
    let first = body(&pages.project, "goal").is_empty();
    let objective = [notes.objective.clone()];
    let (goal, turn): (&[String], &[String]) = if first { (&objective, &[]) } else { (&[], &objective) };
    let same_goal = plain(&body(&pages.project, "goal")) == plain(&rule(&notes.objective));
    let wishes = [notes.instructions.clone(), notes.preferences.clone()].concat();
    let lists: [(&str, &[String], usize, End); 14] = [
        ("goal", goal, usize::MAX, End::Bottom),
        ("turns", if same_goal { &[] } else { turn }, usize::MAX, End::Bottom),
        ("instructions", &wishes, usize::MAX, End::Bottom),
        ("limits", &notes.limits, usize::MAX, End::Bottom),
        ("decisions", &notes.decisions, usize::MAX, End::Bottom),
        ("corrections", &notes.corrections, usize::MAX, End::Bottom),
        ("rejected", &notes.rejected, usize::MAX, End::Bottom),
        ("later", &notes.later, usize::MAX, End::Bottom),
        ("failed", &notes.failed, usize::MAX, End::Top),
        ("recipes", &notes.good, usize::MAX, End::Top),
        ("how", &notes.how, usize::MAX, End::Top),
        ("changes", &no_room, MOST_LINES + no_room.len() - notes.changes.len(), End::Top),
        ("worked", &notes.worked, MOST_LINES, End::Top),
        ("done", &[], 0, End::Top),
    ];
    // The user's own words only make room for newer ones.
    let theirs = |key: &str| matches!(key, "turns" | "instructions" | "limits" | "decisions" | "corrections" | "rejected");
    let newer = lists.iter().any(|(key, items, ..)| theirs(key) && !items.is_empty()) || !notes.chat.corrections.is_empty() || !notes.chat.decisions.is_empty();
    for (key, items, most, end) in lists.into_iter().filter(|list| list.0 != "done") {
        let known: Vec<String> = body(pages.of(key), key).lines().map(plain).collect();
        let mut new: Vec<String> = Vec::new();
        for (at, item) in items.iter().filter(|item| !item.trim().is_empty()).enumerate() {
            let short = if in_context(key) { tidy(item, LONGEST) } else { rule(item) };
            if known.contains(&plain(&short)) {
                continue;
            }
            if at >= most {
                aside.push(format!("Also: {short}"));
                continue;
            }
            new.push(short);
        }
        let may_go = key != "goal" && (!theirs(key) || newer);
        let page = pages.of(key);
        let made = find(page, key).is_none();
        let starts = notes.outdated.iter().chain(notes.chat.done.iter().filter(|_| key == "later"));
        let gone: Vec<String> = if may_go { starts.filter_map(|start| take_line(page, key, start)).collect() } else { Vec::new() };
        let dated = in_context(key) || matches!(key, "failed" | "recipes" | "turns");
        let new: Vec<String> = if dated { new.iter().map(|item| format!("{item} ({day})")).collect() } else { new };
        let added = add_to(page, key, &new, end);
        if !added.is_empty() || !gone.is_empty() {
            if in_context(key) {
                away.push((key, gone.clone()));
            } else {
                aside.extend(gone.iter().map(|line| format!("No longer: {}", line.trim_start_matches("- "))));
            }
            saved.parts.push(Part { key: key.to_owned(), chat: None, made, added, gone });
        }
    }
    let mut earlier_recipe = None;
    if let Some(recipe) = &notes.recipe {
        let recipe = recipe.tidied();
        let name = save_recipe(project, task, &recipe)?;
        *recipe_file = Some(name.clone());
        let title = if recipe.title.is_empty() { &recipe.goal } else { &recipe.title };
        let title = first_line(title, 80).replace(['[', ']'], "");
        let line = format!("[{title}]({RECIPES}/{name}): {} ({day})", first_line(&recipe.goal, 120));
        // The one with the same title is the one that was changed.
        let page = &mut pages.project;
        let made = find(page, "recipes").is_none();
        let now = body(page, "recipes");
        let before = now.lines().find(|line| recipe_title(line).is_some_and(|known| plain(known) == plain(&title)));
        earlier_recipe = before.and_then(self::recipe_file).map(str::to_owned);
        if let Some(before) = before {
            set(page, "recipes", &now.lines().filter(|l| *l != before).collect::<Vec<_>>().join("\n"));
        }
        let added = add_to(page, "recipes", &[line], End::Top);
        saved.parts.push(Part { key: "recipes".into(), chat: None, made, added, gone: before.map(str::to_owned).into_iter().collect() });
    }
    let entry = format!("{} \u{b7} {} \u{b7} {} \u{b7} {}", task.when, task.agent, first_line(&tidy(&one_line(task.asked), 400), 120), task.outcome);
    let aside: Vec<String> = aside.iter().map(|line| format!("{} ({day})", tidy(line, 4100))).collect();
    for (key, items) in [("done", aside), ("log", vec![entry])] {
        let made = find(&pages.context, key).is_none();
        let added = add_to(&mut pages.context, key, &items, End::Top);
        if !added.is_empty() {
            saved.parts.push(Part { key: key.into(), chat: None, made, added, gone: Vec::new() });
        }
    }
    saved.recipe.clone_from(recipe_file);
    for (key, lines) in away {
        archive(project, key, &lines)?;
    }
    for (key, most) in KEPT {
        move_old(project, pages.of(key), key, most)?;
    }
    if there.is_none() && pages.project == HEAD {
        // Only something for context.md came.
        pages.project.clear();
        saved.made = false;
    }
    if old.project == pages.project && old.context == pages.context {
        return Ok(saved);
    }
    let mut copy = None;
    if there.is_some() || !old.context.is_empty() || recipe_file.is_some() {
        // A recipe can always be undone, also when it is the first thing in the file.
        let copy = copy.insert(keep_copy(project, &if there.is_some() { old.clone() } else { Pages { project: HEAD.into(), ..old.clone() } })?);
        if let Some(name) = recipe_file {
            let note = copy.with_extension("recipe");
            at("write", &note, fs::write(&note, name))?;
        }
    }
    if old.context != pages.context {
        write_context(project, &pages.context)?;
    }
    if old.project != pages.project {
        replace(&path, &pages.project)?;
    }
    if let Some(before) = earlier_recipe {
        // If it cannot be moved it stays, but nothing leads to it any more.
        if let Ok(Some(moved)) = set_aside(project, &before, "replaced") {
            if let Some(note) = copy.map(|copy| copy.with_extension("recipe")) {
                let _ = fs::write(&note, format!("{}\n{before}\n{moved}", recipe_file.as_deref().unwrap_or_default()));
            }
            saved.replaced = Some((before, moved));
        }
    }
    Ok(saved)
}

/// Takes back what one task added. Whatever came later stays. Returns false if none of it is there any more.
pub fn take_back(project: &Path, saved: &Saved) -> Result<bool, Trouble> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    chosen(project)?;
    let old = Pages::read(project)?;
    let mut pages = old.clone().upgraded();
    for part in &saved.parts {
        // Saved by an earlier version.
        let key = if part.key == "preferences" { "instructions" } else { &part.key };
        let page = pages.of(key);
        let now = lines_of(page, key, part.chat);
        let mut gone = part.gone.clone();
        // These came back with the files.
        gone.retain(|line| !saved.out.iter().any(|out| out.there && out.key == part.key && out.chat == part.chat && out.back.contains(line)));
        let mut left: Vec<String> = Vec::new();
        for line in now {
            if part.added.contains(&line) {
                left.append(&mut gone);
            } else {
                left.push(line);
            }
        }
        if part.added.is_empty() {
            // It only took lines away, such as a task that is done.
            gone.retain(|line| !left.contains(line));
            left.append(&mut gone);
        }
        set_lines(page, key, part.chat, "", &left);
        if let Some(section) = SECTIONS.iter().find(|s| s.key == key).filter(|_| part.made && body(page, key).is_empty()) {
            cut(page, section);
        }
    }
    if pages.project == old.project && pages.context == old.context {
        return Ok(false);
    }
    if let Some(name) = &saved.recipe {
        set_aside(project, name, "taken-back")?;
    }
    if let Some((name, moved)) = &saved.replaced {
        put_back(project, name, moved)?;
    }
    put_down(project, &old, &pages, saved)?;
    Ok(true)
}

fn lines_of(page: &str, key: &str, chat: Option<i64>) -> Vec<String> {
    chat.map_or_else(|| body(page, key).lines().map(str::to_owned).collect(), |chat| chat_lines(page, chat))
}

fn set_lines(page: &mut String, key: &str, chat: Option<i64>, title: &str, lines: &[String]) {
    let Some(chat) = chat else { return set(page, key, &lines.join("\n")) };
    let known = body(page, "chats").lines().filter_map(chat_head).find(|(id, _)| *id == chat).map(|(_, title)| title.to_owned());
    set_chat(page, chat, known.as_deref().unwrap_or(title), lines);
}

/// Writes the pages after something of `saved` was taken out. A file that came with it goes with it.
fn put_down(project: &Path, old: &Pages, pages: &Pages, saved: &Saved) -> Result<(), Trouble> {
    let home = home(project);
    keep_copy(project, old)?;
    for (path, before, text, made, head) in [
        (home.join(FILE), &old.project, &pages.project, saved.made && home == project, HEAD),
        (context_file(project), &old.context, &pages.context, saved.made_context, CONTEXT_HEAD),
    ] {
        if made && (text.trim() == head.trim() || text.trim().is_empty()) {
            if path.is_file() {
                at("remove", &path, fs::remove_file(&path))?;
            }
        } else if before != text {
            replace(&path, &format!("{}\n", text.trim_end()))?;
        }
    }
    Ok(())
}

/// Of these there is only one: what a fact is called, or where a chat stands.
fn only_one(key: &str, line: &str) -> Option<String> {
    match key {
        "facts" => line.trim_start_matches("- ").split_once(": ").map(|(name, _)| plain(name)),
        "chats" if line.starts_with("- Now (") => Some(String::new()),
        _ => None,
    }
}

/// What of `saved` is not true without the files that were `undone`: all that tells of the work, or if some files were
/// `kept` only the lines that name one that was not. What the user decided or wished stays, and so does what went wrong.
fn untrue(saved: &Saved, undone: &[String], kept: &[String]) -> Vec<Out> {
    if undone.is_empty() {
        return Vec::new();
    }
    let names = about(undone, kept);
    let gone = |line: &str| kept.is_empty() || names(line);
    let done: Vec<&String> = saved.parts.iter().filter(|part| part.key == "done").flat_map(|part| &part.added).collect();
    let noted = |label: &str, line: &str| done.iter().find(|known| known.starts_with(&format!("- {label}: {line} ("))).map(|known| (*known).clone());
    let mut all = Vec::new();
    for part in &saved.parts {
        let mut out = |key: &str, line: Option<&String>, back: Vec<String>| {
            all.push(Out { key: key.to_owned(), chat: part.chat.filter(|_| key == part.key), line: line.cloned(), back, ..Out::default() });
        };
        match part.key.as_str() {
            "chats" | "facts" => {
                for line in part.added.iter().filter(|line| gone(line)) {
                    let Some(name) = only_one(&part.key, line) else { continue };
                    let back: Vec<String> = part.gone.iter().filter(|old| only_one(&part.key, old).as_ref() == Some(&name)).cloned().collect();
                    for old in back.iter().filter(|_| part.key == "facts") {
                        if let Some(noted) = noted("No longer", old.trim_start_matches("- ")) {
                            out("done", Some(&noted), Vec::new());
                        }
                    }
                    out(&part.key, Some(line), back);
                }
                // A task that was finished is open again.
                for line in part.gone.iter().filter(|line| line.starts_with("- To do: ") && gone(line)) {
                    if let Some(noted) = noted("Done", unlabelled(line)) {
                        out("done", Some(&noted), Vec::new());
                        out(&part.key, None, vec![line.clone()]);
                    }
                }
            }
            // One that no task of the list stood for goes like any other line about the work.
            "done" => {
                let open = |line: &&String| saved.parts.iter().flat_map(|part| &part.gone).any(|task| task.starts_with("- To do: ") && line.starts_with(&format!("- Done: {} (", unlabelled(task))));
                part.added.iter().filter(|line| line.starts_with("- Done: ") && gone(line) && !open(line)).for_each(|line| out("done", Some(line), Vec::new()));
            }
            "changes" | "worked" | "how" => {
                part.added.iter().filter(|line| gone(line)).for_each(|line| out(&part.key, Some(line), Vec::new()));
                part.gone.iter().filter(|line| gone(line)).for_each(|line| out(&part.key, None, vec![line.clone()]));
            }
            _ => {}
        }
    }
    all
}

/// Brings what one task saved in line with its files: what tells of files that are `undone` goes out, and comes back when
/// they are put back. A line that somebody changed since stays as it is. `others` is what else this chat saved. Returns the
/// same with what is out now.
pub fn follow(project: &Path, saved: &Saved, undone: &[String], kept: &[String], others: &[&Saved], title: &str) -> Result<Saved, Trouble> {
    let want = untrue(saved, undone, kept);
    let (stay, again): (Vec<Out>, Vec<Out>) = saved.out.iter().cloned().partition(|out| want.iter().any(|want| want.is(out)));
    let new: Vec<Out> = want.into_iter().filter(|want| !stay.iter().any(|out| out.is(want))).collect();
    if again.is_empty() && new.is_empty() {
        return Ok(saved.clone());
    }
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    chosen(project)?;
    let old = Pages::read(project)?;
    let mut pages = old.clone().upgraded();
    let mut now = Saved { out: stay, ..saved.clone() };
    let write = |page: &mut String, out: &Out, lines: &mut [String]| {
        if out.chat.is_some() {
            in_order(lines);
        }
        set_lines(page, &out.key, out.chat, title, lines);
    };
    let place = |lines: &[String], at: usize| at.min(lines.iter().position(|line| line.starts_with(OLDER)).unwrap_or(lines.len()));
    // From the last to the first, so that each finds its place.
    for out in again.into_iter().rev() {
        let page = pages.of(&out.key);
        let mut lines = lines_of(page, &out.key, out.chat);
        let Some(line) = out.line.clone() else {
            if out.back.iter().any(|line| lines.contains(line)) {
                lines.retain(|line| !out.back.contains(line));
                write(page, &out, &mut lines);
            }
            continue;
        };
        let name = only_one(&out.key, &line);
        let same: Vec<usize> = (0..lines.len()).filter(|at| name.is_some() && only_one(&out.key, &lines[*at]) == name).collect();
        let was = saved.parts.iter().filter(|part| part.key == out.key && part.chat == out.chat).flat_map(|part| &part.gone);
        let ours: Vec<&String> = was.chain(&out.back).chain(others.iter().flat_map(|other| &other.out).filter(|other| other.there).flat_map(|other| &other.back)).collect();
        let changed = same.iter().any(|at| !ours.contains(&&lines[*at])) || !out.there && same.is_empty();
        if changed || lines.contains(&line) {
            continue;
        }
        let at = place(&lines, same.first().copied().unwrap_or(lines.len().saturating_sub(out.below)));
        same.iter().rev().for_each(|at| drop(lines.remove(*at)));
        lines.insert(at, line);
        if page.is_empty() {
            page.push_str(if in_context(&out.key) { CONTEXT_HEAD } else { HEAD });
        }
        ensure(page, &out.key);
        write(page, &out, &mut lines);
    }
    for mut out in new {
        let page = pages.of(&out.key);
        let mut lines = lines_of(page, &out.key, out.chat);
        let at = out.line.as_ref().map(|line| lines.iter().position(|known| known == line));
        out.there = at != Some(None);
        if out.there {
            // What came back may itself be of a task whose files were undone while this line stood in its place.
            let dead = |line: &String| others.iter().flat_map(|other| &other.out).find(|other| !other.there && other.key == out.key && other.chat == out.chat && other.line.as_ref() == Some(line));
            let mut back = std::mem::take(&mut out.back);
            for _ in 0..others.len() {
                back = back.into_iter().flat_map(|line| dead(&line).map_or_else(|| vec![line.clone()], |other| other.back.clone())).collect();
            }
            back.retain(|line| !lines.contains(line));
            let at = match at.flatten() {
                Some(at) => {
                    lines.remove(at);
                    out.below = lines.len() - at;
                    at
                }
                None => place(&lines, lines.len()),
            };
            lines.splice(at..at, back.iter().cloned());
            out.back = back;
            if !lines.is_empty() {
                ensure(page, &out.key);
            }
            write(page, &out, &mut lines);
            let made = [saved].iter().chain(others).flat_map(|one| &one.parts).any(|part| part.key == out.key && part.made);
            if let Some(section) = SECTIONS.iter().find(|s| s.key == out.key).filter(|_| made && body(page, &out.key).is_empty()) {
                cut(page, section);
            }
        }
        now.out.push(out);
    }
    if pages.project != old.project || pages.context != old.context {
        put_down(project, &old, &pages, saved)?;
    }
    Ok(now)
}

/// A recipe goes with its line. It is moved, not deleted, because the user may have added to it.
fn set_aside(project: &Path, name: &str, stamp: &str) -> Result<Option<String>, Trouble> {
    let file = home(project).join(RECIPES).join(name);
    if Path::new(name).components().count() != 1 || !file.is_file() {
        return Ok(None);
    }
    let removed = private_folder(project)?.join("removed");
    at("make the folder", &removed, fs::create_dir_all(&removed))?;
    let names = (1..).map(|n| if n == 1 { format!("{stamp}-{name}") } else { format!("{stamp}-{n}-{name}") });
    let free = { names }.find(|to| !removed.join(to).exists()).unwrap_or_default();
    at("move", &file, fs::rename(&file, removed.join(&free)))?;
    Ok(Some(free))
}

/// The recipe that was there before comes back.
fn put_back(project: &Path, name: &str, moved: &str) -> Result<(), Trouble> {
    let (file, from) = (home(project).join(RECIPES).join(name), project.join(folder_name(project)).join("removed").join(moved));
    let plain = |name: &str| Path::new(name).components().count() == 1;
    if plain(name) && plain(moved) && from.is_file() && !file.exists() {
        at("move", &from, fs::rename(&from, &file))?;
    }
    Ok(())
}

/// Puts back `project.md` as it was before the last change. Returns false if there is no copy.
pub fn undo(project: &Path) -> Result<bool, Trouble> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    chosen(project)?;
    let Some(last) = copies(project)?.pop() else { return Ok(false) };
    undo_copy(project, last)
}

fn undo_copy(project: &Path, last: PathBuf) -> Result<bool, Trouble> {
    let before = last.with_extension("context");
    // Copies of earlier versions have none, and then context.md stays as it is.
    if let Some(text) = text_of(&before)? {
        let file = context_file(project);
        if !text.is_empty() {
            replace(&file, &text)?;
        } else if file.is_file() {
            at("remove", &file, fs::remove_file(&file))?;
        }
        at("remove", &before, fs::remove_file(&before))?;
    }
    replace(&home(project).join(FILE), &fs::read_to_string(&last).map_err(|error| Trouble::reading(&last, error))?)?;
    let note = last.with_extension("recipe");
    if let Ok(names) = fs::read_to_string(&note) {
        let mut names = names.lines();
        set_aside(project, names.next().unwrap_or_default(), &last.file_stem().unwrap_or_default().to_string_lossy())?;
        if let (Some(name), Some(moved)) = (names.next(), names.next()) {
            put_back(project, name, moved)?;
        }
        at("remove", &note, fs::remove_file(&note))?;
    }
    at("remove", &last, fs::remove_file(&last))?;
    Ok(true)
}

/// Copies `project.md` with its recipes and older entries to the new primary folder of a project. A folder that has a
/// `project.md` keeps it as it is. The old files stay where they are, and nothing is written over.
pub fn carry_over(old: &Path, new: &Path) -> Result<(), Trouble> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let from = home(old);
    let page = from.join(FILE);
    let apart = from != old;
    if !page.is_file() || home(new).join(FILE).exists() && !(apart && home(new) == new) {
        return Ok(());
    }
    chosen(new)?;
    let to = if apart { private_folder(new)? } else { new.to_owned() };
    let copy = |from: &Path, to: &Path| if to.exists() { Ok(()) } else { at("make", to, fs::copy(from, to).map(drop)) };
    let recipes = from.join(RECIPES);
    if recipes.is_dir() {
        let folder = to.join(RECIPES);
        at("make the folder", &folder, fs::create_dir_all(&folder))?;
        for entry in fs::read_dir(&recipes).map_err(|error| Trouble::reading(&recipes, error))? {
            let file = entry.map_err(|error| Trouble::reading(&recipes, error))?.path();
            if let Some(name) = file.file_name().filter(|_| file.is_file()) {
                copy(&file, &folder.join(name))?;
            }
        }
    }
    // The page links to its older entries by the name that this folder has here.
    let own = folder_name(old);
    for name in SECTIONS.iter().map(|s| s.key).chain(["preferences", "state"]).map(|key| format!("{key}-archive.md")) {
        let file = old.join(own).join(&name);
        if file.is_file() {
            let folder = new.join(own);
            at("make the folder", &folder, fs::create_dir_all(&folder))?;
            private_folder(new)?;
            copy(&file, &folder.join(name))?;
        }
    }
    let context = context_file(old);
    if context.is_file() {
        let to = if context.parent() == Some(old) { context_file(new) } else { private_folder(new)?.join(CONTEXT) };
        copy(&context, &to)?;
    }
    copy(&page, &to.join(FILE))
}

/// Adds lines to a section, which is made if it is not there. Returns those that are new.
pub(crate) fn add_to(page: &mut String, key: &str, items: &[String], end: End) -> Vec<String> {
    if items.is_empty() {
        return Vec::new();
    }
    ensure(page, key);
    add(page, key, items, end)
}

#[derive(Clone, Copy)]
pub(crate) enum End {
    Top,
    Bottom,
}

fn markers(app: &str, key: &str) -> (String, String) {
    (format!("<!-- {app}:{key} -->"), format!("<!-- /{app}:{key} -->"))
}

/// Adds a section if it is missing: before the one that comes after it, or at the end of the file.
fn ensure(page: &mut String, key: &str) -> bool {
    let Some(place) = SECTIONS.iter().position(|s| s.key == key).filter(|_| find(page, key).is_none()) else { return false };
    let Section { title, about, .. } = &SECTIONS[place];
    let (open, close) = markers("vriksh", key);
    let new = format!("## {title}\n\n_{about}_\n\n{open}\n{close}\n");
    let next = SECTIONS[place + 1..].iter().find_map(|section| beginning(page, section));
    match next.filter(|at| page[*at..].starts_with("## ")) {
        Some(at) => page.insert_str(at, &format!("{new}\n")),
        None => {
            page.truncate(page.trim_end().len());
            page.push_str(&format!("\n\n{new}"));
        }
    }
    true
}

/// Where the text between a section's markers is. Pages from before the app was renamed keep their old markers.
fn find(page: &str, key: &str) -> Option<(usize, usize)> {
    ["vriksh", "combiagent"].into_iter().find_map(|app| {
        let (open, close) = markers(app, key);
        let start = page.find(&open)? + open.len();
        Some((start, start + page[start..].find(&close)?))
    })
}

fn body(page: &str, key: &str) -> String {
    find(page, key).map_or_else(String::new, |(start, end)| page[start..end].trim().to_owned())
}

fn set(page: &mut String, key: &str, text: &str) {
    if let Some((start, end)) = find(page, key) {
        let text = if text.is_empty() { "\n".to_owned() } else { format!("\n{text}\n") };
        page.replace_range(start..end, &text);
    }
}

fn add(page: &mut String, key: &str, items: &[String], end: End) -> Vec<String> {
    let old = body(page, key);
    let known: Vec<&str> = old.lines().map(str::trim).collect();
    let mut new: Vec<String> = Vec::new();
    for item in items {
        // A marker inside a note would cut the section short.
        let line = format!("- {}", item.replace("<!--", "").replace("-->", ""));
        if !known.contains(&line.as_str()) && !new.contains(&line) {
            new.push(line);
        }
    }
    if new.is_empty() {
        return new;
    }
    let lines = new.join("\n");
    let text = match (old.is_empty(), end) {
        (true, _) => lines,
        (_, End::Top) => format!("{lines}\n{old}"),
        (_, End::Bottom) => format!("{old}\n{lines}"),
    };
    set(page, key, &text);
    new
}

/// How many lines stay in a section that grows with every task.
const KEPT: [(&str, usize); 6] = [("log", 30), ("changes", 30), ("worked", 30), ("failed", 30), ("how", 30), ("done", 60)];

/// How the line begins that leads to the older ones.
const OLDER: &str = "Older entries: [";

/// Keeps the file short to read: older lines go to a file of their own, linked from here.
fn move_old(project: &Path, page: &mut String, key: &str, most: usize) -> Result<(), Trouble> {
    let inside = in_context(key) && context_file(project).parent() != Some(project) || home(project) != project;
    let link = format!("{OLDER}{key}]({}{key}-archive.md)", if inside { String::new() } else { format!("{}/", folder_name(project)) });
    let all = body(page, key);
    let lines: Vec<&str> = all.lines().filter(|line| !line.starts_with(OLDER)).collect();
    if lines.len() <= most {
        return Ok(());
    }
    let (kept, old) = lines.split_at(most);
    archive(project, key, &old.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>())?;
    set(page, key, &format!("{}\n{link}", kept.join("\n")));
    Ok(())
}

/// Nothing is lost: what goes out of the page is put in front of the older entries of its kind.
fn archive(project: &Path, key: &str, old: &[String]) -> Result<(), Trouble> {
    if old.is_empty() {
        return Ok(());
    }
    let folder = private_folder(project)?;
    let path = folder.join(format!("{key}-archive.md"));
    let before = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Trouble::reading(&path, error)),
    };
    let old = old.join("\n");
    // They are there already if writing the page itself failed last time.
    if before.starts_with(&old) {
        return Ok(());
    }
    replace(&path, format!("{old}\n{before}").trim_end())
}

fn copies(project: &Path) -> Result<Vec<PathBuf>, Trouble> {
    let folder = project.join(folder_name(project)).join("copies");
    let mut found = Vec::new();
    match fs::read_dir(&folder) {
        Ok(entries) => {
            for entry in entries {
                let path = entry.map_err(|error| Trouble::reading(&folder, error))?.path();
                if path.extension().is_some_and(|end| end == "md") {
                    found.push(path);
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(Trouble::reading(&folder, error)),
    }
    found.sort();
    Ok(found)
}

/// The app's own folder in a project. It tells Git to leave it alone, so that nothing in it is
/// pushed by accident, and the user's own .gitignore need not change.
pub fn private_folder(project: &Path) -> Result<PathBuf, Trouble> {
    chosen(project)?;
    let folder = project.join(folder_name(project));
    at("make the folder", &folder, fs::create_dir_all(&folder))?;
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        let text = "# Made by Vriksh. Nothing in this folder needs to be shared.\n*\n";
        at("make", &ignore, fs::write(&ignore, text))?;
    }
    Ok(folder)
}

fn keep_copy(project: &Path, pages: &Pages) -> Result<PathBuf, Trouble> {
    let old = copies(project)?;
    let is = |path: &Path, text: &str| fs::read_to_string(path).is_ok_and(|kept| kept == text);
    // The last try got this far.
    if let Some(last) = old.last().filter(|last| is(last, &pages.project) && is(&last.with_extension("context"), &pages.context)) {
        return Ok(last.clone());
    }
    let last = old.last().and_then(|path| path.file_stem()?.to_str()?.parse::<u64>().ok());
    let folder = private_folder(project)?.join("copies");
    at("make the folder", &folder, fs::create_dir_all(&folder))?;
    let copy = folder.join(format!("{:010}.md", last.unwrap_or(0) + 1));
    let context = copy.with_extension("context");
    at("make", &context, fs::write(&context, &pages.context))?;
    at("make", &copy, fs::write(&copy, &pages.project))?;
    for path in old.iter().take((old.len() + 1).saturating_sub(KEPT_COPIES)) {
        at("remove", path, fs::remove_file(path))?;
        for note in ["recipe", "context"].map(|end| path.with_extension(end)) {
            if note.is_file() {
                at("remove", &note, fs::remove_file(&note))?;
            }
        }
    }
    Ok(copy)
}

/// How often a page that somebody else holds is tried again, for a fifth of a second at most.
const TRIES: usize = 5;
/// The number Windows gives when another program has a file open.
const SHARED: i32 = 32;

/// Never leaves half a file behind, even if the PC stops in the middle.
pub(crate) fn replace(path: &Path, text: &str) -> Result<(), Trouble> {
    let new = path.with_extension("md.new");
    at("make", &new, fs::write(&new, text))?;
    let mut moved = fs::rename(&new, path);
    // A virus scanner or a search may hold the page for a moment, most often right after it was written.
    for _ in 0..TRIES {
        if !moved.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(SHARED)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        moved = fs::rename(&new, path);
    }
    if moved.is_err() {
        let _ = fs::remove_file(&new);
    }
    at("write", path, moved)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
