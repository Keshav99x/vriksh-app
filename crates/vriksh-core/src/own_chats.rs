//! The conversations that agents had in a chat before another one took over, so that they can go on with them.

use crate::store::Store;
use rusqlite::{params, Connection, OptionalExtension, Result};

/// What an agent has of a chat, in its own files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnChat {
    /// Its name for it.
    pub conversation: String,
    /// Where it worked. Most agents find a conversation only in the same folder.
    pub folder: String,
    /// The last message of the chat that it knows.
    pub upto: i64,
    /// The folders of the project, and the lines of the memory, that it was told.
    pub folders: Option<Vec<String>>,
    pub rules: Option<String>,
    pub size: Option<Size>,
}

/// How many tokens a conversation had at its first step and at its last one, and when that was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub first: u64,
    pub now: u64,
    pub at: i64,
}

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS own_chats (
            chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE, account TEXT NOT NULL,
            conversation TEXT NOT NULL, folder TEXT NOT NULL, upto INTEGER NOT NULL, folders TEXT, rules TEXT,
            PRIMARY KEY (chat, account)
        );
        CREATE TABLE IF NOT EXISTS conversation_sizes (
            chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE, account TEXT NOT NULL,
            first INTEGER NOT NULL, now INTEGER NOT NULL, at INTEGER NOT NULL,
            PRIMARY KEY (chat, account)
        );",
    )
}

impl Store {
    pub fn own_chat(&self, chat: i64, account: &str) -> Result<Option<OwnChat>> {
        let mut query = self.db.prepare("SELECT conversation, folder, upto, folders, rules, first, now, sizes.at FROM own_chats LEFT JOIN conversation_sizes AS sizes USING (chat, account) WHERE chat = ?1 AND account = ?2")?;
        query.query_row(params![chat, account], |row| {
            let count = |at: usize| row.get::<_, Option<i64>>(at).map(|n| n.and_then(|n| u64::try_from(n).ok()));
            let size = count(5)?.zip(count(6)?).zip(row.get::<_, Option<i64>>(7)?).map(|((first, now), at)| Size { first, now, at });
            Ok(OwnChat {
                conversation: row.get(0)?,
                folder: row.get(1)?,
                upto: row.get(2)?,
                folders: row.get::<_, Option<String>>(3)?.and_then(|all| serde_json::from_str(&all).ok()),
                rules: row.get(4)?,
                size,
            })
        })
        .optional()
    }

    pub fn set_own_chat(&self, chat: i64, account: &str, own: &OwnChat) -> Result<()> {
        let folders = own.folders.as_ref().and_then(|all| serde_json::to_string(all).ok());
        self.db.execute(
            "INSERT OR REPLACE INTO own_chats (chat, account, conversation, folder, upto, folders, rules) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![chat, account, own.conversation, own.folder, own.upto, folders, own.rules],
        ).map(drop)
    }

    /// A new conversation begins, so the one before is not gone on with any more.
    pub fn forget_own_chat(&self, chat: i64, account: &str) -> Result<()> {
        self.db.execute("DELETE FROM own_chats WHERE chat = ?1 AND account = ?2", params![chat, account])?;
        self.db.execute("DELETE FROM conversation_sizes WHERE chat = ?1 AND account = ?2", params![chat, account]).map(drop)
    }

    pub fn set_size(&self, chat: i64, account: &str, tokens: u64) -> Result<()> {
        self.db.execute(
            "INSERT INTO conversation_sizes (chat, account, first, now, at) VALUES (?1, ?2, ?3, ?3, unixepoch())
             ON CONFLICT (chat, account) DO UPDATE SET now = ?3, at = unixepoch()",
            params![chat, account, i64::try_from(tokens).unwrap_or(i64::MAX)],
        ).map(drop)
    }
}
