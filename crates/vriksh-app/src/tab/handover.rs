//! What the next agent of a chat is told of what came before.

use super::*;
use std::collections::HashSet;
use vriksh_core::relevant::{self, Piece};

impl Tab {
    /// Keep the transcript intact. The next send supplies what matters of the chat to the
    /// new CLI, even if the window was closed after switching or sign-in failed.
    pub fn continuation(&self, text: &str) -> String {
        let (before, text, _) = self.parts_in(&self.messages, text);
        Prompt { before, text, images: Vec::new() }.whole()
    }

    /// All that goes along with the next message because another agent takes over, for the user to read. What fits the
    /// words of that message is chosen only when it is sent. Empty when nobody takes over.
    pub fn hands_over(&self) -> String {
        if !self.lacks_the_chat() {
            return String::new();
        }
        let all = self.parts_in(&self.messages, "").0;
        all.strip_suffix(REQUEST).unwrap_or(&all).trim_end().to_owned()
    }

    /// What Vriksh says first, and what the user wrote.
    pub(super) fn parts_in(&self, before: &[Shown], text: &str) -> (String, String, Vec<(String, String)>) {
        if self.side.is_some() {
            let (before, said) = self.parts_beside(before, text);
            return (before, said, Vec::new());
        }
        if self.is_command(text) {
            return (String::new(), text.to_owned(), Vec::new());
        }
        let lacks = self.lacks_the_chat_in(before);
        let mut parts = Vec::new();
        let mut sent = Vec::new();
        let mut include = |label: &str, words: String| {
            if !words.is_empty() {
                if !label.is_empty() { sent.push((label.to_owned(), hide(&words))) }
                parts.push(words);
            }
        };
        if let Some(own) = self.handed.as_ref().filter(|_| lacks) {
            include("Edited handover", own.trim().into());
            if !parts.is_empty() { parts.push(REQUEST.into()) }
            return (parts.join("\n\n"), text.to_owned(), sent);
        }
        include(if self.needs_rules() { "Project and shared rules" } else { "Changed rules and folders" }, self.opening());
        if self.chat.agent == AgentKind::Grok && self.skill_names() != self.skills_told {
            // The others find their skills by themselves.
            include("", vriksh_core::skills::lines(&self.kit.skills));
        }
        let since = self.goes_on.filter(|_| lacks).and_then(|upto| Some((upto, self.after(upto)?.min(before.len()))));
        let turns = match since {
            Some((_, from)) => self.turns_since(from, &before[from..], text),
            None if lacks => self.turns(before, text),
            None => Vec::new(),
        };
        if self.needs_rules() || lacks {
            include("Matching notes and messages", self.fitting(&turns, text));
        } else {
            include("Matching notes", self.fitting_later(text));
        }
        if lacks {
            include("Chat handover", match since {
                Some((upto, _)) => self.news_since(before, upto, text),
                None => self.handover_of(before, &turns),
            });
            parts.push(REQUEST.into());
        }
        (parts.join("\n\n"), text.to_owned(), sent)
    }

    /// Whether another agent said something here before, or this one no longer knows it.
    pub(super) fn carries_on(&self) -> bool {
        self.forgotten && self.answered() || self.messages.iter().any(|m| m.role == Role::Note && m.text.starts_with("Switched from "))
    }

    /// Whether the agent was switched and has not answered since, other than to a command, which it gets alone.
    pub(super) fn lacks_the_chat(&self) -> bool {
        self.lacks_the_chat_in(&self.messages)
    }

    pub(super) fn lacks_the_chat_in(&self, before: &[Shown]) -> bool {
        if self.forgotten && before.iter().any(|m| m.role == Role::Agent) {
            return true;
        }
        let Some(at) = before.iter().rposition(|m| m.role == Role::Note && m.text.starts_with("Switched from ")) else {
            return false;
        };
        let mut command = false;
        !before[at..].iter().any(|m| {
            if m.role == Role::User {
                command = self.is_command(&m.text);
            }
            m.role == Role::Agent && !command
        })
    }

    pub fn handover(&self) -> String {
        self.handover_of(&self.messages, &self.turns(&self.messages, ""))
    }

    /// What the next agent gets of this chat, chosen by fixed rules: the first two requests and the last two whole, how
    /// the replies to them end, the newest reply whole, and one line of each request between. Of a reply that was cut off
    /// goes along all that was said, and what was done on the way.
    pub(super) fn handover_of(&self, messages: &[Shown], turns: &[Turn]) -> String {
        let look = if self.links.is_some() { " Each message has its number: with it, earlier_messages reads all of it, also what is left out here." } else { "" };
        self.told_of(format!("Carry on with this chat. Check the files first, because its last step may be unfinished.{look}"), messages, turns)
    }

    pub(super) fn told_of(&self, first: String, messages: &[Shown], turns: &[Turn]) -> String {
        let folders = self.paths();
        let mut said = vec![first, self.forked(messages)];
        let newest = newest(turns);
        let short: Vec<usize> = (0..turns.len()).filter(|at| !is_whole(*at, turns)).collect();
        let listed = &short[short.len().saturating_sub(MOST_LISTED)..];
        let mut lines: Vec<String> = Vec::new();
        for (at, turn) in turns.iter().enumerate() {
            if !is_whole(at, turns) {
                if at == short[0] {
                    let more = if listed.len() < short.len() { format!(" The newest {} of {}.", listed.len(), short.len()) } else { String::new() };
                    lines.push(format!("Requests between, shortened.{more}"));
                }
                if listed.contains(&at) {
                    let text = turn.asked.split_whitespace().collect::<Vec<_>>().join(" ");
                    lines.push(format!("#{} User: {}{}", turn.number, first_line(&text, 160), turn.attached()));
                }
                if Some(&at) == short.last() {
                    said.push(std::mem::take(&mut lines).join("\n"));
                }
                continue;
            }
            if !turn.asked.is_empty() || !turn.images.is_empty() {
                said.push(format!("#{} User: {}{}", turn.number, bounded(&turn.asked, turn.number), turn.attached()));
            }
            if turn.unfinished {
                said.push(all_of_it(turn, self.links.is_some()));
            } else if Some(at) == newest {
                said.extend(turn.answers.iter().map(|a| format!("#{} {}: {}", a.number, a.who, bounded(&a.text, a.number))));
            } else if let Some(a) = turn.answers.last() {
                said.push(format!("#{} {}: {}", a.number, a.who, manners::end_of(&a.text)));
            }
        }
        said.push(records(messages, &folders));
        said.push(self.undone_files());
        said.retain(|part| !part.is_empty());
        said.join("\n\n")
    }

    /// The parts of `context.md` and of the middle of the chat that fit the request. The handover has the rest whole.
    fn fitting(&self, turns: &[Turn], now: &str) -> String {
        let project = Path::new(&self.chat.project);
        let mut pieces = if self.needs_rules() && !self.chat.project.is_empty() { memory::context_pieces(project) } else { Vec::new() };
        for piece in &mut pieces {
            piece.place = format!("context.md, {}", piece.place);
        }
        let newest = newest(turns);
        for (at, turn) in turns.iter().enumerate() {
            if !is_whole(at, turns) {
                pieces.extend(relevant::split(&turn.asked).into_iter().map(|text| Piece { place: format!("#{} User", turn.number), text, weight: 1.3 }));
            }
            if Some(at) != newest && !turn.unfinished {
                for a in &turn.answers {
                    pieces.extend(relevant::split(&a.text).into_iter().map(|text| Piece { place: format!("#{} {}", a.number, a.who), text, weight: 1.0 }));
                }
            }
        }
        let mut about = now.to_owned();
        if relevant::is_vague(now) {
            // "Continue" means the work that is open.
            let last = turns.iter().rev().find(|turn| !relevant::is_vague(&turn.asked)).map_or("", |turn| &turn.asked);
            about = format!("{now}\n{last}\n{}", if self.chat.project.is_empty() { String::new() } else { memory::open_tasks(project, self.chat.id) });
        }
        let chosen = relevant::pick(&pieces, &about, MOST_FITTING);
        if chosen.is_empty() {
            return String::new();
        }
        let lines: Vec<String> = chosen.iter().map(|at| format!("[{}] {}", pieces[*at].place, hide(&pieces[*at].text))).collect();
        format!("Earlier parts that fit this request. Newer words of the user count more:\n{}", lines.join("\n"))
    }

    /// The few lines of the memory beyond `project.md` that surely fit a later message, unless this agent knows them.
    fn fitting_later(&self, now: &str) -> String {
        if self.chat.project.is_empty() {
            return String::new();
        }
        let mut pieces = memory::context_pieces(Path::new(&self.chat.project));
        // What was saved from this chat its agent wrote itself.
        let own: HashSet<&str> = self.messages.iter().filter_map(|m| m.page.as_ref()).flat_map(|page| &page.parts).flat_map(|part| &part.added).map(|line| line.trim()).collect();
        pieces.retain(|piece| !own.contains(piece.text.trim()) && !self.known.contains(&*hide(&piece.text)));
        let last = self.messages.iter().rev().find(|m| m.is_request()).map_or("", |m| m.text.as_str());
        let lines: Vec<String> = relevant::pick_sure(&pieces, now, last, MOST_LATER).iter().map(|at| format!("[{}] {}", pieces[*at].place, hide(&pieces[*at].text))).collect();
        if lines.is_empty() && relevant::is_vague(now) { return self.open_after_a_break() }
        if lines.is_empty() { String::new() } else { format!("[Vriksh: from the project's memory, because it may fit. The user's words and the files count more.\n{}]", lines.join("\n")) }
    }

    /// "Go on", hours or days later: the user may no longer know with what, and the agent has a long chat to look through.
    fn open_after_a_break(&self) -> String {
        let last = self.messages.iter().rev().map(|m| m.at).find(|at| *at > 0).unwrap_or(0);
        if last == 0 || now_seconds() - last < BREAK {
            return String::new();
        }
        let open = memory::open_tasks(Path::new(&self.chat.project), self.chat.id);
        let mut size = 0;
        let lines: Vec<&str> = open.lines().map(memory::readable).filter(|line| !self.known.contains(*line)).take_while(|line| {
            size += line.len() + 1;
            size <= MOST_LATER
        }).collect();
        if lines.is_empty() { String::new() } else { format!("[Vriksh: the user was away for a while. Still open from this chat, by the project's memory. Say in one line where you go on:\n{}]", hide(&lines.join("\n"))) }
    }

    /// Each request with the end of its reply. With all that was said and done if it was cut off and nobody finished it since.
    pub(super) fn turns(&self, messages: &[Shown], now: &str) -> Vec<Turn> {
        let mut turns = self.turns_in(messages, now, self.left_out);
        if !self.first.is_empty() {
            let mut all = self.turns_in(&self.first, "", 0);
            all.truncate(2);
            all.append(&mut turns);
            turns = all;
        }
        only_the_last_is_open(&mut turns);
        turns
    }

    /// The same for the messages that begin here.
    pub(super) fn turns_since(&self, from: usize, since: &[Shown], now: &str) -> Vec<Turn> {
        let mut turns = self.turns_in(since, now, self.left_out + from);
        only_the_last_is_open(&mut turns);
        turns
    }

    fn turns_in(&self, messages: &[Shown], now: &str, before: usize) -> Vec<Turn> {
        // The name of who answered stands in the line about the switch that came after it.
        let mut agent = self.agent_name();
        let names: Vec<String> = messages.iter().rev().map(|m| {
            if let Some((previous, _)) = m.text.strip_prefix("Switched from ").filter(|_| m.role == Role::Note).and_then(|s| s.split_once(" to ")) {
                previous.clone_into(&mut agent);
            }
            agent.clone()
        }).collect();
        let mut turns: Vec<Turn> = Vec::new();
        let mut from = 0;
        while from < messages.len() {
            let asked = messages[from].role == Role::User;
            let end = messages[from + 1..].iter().position(Shown::is_request).map_or(messages.len(), |at| from + 1 + at);
            let command = asked && self.is_command(&messages[from].text);
            // The request that is sent now is not told twice.
            let again = end == messages.len() && messages[from].text.trim() == now.trim() && !messages[from..].iter().any(|m| m.role == Role::Agent);
            let mut turn = Turn { number: before + from + 1, asked: String::new(), images: Vec::new(), answers: Vec::new(), steps: Vec::new(), unfinished: false };
            if asked && !command && !again {
                turn.asked = hide(messages[from].text.trim());
                turn.images.clone_from(&messages[from].images);
            }
            for added in messages[from + 1..end].iter().filter(|m| m.role == Role::User) {
                let text = hide(added.text.trim());
                turn.asked = format!("{}\nAdded by the user while you worked: {text}", turn.asked).trim_start().to_owned();
                turn.images.extend(added.images.iter().cloned());
            }
            let reply: Vec<usize> = (from..end).filter(|at| messages[*at].role == Role::Agent && !messages[*at].visible().trim().is_empty()).collect();
            let of_last = end == messages.len();
            turn.unfinished = !command && (!reply.is_empty() || messages[from..end].iter().any(Shown::is_step))
                && (messages[from..end].iter().any(|m| m.role == Role::Note && was_cut_off(&m.text))
                    || of_last && (self.last_failed || self.limit.is_some()
                        // It did something after its last words, so they were not the end.
                        || messages[reply.last().map_or(from, |last| *last)..end].iter().any(Shown::is_step)));
            if turn.unfinished {
                turn.steps = (from..end).filter(|at| messages[*at].is_step()).map(|at| (before + at + 1, step_line(&messages[at]))).collect();
            }
            let on_the_way = if turn.unfinished { usize::MAX } else { 1 };
            for at in reply.iter().skip(reply.len().saturating_sub(on_the_way)) {
                turn.answers.push(Answered { number: before + at + 1, who: names[names.len() - 1 - at].clone(), text: hide(messages[*at].visible().trim()) });
            }
            if !turn.asked.is_empty() || !turn.images.is_empty() || !turn.answers.is_empty() || turn.unfinished {
                turns.push(turn);
            }
            from = end;
        }
        turns
    }
}

/// A single message is not longer than this in a handover, in bytes. The rest can be looked up.
const MOST_OF_ONE: usize = 16_000;
/// All that was said in a reply that was cut off is not longer than this, in bytes: about 17,000 tokens. The newest counts.
const MOST_UNFINISHED: usize = 60_000;
/// How many steps of such a reply have their words.
const MOST_STEPS: usize = 60;
/// How many requests between the first and the last ones have a line.
const MOST_LISTED: usize = 40;
/// All that is chosen because it fits, in bytes: about 1,000 tokens.
const MOST_FITTING: usize = 3500;
/// So long without a message, in seconds, is a break.
const BREAK: i64 = 3 * 3600;
/// The same for each later message: about 200 tokens.
const MOST_LATER: usize = 700;

/// Several agents in a row may have reached their limits. What the last one finished is not told in all its steps.
fn only_the_last_is_open(turns: &mut [Turn]) {
    let open = turns.iter().rposition(|turn| !turn.unfinished && !turn.answers.is_empty()).map_or(0, |at| at + 1);
    for turn in &mut turns[..open] {
        turn.unfinished = false;
        turn.answers.drain(..turn.answers.len().saturating_sub(1));
    }
}

/// Between what Vriksh says and what the user wrote.
const REQUEST: &str = "Current user request:";

struct Answered {
    number: usize,
    who: String,
    text: String,
}

pub(super) struct Turn {
    number: usize,
    /// Empty for a command.
    asked: String,
    images: Vec<String>,
    answers: Vec<Answered>,
    /// The reply was cut off. Then `answers` are all that was said, and `steps` all that was done, by their numbers.
    unfinished: bool,
    steps: Vec<(usize, String)>,
}

impl Turn {
    fn attached(&self) -> String {
        if self.images.is_empty() { String::new() } else { format!(" [attached: {}]", self.images.join(", ")) }
    }
}

/// The turn with the newest reply.
fn newest(turns: &[Turn]) -> Option<usize> {
    turns.iter().rposition(|turn| !turn.answers.is_empty())
}

/// What a step did, in a few words.
fn step_line(step: &Shown) -> String {
    let (title, about) = crate::steps::parts(step);
    let failed = if step.status == Some(ToolStatus::Failed) { " (failed)" } else { "" };
    // The end of a path says more than its beginning, and a command is told by its beginning.
    first_line(&hide(&format!("{title}: {about}")), 140) + failed
}

/// A reply that was cut off: its words and steps in the order in which they came.
fn all_of_it(turn: &Turn, can_look: bool) -> String {
    let mut room = MOST_UNFINISHED;
    let mut parts: Vec<(usize, String)> = Vec::new();
    let mut left: Vec<usize> = Vec::new();
    for a in turn.answers.iter().rev() {
        if a.text.len() <= room {
            room -= a.text.len();
            parts.push((a.number, format!("#{} {}: {}", a.number, a.who, a.text)));
        } else {
            // What is older than this has no room either, so that nothing is missing in the middle.
            if parts.is_empty() {
                parts.push((a.number, format!("#{} {}: {}\n(#{} is shortened.)", a.number, a.who, shortened(&a.text, room), a.number)));
            } else {
                left.push(a.number);
            }
            room = 0;
        }
    }
    let silent = turn.steps.len().saturating_sub(MOST_STEPS);
    parts.extend(turn.steps[silent..].iter().map(|(number, did)| (*number, format!("#{number} Step: {did}"))));
    parts.sort_by_key(|part| part.0);
    let mut said = vec!["This reply was cut off. All that was said and done in it:".to_owned()];
    if let (Some(last), Some(first)) = (left.first(), left.last()) {
        let look = if can_look { format!(" Read them with earlier_messages from {first}.") } else { String::new() };
        said.push(format!("Left out here, because it is very long: {} older texts, #{first} to #{last}.{look}", left.len()));
    }
    if silent > 0 {
        said.push(format!("Left out here: the first {silent} steps."));
    }
    said.extend(parts.into_iter().map(|part| part.1));
    said.join("\n")
}

fn is_whole(at: usize, turns: &[Turn]) -> bool {
    at < 2 || at + 2 >= turns.len() || turns[at].unfinished || Some(at) == newest(turns)
}

fn bounded(text: &str, number: usize) -> String {
    if text.len() <= MOST_OF_ONE { text.to_owned() } else { format!("{}\n(#{number} is shortened.)", shortened(text, MOST_OF_ONE)) }
}

/// Which files changed, and which commands failed, how, and did not work later.
pub(super) fn records(messages: &[Shown], folders: &[PathBuf]) -> String {
    let (mut files, mut failed): (Vec<String>, Vec<(String, String)>) = (Vec::new(), Vec::new());
    for m in messages.iter().filter(|m| m.is_step()) {
        let (title, detail) = m.text.split_once('\n').unwrap_or((&m.text, ""));
        let bad = m.status == Some(ToolStatus::Failed);
        if crate::steps::changes_files(title) && !bad {
            let many = title.ends_with(" files") && title != "Change files";
            for path in detail.lines().take(if many { usize::MAX } else { 1 }).filter(|line| changed::inside(folders, line)) {
                let short = folders.iter().find_map(|f| Path::new(path).strip_prefix(f).ok()).unwrap_or(Path::new(path)).display().to_string();
                files.retain(|known| *known != short);
                files.push(short);
            }
        } else if title == "Run a command" {
            let command = first_line(&hide(&crate::steps::parts(m).1), 90);
            failed.retain(|(known, _)| *known != command);
            if bad {
                // The end of what it said tells why, as a rule.
                let why = detail.trim_end().rsplit_once('\n').map_or("", |(_, last)| last.trim());
                failed.push((command, first_line(&hide(why), 160)));
            }
        }
    }
    let list = |what: &str, all: &[String], most: usize, between: &str| {
        let more = all.len().saturating_sub(most);
        let newest = all[more..].join(between);
        (!all.is_empty()).then(|| format!("{what}: {newest}{}", if more > 0 { format!(" and {more} more") } else { String::new() }))
    };
    let failed: Vec<String> = failed.into_iter().map(|(command, why)| if why.is_empty() { command } else { format!("{command} -> {why}") }).collect();
    [list("Files changed", &files, 20, ", "), list("Commands that failed and did not work later", &failed, 6, " | ")].into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// The beginning and the end of a long text, in bytes.
pub(super) fn shortened(text: &str, most: usize) -> String {
    const CUT: &str = " [\u{2026}] ";
    if text.len() <= most {
        return text.to_owned();
    }
    let most = most.saturating_sub(CUT.len());
    let (head, tail) = (text.floor_char_boundary(most * 2 / 3), text.ceil_char_boundary(text.len() - most / 3));
    format!("{}{CUT}{}", text[..head].trim_end(), text[tail..].trim_start())
}
