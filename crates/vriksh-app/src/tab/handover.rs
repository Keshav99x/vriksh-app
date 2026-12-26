//! What the next agent of a chat is told of what came before.

use super::*;
use vriksh_core::relevant::{self, Piece};

impl Tab {
    /// Keep the transcript intact. The next send supplies what matters of the chat to the
    /// new CLI, even if the window was closed after switching or sign-in failed.
    pub fn continuation(&self, text: &str) -> String {
        let (before, text) = self.parts_in(&self.messages, text);
        Prompt { before, text, images: Vec::new() }.whole()
    }

    /// What Vriksh says first, and what the user wrote.
    pub(super) fn parts_in(&self, before: &[Shown], text: &str) -> (String, String) {
        if self.is_command(text) {
            return (String::new(), text.to_owned());
        }
        let lacks = self.lacks_the_chat_in(before);
        let mut parts = vec![self.opening()];
        if self.chat.agent == AgentKind::Grok && self.skill_names() != self.skills_told && !parts[0].is_empty() {
            // The others find their skills by themselves.
            parts.push(vriksh_core::skills::lines(&self.kit.skills));
        }
        let turns = if lacks { self.turns(before, text) } else { Vec::new() };
        if self.told.is_none() || lacks {
            parts.push(self.fitting(&turns, text));
        }
        if lacks {
            parts.push(self.handover_of(before, &turns));
            parts.push("Current user request:".into());
        }
        parts.retain(|part| !part.is_empty());
        (parts.join("\n\n"), text.to_owned())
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
    /// the replies to them end, the newest reply whole, and one line of each request between.
    fn handover_of(&self, messages: &[Shown], turns: &[Turn]) -> String {
        let folders: Vec<PathBuf> = self.folders().into_iter().map(PathBuf::from).collect();
        let look = if self.links.is_some() { " Each message has its number: with it, earlier_messages reads all of it, also what is left out here." } else { "" };
        let mut said = vec![format!("Carry on with this chat. Check the files first, because its last step may be unfinished.{look}")];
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
            if Some(at) == newest {
                said.extend(turn.answers.iter().map(|a| format!("#{} {}: {}", a.number, a.who, bounded(&a.text, a.number))));
            } else if let Some(a) = turn.answers.last() {
                said.push(format!("#{} {}: {}", a.number, a.who, manners::end_of(&a.text)));
            }
        }
        said.push(records(messages, &folders));
        said.retain(|part| !part.is_empty());
        said.join("\n\n")
    }

    /// The parts of `context.md` and of the middle of the chat that fit the request. The handover has the rest whole.
    fn fitting(&self, turns: &[Turn], now: &str) -> String {
        let project = Path::new(&self.chat.project);
        let mut pieces = if self.told.is_none() && !self.chat.project.is_empty() { memory::context_pieces(project) } else { Vec::new() };
        for piece in &mut pieces {
            piece.place = format!("context.md, {}", piece.place);
        }
        let newest = newest(turns);
        for (at, turn) in turns.iter().enumerate() {
            if !is_whole(at, turns) {
                pieces.extend(relevant::split(&turn.asked).into_iter().map(|text| Piece { place: format!("#{} User", turn.number), text, weight: 1.3 }));
            }
            if Some(at) != newest {
                for a in &turn.answers {
                    pieces.extend(relevant::split(&a.text).into_iter().map(|text| Piece { place: format!("#{} {}", a.number, a.who), text, weight: 1.0 }));
                }
            }
        }
        let mut about = now.to_owned();
        if relevant::is_vague(now) {
            // "Continue" means the work that is open.
            let last = turns.iter().rev().find(|turn| !relevant::is_vague(&turn.asked)).map_or("", |turn| &turn.asked);
            about = format!("{last}\n{}", if self.chat.project.is_empty() { String::new() } else { memory::open_tasks(project, self.chat.id) });
        }
        let chosen = relevant::pick(&pieces, &about, MOST_FITTING);
        if chosen.is_empty() {
            return String::new();
        }
        let lines: Vec<String> = chosen.iter().map(|at| format!("[{}] {}", pieces[*at].place, hide(&pieces[*at].text))).collect();
        format!("Earlier parts that fit this request. Newer words of the user count more:\n{}", lines.join("\n"))
    }

    /// Each request with the end of its reply, and all that was said on the way if the reply was cut off.
    fn turns(&self, messages: &[Shown], now: &str) -> Vec<Turn> {
        let mut turns = self.turns_in(messages, now, self.left_out);
        if !self.first.is_empty() {
            let mut all = self.turns_in(&self.first, "", 0);
            all.truncate(2);
            all.append(&mut turns);
            turns = all;
        }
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
            let end = messages[from + 1..].iter().position(|m| m.role == Role::User).map_or(messages.len(), |at| from + 1 + at);
            let command = asked && self.is_command(&messages[from].text);
            // The request that is sent now is not told twice.
            let again = end == messages.len() && messages[from].text.trim() == now.trim() && !messages[from..].iter().any(|m| m.role == Role::Agent);
            let mut turn = Turn { number: before + from + 1, asked: String::new(), images: Vec::new(), answers: Vec::new() };
            if asked && !command && !again {
                turn.asked = hide(messages[from].text.trim());
                turn.images.clone_from(&messages[from].images);
            }
            let reply: Vec<usize> = (from..end).filter(|at| messages[*at].role == Role::Agent && !messages[*at].visible().trim().is_empty()).collect();
            let of_last = end == messages.len();
            let stopped = of_last && (messages[from..end].iter().any(|m| m.role == Role::Note && was_cut_off(&m.text))
                || (self.last_failed || self.limit.is_some())
                // It did something after its last words, so they were not the end.
                || reply.last().is_some_and(|last| messages[*last..end].iter().any(Shown::is_step)));
            let on_the_way = if stopped { 3 } else { 1 };
            for at in reply.iter().skip(reply.len().saturating_sub(on_the_way)) {
                turn.answers.push(Answered { number: before + at + 1, who: names[names.len() - 1 - at].clone(), text: hide(messages[*at].visible().trim()) });
            }
            if !turn.asked.is_empty() || !turn.images.is_empty() || !turn.answers.is_empty() {
                turns.push(turn);
            }
            from = end;
        }
        turns
    }
}

/// A single message is not longer than this in a handover, in bytes. The rest can be looked up.
const MOST_OF_ONE: usize = 16_000;
/// How many requests between the first and the last ones have a line.
const MOST_LISTED: usize = 40;
/// All that is chosen because it fits, in bytes: about 1,000 tokens.
const MOST_FITTING: usize = 3500;

struct Answered {
    number: usize,
    who: String,
    text: String,
}

struct Turn {
    number: usize,
    /// Empty for a command.
    asked: String,
    images: Vec<String>,
    answers: Vec<Answered>,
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

fn is_whole(at: usize, turns: &[Turn]) -> bool {
    at < 2 || at + 2 >= turns.len() || Some(at) == newest(turns)
}

fn bounded(text: &str, number: usize) -> String {
    if text.len() <= MOST_OF_ONE { text.to_owned() } else { format!("{}\n(#{number} is shortened.)", shortened(text, MOST_OF_ONE)) }
}

/// Which files changed, and which commands failed, how, and did not work later.
fn records(messages: &[Shown], folders: &[PathBuf]) -> String {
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
fn shortened(text: &str, most: usize) -> String {
    const CUT: &str = " [\u{2026}] ";
    if text.len() <= most {
        return text.to_owned();
    }
    let most = most.saturating_sub(CUT.len());
    let (head, tail) = (text.floor_char_boundary(most * 2 / 3), text.ceil_char_boundary(text.len() - most / 3));
    format!("{}{CUT}{}", text[..head].trim_end(), text[tail..].trim_start())
}
