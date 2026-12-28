//! What was decided, refused and left open in a chat. Each line belongs to the message that it came from.

use crate::store::Store;
use rusqlite::{params, Connection, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    Decided,
    Refused,
    Open,
}

impl PointKind {
    fn name(self) -> &'static str {
        match self {
            Self::Decided => "decided",
            Self::Refused => "refused",
            Self::Open => "open",
        }
    }

    fn named(name: &str) -> Self {
        match name {
            "refused" => Self::Refused,
            "open" => Self::Open,
            _ => Self::Decided,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    pub id: i64,
    pub kind: PointKind,
    pub line: String,
    /// The message that it came from. When that one is deleted, the line goes too.
    pub message: i64,
}

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS points (
            id INTEGER PRIMARY KEY,
            chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            line TEXT NOT NULL,
            message INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS points_by_chat ON points (chat);
        CREATE INDEX IF NOT EXISTS points_by_message ON points (message);",
    )
}

impl Store {
    /// In the order in which they were said.
    pub fn points(&self, chat: i64) -> Result<Vec<Point>> {
        let mut query = self.db.prepare("SELECT id, kind, line, message FROM points WHERE chat = ?1 ORDER BY message, id")?;
        let rows = query.query_map([chat], |row| {
            Ok(Point { id: row.get(0)?, kind: PointKind::named(&row.get::<_, String>(1)?), line: row.get(2)?, message: row.get(3)? })
        })?;
        rows.collect()
    }

    pub fn add_point(&self, chat: i64, kind: PointKind, line: &str, message: i64) -> Result<()> {
        self.db.execute("INSERT INTO points (chat, kind, line, message) VALUES (?1, ?2, ?3, ?4)", params![chat, kind.name(), line, message]).map(drop)
    }

    pub fn drop_point(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM points WHERE id = ?1", [id]).map(drop)
    }
}
