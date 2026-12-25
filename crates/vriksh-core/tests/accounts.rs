//! The list of connected agents, and the move from the five fixed places of earlier versions.

use vriksh_core::agent::AgentKind;
use vriksh_core::store::{Chat, Role, Store};
use rusqlite::Connection;
use std::path::Path;

/// A database as the version before this one left it, with made-up chats.
fn earlier(file: &Path) {
    let db = Connection::open(file).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
        CREATE TABLE chats (id INTEGER PRIMARY KEY, title TEXT NOT NULL, project TEXT NOT NULL, agent TEXT NOT NULL,
            account TEXT NOT NULL, model TEXT, effort TEXT, mode TEXT NOT NULL, conversation TEXT, open INTEGER NOT NULL,
            changed INTEGER NOT NULL DEFAULT (unixepoch()));
        CREATE TABLE messages (id INTEGER PRIMARY KEY, chat INTEGER NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
            role TEXT NOT NULL, text TEXT NOT NULL, images TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
        CREATE INDEX messages_by_chat ON messages (chat, id);
        CREATE TABLE chat_calls (chat INTEGER PRIMARY KEY REFERENCES chats (id) ON DELETE CASCADE, calls TEXT NOT NULL);
        CREATE TABLE settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO chats (id, title, project, agent, account, mode, conversation, open) VALUES
            (1, 'Rain', 'C:\\made-up', 'claude', 'claude', 'default', 'c-1', 1),
            (2, 'Timer', 'C:\\made-up', 'codex', 'codex-3', 'ask', 't-3', 0),
            (3, 'Poem', '', 'opencode', 'opencode', 'plan', NULL, 0);
        INSERT INTO messages (chat, role, text, images) VALUES (1, 'user', 'Hello', '[]'), (2, 'agent', 'Done', '[]');
        INSERT INTO chat_calls VALUES (2, 'auto');
        INSERT INTO settings VALUES ('glass strength', 'Clear');
        PRAGMA user_version = 1;",
    )
    .unwrap();
}

/// What the version before this one makes of the chats: it knows the three kinds, and five places.
fn seen_by_the_earlier_one(file: &Path) -> Vec<(i64, String)> {
    let db = Connection::open(file).unwrap();
    assert_eq!(db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)).unwrap(), 1, "it refuses a higher one");
    let mut query = db.prepare("SELECT id, account FROM chats WHERE agent IN ('claude', 'codex', 'opencode') ORDER BY id").unwrap();
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

fn list(store: &Store) -> Vec<(String, String, Option<String>)> {
    store.accounts.all().into_iter().map(|a| (a.id, a.name, a.folder)).collect()
}

fn five() -> Vec<(String, String, Option<String>)> {
    [
        ("claude", "Claude Code", None),
        ("codex-1", "Codex 1", None),
        ("codex-2", "Codex 2", Some("accounts/codex-2")),
        ("codex-3", "Codex 3", Some("accounts/codex-3")),
        ("opencode", "OpenCode", None),
    ]
    .map(|(id, name, folder)| (id.into(), name.into(), folder.map(Into::into)))
    .into()
}

#[test]
fn the_five_places_move_over_once_and_everything_else_stays() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    let copy = folder.path().join("chats.before-agent-list.db");
    // Twice in a row, and what the user changed after the first time stays.
    for round in 0..2 {
        let store = Store::open(&file).unwrap();
        let mut wanted = five();
        if round == 1 {
            wanted[1].1 = "Codex studio".into();
        }
        assert_eq!(list(&store), wanted);
        assert!(store.accounts.all().iter().all(|a| a.leaves_out && a.program.is_none()));
        let chats = store.chats().unwrap();
        let mut chats: Vec<_> = chats.iter().map(|c| (c.id, c.agent, c.account.as_str(), c.conversation.as_deref())).collect();
        chats.sort_by_key(|c| c.0);
        let codex = (2, AgentKind::Codex, "codex-3", Some("t-3"));
        assert_eq!(chats, [(1, AgentKind::Claude, "claude", Some("c-1")), codex, (3, AgentKind::OpenCode, "opencode", None)]);
        assert_eq!(store.messages(2, None, 9).unwrap()[0].text, "Done");
        assert_eq!(store.calls(2).unwrap().as_deref(), Some("auto"));
        assert_eq!(store.setting("glass strength").unwrap().as_deref(), Some("Clear"));
        store.rename_account("codex-1", "Codex studio").unwrap();
        if round == 0 {
            std::fs::remove_file(&copy).unwrap();
        }
    }
    assert!(!copy.exists(), "nothing is moved, and so nothing copied, a second time");
    assert_eq!(seen_by_the_earlier_one(&file).len(), 3);
}

#[test]
fn the_copy_holds_the_chats_as_they_were() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    // Left by a try that was cut off.
    std::fs::write(folder.path().join("chats.before-agent-list.new"), "half").unwrap();
    drop(Store::open(&file).unwrap());
    let copy = Connection::open(folder.path().join("chats.before-agent-list.db")).unwrap();
    assert!(!copy.table_exists(None, "agents").unwrap());
    assert_eq!(copy.query_row("SELECT count(*) FROM messages", [], |row| row.get::<_, i64>(0)).unwrap(), 2);
    assert!(!folder.path().join("chats.before-agent-list.new").exists());
}

#[test]
fn a_move_that_fails_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    // The copy cannot be put in its place.
    std::fs::create_dir_all(folder.path().join("chats.before-agent-list.db/full")).unwrap();
    let error = Store::open(&file).err().unwrap().to_string();
    assert!(error.contains("nothing was changed"), "{error}");
    let db = Connection::open(&file).unwrap();
    assert!(!db.table_exists(None, "agents").unwrap() && !db.table_exists(None, "waiting_notes").unwrap());
    drop(db);
    assert_eq!(seen_by_the_earlier_one(&file).len(), 3);
    // And the next try works.
    std::fs::remove_dir_all(folder.path().join("chats.before-agent-list.db")).unwrap();
    assert_eq!(list(&Store::open(&file).unwrap()), five());
}

#[test]
fn a_new_pc_starts_with_nothing_connected() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    for _ in 0..2 {
        assert!(Store::open(&file).unwrap().accounts.is_empty());
    }
    assert!(!folder.path().join("chats.before-agent-list.db").exists());
}

#[test]
fn agents_are_added_ordered_renamed_and_removed() {
    let store = Store::in_memory().unwrap();
    let shared = store.accounts.clone();
    let usual = store.add_account(AgentKind::Codex, false, None, true).unwrap();
    let own = store.add_account(AgentKind::Codex, true, Some("C:/codex.exe".into()), false).unwrap();
    assert_eq!((usual.id.as_str(), usual.name.as_str(), usual.folder), ("codex-1", "Codex", None));
    assert_eq!((own.id.as_str(), own.name.as_str(), own.folder.as_deref()), ("codex-2", "Codex 2", Some("accounts/codex-2")));
    assert_eq!(shared.get("codex-2"), store.accounts.get("codex-2"), "everyone sees the change");
    store.add_account(AgentKind::Claude, false, None, true).unwrap();
    let ids = || shared.all().into_iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(ids(), ["codex-1", "codex-2", "claude-1"]);
    store.move_account("claude-1", true).unwrap();
    store.move_account("codex-1", true).unwrap();
    store.move_account("codex-2", false).unwrap();
    assert_eq!(ids(), ["codex-1", "claude-1", "codex-2"]);
    store.rename_account("codex-2", "Studio").unwrap();
    assert_eq!(shared.find("studio").map(|a| a.id).as_deref(), Some("codex-2"));
    assert_eq!((shared.badge("codex-1").as_deref(), shared.badge("codex-2").as_deref(), shared.badge("claude-1")), (Some("C"), Some("S"), None));
    store.remove_account("codex-2").unwrap();
    assert!(shared.get("codex-2").is_none() && shared.find("Studio").is_none());
    assert_eq!(shared.name("codex-2"), "Studio", "old chats keep its name");
    // Neither its id nor its sign-in folder is used again.
    assert_eq!(store.add_account(AgentKind::Codex, true, None, true).unwrap().id, "codex-3");
}

/// The earlier version would run a fourth Codex with the usual sign-in. It must not see such a chat.
#[test]
fn an_earlier_version_does_not_see_chats_of_agents_it_cannot_run() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    let store = Store::open(&file).unwrap();
    let four = store.add_account(AgentKind::Codex, true, None, true).unwrap();
    assert_eq!(four.id, "codex-4");
    let mut chat = Chat {
        id: 0, title: "New".into(), project: String::new(), agent: AgentKind::Codex, account: four.id, model: None, effort: None,
        mode: "ask".into(), conversation: None, open: true,
    };
    chat.id = store.add_chat(&chat).unwrap();
    store.add_message(chat.id, Role::User, "Hello", &[]).unwrap();
    store.save_chat(&chat).unwrap();
    assert_eq!(store.chat(chat.id).unwrap().unwrap(), chat);
    assert_eq!(seen_by_the_earlier_one(&file).len(), 3);
    chat.account = "codex-2".into();
    store.save_chat(&chat).unwrap();
    assert_eq!(seen_by_the_earlier_one(&file).len(), 4, "it comes back with an agent that it knows");
}
