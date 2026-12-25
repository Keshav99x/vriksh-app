//! Projects: a name, one or more folders, and the one of them that work happens in. They are Vriksh's own list.
//! Nothing here makes, changes or deletes a folder.

use crate::store::{folder_key, Store};
use rusqlite::{params, Connection, OptionalExtension, Result, Row};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    /// All of them, with the primary one.
    pub folders: Vec<String>,
    /// Agents work here, and `project.md` is here.
    pub primary: String,
    pub pinned: bool,
}

impl Project {
    pub fn others(&self) -> impl Iterator<Item = &String> {
        self.folders.iter().filter(|f| folder_key(f) != folder_key(&self.primary))
    }

    /// Why this cannot be saved, if there is a reason. `all` are the other projects, and may hold this one too.
    pub fn problem(&self, all: &[Self]) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Give the project a name.".into());
        }
        if self.primary.is_empty() {
            return Some("Add at least one folder.".into());
        }
        let same = all.iter().find(|p| p.id != self.id && folder_key(&p.primary) == folder_key(&self.primary));
        same.map(|p| format!("“{}” already works in {}. Choose another primary folder.", p.name, folder_name(&self.primary)))
    }
}

/// The last part of a path, or all of it for a drive.
pub fn folder_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Adds the tables. An older Vriksh leaves them alone and still opens every chat, because each chat also keeps its folder.
pub(crate) fn prepare(db: &Connection, make: bool) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            folders TEXT NOT NULL,
            main TEXT NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0,
            place INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS chat_projects (
            chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
            project INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS chat_folders (
            chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
            told TEXT NOT NULL
        )",
    )?;
    if !make {
        return Ok(());
    }
    // The folders that had chats become projects, the last used first, and keep their pins.
    let saved: Option<String> = db.query_row("SELECT value FROM settings WHERE name = 'workspace'", [], |row| row.get(0)).optional()?;
    let saved: serde_json::Value = saved.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let pinned: HashSet<String> = crate::claude::strings(&saved["projects"]).iter().map(|p| folder_key(p)).collect();
    let mut query = db.prepare("SELECT id, project FROM chats WHERE project <> '' ORDER BY changed DESC, id DESC")?;
    let chats: Vec<(i64, String)> = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_>>()?;
    let mut made: HashMap<String, i64> = HashMap::new();
    for (chat, folder) in chats {
        let key = folder_key(&folder);
        let project = match made.get(&key) {
            Some(id) => *id,
            None => {
                let place = i64::try_from(made.len()).unwrap_or(0);
                let id = insert(db, &folder_name(&folder), std::slice::from_ref(&folder), &folder, pinned.contains(&key), place)?;
                made.insert(key, id);
                id
            }
        };
        db.execute("INSERT INTO chat_projects (chat, project) VALUES (?1, ?2)", [chat, project])?;
    }
    // Their agents know the folder, and were told to read project.md.
    db.execute("INSERT INTO chat_folders SELECT id, ?1 FROM chats WHERE project <> '' AND conversation IS NOT NULL", ["[]"]).map(drop)
}

fn insert(db: &Connection, name: &str, folders: &[String], primary: &str, pinned: bool, place: i64) -> Result<i64> {
    db.execute(
        "INSERT INTO projects (name, folders, main, pinned, place) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, serde_json::Value::from(folders).to_string(), primary, pinned, place],
    )?;
    Ok(db.last_insert_rowid())
}

fn read(row: &Row) -> Result<Project> {
    let primary: String = row.get("main")?;
    let folders: String = row.get("folders")?;
    let mut folders = serde_json::from_str(&folders).map(|list| crate::claude::strings(&list)).unwrap_or_default();
    if !folders.iter().any(|f| folder_key(f) == folder_key(&primary)) {
        folders.insert(0, primary.clone());
    }
    Ok(Project { id: row.get("id")?, name: row.get("name")?, folders, primary, pinned: row.get("pinned")? })
}

impl Store {
    /// The pinned ones first, and the newest of each before the others.
    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut query = self.db.prepare("SELECT * FROM projects ORDER BY pinned DESC, place, id")?;
        let all = query.query_map([], read)?;
        all.collect()
    }

    /// Saves a new one, on top of the others. Its `id` is not used.
    pub fn add_project(&self, project: &Project) -> Result<i64> {
        let place = self.db.query_row("SELECT coalesce(min(place), 1) - 1 FROM projects", [], |row| row.get(0))?;
        insert(&self.db, project.name.trim(), &project.folders, &project.primary, project.pinned, place)
    }

    /// The project that works in this folder. It is made when there is none, because the user chose the folder.
    pub fn project_for(&self, folder: &str) -> Result<Project> {
        if let Some(found) = self.projects()?.into_iter().find(|p| folder_key(&p.primary) == folder_key(folder)) {
            return Ok(found);
        }
        let mut new = Project { id: 0, name: folder_name(folder), folders: vec![folder.into()], primary: folder.into(), pinned: false };
        new.id = self.add_project(&new)?;
        Ok(new)
    }

    /// Its chats go along when the primary folder changes, with the notes that still wait and the choice to search.
    pub fn save_project(&self, project: &Project) -> Result<()> {
        let change = self.db.unchecked_transaction()?;
        let old: String = change.query_row("SELECT main FROM projects WHERE id = ?1", [project.id], |row| row.get(0))?;
        change.execute(
            "UPDATE projects SET name = ?2, folders = ?3, main = ?4, pinned = ?5 WHERE id = ?1",
            params![project.id, project.name.trim(), serde_json::Value::from(project.folders.as_slice()).to_string(), project.primary, project.pinned],
        )?;
        let (old, new) = (folder_key(&old), folder_key(&project.primary));
        if old != new {
            change.execute("UPDATE chats SET project = ?2, conversation = CASE WHEN agent LIKE 'codex%' THEN conversation END WHERE id IN (SELECT chat FROM chat_projects WHERE project = ?1)", params![project.id, project.primary])?;
            // Where the conversation was let go above, the next one is told about the project from the start.
            change.execute("DELETE FROM chat_folders WHERE chat IN (SELECT id FROM chats WHERE conversation IS NULL)", [])?;
            change.execute("UPDATE waiting_notes SET project = ?2 WHERE project = ?1", [&old, &new])?;
            change.execute("UPDATE waiting_memory SET project = ?2, entry = json_set(entry, '$.folder', ?3) WHERE project = ?1", [&old, &new, &project.primary])?;
            change.execute("INSERT OR IGNORE INTO project_tools SELECT ?2, item FROM project_tools WHERE project = ?1", [&old, &new])?;
            change.execute("INSERT OR IGNORE INTO kept_out SELECT ?2 FROM kept_out WHERE project = ?1", [&old, &new])?;
            change.execute("INSERT OR IGNORE INTO searched_projects SELECT ?2 FROM searched_projects WHERE project = ?1", [&old, &new])?;
        }
        change.commit()
    }

    /// Takes it off the list. Its files and its chats stay.
    pub fn remove_project(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM projects WHERE id = ?1", [id]).map(drop)
    }

    /// Which project each chat belongs to.
    pub fn chat_projects(&self) -> Result<HashMap<i64, i64>> {
        let mut query = self.db.prepare("SELECT chat, project FROM chat_projects")?;
        let all = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        all.collect()
    }

    pub fn set_chat_project(&self, chat: i64, project: i64) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO chat_projects (chat, project) VALUES (?1, ?2)", [chat, project]).map(drop)
    }

    /// The other folders that the agent of this chat was told about. `None` if it has been told nothing yet.
    pub fn told_folders(&self, chat: i64) -> Result<Option<Vec<String>>> {
        let told: Option<String> = self.db.query_row("SELECT told FROM chat_folders WHERE chat = ?1", [chat], |row| row.get(0)).optional()?;
        Ok(told.map(|t| serde_json::from_str(&t).map(|list| crate::claude::strings(&list)).unwrap_or_default()))
    }

    pub fn set_told_folders(&self, chat: i64, told: Option<&[String]>) -> Result<()> {
        match told {
            Some(told) => self.db.execute("INSERT OR REPLACE INTO chat_folders (chat, told) VALUES (?1, ?2)", params![chat, serde_json::Value::from(told).to_string()]),
            None => self.db.execute("DELETE FROM chat_folders WHERE chat = ?1", [chat]),
        }
        .map(drop)
    }
}
