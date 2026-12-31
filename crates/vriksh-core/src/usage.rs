//! How much of an account's limits is used, and the tokens of each chat, as the agents report them.

use crate::agent::AgentKind;
use std::collections::HashMap;
use crate::agent::{Tokens, Usage};
use crate::store::Store;
use rusqlite::{params, Connection, OptionalExtension, Result};
use serde_json::{json, Value};

/// What one account last said about its limits.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Limits {
    pub list: Vec<Usage>,
    /// When it said so, in seconds since 1970.
    pub at: i64,
}

impl Limits {
    /// Puts in what is new. A limit that is not mentioned stays as it was.
    pub fn take(&mut self, news: Vec<Usage>, now: i64) {
        for new in news {
            match self.list.iter_mut().find(|u| u.label == new.label) {
                Some(old) => *old = new,
                None => self.list.push(new),
            }
        }
        self.at = now;
    }

    /// Those that still count. After its reset, nobody knows how much of a limit is used.
    pub fn current(&self, now: i64) -> impl Iterator<Item = &Usage> {
        self.list.iter().filter(move |u| u.resets_at.is_none_or(|at| at > now))
    }
}

/// All tokens of one chat since they are counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    pub tokens: Tokens,
    /// When counting began, if the chat had begun before.
    pub since: Option<i64>,
}

/// What one account used on one day with one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    /// How many days ago, by the clock of this PC. 0 is today.
    pub ago: u32,
    pub account: String,
    pub agent: String,
    /// Empty if the agent did not tell.
    pub model: String,
    pub tokens: Tokens,
}

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS chat_tokens (
            chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
            fresh INTEGER NOT NULL, again INTEGER NOT NULL, written INTEGER NOT NULL,
            partly INTEGER NOT NULL, since INTEGER
        );
        CREATE TABLE IF NOT EXISTS used_tokens (
            day TEXT NOT NULL, account TEXT NOT NULL, agent TEXT NOT NULL, model TEXT NOT NULL,
            fresh INTEGER NOT NULL, again INTEGER NOT NULL, written INTEGER NOT NULL, partly INTEGER NOT NULL,
            PRIMARY KEY (day, account, agent, model)
        );
        CREATE TABLE IF NOT EXISTS account_limits (account TEXT PRIMARY KEY, limits TEXT NOT NULL, at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS last_models (account TEXT PRIMARY KEY, model TEXT, effort TEXT);
        CREATE TABLE IF NOT EXISTS model_names (agent TEXT, id TEXT, name TEXT NOT NULL, PRIMARY KEY (agent, id));",
    )
}

impl Store {
    pub fn tokens(&self, chat: i64) -> Result<Option<Counted>> {
        let mut query = self.db.prepare("SELECT fresh, again, written, partly, since FROM chat_tokens WHERE chat = ?1")?;
        query
            .query_row([chat], |row| {
                let count = |at: usize| row.get::<_, i64>(at).map(|n| u64::try_from(n).unwrap_or(0));
                let tokens = Tokens { fresh: count(0)?, again: count(1)?, written: count(2)?, partly: row.get(3)? };
                Ok(Counted { tokens, since: row.get(4)? })
            })
            .optional()
    }

    pub fn set_tokens(&self, chat: i64, counted: &Counted) -> Result<()> {
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let Counted { tokens, since } = counted;
        self.db.execute(
            "INSERT OR REPLACE INTO chat_tokens (chat, fresh, again, written, partly, since) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![chat, count(tokens.fresh), count(tokens.again), count(tokens.written), tokens.partly, since],
        )?;
        Ok(())
    }

    /// Adds to what an account has used today.
    pub fn add_used(&self, account: &str, agent: AgentKind, model: &str, used: Tokens) -> Result<()> {
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        self.db.execute(
            "INSERT INTO used_tokens (day, account, agent, model, fresh, again, written, partly) VALUES (date('now', 'localtime'), ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (day, account, agent, model) DO UPDATE SET fresh = fresh + excluded.fresh, again = again + excluded.again,
             written = written + excluded.written, partly = max(partly, excluded.partly)",
            params![account, agent.id(), model, count(used.fresh), count(used.again), count(used.written), used.partly],
        )?;
        Ok(())
    }

    /// What all accounts used in the last days, today included, the newest first.
    pub fn used(&self, days: u32) -> Result<Vec<Used>> {
        let mut query = self.db.prepare(
            "SELECT CAST(julianday(date('now', 'localtime')) - julianday(day) AS INTEGER) AS ago, account, agent, model, fresh, again, written, partly
             FROM used_tokens WHERE ago >= 0 AND ago < ?1 ORDER BY ago, account, model",
        )?;
        let rows = query.query_map([days], |row| {
            let count = |at: usize| row.get::<_, i64>(at).map(|n| u64::try_from(n).unwrap_or(0));
            let tokens = Tokens { fresh: count(4)?, again: count(5)?, written: count(6)?, partly: row.get(7)? };
            Ok(Used { ago: row.get(0)?, account: row.get(1)?, agent: row.get(2)?, model: row.get(3)?, tokens })
        })?;
        rows.collect()
    }

    /// The names that an agent last gave its models, by their ids.
    pub fn model_names(&self, agent: AgentKind) -> Result<HashMap<String, String>> {
        let mut query = self.db.prepare("SELECT id, name FROM model_names WHERE agent = ?1")?;
        let rows = query.query_map([agent.id()], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    pub fn set_model_name(&self, agent: AgentKind, id: &str, name: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO model_names (agent, id, name) VALUES (?1, ?2, ?3)", params![agent.id(), id, name]).map(drop)
    }

    /// What each account last said about its limits.
    pub fn limits(&self) -> Result<Vec<(String, Limits)>> {
        let mut query = self.db.prepare("SELECT account, limits, at FROM account_limits")?;
        let rows = query.query_map([], |row| {
            let list: Value = serde_json::from_str(&row.get::<_, String>(1)?).unwrap_or_default();
            let list = list.as_array().into_iter().flatten().filter_map(|u| {
                Some(Usage { label: u["label"].as_str()?.to_owned(), used_percent: u["used"].as_f64()?, resets_at: u["resets"].as_i64() })
            });
            Ok((row.get(0)?, Limits { list: list.collect(), at: row.get(2)? }))
        })?;
        rows.collect()
    }

    pub fn set_limits(&self, account: &str, limits: &Limits) -> Result<()> {
        let list = limits.list.iter().map(|u| json!({ "label": u.label, "used": u.used_percent, "resets": u.resets_at }));
        let list = Value::Array(list.collect()).to_string();
        self.db.execute("INSERT OR REPLACE INTO account_limits (account, limits, at) VALUES (?1, ?2, ?3)", params![account, list, limits.at])?;
        Ok(())
    }

    /// The account belongs to someone else now, or to nobody.
    pub fn forget_limits(&self, account: &str) -> Result<()> {
        self.db.execute("DELETE FROM account_limits WHERE account = ?1", [account])?;
        Ok(())
    }

    /// The model and the effort that the user last chose for an agent.
    pub fn last_model(&self, account: &str) -> Result<(Option<String>, Option<String>)> {
        let mut query = self.db.prepare("SELECT model, effort FROM last_models WHERE account = ?1")?;
        Ok(query.query_row([account], |row| Ok((row.get(0)?, row.get(1)?))).optional()?.unwrap_or_default())
    }

    pub fn set_last_model(&self, account: &str, model: Option<&str>, effort: Option<&str>) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO last_models (account, model, effort) VALUES (?1, ?2, ?3)", params![account, model, effort])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_used_is_added_up_for_each_day_account_and_model() {
        let store = Store::in_memory().unwrap();
        let tokens = |fresh, partly| Tokens { fresh, again: 100, written: 10, partly };
        store.add_used("codex-1", AgentKind::Codex, "luna", tokens(5, false)).unwrap();
        store.add_used("codex-1", AgentKind::Codex, "luna", tokens(7, true)).unwrap();
        store.add_used("codex-1", AgentKind::Codex, "", tokens(1, false)).unwrap();
        store.add_used("codex-2", AgentKind::Codex, "luna", tokens(2, false)).unwrap();
        let old = |days: i64| {
            let sql = "INSERT INTO used_tokens VALUES (date('now', 'localtime', ?1), 'codex-1', 'codex', 'luna', 9, 0, 0, 0)";
            store.db.execute(sql, [format!("-{days} days")]).unwrap();
        };
        old(6);
        old(7);

        let today = store.used(1).unwrap();
        assert_eq!(today.len(), 3);
        let luna = today.iter().find(|u| u.account == "codex-1" && u.model == "luna").unwrap();
        // It is not whole any more once a part of it was not.
        assert_eq!(luna.tokens, Tokens { fresh: 12, again: 200, written: 20, partly: true });
        assert_eq!(store.used(7).unwrap().iter().map(|u| u.ago).collect::<Vec<_>>(), [0, 0, 0, 6]);
        assert_eq!(store.used(30).unwrap().len(), 5);
    }
}
