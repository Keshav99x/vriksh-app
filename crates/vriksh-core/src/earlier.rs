//! A tool for an agent that carries on with a chat: it reads older messages of that chat, which the handover left out.
//! It only reads, only this chat, and never hands out what looks like a password or a key.

use crate::agent::first_line;
use crate::link::{Extra, Kind};
use crate::memory::split_notes;
use crate::secrets::hide;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub const EARLIER: &str = "earlier_messages";
/// The same for the chat that a side chat is beside.
pub const MAIN: &str = "main_chat";
/// The most that one look brings, in bytes: about 1,000 tokens.
pub const MOST: usize = 3600;
/// How much of one long message comes at a time.
const PART: usize = 2400;

pub fn tool(chats: PathBuf) -> Extra {
    Extra {
        name: EARLIER,
        description: "Reads older messages of this chat, which the handover left out or shortened.",
        takes: &[("words", "What to look for"), ("from", "Or the number of the message to read on from"), ("part", "With from: which part of a long message, 1 is its beginning")],
        kind: Kind::Earlier,
        only_if: None,
        run: Box::new(move |access, said| {
            let messages = read(&chats, access.chat).map_err(|error| format!("The chat could not be read: {error}"))?;
            Ok(asked(&lines(&messages), said))
        }),
    }
}

/// The lookup of a side chat. It also tells when a step was and whether it failed, and shows a step whole when its number is given.
pub fn main_tool(chats: PathBuf) -> Extra {
    Extra {
        name: MAIN,
        description: "Reads the main chat as it is now: messages and steps with their number and time. Give words to search, or a number to read on from.",
        takes: &[("words", "What to look for"), ("from", "Or the number to read on from. That one comes whole"), ("part", "With from: which part of a long message, 1 is its beginning")],
        kind: Kind::Main,
        only_if: None,
        run: Box::new(move |access, said| {
            let main = access.main.ok_or("There is no main chat.")?;
            let messages = read_timed(&chats, main, number(said, "from")).map_err(|error| format!("The chat could not be read: {error}"))?;
            Ok(asked(&messages, said))
        }),
    }
}

pub(crate) fn number(said: &serde_json::Value, name: &str) -> Option<usize> {
    said[name].as_u64().or(said[name].as_str().and_then(|n| n.trim().trim_start_matches('#').parse().ok())).map(|n| usize::try_from(n).unwrap_or(usize::MAX))
}

pub(crate) fn asked(messages: &[String], said: &serde_json::Value) -> String {
    look(messages, said["words"].as_str().unwrap_or_default(), number(said, "from"), number(said, "part").unwrap_or(1))
}

/// What to show of each message of a chat, with its time and the end of each command. Only the step with the number `whole` keeps all of its text.
fn read_timed(chats: &Path, chat: i64, whole: Option<usize>) -> rusqlite::Result<Vec<String>> {
    let db = Connection::open_with_flags(chats, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT role, messages.text, coalesce(step_outputs.text, ''), strftime('%Y-%m-%d %H:%M', at, 'unixepoch', 'localtime'),
                EXISTS (SELECT 1 FROM failed_steps WHERE message = id)
         FROM messages LEFT JOIN step_outputs ON message = id WHERE chat = ?1 ORDER BY id",
    )?;
    let rows = query.query_map([chat], |row| {
        let (role, text, output, at, failed): (String, String, String, String, bool) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?);
        Ok((role, text, output, at, failed))
    })?;
    let mut messages: Vec<String> = Vec::new();
    for row in rows {
        let (role, text, output, at, failed) = row?;
        messages.push(match role.as_str() {
            _ if text.trim().is_empty() => String::new(),
            "tool" => {
                let (title, about) = text.split_once('\n').unwrap_or((&text, ""));
                let all = whole == Some(messages.len() + 1) || title == "Run a command";
                let about = if all { about.to_owned() } else { first_line(about, 160) };
                let failed = if failed { ", failed" } else { "" };
                let output = if output.is_empty() { output } else { format!("\n\n{output}") };
                format!("Step ({at}{failed}): {title}: {about}{output}")
            }
            "agent" => format!("Agent ({at}): {}", split_notes(&text).0),
            "user" => format!("User ({at}): {text}"),
            _ => format!("Vriksh ({at}): {text}"),
        });
    }
    Ok(messages)
}

/// Who said it, and what.
pub(crate) fn read(chats: &Path, chat: i64) -> rusqlite::Result<Vec<(String, String)>> {
    let db = Connection::open_with_flags(chats, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare("SELECT role, messages.text, coalesce(step_outputs.text, '') FROM messages LEFT JOIN step_outputs ON message = id WHERE chat = ?1 ORDER BY id")?;
    let rows = query.query_map([chat], |row| {
        let (text, output): (String, String) = (row.get(1)?, row.get(2)?);
        Ok((row.get::<_, String>(0)?, if output.is_empty() { text } else { format!("{text}\n\n{output}") }))
    })?;
    rows.collect()
}

/// What to show of each message. Nothing for one that is left out.
pub(crate) fn lines(messages: &[(String, String)]) -> Vec<String> {
    messages.iter().map(|(role, text)| {
        let (who, text) = match role.as_str() {
            "user" => ("User", text.clone()),
            "agent" => ("Agent", split_notes(text).0),
            // The result of a command may be gone. What another step brought is long, and can be had again.
            "tool" if text.starts_with("Run a command\n") => ("Step", text.replacen('\n', ": ", 1)),
            "tool" => ("Step", text.split_once('\n').map_or(text.clone(), |(title, about)| format!("{title}: {}", first_line(about, 160)))),
            _ => return String::new(),
        };
        if text.trim().is_empty() { String::new() } else { format!("{who}: {}", text.trim()) }
    }).collect()
}

/// The words that say something, from a text in small letters.
pub(crate) fn key_words(low: &str) -> Vec<&str> {
    low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 || !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())).collect()
}

fn look(messages: &[String], words: &str, from: Option<usize>, part: usize) -> String {
    let said: Vec<(usize, String)> = messages.iter().enumerate().filter(|(_, line)| !line.is_empty()).map(|(at, line)| (at + 1, hide(line.trim()))).collect();
    let low = words.to_lowercase();
    let words = key_words(&low);
    let mut found: Vec<&(usize, String)> = said.iter().collect();
    let longest = if from.is_none() && !words.is_empty() {
        let score = |text: &str| {
            let text = text.to_lowercase();
            words.iter().filter(|w| text.contains(**w)).count()
        };
        found.retain(|m| score(&m.1) > 0);
        // The best first, and of equal ones the newest.
        found.sort_by_key(|m| std::cmp::Reverse((score(&m.1), m.0)));
        900
    } else {
        found.retain(|m| m.0 >= from.unwrap_or(1));
        PART
    };
    if found.is_empty() {
        return format!("Nothing found. This chat has {} messages.", messages.len());
    }
    let mut chosen = Vec::new();
    let mut size = 0;
    for (at, text) in &found {
        let text = match from {
            Some(from) if text.len() > PART => piece(text, *at, if *at == from { part } else { 1 }),
            None if text.len() > longest => format!("{}\n(Shortened. All of it: from {at}.)", around(text, &words, longest)),
            _ => text.clone(),
        };
        size += text.len() + 8;
        if size > MOST - 100 && !chosen.is_empty() {
            break;
        }
        chosen.push((*at, text));
    }
    let more = found.len() - chosen.len();
    let next = chosen.last().map_or(0, |c| c.0) + 1;
    chosen.sort_by_key(|c| c.0);
    let mut out = chosen.iter().map(|(at, text)| format!("#{at} {text}")).collect::<Vec<_>>().join("\n\n");
    if more > 0 {
        out.push_str(&if longest == 900 { format!("\n\n({more} more fit these words. Ask with other words, or from a number.)") } else { format!("\n\n(It goes on from {next}.)") });
    }
    out
}

/// One part of a long message, and how to get the next one.
fn piece(text: &str, at: usize, part: usize) -> String {
    let start = text.floor_char_boundary(part.saturating_sub(1).saturating_mul(PART));
    let end = text.floor_char_boundary(start.saturating_add(PART));
    let more = if end < text.len() { format!("\n(#{at} goes on: from {at}, part {}.)", part.max(1) + 1) } else { String::new() };
    if start == text.len() { format!("(#{at} has no part {part}.)") } else { format!("{}{more}", &text[start..end]) }
}

/// The part of a long message where the most of the words are together, or its beginning.
pub(crate) fn around(text: &str, words: &[&str], most: usize) -> String {
    let low = text.to_lowercase();
    let mut places: Vec<(usize, usize)> = words.iter().enumerate().flat_map(|(n, word)| low.match_indices(word).map(move |(at, _)| (at, n))).collect();
    places.sort_unstable();
    // The end of the stretch moves along with its beginning.
    let (mut inside, mut end, mut best) = (vec![0usize; words.len()], 0, (0, 0));
    for start in 0..places.len() {
        while end < places.len() && places[end].0 < places[start].0 + most * 2 / 3 {
            inside[places[end].1] += 1;
            end += 1;
        }
        let different = inside.iter().filter(|n| **n > 0).count();
        if different > best.0 {
            best = (different, places[start].0);
        }
        inside[places[start].1] -= 1;
    }
    // Some letters change their length in small letters. Then the place is only about right.
    let start = text.floor_char_boundary(if best.1 < most / 3 { 0 } else { best.1 - most / 6 });
    let end = text.floor_char_boundary((start + most).min(text.len()));
    format!("{}{}{}", if start > 0 { "\u{2026}" } else { "" }, &text[start..end], if end < text.len() { "\u{2026}" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(messages: &[(String, String)], words: &str, from: Option<usize>, part: usize) -> String {
        super::look(&lines(messages), words, from, part)
    }

    #[test]
    fn only_a_small_part_comes_and_the_rest_can_be_read_on() {
        let mut all: Vec<(String, String)> = (0..40).map(|n| ("agent".into(), format!("Answer {n} {}", "with words ".repeat(60)))).collect();
        all.insert(3, ("user".into(), "Use a two-hour timer, password: hunter22".into()));
        all.insert(4, ("tool".into(), "Run a command\nnode test.js\nlong output".into()));
        all.insert(5, ("note".into(), "Stopped".into()));
        let said = look(&all, "timer", None, 1);
        assert_eq!(said, "#4 User: Use a two-hour timer, password: [hidden: 8 characters]");
        let said = look(&all, "", Some(4), 1);
        assert!(said.starts_with("#4 User: ") && said.contains("#5 Step: Run a command: node test.js\n") && !said.contains("Stopped") && said.len() <= MOST, "{said}");
        let next: usize = said.rsplit_once("from ").unwrap().1.trim_end_matches(".)").parse().unwrap();
        assert!(look(&all, "", Some(next), 1).starts_with(&format!("#{next} ")));
        assert!(look(&all, "words answer", None, 1).len() <= MOST);
        assert!(look(&all, "zebra", None, 1).starts_with("Nothing found"));
        assert_eq!(look(&[("user".into(), "ä".repeat(5000))], "", None, 1).chars().next(), Some('#'));
    }

    /// In a real chat the three layers stood at the end of a long answer, and nobody could read them.
    #[test]
    fn a_long_message_is_found_at_the_right_place_and_read_to_its_end() {
        let long = format!("Layer cake is nice. {}### Layer 1\nAlways.\n### Layer 2\nBy relevance.\n### Layer 3\nThe whole history.", "Other w\u{f6}rds here. ".repeat(500));
        let all = vec![("agent".to_owned(), long.clone()), ("tool".to_owned(), "Run a command\ncargo test\n\n212 passed".to_owned())];
        let said = look(&all, "Layer 1, 2 and 3", None, 1);
        assert!(said.contains("The whole history.") && said.contains("from 1.)"), "{said}");
        let mut read = String::new();
        for part in 1.. {
            let said = look(&all, "", Some(1), part);
            assert!(said.len() <= MOST);
            let text = said.split("\n\n#2 ").next().unwrap().trim_start_matches("#1 ").to_owned();
            let (piece, more) = text.split_once("\n(#1 goes on: ").map_or((text.as_str(), false), |(piece, _)| (piece, true));
            read.push_str(piece);
            if !more {
                break;
            }
        }
        assert_eq!(read, format!("Agent: {long}"));
        assert!(look(&all, "212 passed", None, 1).contains("#2 Step: Run a command: cargo test"));
    }
}
