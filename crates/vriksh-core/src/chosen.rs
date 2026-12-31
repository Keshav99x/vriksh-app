//! The servers that the user added, and where their tools and the skills are on.
//!
//! All of it is off until the user switches it on, for one chat or for a project. A chat follows its project until it
//! gets a choice of its own. A skill can also be on everywhere, and then a project can leave it out. The database never holds the value of a key, only its name.

use crate::servers::Server;
use crate::store::{folder_key, Store};
use rusqlite::{params, Result};
use std::collections::BTreeSet;

/// What a switch is for.
pub fn server_item(id: i64) -> String {
    format!("server {id}")
}

pub fn skill_item(name: &str) -> String {
    format!("skill {name}")
}

/// In place of a project, for what is on in all of them.
const EVERYWHERE: &str = "*";

/// In a project that leaves out what is on everywhere.
fn left_out(item: &str) -> String {
    format!("not {item}")
}

impl Store {
    pub fn servers(&self) -> Result<Vec<Server>> {
        let mut query = self.db.prepare("SELECT id, about FROM added_servers ORDER BY name")?;
        let all = query.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?.collect::<Result<Vec<(i64, String)>>>()?;
        // One that a newer Vriksh wrote in another way is left out, and left as it is.
        Ok(all.into_iter().filter_map(|(id, about)| Some(Server { id, ..serde_json::from_str(&about).ok()? })).collect())
    }

    /// A new one gets its number here.
    pub fn save_server(&self, server: &mut Server) -> Result<()> {
        let about = serde_json::to_string(server).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        if server.id == 0 {
            self.db.execute("INSERT INTO added_servers (name, about) VALUES (?1, ?2)", [&server.name, &about])?;
            server.id = self.db.last_insert_rowid();
            return Ok(());
        }
        self.db.execute("UPDATE added_servers SET name = ?2, about = ?3 WHERE id = ?1", params![server.id, server.name, about]).map(drop)
    }

    pub fn remove_server(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM added_servers WHERE id = ?1", [id])?;
        self.forget_item(&server_item(id))
    }

    /// It is off everywhere.
    pub fn forget_item(&self, item: &str) -> Result<()> {
        self.db.execute("DELETE FROM project_tools WHERE item = ?1 OR item = ?2", [item, &left_out(item)])?;
        self.db.execute("DELETE FROM chat_tools WHERE item = ?1", [item]).map(drop)
    }

    fn items(&self, key: &str) -> Result<BTreeSet<String>> {
        let mut query = self.db.prepare("SELECT item FROM project_tools WHERE project = ?1")?;
        let all = query.query_map([key], |row| row.get(0))?.collect();
        all
    }

    /// What is on in every project that does not leave it out.
    pub fn everywhere_items(&self) -> Result<BTreeSet<String>> {
        self.items(EVERYWHERE)
    }

    pub fn project_items(&self, project: &str) -> Result<BTreeSet<String>> {
        let own = self.items(&folder_key(project))?;
        let mut all = self.everywhere_items()?;
        all.retain(|item| !own.contains(&left_out(item)));
        all.extend(own.into_iter().filter(|item| !item.starts_with("not ")));
        Ok(all)
    }

    /// Projects that left it out have it again when it is switched on everywhere.
    pub fn set_everywhere(&self, item: &str, on: bool) -> Result<()> {
        self.db.execute("DELETE FROM project_tools WHERE item = ?1", [left_out(item)])?;
        self.set_row(EVERYWHERE, item, on)
    }

    fn set_row(&self, key: &str, item: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO project_tools VALUES (?1, ?2)" } else { "DELETE FROM project_tools WHERE project = ?1 AND item = ?2" };
        self.db.execute(sql, [key, item]).map(drop)
    }

    /// What is on in a chat.
    pub fn chat_items(&self, chat: i64, project: &str) -> Result<BTreeSet<String>> {
        let mut all = self.project_items(project)?;
        let mut query = self.db.prepare("SELECT item, chosen FROM chat_tools WHERE chat = ?1")?;
        for own in query.query_map([chat], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)))? {
            match own? {
                (item, true) => _ = all.insert(item),
                (item, false) => _ = all.remove(&item),
            }
        }
        Ok(all)
    }

    pub fn set_chat_item(&self, chat: i64, item: &str, on: bool) -> Result<()> {
        self.db.execute("INSERT INTO chat_tools VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET chosen = ?3", params![chat, item, on]).map(drop)
    }

    pub fn set_project_item(&self, project: &str, item: &str, on: bool) -> Result<()> {
        let key = folder_key(project);
        self.set_row(&key, &left_out(item), !on && self.everywhere_items()?.contains(item))?;
        self.set_row(&key, item, on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_on_everywhere_can_be_left_out_in_one_project() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("chats.db")).unwrap();
        let (item, one, two) = (skill_item("cuts"), "C:/one", "C:/two");
        let on = |project: &str| store.chat_items(0, project).unwrap().contains(&item);
        store.set_everywhere(&item, true).unwrap();
        assert!(on(one) && on(two) && on(""));
        store.set_project_item(one, &item, false).unwrap();
        assert!(!on(one) && on(two));
        store.set_project_item(one, &item, true).unwrap();
        store.set_everywhere(&item, false).unwrap();
        assert!(on(one) && !on(two));
        store.set_everywhere(&item, true).unwrap();
        store.set_project_item(two, &item, false).unwrap();
        store.forget_item(&item).unwrap();
        store.set_everywhere(&item, true).unwrap();
        assert!(on(one) && on(two), "a new skill with an old name begins anew");
    }
}
