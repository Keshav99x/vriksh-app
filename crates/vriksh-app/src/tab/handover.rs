//! What the next agent of a chat is told of what came before.

use super::*;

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
        let mut first = self.opening();
        if self.chat.agent == AgentKind::Grok && self.skill_names() != self.skills_told {
            // The others find their skills by themselves.
            let skills = vriksh_core::skills::lines(&self.kit.skills);
            first.push_str(if first.is_empty() || skills.is_empty() { "" } else { "\n\n" });
            first.push_str(&skills);
        }
        if lacks {
            first.push_str(if first.is_empty() { "" } else { "\n\n" });
            first.push_str(&self.handover_of(before, text));
            first.push_str("\n\nCurrent user request:");
        }
        (first, text.to_owned())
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
        self.handover_of(&self.messages, "")
    }

    /// What the next agent needs of this chat, chosen by fixed rules: what the user wrote, and the last message of each
    /// reply, which is the answer. What an agent says on the way to it is left out, unless it was stopped there. The
    /// first request, the newest one and the newest answer come before everything else when there is not room for all.
    pub(super) fn handover_of(&self, messages: &[Shown], now: &str) -> String {
        let folders: Vec<PathBuf> = self.folders().into_iter().map(PathBuf::from).collect();
        let mut parts = self.what_counts(messages, now);
        let records = records(messages, &folders);
        let head = format!(
            "Carry on with this chat. Check the files first, because its last step may be unfinished.{}",
            if self.links.is_some() { " Progress messages and long parts are left out: earlier_messages reads them." } else { "" }
        );
        let mut room = Room(MOST_HANDED_OVER.saturating_sub(head.len() + records.len() + 40));
        let first = parts.iter().position(|p| p.kind == Kind::Asked);
        let last = parts.iter().rposition(|p| p.kind == Kind::Asked);
        let answer = parts.iter().rposition(|p| p.kind == Kind::Answered);
        for (at, most) in [(first, 2500), (last.filter(|at| Some(*at) != first), 900), (answer, 1500)] {
            if let Some(at) = at {
                room.take(&mut parts[at], most, 0);
            }
        }
        for part in parts.iter_mut().rev().filter(|p| p.kind == Kind::OnTheWay) {
            room.take(part, 220, 60);
        }
        // The user's own words are kept whole as long as they fit, the newest first.
        for part in parts.iter_mut().rev().filter(|p| p.kind == Kind::Asked && !p.kept) {
            let whole = part.text.len() + 200 <= room.0;
            room.take(part, if whole { usize::MAX } else { 400 }, 80);
        }
        for part in parts.iter_mut().rev().filter(|p| p.kind == Kind::Answered && !p.kept) {
            let most = if room.0 > MOST_HANDED_OVER / 3 { 700 } else { 280 };
            room.take(part, most, 80);
        }
        let mut said = vec![head];
        said.extend(parts.iter().filter(|p| p.kept).map(|p| format!("{}: {}", p.who, p.text)));
        said.extend(Some(records).filter(|r| !r.is_empty()));
        said.join("\n\n")
    }

    fn what_counts(&self, messages: &[Shown], now: &str) -> Vec<Part> {
        // The name of who answered stands in the line about the switch that came after it.
        let mut agent = self.agent_name();
        let names: Vec<String> = messages.iter().rev().map(|m| {
            if let Some((previous, _)) = m.text.strip_prefix("Switched from ").filter(|_| m.role == Role::Note).and_then(|s| s.split_once(" to ")) {
                previous.clone_into(&mut agent);
            }
            agent.clone()
        }).collect();
        let name = |at: usize| names[names.len() - 1 - at].clone();
        let mut parts: Vec<Part> = Vec::new();
        let mut from = 0;
        while from < messages.len() {
            let asked = messages[from].role == Role::User;
            let end = messages[from + 1..].iter().position(|m| m.role == Role::User).map_or(messages.len(), |at| from + 1 + at);
            let part = |at: usize, who: String, kind: Kind| Part { who, text: hide(messages[at].visible().trim()), kind, kept: false };
            let command = asked && self.is_command(&messages[from].text);
            // The request that is sent now is not told twice.
            let again = end == messages.len() && messages[from].text.trim() == now.trim() && !messages[from..].iter().any(|m| m.role == Role::Agent);
            if asked && !command && !again && !messages[from].text.trim().is_empty() {
                parts.push(part(from, "User".into(), Kind::Asked));
            }
            let reply: Vec<usize> = (from..end).filter(|at| messages[*at].role == Role::Agent && !messages[*at].visible().trim().is_empty()).collect();
            let of_last = end == messages.len();
            let stopped = of_last && (messages[from..end].iter().any(|m| m.role == Role::Note && (m.text == STOPPED || m.text.starts_with("The agent")))
                || (self.last_failed || self.limit.is_some())
                // It did something after its last words, so they were not the end.
                || reply.last().is_some_and(|last| messages[*last..end].iter().any(Shown::is_step)));
            let on_the_way = if stopped { 3 } else { 1 };
            for at in reply.iter().skip(reply.len().saturating_sub(on_the_way)) {
                let kind = if Some(at) == reply.last() { Kind::Answered } else { Kind::OnTheWay };
                let part = part(*at, name(*at), kind);
                if parts.iter().all(|p| p.text != part.text) {
                    parts.push(part);
                }
            }
            from = end;
        }
        parts
    }
}

/// About 1,500 tokens at three and a half letters each, with everything that is in a handover.
const MOST_HANDED_OVER: usize = 5200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Asked,
    /// The last message of a reply.
    Answered,
    /// One before it, in a reply that was stopped.
    OnTheWay,
}

/// How many bytes are left.
struct Room(usize);

impl Room {
    /// Keeps as much of a part as there is room for, but less than `least` of it says nothing.
    fn take(&mut self, part: &mut Part, most: usize, least: usize) {
        let room = most.min(self.0.saturating_sub(part.who.len() + 4));
        if room >= least.min(part.text.len()) {
            part.text = shortened(&part.text, room);
            part.kept = true;
            self.0 = self.0.saturating_sub(part.text.len() + part.who.len() + 4);
        }
    }
}

struct Part {
    who: String,
    text: String,
    kind: Kind,
    kept: bool,
}

/// Which files changed, and which commands failed and did not work later.
fn records(messages: &[Shown], folders: &[PathBuf]) -> String {
    let (mut files, mut failed): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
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
            failed.retain(|known| *known != command);
            if bad {
                failed.push(command);
            }
        }
    }
    let list = |what: &str, all: &[String], most: usize, between: &str| {
        let more = all.len().saturating_sub(most);
        let newest = all[more..].join(between);
        (!all.is_empty()).then(|| format!("{what}: {newest}{}", if more > 0 { format!(" and {more} more") } else { String::new() }))
    };
    [list("Files changed", &files, 8, ", "), list("Commands that failed", &failed, 3, " | ")].into_iter().flatten().map(|line| shortened(&line, 380)).collect::<Vec<_>>().join("\n")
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
