//! `project.md`: what every agent should know about a project, whichever one is chosen.
//!
//! The app writes only between its own markers. Everything else in the file is the user's.

use crate::agent::first_line;
use crate::trouble::{at, Trouble};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub const FILE: &str = "project.md";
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

const SECTIONS: [Section; 9] = [
    Section { key: "instructions", title: "Instructions", about: "What this project is for and the rules every agent follows." },
    Section { key: "preferences", title: "Preferences", about: "How the user likes things done here." },
    Section { key: "facts", title: "Key facts", about: "Goal, links, main results and choices. A line changes only when the same thing gets a new value." },
    Section { key: "state", title: "Current state", about: "Where the work stands now, one line for each chat, newest first." },
    Section { key: "changes", title: "Changes", about: "What was changed, newest first." },
    Section { key: "worked", title: "What worked", about: "Approaches and settings that gave good results." },
    Section { key: "recipes", title: "Recipes", about: "Results the user liked, one file each. Open one only for a similar task." },
    Section { key: "failed", title: "What did not work", about: "What was tried and should not be repeated." },
    Section { key: "log", title: "Log", about: "One line for each task, newest first." },
];

/// What an agent reports at the end of a task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// Why it is worth keeping, when no file was changed: `decision`, `learned` or `asked`.
    pub why: String,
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
    pub recipe: Option<Recipe>,
    /// For the memory of all projects, see `everywhere.rs`: what this project is, and what holds for all of them.
    pub summary: String,
    pub elsewhere: Vec<String>,
    pub about_me: Vec<String>,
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
    pub parts: Vec<Part>,
    recipe: Option<String>,
    /// The recipe that this one took the place of, and the name that it has now in the folder `removed`.
    replaced: Option<(String, String)>,
}

/// The lines of one section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    key: String,
    /// The section came with them.
    made: bool,
    pub added: Vec<String>,
    /// What stood there instead.
    pub gone: Vec<String>,
}

impl Part {
    pub fn title(&self) -> &'static str {
        SECTIONS.iter().find(|s| s.key == self.key).map_or("", |s| s.title)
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
}

impl Entry {
    pub fn write(&self, project: &Path) -> Result<Saved, Trouble> {
        let Self { when, agent, asked, outcome, notes, chat, title } = self;
        record(project, &Task { when, agent, asked, outcome, chat: *chat, title }, notes)
    }
}

/// Only a folder that the user chose is written to. Without one, a path would mean wherever this program was started.
pub(crate) fn chosen(project: &Path) -> Result<(), Trouble> {
    let none = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "no project folder was chosen");
    at("write into the project", project, if project.is_absolute() { Ok(()) } else { Err(none()) })
}

/// Added to each agent's instructions. It is the same for every project and chat, so agents can keep it ready.
pub const BRIEF: &str = "\
You work in Vriksh, where several AI agents share one project and its memory, project.md. Vriksh gives you the \
part that you need and writes that file from the block below. Never edit it: if the user asks you to, use the block \
and say that Vriksh saves it.\n\
Most replies need no block: never for a question, an explanation or reading. End your reply with it only when you \
changed project files, or with \"why\": \"decision\" (the user decided or wished something), \"learned\" (the next agent \
must know it) or \"asked\" (to save). If unsure, leave it out. Only what is new and helps next time, one short \
sentence a line, no secrets. Vriksh hides it from the user.\n\
```vriksh-notes\n\
{\"why\": \"\", \"facts\": {\"name\": \"value\"}, \"preferences\": [], \"instructions\": [], \"state\": \"\", \"changes\": [], \
\"worked\": [], \"failed\": [], \"outdated\": []}\n\
```\n\
facts: goal, live links, main results, choices; the same name changes one. preferences: every lasting wish for the \
project, also said in passing (\"at least 3 of each\"); none replaces asking for approval. state: where this chat's \
work stands, two sentences at most. outdated: how lines begin that are no longer true.\n\
When the user likes a result, add \"recipe\": {\"title\": \"\", \"goal\": \"\", \"sample\": [files used], \"settings\": \
[exact final values], \"steps\": [], \"style\": [], \"rejected\": [what and why]}. A changed recipe keeps its title.";

/// Added to a message that may hold a lasting wish, because agents tend to miss one that is said in passing.
pub const WISH: &str = "\n\n[Vriksh: if the user's message states a lasting wish for the project, add it to preferences in the block.]";

/// Whether the user's words sound like a rule and not only like a task.
pub fn may_be_wish(text: &str) -> bool {
    const SIGNS: [&str; 20] = [
        "always", "never", "from now on", "at least", "at most", "only use", "use only", "only real", "every time", "each time", "no need to", "dont ask", "don't ask", "do not ask",
        "dont use", "don't use", "do not use", "i want all", "i prefer", "remember",
    ];
    let text = text.to_lowercase().replace('\u{2019}', "'");
    SIGNS.iter().any(|sign| text.match_indices(sign).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric) && !text[at + sign.len()..].starts_with(char::is_alphanumeric)))
}

/// The most that is handed over from `project.md`, in bytes: about 1,500 tokens.
pub const MOST_HANDED: usize = 5200;

/// What an agent gets once, in front of the first message of a conversation: the project, and what it must know of
/// `project.md`. The rest of that file is only named, so that nobody pays for reading it without a need.
pub fn opening(name: &str, primary: &str, others: &[&str]) -> String {
    let mut said = format!("<project>\n{}. Work in {primary}.", name.trim_end_matches('.'));
    if !others.is_empty() {
        said.push_str(&format!(" Other folders: {}. Open those only when the user asks.", others.join("; ")));
    }
    let primary = Path::new(primary);
    let name = page_name(primary);
    if let Ok(page) = fs::read_to_string(primary.join(&name)) {
        said.push_str(&handed(&page).replace(FILE, &name));
    }
    if name != FILE && primary.join(FILE).is_file() {
        said.push_str("\nThe project.md there is the user's own.");
    }
    said.push_str("\n</project>");
    said
}

/// The user's rules and wishes for this project.
pub(crate) fn rules(page: &str) -> String {
    format!("{}\n{}", body(page, "instructions"), body(page, "preferences"))
}

fn handed(page: &str) -> String {
    const CUT: &str = "(more in project.md)";
    let [instructions, preferences, facts, state] = ["instructions", "preferences", "facts", "state"].map(|key| body(page, key));
    let facts = fitting(&facts, MOST_FACTS + 100, false, CUT);
    let state = state.lines().map(readable).collect::<Vec<_>>().join("\n");
    // The state is short as a rule, and rules matter more than wishes when there is not room for all of them.
    let state = fitting(&state, MOST_HANDED / 3, false, CUT);
    let left = MOST_HANDED - state.len() - facts.len();
    let instructions = fitting(&instructions, left - preferences.len().min(left / 3), true, CUT);
    let preferences = fitting(&preferences, left - instructions.len(), true, CUT);
    let mut said = String::new();
    for (title, text) in [("Instructions", instructions), ("Preferences", preferences), ("Key facts", facts), ("Current state", state)] {
        if !text.is_empty() {
            said.push_str(&format!("\n{title}:\n{text}"));
        }
    }
    let mut rest: Vec<String> = [("changes", "changes"), ("worked", "what worked"), ("failed", "what failed"), ("recipes", "recipes"), ("log", "log")]
        .into_iter()
        .filter(|(key, _)| !body(page, key).is_empty())
        .map(|(key, title)| if key == "recipes" { recipe_titles(page) } else { title.to_owned() })
        .collect();
    let own = of_the_user(page);
    if own > 0 {
        rest.push(format!("{own} line(s) that the user wrote there"));
    }
    if !rest.is_empty() {
        said.push_str(&format!("\nMore is in project.md, to open only when a task needs it: {}.", rest.join(", ")));
    }
    said
}

/// The newest recipes by name, so that an agent opens the right one, and keeps its title when it changes it.
fn recipe_titles(page: &str) -> String {
    let all = body(page, "recipes");
    let titles: Vec<String> = all.lines().filter_map(recipe_title).take(4).map(|title| first_line(title, 60)).collect();
    if titles.is_empty() { "recipes".into() } else { format!("recipes ({})", titles.join("; ")) }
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
        page.replace_range(from..close, "\n");
    }
}

/// How many lines of the page are not from Vriksh.
fn of_the_user(page: &str) -> usize {
    let mut page = page.to_owned();
    SECTIONS.iter().for_each(|section| cut(&mut page, section));
    page.lines().filter(|line| !line.trim().is_empty() && line.trim() != "# Project memory").count()
}

/// How the notes begin. An agent that goes on with an old conversation may still write the old name.
pub const FENCES: [&str; 2] = ["```vriksh-notes", "```combiagent-notes"];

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
    let part = |page: &str| SECTIONS.iter().any(|section| find(page, section.key).is_some());
    home(project) == project && fs::read_to_string(project.join(FILE)).is_ok_and(|page| !page.trim().is_empty() && !part(&page))
}

/// From now on the page is in the app's own folder, and the user's `project.md` is left alone.
pub fn keep_apart(project: &Path) -> Result<(), Trouble> {
    let file = private_folder(project)?.join(FILE);
    if file.is_file() { Ok(()) } else { replace(&file, HEAD) }
}

const HEAD: &str = "# Project memory\n";

/// Splits a reply into what the user should see and the notes for `project.md`.
pub fn split_notes(reply: &str) -> (String, Option<Notes>) {
    let last = FENCES.iter().filter_map(|fence| Some((reply.rfind(fence)?, fence.len()))).max();
    let Some((start, fence)) = last else { return (reply.to_owned(), None) };
    let shown = reply[..start].trim_end().to_owned();
    let body = &reply[start + fence..];
    // While the reply is still arriving, the block has no end yet: hide it, and save nothing.
    let Some(end) = body.rfind("```") else { return (shown, None) };
    let Ok(value) = serde_json::from_str::<Value>(body[..end].trim()) else {
        return (reply.to_owned(), None);
    };
    let list = |key: &str| {
        let items = value[key].as_array().into_iter().flatten();
        items.filter_map(Value::as_str).map(one_line).filter(|item| !item.is_empty()).collect()
    };
    let notes = Notes {
        why: one_line(value["why"].as_str().unwrap_or_default()).to_lowercase(),
        instructions: list("instructions"),
        preferences: list("preferences"),
        facts: read_facts(&value["facts"]),
        state: one_line(value["state"].as_str().unwrap_or_default()),
        changes: list("changes"),
        worked: list("worked"),
        failed: list("failed"),
        outdated: list("outdated"),
        recipe: read_recipe(&value["recipe"]),
        summary: one_line(value["summary"].as_str().unwrap_or_default()),
        elsewhere: list("elsewhere"),
        about_me: list("about_me"),
    };
    let after = body[end + 3..].trim();
    let shown = if after.is_empty() { shown } else { format!("{shown}\n\n{after}") };
    (shown, Some(notes))
}

/// Names and values, also when an agent writes a list of "name: value".
fn read_facts(value: &Value) -> Vec<(String, String)> {
    let one = |name: &str, value: &str| Some((one_line(name), one_line(value))).filter(|(name, value)| !name.is_empty() && !value.is_empty());
    if let Some(all) = value.as_object() {
        let text = |value: &Value| value.as_str().map_or_else(|| if value.is_number() { value.to_string() } else { String::new() }, str::to_owned);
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
const LONGEST_FACT: usize = 160;
const LONGEST_STATE: usize = 320;
/// All key facts together, in bytes: about 300 tokens.
const MOST_FACTS: usize = 1050;
/// How many chats have a line about where their work stands.
const MOST_STATES: usize = 4;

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
fn plain(line: &str) -> String {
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
    for (name, value) in facts {
        let name = tidy(&name.replace(':', " "), 40);
        let (value, key) = (tidy(value, LONGEST_FACT), plain(&name));
        if key.is_empty() || value.is_empty() || lines.iter().filter_map(|l| name_of(l)).any(|(_, known)| known == value) {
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

/// The line of this chat about where its work stands, above those of the others. Returns it, what it took the place of,
/// and the lines that there is no more room for.
fn put_state(page: &mut String, task: &Task, day: &str, state: &str) -> Option<(String, Vec<String>, Vec<String>)> {
    const EARLIER: &str = "<!-- chat earlier -->";
    let state = tidy(state, LONGEST_STATE);
    let mark = format!("<!-- chat {} -->", task.chat);
    let title = tidy(&task.title.replace('*', ""), 48);
    let title = if title.is_empty() { "Work".to_owned() } else { title };
    let now = body(page, "state");
    let old = now.lines().find(|line| line.ends_with(&mark));
    // The same words again are nothing new, also on another day.
    if state.is_empty() || old.is_some_and(|line| readable(line).split_once("): ").is_some_and(|(_, known)| known == state)) {
        return None;
    }
    let line = format!("- **{title}** ({day}): {state} {mark}");
    // From the time when there was one for all chats. Nobody knows which chat it is from, so it goes after a while.
    let free: Vec<&str> = now.lines().filter(|line| !line.contains("<!-- chat ") && !line.trim().is_empty()).collect();
    let earlier = if free.is_empty() { now.lines().find(|line| line.ends_with(EARLIER)).map(str::to_owned) } else { Some(format!("- **Earlier**: {} {EARLIER}", tidy(&free.join(" "), LONGEST_STATE))) };
    let mut lines = vec![line.clone()];
    lines.extend(now.lines().filter(|l| l.contains("<!-- chat ") && !l.ends_with(EARLIER) && Some(*l) != old).map(str::to_owned));
    let mut away = lines.split_off(lines.len().min(MOST_STATES));
    match earlier {
        Some(earlier) if lines.len() < 3 => lines.push(earlier),
        Some(earlier) => away.push(earlier),
        None => {}
    }
    ensure(page, "state");
    set(page, "state", &lines.join("\n"));
    Some((line, old.map(str::to_owned).into_iter().collect(), away))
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
    let old = match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(Trouble::reading(&path, error)),
    };
    let mut page = old.clone().unwrap_or_else(|| HEAD.to_owned());
    let mut saved = Saved { why: notes.why.clone(), made: old.is_none(), ..Saved::default() };
    // A recipe can always be undone, also when it is the first thing in the file.
    let old = old.or_else(|| notes.recipe.is_some().then(|| page.clone()));
    let day = task.when.split(' ').next().unwrap_or_default();
    let tidied = |items: &[String], most: usize| items.iter().map(|item| tidy(item, LONGEST)).filter(|item| !item.is_empty()).take(most).collect::<Vec<_>>();
    let mut away: Vec<(&str, Vec<String>)> = Vec::new();
    let (came, went, mut no_room) = put_facts(&mut page, &notes.facts);
    let had = |key: &str| old.as_deref().is_some_and(|page| find(page, key).is_some());
    if !came.is_empty() {
        saved.parts.push(Part { key: "facts".into(), made: !had("facts"), added: came, gone: went });
    }
    // A choice that has no place among the facts is still kept.
    no_room.extend(notes.changes.iter().cloned());
    let lists = [
        ("instructions", tidied(&notes.instructions, usize::MAX), End::Bottom),
        ("preferences", tidied(&notes.preferences, usize::MAX), End::Bottom),
        ("changes", tidied(&no_room, MOST_LINES + no_room.len() - notes.changes.len()), End::Top),
        ("worked", tidied(&notes.worked, MOST_LINES), End::Top),
        ("failed", tidied(&notes.failed, MOST_LINES), End::Top),
    ];
    for (key, items, end) in lists {
        let known: Vec<String> = body(&page, key).lines().map(plain).collect();
        let items: Vec<String> = items.into_iter().filter(|item| !known.contains(&plain(item))).collect();
        // The user's own rules and wishes only make room for newer ones.
        let theirs = matches!(key, "instructions" | "preferences");
        let gone: Vec<String> = if theirs && items.is_empty() { Vec::new() } else { notes.outdated.iter().filter_map(|start| take_line(&mut page, key, start)).collect() };
        let items = if theirs { items } else { items.iter().map(|item| format!("{item} ({day})")).collect() };
        let added = add_to(&mut page, key, &items, end);
        if !added.is_empty() || !gone.is_empty() {
            away.push((key, gone.clone()));
            saved.parts.push(Part { key: key.to_owned(), made: !had(key), added, gone });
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
        let now = body(&page, "recipes");
        let before = now.lines().find(|line| recipe_title(line).is_some_and(|known| plain(known) == plain(&title)));
        earlier_recipe = before.and_then(self::recipe_file).map(str::to_owned);
        if let Some(before) = before {
            set(&mut page, "recipes", &now.lines().filter(|l| *l != before).collect::<Vec<_>>().join("\n"));
        }
        let added = add_to(&mut page, "recipes", &[line], End::Top);
        saved.parts.push(Part { key: "recipes".into(), made: !had("recipes"), added, gone: before.map(str::to_owned).into_iter().collect() });
    }
    if let Some((line, gone, old)) = put_state(&mut page, task, day, &notes.state) {
        away.push(("state", old));
        saved.parts.insert(0, Part { key: "state".into(), made: !had("state"), added: vec![line], gone });
    }
    let entry = format!("{} \u{b7} {} \u{b7} {} \u{b7} {}", task.when, task.agent, first_line(&tidy(&one_line(task.asked), 400), 120), task.outcome);
    let made = !had("log");
    let added = add_to(&mut page, "log", &[entry], End::Top);
    if !added.is_empty() {
        saved.parts.push(Part { key: "log".into(), made, added, gone: Vec::new() });
    }
    saved.recipe.clone_from(recipe_file);
    for (key, lines) in away {
        archive(project, key, &lines)?;
    }
    for (key, most) in KEPT {
        move_old(project, &mut page, key, most)?;
    }
    let mut copy = None;
    if let Some(old) = old {
        if old == page {
            return Ok(saved);
        }
        let copy = copy.insert(keep_copy(project, &old)?);
        if let Some(name) = recipe_file {
            let note = copy.with_extension("recipe");
            at("write", &note, fs::write(&note, name))?;
        }
    }
    replace(&path, &page)?;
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
    let home = home(project);
    let path = home.join(FILE);
    let old = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(Trouble::reading(&path, error)),
    };
    let mut page = old.clone();
    for part in &saved.parts {
        let now = body(&page, &part.key);
        let mut gone = part.gone.clone();
        let mut left: Vec<String> = Vec::new();
        for line in now.lines() {
            if part.added.iter().any(|added| added == line) {
                left.append(&mut gone);
            } else {
                left.push(line.to_owned());
            }
        }
        set(&mut page, &part.key, &left.join("\n"));
        if let Some(section) = SECTIONS.iter().find(|s| s.key == part.key).filter(|_| part.made && left.is_empty()) {
            cut(&mut page, section);
        }
    }
    if page == old {
        return Ok(false);
    }
    if let Some(name) = &saved.recipe {
        set_aside(project, name, "taken-back")?;
    }
    if let Some((name, moved)) = &saved.replaced {
        put_back(project, name, moved)?;
    }
    if saved.made && home == project && page.trim() == HEAD.trim() {
        at("remove", &path, fs::remove_file(&path))?;
    } else {
        keep_copy(project, &old)?;
        replace(&path, &format!("{}\n", page.trim_end()))?;
    }
    Ok(true)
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
    for name in SECTIONS.map(|section| format!("{}-archive.md", section.key)) {
        let file = old.join(own).join(&name);
        if file.is_file() {
            let folder = new.join(own);
            at("make the folder", &folder, fs::create_dir_all(&folder))?;
            private_folder(new)?;
            copy(&file, &folder.join(name))?;
        }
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
const KEPT: [(&str, usize); 4] = [("log", 30), ("changes", 15), ("worked", 10), ("failed", 10)];

/// Keeps the file short to read: older lines go to a file of their own, linked from here.
fn move_old(project: &Path, page: &mut String, key: &str, most: usize) -> Result<(), Trouble> {
    let link = format!("Older entries: [{key}]({}{key}-archive.md)", if home(project) == project { format!("{}/", folder_name(project)) } else { String::new() });
    let all = body(page, key);
    let lines: Vec<&str> = all.lines().filter(|line| *line != link).collect();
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

fn keep_copy(project: &Path, text: &str) -> Result<PathBuf, Trouble> {
    let old = copies(project)?;
    // The last try got this far.
    if let Some(last) = old.last().filter(|last| fs::read_to_string(last).is_ok_and(|kept| kept == text)) {
        return Ok(last.clone());
    }
    let last = old.last().and_then(|path| path.file_stem()?.to_str()?.parse::<u64>().ok());
    let folder = private_folder(project)?.join("copies");
    at("make the folder", &folder, fs::create_dir_all(&folder))?;
    let copy = folder.join(format!("{:010}.md", last.unwrap_or(0) + 1));
    at("make", &copy, fs::write(&copy, text))?;
    for path in old.iter().take((old.len() + 1).saturating_sub(KEPT_COPIES)) {
        at("remove", path, fs::remove_file(path))?;
        let note = path.with_extension("recipe");
        if note.is_file() {
            at("remove", &note, fs::remove_file(&note))?;
        }
    }
    Ok(copy)
}

/// Never leaves half a file behind, even if the PC stops in the middle.
pub(crate) fn replace(path: &Path, text: &str) -> Result<(), Trouble> {
    let new = path.with_extension("md.new");
    at("make", &new, fs::write(&new, text))?;
    let moved = fs::rename(&new, path);
    if moved.is_err() {
        let _ = fs::remove_file(&new);
    }
    at("write", path, moved)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
