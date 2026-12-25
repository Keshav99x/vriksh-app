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

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS chat_tokens (
            chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE,
            fresh INTEGER NOT NULL, again INTEGER NOT NULL, written INTEGER NOT NULL,
            partly INTEGER NOT NULL, since INTEGER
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
