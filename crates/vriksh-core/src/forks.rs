//! A chat that goes on from an earlier place: as a branch beside it, or in its own place. Nothing that was said is lost.
//! Also the two marks that a chat can have: its end was not seen yet, and it is put away.

use crate::store::{Chat, Store};
use rusqlite::{params, Connection, Result};
use std::collections::HashSet;

/// A mark of a chat that the lists show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Its agent has ended, and the user has not looked since.
    Unread,
    /// The user is done with it, so it stands apart from the others.
    PutAway,
}

impl Mark {
    fn table(self) -> &'static str {
        match self {
            Self::Unread => "unread_chats",
            Self::PutAway => "put_away_chats",
        }
    }
}

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS unread_chats (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE);
         CREATE TABLE IF NOT EXISTS put_away_chats (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE);",
    )
}

impl Store {
    pub fn marked(&self, mark: Mark) -> Result<HashSet<i64>> {
        let mut query = self.db.prepare(&format!("SELECT chat FROM {}", mark.table()))?;
        let rows = query.query_map([], |row| row.get(0))?;
        rows.collect()
    }

    pub fn set_mark(&self, chat: i64, mark: Mark, on: bool) -> Result<()> {
        let table = mark.table();
        let sql = if on { format!("INSERT OR IGNORE INTO {table} SELECT id FROM chats WHERE id = ?1") } else { format!("DELETE FROM {table} WHERE chat = ?1") };
        self.db.execute(&sql, [chat]).map(drop)
    }

    /// Saves `branch` as a new chat with all messages of the chat `from` up to and with `upto`. Returns its id.
    /// What changed files and memory can be taken back only where it happened.
    pub fn branch(&self, from: i64, upto: i64, branch: &Chat) -> Result<i64> {
        let write = self.db.unchecked_transaction()?;
        let id = self.insert_chat(&write, branch)?;
        copy_choices(&write, from, id)?;
        let base: i64 = write.query_row("SELECT coalesce(max(id), 0) FROM messages", [], |row| row.get(0))?;
        copy_messages(&write, from, id, upto.saturating_add(1), base.max(0))?;
        write.commit()?;
        Ok(id)
    }

    /// The chat goes on before the message `cut`. That one and all after it go to a new chat, `later`, which also gets a
    /// copy of what was said before, and the conversation that the agent has of all of it. Returns the id of the new chat.
    pub fn go_back(&self, chat: i64, cut: i64, later: &Chat) -> Result<i64> {
        let write = self.db.unchecked_transaction()?;
        let id = self.insert_chat(&write, later)?;
        copy_choices(&write, chat, id)?;
        // Messages stand in the order of their ids, and those that move keep theirs, so the copies get lower ones.
        let base: i64 = write.query_row("SELECT min(coalesce(min(id), 0), 0) - 1 - (SELECT count(*) FROM messages WHERE chat = ?1 AND id < ?2) FROM messages", [chat, cut], |row| row.get(0))?;
        copy_messages(&write, chat, id, cut, base)?;
        write.execute("UPDATE points SET chat = ?2 WHERE chat = ?1 AND message >= ?3", [chat, id, cut])?;
        write.execute("UPDATE messages SET chat = ?2 WHERE chat = ?1 AND id >= ?3", [chat, id, cut])?;
        // An agent that was here only before that place still has a conversation that fits.
        write.execute(
            "UPDATE own_chats SET chat = ?2 WHERE chat = ?1 AND (upto >= ?3 OR conversation = (SELECT conversation FROM chats WHERE id = ?1))",
            [chat, id, cut],
        )?;
        write.execute("UPDATE conversation_sizes SET chat = ?2 WHERE chat = ?1 AND account NOT IN (SELECT account FROM own_chats WHERE chat = ?1)", [chat, id])?;
        write.execute("UPDATE chat_folders SET chat = ?2 WHERE chat = ?1", [chat, id])?;
        write.execute("UPDATE settings SET name = ?2 WHERE name = ?1", [format!("told {chat}"), format!("told {id}")])?;
        write.execute("UPDATE chats SET conversation = NULL WHERE id = ?1", [chat])?;
        write.execute("INSERT OR IGNORE INTO put_away_chats VALUES (?1)", [id])?;
        write.commit()?;
        Ok(id)
    }
}

/// Its project, its tools and what its agent may ask others.
fn copy_choices(db: &Connection, from: i64, to: i64) -> Result<()> {
    for sql in [
        "INSERT INTO chat_projects (chat, project) SELECT ?2, project FROM chat_projects WHERE chat = ?1",
        "INSERT INTO chat_tools (chat, item, chosen) SELECT ?2, item, chosen FROM chat_tools WHERE chat = ?1",
        "INSERT INTO chat_calls (chat, calls) SELECT ?2, calls FROM chat_calls WHERE chat = ?1",
        "INSERT INTO browsing_chats (chat) SELECT ?2 FROM browsing_chats WHERE chat = ?1",
    ] {
        db.execute(sql, [from, to])?;
    }
    Ok(())
}

/// Copies the messages before `cut`, with what belongs to them. The first copy gets the id after `base`.
fn copy_messages(db: &Connection, from: i64, to: i64, cut: i64, base: i64) -> Result<()> {
    db.execute_batch("CREATE TEMP TABLE IF NOT EXISTS copied (old INTEGER PRIMARY KEY, new INTEGER NOT NULL); DELETE FROM temp.copied;")?;
    db.execute("INSERT INTO temp.copied SELECT id, ?3 + row_number() OVER (ORDER BY id) FROM messages WHERE chat = ?1 AND id < ?2", [from, cut, base])?;
    db.execute("INSERT INTO messages (id, chat, role, text, images, at) SELECT new, ?1, role, text, images, at FROM messages JOIN temp.copied ON old = id", [to])?;
    db.execute("INSERT INTO points (chat, kind, line, message) SELECT ?2, kind, line, new FROM points JOIN temp.copied ON old = message WHERE chat = ?1 ORDER BY points.id", params![from, to])?;
    db.execute_batch(
        "INSERT INTO likes (message, liked, told) SELECT new, liked, told FROM likes JOIN temp.copied ON old = message;
         INSERT INTO failed_steps (message) SELECT new FROM failed_steps JOIN temp.copied ON old = message;
         INSERT INTO added_messages (message) SELECT new FROM added_messages JOIN temp.copied ON old = message;
         INSERT INTO step_outputs (message, text) SELECT new, text FROM step_outputs JOIN temp.copied ON old = message;
         INSERT INTO sent_memory (message, parts) SELECT new, parts FROM sent_memory JOIN temp.copied ON old = message;
         INSERT INTO helper_steps (message, steps) SELECT new, steps FROM helper_steps JOIN temp.copied ON old = message;
         DROP TABLE temp.copied;",
    )
}
