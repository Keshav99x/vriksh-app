//! Saved chats, in one SQLite file on this PC.

use crate::accounts::{own_folder, Account, Accounts, FIRST_FIVE};
use crate::agent::AgentKind;
use crate::everywhere::{Change, Kept};
use crate::memory::{self, Entry};
use crate::projects;
use rusqlite::{params, Connection, OptionalExtension, Result, Row};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const VERSION: i64 = 1;
/// After the kind of an agent that was not one of the first five places.
const ADDED: &str = ":added";

/// Copies all chats beside them, as they were. A copy from an earlier try that did not succeed is replaced.
fn back_up(db: &Connection, file: &Path, name: &str) -> Result<()> {
    let failed = |error: std::io::Error| rusqlite::Error::ToSqlConversionFailure(format!("the chats could not be copied first, so nothing was changed: {error}").into());
    let copy = file.with_extension(format!("{name}.db"));
    let unfinished = file.with_extension(format!("{name}.new"));
    if unfinished.exists() {
        std::fs::remove_file(&unfinished).map_err(failed)?;
    }
    db.execute("VACUUM INTO ?1", [unfinished.display().to_string()])?;
    std::fs::rename(&unfinished, &copy).map_err(failed)
}

/// A side chat goes with the chat it is beside.
const ITS_SIDE_CHATS: &str = "DELETE FROM chats WHERE id IN (SELECT chat FROM side_chats WHERE main = ?1)";

/// How many of these copies stay. Those that the user or an older version made are never touched.
const KEPT_FOR_UPDATES: usize = 5;

/// Copies the chats before a new version of the app opens them. Returns where the copy is.
pub fn copy_for_update(file: &Path) -> Result<PathBuf> {
    const NAME: &str = "before-update-";
    let failed = |error: std::io::Error| rusqlite::Error::ToSqlConversionFailure(error.to_string().into());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let name = format!("{NAME}{now:011}");
    back_up(&Connection::open(file)?, file, &name)?;
    let start = format!("{}.{NAME}", file.file_stem().unwrap_or_default().to_string_lossy());
    let ours = |path: &PathBuf| path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(&start)?.strip_suffix(".db")).is_some_and(|n| n.len() == 11 && n.bytes().all(|b| b.is_ascii_digit()));
    let mut copies: Vec<PathBuf> = std::fs::read_dir(file.parent().unwrap_or(Path::new("."))).map_err(failed)?.flatten().map(|entry| entry.path()).filter(ours).collect();
    copies.sort();
    for old in copies.iter().rev().skip(KEPT_FOR_UPDATES) {
        let _ = std::fs::remove_file(old);
    }
    Ok(file.with_extension(format!("{name}.db")))
}

fn add_first_five(db: &Connection) -> Result<()> {
    for (place, (id, kind, name, own)) in FIRST_FIVE.into_iter().enumerate() {
        db.execute(
            "INSERT OR IGNORE INTO agents (id, kind, name, folder, leaves_out, place) VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![id, kind.id(), name, own.then(|| own_folder(id)), i64::try_from(place).unwrap_or(0)],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub id: i64,
    pub title: String,
    pub project: String,
    pub agent: AgentKind,
    /// Which of the agent's accounts, for example `codex-2`.
    pub account: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: String,
    /// The agent's own id for the conversation.
    pub conversation: Option<String>,
    pub open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Agent,
    Tool,
    /// Something the app said, such as a reached limit.
    Note,
}

impl Role {
    fn id(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Agent => "agent",
            Self::Tool => "tool",
            Self::Note => "note",
        }
    }

    fn from_id(id: &str) -> Self {
        match id {
            "user" => Self::User,
            "agent" => Self::Agent,
            "tool" => Self::Tool,
            _ => Self::Note,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: i64,
    pub role: Role,
    pub text: String,
    pub images: Vec<String>,
    /// When it was written, in seconds since 1970.
    pub at: i64,
    /// Whether the user likes it, and whether the agent has been told so.
    pub liked: Option<bool>,
    pub told: bool,
}

/// The same for every way of writing one Windows folder.
pub fn folder_key(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Where the notes of a chat wait that works in a copy, until something of it comes into the project.
pub fn held_notes(chat: i64) -> String {
    format!("copy {chat}")
}

pub struct Store {
    pub(crate) db: Connection,
    /// The connected agents. Everyone who has a copy sees every change.
    pub accounts: Accounts,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        // These chats were made when there were five fixed places. They are copied before anything is changed.
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let move_five = version == 1 && !db.table_exists(None, "agents")?;
        // The same for those from before there were projects. One copy is enough for both.
        let make_projects = version == 1 && !db.table_exists(None, "projects")?;
        if let Some(file) = db.path().filter(|file| make_projects && !file.is_empty()).map(PathBuf::from) {
            back_up(&db, &file, if move_five { "before-agent-list" } else { "before-projects" })?;
        }
        let change = db.transaction()?;
        if version > VERSION {
            return Err(rusqlite::Error::ToSqlConversionFailure(
                "these chats were saved by a newer Vriksh".into(),
            ));
        }
        if version < 1 {
            change.execute_batch(
                "CREATE TABLE chats (
                    id INTEGER PRIMARY KEY,
                    title TEXT NOT NULL,
                    project TEXT NOT NULL,
                    agent TEXT NOT NULL,
                    account TEXT NOT NULL,
                    model TEXT,
                    effort TEXT,
                    mode TEXT NOT NULL,
                    conversation TEXT,
                    open INTEGER NOT NULL,
                    changed INTEGER NOT NULL DEFAULT (unixepoch())
                );
                CREATE TABLE messages (
                    id INTEGER PRIMARY KEY,
                    chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
                    role TEXT NOT NULL,
                    text TEXT NOT NULL,
                    images TEXT NOT NULL,
                    at INTEGER NOT NULL DEFAULT (unixepoch())
                );
                CREATE INDEX messages_by_chat ON messages (chat, id);",
            )?;
        }
        // Added later. An older Vriksh leaves it alone, so the version stays the same.
        change.execute_batch(
            "CREATE TABLE IF NOT EXISTS chat_calls (
                chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
                calls TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS side_chats (
                chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
                main INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS browsing_chats (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS added_servers (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, about TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS project_tools (project TEXT NOT NULL, item TEXT NOT NULL, PRIMARY KEY (project, item));
            CREATE TABLE IF NOT EXISTS chat_tools (
                chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
                item TEXT NOT NULL,
                chosen INTEGER NOT NULL,
                PRIMARY KEY (chat, item)
            );
            CREATE TABLE IF NOT EXISTS likes (
                message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
                liked INTEGER NOT NULL,
                told INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS searched_projects (project TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS kept_out (project TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS waiting_memory (id INTEGER PRIMARY KEY, chat INTEGER NOT NULL, project TEXT NOT NULL, entry TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS memory_saves (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE, changes TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS page_saves (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE, saved TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS sent_memory (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE, parts TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS failed_steps (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS added_messages (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS drafts (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE, saved TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS waiting_messages (id INTEGER PRIMARY KEY AUTOINCREMENT, chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE, saved TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS step_outputs (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE, text TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS helper_steps (message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE, steps TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS job_chats (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE, job INTEGER NOT NULL, place INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS about_me_lines (id INTEGER PRIMARY KEY, chat INTEGER NOT NULL, line TEXT NOT NULL UNIQUE, answered INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS waiting_notes (id INTEGER PRIMARY KEY, project TEXT NOT NULL, entry TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS agents (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                folder TEXT,
                program TEXT,
                leaves_out INTEGER NOT NULL,
                place INTEGER NOT NULL,
                removed INTEGER NOT NULL DEFAULT 0
            )",
        )?;
        if move_five {
            add_first_five(&change)?;
        }
        projects::prepare(&change, make_projects)?;
        crate::usage::prepare(&change)?;
        crate::own_chats::prepare(&change)?;
        crate::points::prepare(&change)?;
        crate::forks::prepare(&change)?;
        crate::look_up::prepare(&change)?;
        change.pragma_update(None, "user_version", VERSION)?;
        change.commit()?;
        let store = Self { db, accounts: Accounts::default() };
        store.read_accounts()?;
        Ok(store)
    }

    fn read_accounts(&self) -> Result<()> {
        let mut query = self.db.prepare("SELECT * FROM agents ORDER BY place, rowid")?;
        let all = query.query_map([], |row| {
            // One of a kind that this version does not know is left out, like its chats.
            let Some(kind) = AgentKind::from_id(&row.get::<_, String>("kind")?) else { return Ok(None) };
            Ok(Some(Account {
                id: row.get("id")?,
                kind,
                name: row.get("name")?,
                folder: row.get("folder")?,
                program: row.get::<_, Option<String>>("program")?.map(PathBuf::from),
                leaves_out: row.get("leaves_out")?,
                removed: row.get("removed")?,
            }))
        })?;
        self.accounts.set(all.collect::<Result<Vec<_>>>()?.into_iter().flatten().collect());
        Ok(())
    }

    /// The five places of earlier versions. Does nothing when they are already there.
    pub fn add_first_five(&self) -> Result<()> {
        add_first_five(&self.db)?;
        self.read_accounts()
    }

    /// Connects one more agent, at the end of the list. `own` gives it a sign-in folder of its own.
    pub fn add_account(&self, kind: AgentKind, own: bool, program: Option<PathBuf>, leaves_out: bool) -> Result<Account> {
        let id = self.accounts.new_id(kind);
        let account = Account {
            name: self.accounts.new_name(kind),
            folder: own.then(|| own_folder(&id)),
            id,
            kind,
            program,
            leaves_out,
            removed: false,
        };
        let program = account.program.as_ref().map(|path| path.display().to_string());
        self.db.execute(
            "INSERT INTO agents (id, kind, name, folder, program, leaves_out, place)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, (SELECT coalesce(max(place), 0) + 1 FROM agents))",
            params![account.id, kind.id(), account.name, account.folder, program, leaves_out],
        )?;
        self.read_accounts()?;
        Ok(account)
    }

    pub fn rename_account(&self, id: &str, name: &str) -> Result<()> {
        self.db.execute("UPDATE agents SET name = ?2 WHERE id = ?1", [id, name])?;
        self.read_accounts()
    }

    pub fn set_leaves_out(&self, id: &str, on: bool) -> Result<()> {
        self.db.execute("UPDATE agents SET leaves_out = ?2 WHERE id = ?1", params![id, on])?;
        self.read_accounts()
    }

    /// Changes places with the one above or below.
    pub fn move_account(&self, id: &str, up: bool) -> Result<()> {
        let mut ids: Vec<String> = self.accounts.all().into_iter().map(|a| a.id).collect();
        let Some(at) = ids.iter().position(|a| a == id) else { return Ok(()) };
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        let Some(to) = to.filter(|to| *to < ids.len()) else { return Ok(()) };
        ids.swap(at, to);
        let change = self.db.unchecked_transaction()?;
        for (place, id) in ids.iter().enumerate() {
            change.execute("UPDATE agents SET place = ?2 WHERE id = ?1", params![id, i64::try_from(place).unwrap_or(i64::MAX)])?;
        }
        change.commit()?;
        self.read_accounts()
    }

    /// Takes it off the list. Its name stays for the chats that it had.
    pub fn remove_account(&self, id: &str) -> Result<()> {
        self.db.execute("UPDATE agents SET removed = 1 WHERE id = ?1", [id])?;
        self.read_accounts()
    }

    /// How a chat's agent is written down. An older version with only the five places would run any other agent with
    /// the wrong sign-in, so it gets a word there that it does not know, and leaves the chat out of its list.
    fn kind_of(&self, chat: &Chat) -> String {
        let known = FIRST_FIVE.iter().any(|a| a.0 == chat.account) && self.accounts.known(&chat.account).is_none_or(|a| a.is_first_five());
        if known { chat.agent.id().to_owned() } else { format!("{}{ADDED}", chat.agent.id()) }
    }

    /// Saves a new chat and returns its id. The `id` in `chat` is not used.
    pub fn add_chat(&self, chat: &Chat) -> Result<i64> {
        let write = self.db.unchecked_transaction()?;
        let id = self.insert_chat(&write, chat)?;
        write.commit()?;
        Ok(id)
    }

    pub(crate) fn insert_chat(&self, write: &Connection, chat: &Chat) -> Result<i64> {
        // Standalone working folders and notes are keyed by this ID, even after deletion.
        let id = write.query_row(
            "INSERT INTO chats (id, title, project, agent, account, model, effort, mode, conversation, open)
             VALUES (MAX(COALESCE((SELECT MAX(id) FROM chats), 0),
                         COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE name = 'last chat id'), 0)) + 1,
                     ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) RETURNING id",
            params![
                chat.title, chat.project, self.kind_of(chat), chat.account, chat.model, chat.effort,
                chat.mode, chat.conversation, chat.open
            ], |row| row.get::<_, i64>(0),
        )?;
        write.execute("INSERT OR REPLACE INTO settings VALUES ('last chat id', ?1)", [id.to_string()])?;
        Ok(id)
    }

    pub fn save_chat(&self, chat: &Chat) -> Result<()> {
        self.db.execute(
            "UPDATE chats SET title = ?2, project = ?3, agent = ?4, account = ?5, model = ?6,
                effort = ?7, mode = ?8, conversation = ?9, open = ?10, changed = unixepoch()
             WHERE id = ?1",
            params![
                chat.id, chat.title, chat.project, self.kind_of(chat), chat.account, chat.model,
                chat.effort, chat.mode, chat.conversation, chat.open
            ],
        )?;
        Ok(())
    }

    /// Only its model and effort. The chat does not count as used.
    pub fn set_model(&self, chat: &Chat) -> Result<()> {
        self.db.execute("UPDATE chats SET model = ?2, effort = ?3 WHERE id = ?1", params![chat.id, chat.model, chat.effort])?;
        Ok(())
    }

    /// All chats, the last used first. A chat of an agent this version does not know is left out, and so are side chats.
    pub fn chats(&self) -> Result<Vec<Chat>> {
        let mut query = self.db.prepare("SELECT * FROM chats WHERE id NOT IN (SELECT chat FROM side_chats) ORDER BY changed DESC, id DESC")?;
        let chats = query.query_map([], read_chat)?.collect::<Result<Vec<_>>>()?;
        Ok(chats.into_iter().flatten().collect())
    }

    /// The chats with this text in them, the last used first. The search stays on this PC.
    pub fn history(&self, term: &str) -> Result<Vec<i64>> {
        let mut query = self.db.prepare(
            "SELECT id FROM chats
             WHERE id NOT IN (SELECT chat FROM side_chats)
             AND (?1 = '' OR instr(lower(title), lower(?1)) OR instr(lower(project), lower(?1))
             OR EXISTS (SELECT 1 FROM messages WHERE chat = chats.id AND instr(lower(text), lower(?1))))
             ORDER BY changed DESC, id DESC")?;
        let rows = query.query_map([term], |r| r.get(0))?;
        rows.collect()
    }

    /// When something was last said in a chat, in seconds since 1970.
    pub fn last_used(&self, chat: i64) -> Result<i64> {
        let sql = "SELECT coalesce((SELECT max(at) FROM messages WHERE chat = chats.id), changed) FROM chats WHERE id = ?1";
        self.db.query_row(sql, [chat], |row| row.get(0))
    }

    pub fn chat(&self, id: i64) -> Result<Option<Chat>> {
        let mut query = self.db.prepare("SELECT * FROM chats WHERE id = ?1")?;
        Ok(query.query_row([id], read_chat).optional()?.flatten())
    }

    /// Saves a new side chat beside the chat `main`, which had none.
    pub fn add_side_chat(&self, main: i64, chat: &Chat) -> Result<i64> {
        let id = self.add_chat(chat)?;
        self.db.execute("INSERT INTO side_chats (chat, main) VALUES (?1, ?2)", [id, main])?;
        Ok(id)
    }

    /// The side chat of the chat `main`, if it has one.
    pub fn side_chat(&self, main: i64) -> Result<Option<Chat>> {
        let mut query = self.db.prepare("SELECT chats.* FROM chats JOIN side_chats ON chat = id WHERE main = ?1 ORDER BY id DESC LIMIT 1")?;
        Ok(query.query_row([main], read_chat).optional()?.flatten())
    }

    /// How this chat's agent may ask other agents, if the user chose.
    pub fn calls(&self, chat: i64) -> Result<Option<String>> {
        self.db.query_row("SELECT calls FROM chat_calls WHERE chat = ?1", [chat], |row| row.get(0)).optional()
    }

    pub fn set_calls(&self, chat: i64, calls: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO chat_calls (chat, calls) VALUES (?1, ?2)", params![chat, calls])?;
        Ok(())
    }

    /// Keeps a finished task until it is in the project's `project.md`.
    pub fn add_notes(&self, project: &str, entry: &Entry) -> Result<()> {
        let text = serde_json::to_string(entry).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.db.execute("INSERT INTO waiting_notes (project, entry) VALUES (?1, ?2)", params![folder_key(project), text]).map(drop)
    }

    /// The tasks that are not in `project.md` yet, oldest first.
    pub fn notes(&self, project: &str) -> Result<Vec<(i64, Entry)>> {
        let mut found = self.db.prepare("SELECT id, entry FROM waiting_notes WHERE project = ?1 ORDER BY id")?;
        let rows = found.query_map([folder_key(project)], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        let mut notes = Vec::new();
        for row in rows {
            let (id, text) = row?;
            if let Ok(entry) = serde_json::from_str(&text) {
                notes.push((id, entry));
            }
        }
        Ok(notes)
    }

    pub fn drop_notes(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM waiting_notes WHERE id = ?1", [id]).map(drop)
    }

    /// The notes that wait under one name go to another, or away.
    pub fn move_notes(&self, from: &str, to: Option<&str>) -> Result<()> {
        match to {
            Some(to) => self.db.execute("UPDATE waiting_notes SET project = ?2 WHERE project = ?1", [folder_key(from), folder_key(to)]),
            None => self.db.execute("DELETE FROM waiting_notes WHERE project = ?1", [folder_key(from)]),
        }
        .map(drop)
    }

    /// Of the notes from a copy those go to the project that are true of it. See [`Entry::part`].
    pub fn part_notes(&self, from: &str, project: &str, taken: &[String], left: &[String]) -> Result<()> {
        let change = self.db.unchecked_transaction()?;
        for (id, entry) in self.notes(from)? {
            self.drop_notes(id)?;
            let (now, later) = entry.part(taken, left);
            self.add_notes(project, &now)?;
            if let Some(later) = later {
                self.add_notes(from, &later)?;
            }
        }
        change.commit()
    }

    /// The chats that do one job together: which job, and the place among them.
    pub fn jobs(&self) -> Result<HashMap<i64, (i64, i64)>> {
        let mut query = self.db.prepare("SELECT chat, job, place FROM job_chats")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
        rows.collect()
    }

    pub fn set_job(&self, chat: i64, job: Option<(i64, i64)>) -> Result<()> {
        match job {
            Some((job, place)) => self.db.execute("INSERT OR REPLACE INTO job_chats VALUES (?1, ?2, ?3)", [chat, job, place]),
            None => self.db.execute("DELETE FROM job_chats WHERE chat = ?1", [chat]),
        }
        .map(drop)
    }

    /// The projects that the user keeps out of the memory.
    pub fn kept_out(&self) -> Result<Vec<String>> {
        let mut query = self.db.prepare("SELECT project FROM kept_out")?;
        let all = query.query_map([], |row| row.get(0))?;
        all.collect()
    }

    /// What still waits for the memory goes too when a project is kept out.
    pub fn set_kept_out(&self, project: &str, out: bool) -> Result<()> {
        let key = folder_key(project);
        if out {
            self.db.execute("DELETE FROM waiting_memory WHERE project = ?1", [&key])?;
            self.db.execute("INSERT OR IGNORE INTO kept_out VALUES (?1)", [key]).map(drop)
        } else {
            self.db.execute("DELETE FROM kept_out WHERE project = ?1", [key]).map(drop)
        }
    }

    /// Keeps something for the memory until it is written there.
    pub fn add_kept(&self, chat: i64, kept: &Kept) -> Result<()> {
        self.db.execute("INSERT INTO waiting_memory (chat, project, entry) VALUES (?1, ?2, ?3)", params![chat, folder_key(&kept.folder), json(kept)?]).map(drop)
    }

    pub fn waiting_kept(&self, chat: i64) -> Result<Vec<(i64, Kept)>> {
        let mut query = self.db.prepare("SELECT id, entry FROM waiting_memory WHERE chat = ?1 ORDER BY id")?;
        let rows = query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        let rows: Vec<(i64, String)> = rows.collect::<Result<_>>()?;
        Ok(rows.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect())
    }

    pub fn drop_kept(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM waiting_memory WHERE id = ?1", [id]).map(drop)
    }

    /// What a message saved to the memory, so that it can be taken back.
    pub fn set_saved(&self, message: i64, changes: Option<&[Change]>) -> Result<()> {
        match changes {
            Some(changes) => self.db.execute("INSERT OR REPLACE INTO memory_saves VALUES (?1, ?2)", params![message, json(changes)?]),
            None => self.db.execute("DELETE FROM memory_saves WHERE message = ?1", [message]),
        }
        .map(drop)
    }

    pub fn saved(&self, chat: i64) -> Result<HashMap<i64, Vec<Change>>> {
        let mut query = self.db.prepare("SELECT message, changes FROM memory_saves WHERE message IN (SELECT id FROM messages WHERE chat = ?1)")?;
        let rows = query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        let rows: Vec<(i64, String)> = rows.collect::<Result<_>>()?;
        Ok(rows.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect())
    }

    /// What a message saved to `project.md`.
    pub fn set_page_saved(&self, message: i64, saved: Option<&memory::Saved>) -> Result<()> {
        match saved {
            Some(saved) => self.db.execute("INSERT OR REPLACE INTO page_saves VALUES (?1, ?2)", params![message, json(saved)?]),
            None => self.db.execute("DELETE FROM page_saves WHERE message = ?1", [message]),
        }
        .map(drop)
    }

    pub fn page_saved(&self, chat: i64) -> Result<HashMap<i64, memory::Saved>> {
        let mut query = self.db.prepare("SELECT message, saved FROM page_saves WHERE message IN (SELECT id FROM messages WHERE chat = ?1)")?;
        let rows = query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        let rows: Vec<(i64, String)> = rows.collect::<Result<_>>()?;
        Ok(rows.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect())
    }

    /// Keep the redacted text from send time, since the files may change later.
    pub fn set_sent_memory(&self, message: i64, parts: &[(String, String)]) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO sent_memory VALUES (?1, ?2)", params![message, json(parts)?]).map(drop)
    }

    pub fn sent_memory(&self, chat: i64, from: i64, to: i64) -> Result<HashMap<i64, Vec<(String, String)>>> {
        let mut query = self.db.prepare("SELECT message, parts FROM sent_memory JOIN messages ON message = id WHERE chat = ?1 AND id BETWEEN ?2 AND ?3")?;
        let rows = query.query_map(params![chat, from, to], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        let rows: Vec<(i64, String)> = rows.collect::<Result<_>>()?;
        Ok(rows.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect())
    }

    /// A step of an agent that failed, so that it is still told after a restart.
    pub fn step_failed(&self, message: i64) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO failed_steps VALUES (?1)", [message]).map(drop)
    }

    pub fn failed_steps(&self, chat: i64) -> Result<Vec<i64>> {
        let mut query = self.db.prepare("SELECT message FROM failed_steps WHERE message IN (SELECT id FROM messages WHERE chat = ?1)")?;
        let rows = query.query_map([chat], |row| row.get(0))?;
        rows.collect()
    }

    /// A message that the agent read in the middle of its work, so it belongs to the request before it.
    pub fn set_added(&self, message: i64) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO added_messages VALUES (?1)", [message]).map(drop)
    }

    pub fn added(&self, chat: i64) -> Result<Vec<i64>> {
        let mut query = self.db.prepare("SELECT message FROM added_messages WHERE message IN (SELECT id FROM messages WHERE chat = ?1)")?;
        let rows = query.query_map([chat], |row| row.get(0))?;
        rows.collect()
    }

    /// What is typed in this chat but not sent.
    pub fn draft(&self, chat: i64) -> Result<Option<String>> {
        self.db.query_row("SELECT saved FROM drafts WHERE chat = ?1", [chat], |row| row.get(0)).optional()
    }

    pub fn set_draft(&self, chat: i64, draft: Option<&str>) -> Result<()> {
        match draft {
            Some(draft) => self.db.execute("INSERT OR REPLACE INTO drafts VALUES (?1, ?2)", params![chat, draft]),
            None => self.db.execute("DELETE FROM drafts WHERE chat = ?1", [chat]),
        }
        .map(drop)
    }

    /// Messages that wait until the agent has finished, in their order.
    pub fn waiting(&self, chat: i64) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare("SELECT id, saved FROM waiting_messages WHERE chat = ?1 ORDER BY id")?;
        let all = query.query_map([chat], |row| Ok((row.get(0)?, row.get(1)?)))?;
        all.collect()
    }

    pub fn add_waiting(&self, chat: i64, message: &str) -> Result<i64> {
        self.db.execute("INSERT INTO waiting_messages (chat, saved) VALUES (?1, ?2)", params![chat, message])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn set_waiting(&self, id: i64, message: &str) -> Result<()> {
        self.db.execute("UPDATE waiting_messages SET saved = ?2 WHERE id = ?1", params![id, message]).map(drop)
    }

    pub fn drop_waiting(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM waiting_messages WHERE id = ?1", [id]).map(drop)
    }

    /// The end of what a command said, for an agent that looks it up later. The caller has hidden what is secret.
    pub fn set_output(&self, message: i64, text: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO step_outputs VALUES (?1, ?2)", params![message, text]).map(drop)
    }

    pub fn output(&self, message: i64) -> Result<Option<String>> {
        self.db.query_row("SELECT text FROM step_outputs WHERE message = ?1", [message], |row| row.get(0)).optional()
    }

    /// What the helper did that a step started, in the words of the app.
    pub fn set_helper_steps(&self, message: i64, steps: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO helper_steps VALUES (?1, ?2)", params![message, steps]).map(drop)
    }

    pub fn helper_steps(&self, message: i64) -> Result<Option<String>> {
        self.db.query_row("SELECT steps FROM helper_steps WHERE message = ?1", [message], |row| row.get(0)).optional()
    }

    /// Asks the user about a line for `about-me.md`. After a no it is only asked `again` when they bring it up themselves.
    pub fn propose(&self, chat: i64, line: &str, again: bool) -> Result<()> {
        if again {
            self.db.execute("DELETE FROM about_me_lines WHERE line = ?1 AND answered", [line])?;
        }
        self.db.execute("INSERT OR IGNORE INTO about_me_lines (chat, line) VALUES (?1, ?2)", params![chat, line]).map(drop)
    }

    pub fn proposals(&self, chat: i64) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare("SELECT id, line FROM about_me_lines WHERE chat = ?1 AND NOT answered ORDER BY id")?;
        let all = query.query_map([chat], |row| Ok((row.get(0)?, row.get(1)?)))?;
        all.collect()
    }

    /// The same line is not asked about again after a no. After a yes it is in the page, where the user may delete it.
    pub fn answered(&self, proposal: i64, yes: bool) -> Result<()> {
        let change = if yes { "DELETE FROM about_me_lines WHERE id = ?1" } else { "UPDATE about_me_lines SET answered = 1 WHERE id = ?1" };
        self.db.execute(change, [proposal]).map(drop)
    }

    /// Everything about the memory that is not in its folder, other than which projects are kept out.
    pub fn clear_memory(&self) -> Result<()> {
        self.db.execute_batch("DELETE FROM waiting_memory; DELETE FROM memory_saves; DELETE FROM about_me_lines;
            DELETE FROM waiting_notes WHERE project LIKE 'standalone:%'; DELETE FROM settings WHERE name LIKE 'taken out %';")
    }

    /// Whether agents may search this project's documents and code. Kept here and not in the
    /// project, so that a downloaded project cannot turn it on.
    pub fn setting(&self, name: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT value FROM settings WHERE name = ?1", [name], |row| row.get(0)).optional()
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", [name, value]).map(drop)
    }

    /// As if it had never been set.
    pub fn drop_setting(&self, name: &str) -> Result<()> {
        self.db.execute("DELETE FROM settings WHERE name = ?1", [name]).map(drop)
    }

    pub fn searched(&self, project: &str) -> Result<bool> {
        self.db.query_row("SELECT count(*) FROM searched_projects WHERE project = ?1", [folder_key(project)], |row| row.get::<_, i64>(0)).map(|n| n > 0)
    }

    pub fn set_searched(&self, project: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO searched_projects VALUES (?1)" } else { "DELETE FROM searched_projects WHERE project = ?1" };
        self.db.execute(sql, [folder_key(project)]).map(drop)
    }

    /// Deletes the chat and all its messages. Stop its agent first.
    /// Removes a chat in which nothing was ever said and nothing is typed, also not beside it. The database itself is asked, so a chat whose messages
    /// could not be shown is never taken for an empty one.
    pub fn delete_if_empty(&self, id: i64) -> Result<bool> {
        let gone = self.db.execute(
            "DELETE FROM chats WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM messages WHERE chat = ?1)
             AND NOT EXISTS (SELECT 1 FROM drafts WHERE chat = ?1 OR chat IN (SELECT chat FROM side_chats WHERE main = ?1))",
            [id],
        )?;
        if gone > 0 {
            self.db.execute(ITS_SIDE_CHATS, [id])?;
        }
        Ok(gone > 0)
    }

    /// Only after the user said yes.
    pub fn delete_chat(&self, id: i64) -> Result<()> {
        let write = self.db.unchecked_transaction()?;
        write.execute("DELETE FROM waiting_notes WHERE project = ?1", [format!("{}{id}", crate::everywhere::STANDALONE_QUEUE)])?;
        write.execute("DELETE FROM waiting_notes WHERE project = ?1", [held_notes(id)])?;
        write.execute("DELETE FROM settings WHERE name = ?1", [format!("turn {id}")])?;
        write.execute("DELETE FROM settings WHERE name IN (SELECT 'turn ' || chat FROM side_chats WHERE main = ?1)", [id])?;
        write.execute(ITS_SIDE_CHATS, [id])?;
        write.execute("DELETE FROM settings WHERE name IN (?1, ?2)", [format!("told {id}"), format!("go on {id}")])?;
        write.execute("DELETE FROM chats WHERE id = ?1", [id])?;
        write.commit()
    }

    pub fn add_message(&self, chat: i64, role: Role, text: &str, images: &[String]) -> Result<i64> {
        let images = serde_json::Value::from(images).to_string();
        self.db.execute(
            "INSERT INTO messages (chat, role, text, images) VALUES (?1, ?2, ?3, ?4)",
            params![chat, role.id(), text, images],
        )?;
        let id = self.db.last_insert_rowid();
        self.db.execute("UPDATE chats SET changed = unixepoch() WHERE id = ?1", [chat])?;
        Ok(id)
    }

    /// Replaces a message's text, for example as a reply grows.
    pub fn set_text(&self, message: i64, text: &str) -> Result<()> {
        self.db.execute("UPDATE messages SET text = ?2 WHERE id = ?1", params![message, text])?;
        Ok(())
    }

    /// What the user thinks of a reply. `None` takes it back.
    pub fn set_liked(&self, message: i64, liked: Option<bool>) -> Result<()> {
        match liked {
            Some(liked) => self.db.execute("INSERT OR REPLACE INTO likes (message, liked) VALUES (?1, ?2)", params![message, liked]),
            None => self.db.execute("DELETE FROM likes WHERE message = ?1", [message]),
        }
        .map(drop)
    }

    pub fn set_like_told(&self, message: i64) -> Result<()> {
        self.db.execute("UPDATE likes SET told = 1 WHERE message = ?1", [message]).map(drop)
    }

    pub fn count_before(&self, chat: i64, message: i64) -> Result<usize> {
        let count: i64 = self.db.query_row("SELECT count(*) FROM messages WHERE chat = ?1 AND id < ?2", [chat, message], |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// The oldest messages of a chat, up to `before`.
    pub fn first_messages(&self, chat: i64, before: i64, limit: i64) -> Result<Vec<Message>> {
        let sql = "SELECT max(id) FROM (SELECT id FROM messages WHERE chat = ?1 AND id < ?2 ORDER BY id LIMIT ?3)";
        let last: Option<i64> = self.db.query_row(sql, [chat, before, limit], |row| row.get(0))?;
        last.map_or(Ok(Vec::new()), |last| self.messages(chat, Some(last + 1), usize::MAX))
    }

    /// Up to `limit` messages before `before` (or the newest), oldest first.
    /// The messages from this one on, with a few before it, up to `end`.
    pub fn messages_since(&self, chat: i64, message: i64, more: usize, end: i64) -> Result<Vec<Message>> {
        let begin: i64 = self.db.query_row(
            "SELECT coalesce(min(id), ?2) FROM (SELECT id FROM messages WHERE chat = ?1 AND id <= ?2 ORDER BY id DESC LIMIT ?3)",
            params![chat, message, i64::try_from(more).unwrap_or_default() + 1],
            |row| row.get(0),
        )?;
        let count: i64 = self.db.query_row("SELECT count(*) FROM messages WHERE chat = ?1 AND id >= ?2 AND id < ?3", params![chat, begin, end], |row| row.get(0))?;
        self.messages(chat, Some(end), usize::try_from(count).unwrap_or_default())
    }

    pub fn messages(&self, chat: i64, before: Option<i64>, limit: usize) -> Result<Vec<Message>> {
        let mut query = self.db.prepare(
            "SELECT id, role, text, images, at, liked, coalesce(told, 0) FROM messages LEFT JOIN likes ON message = id
             WHERE chat = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = query.query_map(params![chat, before.unwrap_or(i64::MAX), limit], |row| {
            let images: String = row.get(3)?;
            Ok(Message {
                id: row.get(0)?,
                role: Role::from_id(&row.get::<_, String>(1)?),
                text: row.get(2)?,
                images: serde_json::from_str::<serde_json::Value>(&images)
                    .map(|list| crate::claude::strings(&list))
                    .unwrap_or_default(),
                at: row.get(4)?,
                liked: row.get(5)?,
                told: row.get(6)?,
            })
        })?;
        let mut messages = rows.collect::<Result<Vec<_>>>()?;
        messages.reverse();
        Ok(messages)
    }
}

fn read_chat(row: &Row) -> Result<Option<Chat>> {
    let Some(agent) = AgentKind::from_id(row.get::<_, String>("agent")?.trim_end_matches(ADDED)) else { return Ok(None) };
    Ok(Some(Chat {
        id: row.get("id")?,
        title: row.get("title")?,
        project: row.get("project")?,
        agent,
        account: row.get("account")?,
        model: row.get("model")?,
        effort: row.get("effort")?,
        mode: row.get("mode")?,
        conversation: row.get("conversation")?,
        open: row.get("open")?,
    }))
}

fn json(what: &(impl serde::Serialize + ?Sized)) -> Result<String> {
    serde_json::to_string(what).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
