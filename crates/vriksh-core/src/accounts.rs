//! The agents that the user has connected, with their own names and in their own order.

use crate::agent::AgentKind;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// One connected agent. It says where a sign-in is kept, and never holds one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Never changes and is never used again, because chats refer to it.
    pub id: String,
    pub kind: AgentKind,
    pub name: String,
    /// Its own sign-in folder inside the app's data folder. `None` is the sign-in this PC's own program uses.
    pub folder: Option<String>,
    /// `None` is the program that the app finds by itself.
    pub program: Option<PathBuf>,
    /// Whether it does not get the PC's variables that send it to another server, key or model.
    pub leaves_out: bool,
    /// Kept for the names in old chats.
    pub removed: bool,
}

/// The five places there were before the list could change: id, kind, name, and whether it has its own folder.
pub(crate) const FIRST_FIVE: [(&str, AgentKind, &str, bool); 5] = [
    ("claude", AgentKind::Claude, "Claude Code", false),
    ("codex-1", AgentKind::Codex, "Codex 1", false),
    ("codex-2", AgentKind::Codex, "Codex 2", true),
    ("codex-3", AgentKind::Codex, "Codex 3", true),
    ("opencode", AgentKind::OpenCode, "OpenCode", false),
];

pub(crate) fn own_folder(id: &str) -> String {
    format!("accounts/{id}")
}

impl Account {
    /// Whether an older version, with the five fixed places, would use the same sign-in for this id.
    pub(crate) fn is_first_five(&self) -> bool {
        let folder = |own: bool| own.then(|| own_folder(&self.id));
        FIRST_FIVE.iter().any(|(id, kind, _, own)| *id == self.id && *kind == self.kind && folder(*own) == self.folder)
    }

    /// One or two signs that tell it from others of its kind: the number at the end of its name, or a first letter.
    pub fn badge(&self) -> String {
        let name = self.name.trim();
        let own = name.strip_prefix(self.kind.name()).map(str::trim).filter(|rest| !rest.is_empty()).unwrap_or(name);
        let number: String = own.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        if (1..=2).contains(&number.len()) {
            return number;
        }
        own.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default()
    }
}

/// The list, shared by all parts of the window. Only the store changes it.
#[derive(Debug, Clone, Default)]
pub struct Accounts(Rc<RefCell<Vec<Account>>>);

impl Accounts {
    pub(crate) fn set(&self, all: Vec<Account>) {
        *self.0.borrow_mut() = all;
    }

    /// Those that are connected, in the user's order.
    pub fn all(&self) -> Vec<Account> {
        self.0.borrow().iter().filter(|a| !a.removed).cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().iter().all(|a| a.removed)
    }

    pub fn of(&self, kind: AgentKind) -> Vec<Account> {
        self.all().into_iter().filter(|a| a.kind == kind).collect()
    }

    pub fn get(&self, id: &str) -> Option<Account> {
        self.0.borrow().iter().find(|a| a.id == id && !a.removed).cloned()
    }

    /// Also one that was removed.
    pub(crate) fn known(&self, id: &str) -> Option<Account> {
        self.0.borrow().iter().find(|a| a.id == id).cloned()
    }

    /// By its id or its name, as another agent may write it.
    pub fn find(&self, words: &str) -> Option<Account> {
        let words = words.trim();
        let all = self.all();
        let by_id = all.iter().find(|a| a.id.eq_ignore_ascii_case(words));
        by_id.or_else(|| all.iter().find(|a| a.name.to_lowercase() == words.to_lowercase())).cloned()
    }

    /// Its name, also of one that was removed.
    pub fn name(&self, id: &str) -> String {
        self.known(id).map_or_else(|| "An agent that was removed".into(), |a| a.name)
    }

    /// A short sign beside the logo, when there is more than one of its kind.
    pub fn badge(&self, id: &str) -> Option<String> {
        let account = self.get(id)?;
        (self.of(account.kind).len() > 1).then(|| account.badge()).filter(|b| !b.is_empty())
    }

    /// An id that no agent has or had.
    pub(crate) fn new_id(&self, kind: AgentKind) -> String {
        let all = self.0.borrow();
        (1..).map(|n| format!("{}-{n}", kind.id())).find(|id| all.iter().all(|a| a.id != *id)).unwrap_or_default()
    }

    /// A name that is not taken: the plain one for the first of its kind, then with a number.
    pub fn new_name(&self, kind: AgentKind) -> String {
        let free = |name: &String| self.find(name).is_none();
        let plain = kind.name().to_owned();
        if self.of(kind).is_empty() && free(&plain) {
            return plain;
        }
        (self.of(kind).len() + 1..).map(|n| format!("{plain} {n}")).find(free).unwrap_or(plain)
    }
}
