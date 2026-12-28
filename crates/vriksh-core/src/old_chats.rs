//! A tool for an agent: it looks into the other chats of the same project, when something from before is needed.
//! It only reads, asks the database each time, so a deleted chat is gone at once, and never hands out what looks like a password or a key.

use crate::earlier::{around, asked, key_words, number, read, lines, MOST};
use crate::link::{Extra, Kind};
use crate::memory::split_notes;
use crate::secrets::hide;
use crate::store::folder_key;
use rusqlite::{Connection, OpenFlags, Result};
use serde_json::Value;
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

pub const OLD: &str = "old_chats";
/// How much of one message comes with a search.
const EXCERPT: usize = 500;

pub fn tool(chats: PathBuf) -> Extra {
    let file = chats.clone();
    Extra {
        name: OLD,
        description: "Reads the other chats of this project. Only for something that was said or done before and is not in this chat. No words: the newest chats.",
        takes: &[("words", "What to look for"), ("chat", "The number of one chat, to read only that one"), ("from", "With chat: the message to read on from"), ("part", "With from: which part of a long message")],
        kind: Kind::Old,
        // A project with one chat has nothing to look into, so its agent is not told about this.
        only_if: Some(Box::new(move |access| others(&chats, &access.project, access.chat).is_ok_and(|all| !all.is_empty()))),
        run: Box::new(move |access, said| look(&file, &access.project, access.chat, said).map_err(|error| format!("The chats could not be read: {error}"))),
    }
}

struct Other {
    id: i64,
    title: String,
    day: String,
}

/// The other chats of the project in which something was said, the newest first. A side chat belongs to its main chat and is not one of them.
fn others(chats: &Path, project: &Path, but: i64) -> Result<Vec<Other>> {
    let project = folder_key(&project.to_string_lossy());
    if project.is_empty() {
        return Ok(Vec::new());
    }
    let db = Connection::open_with_flags(chats, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT id, title, project, strftime('%Y-%m-%d', (SELECT max(at) FROM messages WHERE chat = chats.id), 'unixepoch', 'localtime') FROM chats
         WHERE id <> ?1 AND id NOT IN (SELECT chat FROM side_chats) AND EXISTS (SELECT 1 FROM messages WHERE chat = chats.id AND role IN ('user', 'agent'))
         ORDER BY changed DESC, id DESC",
    )?;
    let rows = query.query_map([but], |row| Ok((Other { id: row.get(0)?, title: row.get(1)?, day: row.get::<_, Option<String>>(3)?.unwrap_or_default() }, row.get::<_, String>(2)?)))?;
    let mut all = Vec::new();
    for row in rows {
        let (other, folder) = row?;
        if folder_key(&folder) == project {
            all.push(other);
        }
    }
    Ok(all)
}

fn look(chats: &Path, project: &Path, but: i64, said: &Value) -> Result<String> {
    let all = others(chats, project, but)?;
    if let Some(chat) = number(said, "chat") {
        // Asked again each time, so neither another project nor a deleted chat can be named.
        let Some(other) = all.iter().find(|other| usize::try_from(other.id) == Ok(chat)) else {
            return Ok(format!("This project has no other chat {chat}."));
        };
        return Ok(format!("{}\n\n{}", head(other), asked(&lines(&read(chats, other.id)?), said)));
    }
    if all.is_empty() {
        return Ok("This project has no other chats.".into());
    }
    let low = said["words"].as_str().unwrap_or_default().to_lowercase();
    let words = key_words(&low);
    if words.is_empty() {
        let mut out = String::from("The other chats, the newest first. Give words to search, or chat to read one.");
        for other in all.iter().take(30) {
            out.push_str(&format!("\n{}", head(other)));
        }
        return Ok(out);
    }
    let mut found = Vec::new();
    for (place, other) in all.iter().enumerate() {
        for (at, who, text) in spoken(chats, other.id)? {
            let small = text.to_lowercase();
            let score = words.iter().filter(|word| small.contains(**word)).count();
            if score > 0 {
                found.push((Reverse(score), place, Reverse(at), who, text));
            }
        }
        // Only the best can be shown, so the rest need not be kept.
        found.sort_by_key(|f| (f.0, f.1, f.2));
        found.truncate(40);
    }
    if found.is_empty() {
        return Ok(format!("Nothing found in the {} other chats of this project.", all.len()));
    }
    let (mut out, mut last) = (String::new(), None);
    let mut shown = 0;
    for (_, place, at, who, text) in &found {
        let text = hide(text.trim());
        let text = if text.len() > EXCERPT { around(&text, &words, EXCERPT) } else { text };
        let title = if last == Some(*place) { String::new() } else { format!("{}\n", head(&all[*place])) };
        let next = format!("{title}#{} {who}: {text}\n\n", at.0);
        if out.len() + next.len() > MOST - 160 && shown > 0 {
            break;
        }
        out.push_str(&next);
        last = Some(*place);
        shown += 1;
    }
    out.push_str("(These are from other chats, and may be out of date. All of a message: its chat, and from with its number.)");
    Ok(out)
}

fn head(other: &Other) -> String {
    format!("Chat {} \"{}\", {}", other.id, hide(&other.title), other.day)
}

/// What the user and the agents said, with the number of each message in its chat.
fn spoken(chats: &Path, chat: i64) -> Result<Vec<(usize, &'static str, String)>> {
    let db = Connection::open_with_flags(chats, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare("SELECT at, role, text FROM (SELECT row_number() OVER (ORDER BY id) AS at, role, text FROM messages WHERE chat = ?1) WHERE role IN ('user', 'agent')")?;
    let rows = query.query_map([chat], |row| {
        let (at, role, text): (i64, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let user = role == "user";
        Ok((usize::try_from(at).unwrap_or(0), if user { "User" } else { "Agent" }, if user { text } else { split_notes(&text).0 }))
    })?;
    rows.collect()
}
