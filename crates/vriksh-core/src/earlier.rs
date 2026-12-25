//! A tool for an agent that carries on with a chat: it reads older messages of that chat, which the handover left out.
//! It only reads, only this chat, and never hands out what looks like a password or a key.

use crate::agent::first_line;
use crate::link::{Extra, Kind};
use crate::memory::split_notes;
use crate::secrets::hide;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub const EARLIER: &str = "earlier_messages";
/// The most that one look brings, in bytes: about 1,000 tokens.
pub const MOST: usize = 3600;

pub fn tool(chats: PathBuf) -> Extra {
    Extra {
        name: EARLIER,
        description: "Reads older messages of this chat, which the handover left out or shortened.",
        takes: &[("words", "What to look for"), ("from", "Or the number of the message to read on from")],
        kind: Kind::Earlier,
        run: Box::new(move |access, said| {
            let from = said["from"].as_u64().or(said["from"].as_str().and_then(|n| n.trim().trim_start_matches('#').parse().ok()));
            let messages = read(&chats, access.chat).map_err(|error| format!("The chat could not be read: {error}"))?;
            Ok(look(&messages, said["words"].as_str().unwrap_or_default(), from.map(|n| usize::try_from(n).unwrap_or(usize::MAX))))
        }),
    }
}

/// Who said it, and what.
fn read(chats: &Path, chat: i64) -> rusqlite::Result<Vec<(String, String)>> {
    let db = Connection::open_with_flags(chats, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare("SELECT role, text FROM messages WHERE chat = ?1 ORDER BY id")?;
    let rows = query.query_map([chat], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    rows.collect()
}

fn look(messages: &[(String, String)], words: &str, from: Option<usize>) -> String {
    let said: Vec<(usize, String)> = messages.iter().enumerate().filter_map(|(at, (role, text))| {
        let (who, text) = match role.as_str() {
            "user" => ("User", text.clone()),
            "agent" => ("Agent", split_notes(text).0),
            // What a step brought is long, and can be had again.
            "tool" => ("Step", text.split_once('\n').map_or(text.clone(), |(title, about)| format!("{title}: {}", first_line(about, 160)))),
            _ => return None,
        };
        (!text.trim().is_empty()).then(|| (at + 1, format!("{who}: {}", hide(text.trim()))))
    }).collect();
    let low = words.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).collect();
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
        2400
    };
    if found.is_empty() {
        return format!("Nothing found. This chat has {} messages.", messages.len());
    }
    let mut chosen = Vec::new();
    let mut size = 0;
    for (at, text) in &found {
        let text = if text.len() > longest { around(text, &words, longest) } else { text.clone() };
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

/// The part of a long message where the words are, or its beginning.
fn around(text: &str, words: &[&str], most: usize) -> String {
    let low = text.to_lowercase();
    // Some letters change their length in small letters. Then the place is only about right.
    let place = words.iter().filter_map(|w| low.find(w)).min().unwrap_or(0).saturating_sub(most / 3);
    let start = text.floor_char_boundary(if place < most / 3 { 0 } else { place });
    let end = text.floor_char_boundary((start + most).min(text.len()));
    format!("{}{}{}", if start > 0 { "\u{2026}" } else { "" }, &text[start..end], if end < text.len() { "\u{2026}" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_small_part_comes_and_the_rest_can_be_read_on() {
        let mut all: Vec<(String, String)> = (0..40).map(|n| ("agent".into(), format!("Answer {n} {}", "with words ".repeat(60)))).collect();
        all.insert(3, ("user".into(), "Use a two-hour timer, password: hunter22".into()));
        all.insert(4, ("tool".into(), "Run a command\nnode test.js\nlong output".into()));
        all.insert(5, ("note".into(), "Stopped".into()));
        let said = look(&all, "timer", None);
        assert_eq!(said, "#4 User: Use a two-hour timer, password: [hidden: 8 characters]");
        let said = look(&all, "", Some(4));
        assert!(said.starts_with("#4 User: ") && said.contains("#5 Step: Run a command: node test.js\n") && !said.contains("Stopped") && said.len() <= MOST, "{said}");
        let next: usize = said.rsplit_once("from ").unwrap().1.trim_end_matches(".)").parse().unwrap();
        assert!(look(&all, "", Some(next)).starts_with(&format!("#{next} ")));
        assert!(look(&all, "words answer", None).len() <= MOST);
        assert!(look(&all, "zebra", None).starts_with("Nothing found"));
        assert_eq!(look(&[("user".into(), "ä".repeat(5000))], "", None).chars().next(), Some('#'));
    }
}
