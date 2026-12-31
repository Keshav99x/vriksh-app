//! Finds words in all chats at once. An index of every three letters makes that quick in any language, also inside a word.
//!
//! [`Keeper`] is a thread with a connection of its own. It searches, brings the index up to date, and moves what was saved
//! from SQLite's log into the file, so that the window waits for none of these.

use crate::memory::{readable, split_notes};
use crate::secrets::covered;
use crate::store::Store;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Result, TransactionBehavior};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// More chats than this help nobody. The user writes one more word.
const MOST_CHATS: usize = 200;
/// A reply that still grows is saved every 2 seconds. It comes into the index when it has been left alone for so long.
const SETTLED: i64 = 5;
/// The index gets so much text at once. The window can save between two of these.
const AT_ONCE: usize = 60_000;
/// What was saved is moved into the file so long after it.
const SOON: Duration = Duration::from_secs(1);

pub(crate) fn prepare(db: &Connection) -> Result<()> {
    let new = !db.table_exists(None, "to_index")?;
    // The triggers only make a note, so an older Vriksh that opens these chats goes on as before, and saving stays quick.
    // The text itself is not in the index, and every hit is looked up in the messages. What is deleted is never found.
    db.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS message_words USING fts5 (text, content = '', contentless_delete = 1, tokenize = 'trigram', detail = 'none');
         CREATE TABLE IF NOT EXISTS to_index (message INTEGER PRIMARY KEY, since INTEGER NOT NULL);
         CREATE TRIGGER IF NOT EXISTS message_added AFTER INSERT ON messages BEGIN INSERT OR REPLACE INTO to_index VALUES (new.id, unixepoch()); END;
         CREATE TRIGGER IF NOT EXISTS message_changed AFTER UPDATE OF text ON messages BEGIN INSERT OR REPLACE INTO to_index VALUES (new.id, unixepoch()); END;
         CREATE TRIGGER IF NOT EXISTS message_gone AFTER DELETE ON messages BEGIN INSERT OR REPLACE INTO to_index VALUES (old.id, 0); END;",
    )?;
    if new {
        db.execute("INSERT OR IGNORE INTO to_index SELECT id, 0 FROM messages", [])?;
    }
    Ok(())
}

/// A chat with the words in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub chat: i64,
    /// The newest message that has them. `None` when only the title or the folder does.
    pub message: Option<i64>,
    /// The line around the words, and where in it they stand.
    pub line: String,
    pub words: Range<usize>,
}

/// A line in the notes of a project with the words in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noted {
    pub project: String,
    pub file: PathBuf,
    pub line: String,
    pub words: Range<usize>,
}

/// The words of a search, as they are compared.
pub fn words_of(term: &str) -> Vec<String> {
    term.replace('\0', "").chars().flat_map(low).collect::<String>().split_whitespace().map(str::to_owned).collect()
}

/// A letter as it is compared. Greek has two small ones for the same capital one.
fn low(letter: char) -> impl Iterator<Item = char> {
    letter.to_lowercase().map(|low| if low == 'ς' { 'σ' } else { low })
}

/// Whether a text has all of the words.
pub fn has(text: &str, words: &[String]) -> bool {
    let small: String = text.chars().flat_map(low).collect();
    !words.is_empty() && words.iter().all(|word| small.contains(word.as_str()))
}

/// Where the words stand in a text that has all of them: all together if they stand like that, and else the first one.
pub fn place_of(text: &str, words: &[String]) -> Option<Range<usize>> {
    // Small letters can take more or fewer bytes than capital ones.
    let (mut small, mut from) = (String::with_capacity(text.len()), Vec::with_capacity(text.len()));
    for (at, letter) in text.char_indices() {
        for low in low(letter) {
            small.push(low);
            from.resize(small.len(), at);
        }
    }
    let first = words.first()?;
    if !words.iter().all(|word| small.contains(word.as_str())) {
        return None;
    }
    let together = words.join(" ");
    let (at, long) = small.find(&together).map(|at| (at, together.len())).or_else(|| small.find(first.as_str()).map(|at| (at, first.len())))?;
    let last = from[at + long - 1];
    Some(from[at]..last + text[last..].chars().next().map_or(0, char::len_utf8))
}

/// Every place of one of the words in a text.
pub fn places_of(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    for word in words.iter().filter(|word| !word.is_empty()) {
        let (mut from, word) = (0, std::slice::from_ref(word));
        while let Some(place) = place_of(&text[from..], word) {
            all.push(from + place.start..from + place.end);
            from += place.end;
        }
    }
    all
}

/// A few words before and after, in one line.
fn line_around(text: &str, place: &Range<usize>) -> (String, Range<usize>) {
    const BEFORE: usize = 24;
    const AFTER: usize = 90;
    let one_line = |part: &str| part.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = text[..place.start].char_indices().rev().take(BEFORE).last().map_or(place.start, |(at, _)| at);
    let end = text[place.end..].char_indices().nth(AFTER).map_or(text.len(), |(at, _)| place.end + at);
    let (before, mut after) = (&text[start..place.start], one_line(&text[place.end..end]));
    let mut line = if start > 0 { "\u{2026}".to_owned() } else { String::new() };
    line.push_str(&one_line(before));
    if before.ends_with(char::is_whitespace) && !line.is_empty() {
        line.push(' ');
    }
    let from = line.len();
    line.push_str(&one_line(&text[place.clone()]));
    let words = from..line.len();
    if text[place.end..].starts_with(char::is_whitespace) && !after.is_empty() {
        after.insert(0, ' ');
    }
    line.push_str(&after);
    if end < text.len() {
        line.push('\u{2026}');
    }
    (line, words)
}

/// What the index is asked for: every three letters of the words. `None` when no word is that long.
fn index_query(words: &[String]) -> Option<String> {
    // So many say enough. The text decides in the end.
    const MOST: usize = 24;
    let mut threes = Vec::new();
    for word in words {
        let letters: Vec<char> = word.chars().collect();
        for three in letters.windows(3) {
            // SQLite may not see these as the same letter that we do.
            if three.contains(&'σ') || three.contains(&'\u{307}') {
                continue;
            }
            let three = format!("\"{}\"", three.iter().collect::<String>().replace('"', "\"\""));
            if !threes.contains(&three) {
                threes.push(three);
            }
        }
    }
    let step = threes.len().div_ceil(MOST).max(1);
    let some: Vec<String> = threes.into_iter().step_by(step).collect();
    (!some.is_empty()).then(|| some.join(" AND "))
}

/// The chats with all of these words in one message, in the title or in the folder, the last used first. Side chats are not
/// among them. `None` if `go_on` said no.
fn find(db: &Connection, term: &str, go_on: &dyn Fn() -> bool) -> Result<Option<Vec<Hit>>> {
    const TEXTS: &str = "SELECT messages.id, chat, role, messages.text FROM";
    const MAIN: &str = "chat NOT IN (SELECT chat FROM side_chats)";
    let words = words_of(term);
    if words.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let query = index_query(&words);
    let searches: Vec<(String, Option<&String>)> = match &query {
        Some(_) => vec![
            (format!("{TEXTS} to_index JOIN messages ON messages.id = message WHERE {MAIN} ORDER BY message DESC"), None),
            (format!("{TEXTS} message_words JOIN messages ON messages.id = message_words.rowid WHERE message_words MATCH ?1 AND {MAIN} ORDER BY message_words.rowid DESC"), query.as_ref()),
        ],
        // The index knows nothing shorter than three letters.
        None => vec![(format!("{TEXTS} messages WHERE {MAIN} ORDER BY messages.id DESC"), None)],
    };
    let mut found: HashMap<i64, Hit> = HashMap::new();
    for (sql, given) in searches {
        let mut query = db.prepare(&sql)?;
        let mut rows = query.query(params_from_iter(given))?;
        while let Some(row) = rows.next()? {
            if !go_on() {
                return Ok(None);
            }
            let (id, chat): (i64, i64) = (row.get(0)?, row.get(1)?);
            if found.get(&chat).is_some_and(|hit| hit.message > Some(id)) {
                continue;
            }
            let mut text: String = row.get(3)?;
            match row.get_ref(2)?.as_str() {
                Ok("agent") => text = split_notes(&text).0,
                // As in the chat, where a key is not shown.
                Ok("tool") => text = covered(&text),
                _ => {}
            }
            let Some(place) = place_of(&text, &words) else { continue };
            let (line, words) = line_around(&text, &place);
            found.insert(chat, Hit { chat, message: Some(id), line, words });
            if found.len() >= MOST_CHATS {
                break;
            }
        }
    }
    let mut chats = db.prepare("SELECT id, title, project FROM chats WHERE id NOT IN (SELECT chat FROM side_chats) ORDER BY changed DESC, id DESC")?;
    let mut rows = chats.query([])?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next()? {
        let chat = row.get(0)?;
        let about = format!("{}\n{}", row.get::<_, String>(1)?, row.get::<_, String>(2)?);
        let named = || place_of(&about, &words).map(|_| Hit { chat, message: None, line: String::new(), words: 0..0 });
        hits.extend(found.remove(&chat).or_else(named));
    }
    hits.truncate(MOST_CHATS);
    Ok(Some(hits))
}

/// The lines with all of these words, the newest ones of each file first.
fn in_notes(term: &str, files: &[(String, PathBuf)]) -> Vec<Noted> {
    const MOST: usize = 30;
    let words = words_of(term);
    let mut found = Vec::new();
    // One letter is in every line.
    if term.trim().chars().count() < 2 {
        return found;
    }
    for (project, file) in files {
        let Ok(text) = std::fs::read(file) else { continue };
        for line in String::from_utf8_lossy(&text).lines().rev() {
            let line = readable(line).trim().trim_start_matches("- ");
            if line.starts_with(['#', '_']) || line.starts_with("<!--") {
                continue;
            }
            let Some(place) = place_of(line, &words) else { continue };
            let (line, words) = line_around(line, &place);
            found.push(Noted { project: project.clone(), file: file.clone(), line, words });
            if found.len() == MOST {
                return found;
            }
        }
    }
    found
}

/// Takes the next messages into the index. Returns whether there may be more, and whether some are still too new.
fn index_some(db: &mut Connection) -> Result<(bool, bool)> {
    let write = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let settled = "since <= unixepoch() - ?1 OR since > unixepoch()";
    let next: Vec<i64> = {
        let mut query = write.prepare(&format!("SELECT message FROM to_index WHERE {settled} ORDER BY message DESC LIMIT 400"))?;
        let rows = query.query_map([SETTLED], |row| row.get(0))?;
        rows.collect::<Result<_>>()?
    };
    let (mut size, mut done) = (0, 0);
    for id in &next {
        write.execute("DELETE FROM message_words WHERE rowid = ?1", [id])?;
        if let Some(text) = write.query_row("SELECT text FROM messages WHERE id = ?1", [id], |row| row.get::<_, String>(0)).optional()? {
            write.execute("INSERT INTO message_words (rowid, text) VALUES (?1, ?2)", params![id, text])?;
            size += text.len();
        }
        write.execute("DELETE FROM to_index WHERE message = ?1", [id])?;
        done += 1;
        if size > AT_ONCE {
            break;
        }
    }
    let left: bool = write.query_row("SELECT EXISTS (SELECT 1 FROM to_index)", [], |row| row.get(0))?;
    write.commit()?;
    let more = done < next.len() || next.len() == 400;
    Ok((more, left && !more))
}

enum Ask {
    Find(u64, String, Vec<(String, PathBuf)>),
    /// Something was saved.
    Saved,
}

/// The answers to a search. The chats come first, because a folder may be on a slow disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Chats(std::result::Result<Vec<Hit>, String>),
    Notes(Vec<Noted>),
}

pub struct Keeper {
    asks: Sender<Ask>,
    /// The number of the newest search. An older one ends at its next message.
    newest: Arc<AtomicU64>,
}

impl Keeper {
    /// Looks after the chats in this file from now on. `answer` is called on another thread.
    pub fn start(file: PathBuf, store: &Store, answer: impl Fn(u64, Found) + Send + 'static) -> Result<Self> {
        let db = Connection::open(file)?;
        // The window writes only to SQLite's log. If Vriksh ends in the middle, nothing is lost. If the whole PC loses its power,
        // what was saved in the last second or two may be missing, and the file stays whole.
        store.db.pragma_update(None, "synchronous", "NORMAL")?;
        store.db.pragma_update(None, "wal_autocheckpoint", 0)?;
        let (asks, asked) = channel();
        let saved = asks.clone();
        store.db.commit_hook(Some(move || {
            let _ = saved.send(Ask::Saved);
            false
        }));
        let newest = Arc::new(AtomicU64::new(0));
        let latest = newest.clone();
        // It ends by itself when the store is closed. What it does is safe to end at any time.
        let thread = std::thread::Builder::new().name("chats".into()).spawn(move || keep(db, &asked, &latest, &answer));
        thread.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        Ok(Self { asks, newest })
    }

    /// Asks for the chats with these words, and for the lines in the notes of projects, which are given with their names.
    /// Returns the number that the answers will have. The newest search has the highest one.
    pub fn find(&self, term: &str, notes: Vec<(String, PathBuf)>) -> u64 {
        let id = self.newest.fetch_add(1, SeqCst) + 1;
        let _ = self.asks.send(Ask::Find(id, term.to_owned(), notes));
        id
    }
}

fn keep(mut db: Connection, asks: &Receiver<Ask>, newest: &AtomicU64, answer: &dyn Fn(u64, Found)) {
    let _ = db.pragma_update(None, "synchronous", "NORMAL");
    let mut next = Some(Instant::now() + SOON);
    loop {
        let ask = match next {
            Some(at) => asks.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match ask {
            Ok(Ask::Find(id, term, notes)) => {
                let wanted = || newest.load(SeqCst) == id;
                // Until the newest one is reached, this costs nothing.
                match find(&db, &term, &wanted) {
                    Ok(Some(hits)) => answer(id, Found::Chats(Ok(hits))),
                    Ok(None) => {}
                    Err(error) => answer(id, Found::Chats(Err(error.to_string()))),
                }
                if wanted() {
                    answer(id, Found::Notes(in_notes(&term, &notes)));
                }
            }
            Ok(Ask::Saved) => {
                let soon = Instant::now() + SOON;
                next = Some(next.map_or(soon, |at| at.min(soon)));
            }
            Err(RecvTimeoutError::Timeout) => {
                next = match index_some(&mut db) {
                    Ok((true, _)) => Some(Instant::now() + Duration::from_millis(15)),
                    Ok((false, new)) => {
                        let _ = db.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()));
                        new.then(|| Instant::now() + Duration::from_secs(SETTLED.unsigned_abs()))
                    }
                    // Someone else writes, or the disk is full. The messages are safe, and the search still finds them.
                    Err(_) => Some(Instant::now() + Duration::from_secs(20)),
                };
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentKind;
    use crate::store::{Chat, Role};

    fn chat(store: &Store, title: &str) -> i64 {
        let chat = Chat { id: 0, title: title.into(), project: "K:\\garden".into(), agent: AgentKind::Claude, account: "claude".into(), model: None, effort: None, mode: "default".into(), conversation: None, open: true };
        store.add_chat(&chat).unwrap()
    }
    fn index_all(db: &mut Connection) {
        db.execute("UPDATE to_index SET since = 0", []).unwrap();
        while index_some(db).unwrap().0 {}
        assert_eq!(db.query_row("SELECT count(*) FROM to_index", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    fn chats(db: &Connection, term: &str) -> Vec<i64> {
        let mut ids: Vec<i64> = find(db, term, &|| true).unwrap().unwrap().iter().map(|hit| hit.chat).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn the_same_is_found_before_and_after_it_is_in_the_index() {
        let mut store = Store::in_memory().unwrap();
        let (a, b, c) = (chat(&store, "Roses"), chat(&store, "Ferns"), chat(&store, "Ünal's plan"));
        store.add_message(a, Role::User, "Zeige mir die GRÖSSE der Blätter", &[]).unwrap();
        let said = store.add_message(b, Role::Agent, "Привет, МИР. Οδός 世界の庭 has 100% \"green\" ferns\n```vriksh-notes\n{\"hidden\": 1}\n```", &[]).unwrap();
        for round in 0..2 {
            assert_eq!(chats(&store.db, "grösse"), [a], "{round}");
            assert_eq!(chats(&store.db, "blätter ZEIGE"), [a], "all words, in any order");
            assert!(chats(&store.db, "blätter ferns").is_empty());
            assert_eq!((chats(&store.db, "ΟΔΌΣ"), chats(&store.db, "οδός")), (vec![b], vec![b]));
            assert_eq!(chats(&store.db, "привет"), [b]);
            assert_eq!(chats(&store.db, "世界"), [b], "shorter than the index knows");
            assert_eq!(chats(&store.db, "世界の庭"), [b]);
            assert_eq!(chats(&store.db, "100% \"green\""), [b]);
            assert_eq!(chats(&store.db, "ünal"), [c], "a title");
            assert_eq!(chats(&store.db, "garden"), [a, b, c], "the folder");
            assert!(chats(&store.db, "  ").is_empty());
            assert!(chats(&store.db, "' OR 1=1 --*(NEAR").is_empty());
            index_all(&mut store.db);
        }
        assert!(chats(&store.db, "hidden").is_empty(), "notes are not shown in the chat");
        let hits = find(&store.db, "мир", &|| true).unwrap().unwrap();
        assert_eq!((hits[0].message, &hits[0].line[hits[0].words.clone()]), (Some(said), "МИР"));
        assert_eq!(find(&store.db, "мир", &|| false).unwrap(), None);
    }

    #[test]
    fn all_places_of_all_words() {
        let text = "İ Größe und GRÖSSE, grösse";
        let places = places_of(text, &words_of("GRÖSSE und"));
        assert_eq!(places.iter().map(|p| &text[p.clone()]).collect::<Vec<_>>(), ["GRÖSSE", "grösse", "und"]);
        assert!(has(text, &words_of("und grösse")) && !has(text, &words_of("und rose")) && !has(text, &[]));
    }

    #[test]
    fn a_key_in_a_command_is_not_shown() {
        let store = Store::in_memory().unwrap();
        let a = chat(&store, "A");
        store.add_message(a, Role::Tool, "Run a command\ncurl -H 'Authorization: Bearer abcdef1234567890abcdef1234567890' example", &[]).unwrap();
        let hits = find(&store.db, "authorization", &|| true).unwrap().unwrap();
        assert!(!hits.is_empty() && !hits[0].line.contains("abcdef"), "{hits:?}");
    }

    #[test]
    fn what_is_changed_or_deleted_is_no_longer_found() {
        let mut store = Store::in_memory().unwrap();
        let (a, b) = (chat(&store, "A"), chat(&store, "B"));
        let grows = store.add_message(a, Role::Agent, "marigold", &[]).unwrap();
        store.add_message(b, Role::User, "marigold too", &[]).unwrap();
        index_all(&mut store.db);
        store.set_text(grows, "tulip").unwrap();
        for _ in 0..2 {
            assert_eq!((chats(&store.db, "marigold"), chats(&store.db, "tulip")), (vec![b], vec![a]));
            index_all(&mut store.db);
        }
        store.delete_chat(b).unwrap();
        assert!(chats(&store.db, "marigold").is_empty());
        index_all(&mut store.db);
        let left: i64 = store.db.query_row("SELECT count(*) FROM message_words WHERE message_words MATCH '\"mar\"'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "nothing of it stays in the index");
    }

    #[test]
    fn a_reply_that_still_grows_waits() {
        let mut store = Store::in_memory().unwrap();
        let a = chat(&store, "A");
        store.add_message(a, Role::Agent, "growing", &[]).unwrap();
        assert_eq!(index_some(&mut store.db).unwrap(), (false, true));
        assert_eq!(chats(&store.db, "growing"), [a]);
    }

    #[test]
    fn the_keeper_answers_the_newest_search_and_leaves_the_file_whole() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("chats.db");
        let store = Store::open(&file).unwrap();
        let a = chat(&store, "A");
        let (tell, told) = channel();
        let keeper = Keeper::start(file.clone(), &store, move |id, found| drop(tell.send((id, found)))).unwrap();
        for n in 0..300 {
            store.add_message(a, Role::User, &format!("message {n} about marigolds"), &[]).unwrap();
        }
        let page = folder.path().join("project.md");
        std::fs::write(&page, "# Message 299\n- Older message 299\n- The message 299 is \u{dc}BER all <!-- chat 1 -->\n- Another\n").unwrap();
        let notes = vec![("Garden".to_owned(), page.clone()), ("Gone".to_owned(), folder.path().join("none.md"))];
        keeper.find("mari", Vec::new());
        let last = keeper.find("message 299", notes);
        let mut answers = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(10)).ok()).filter(|(id, _)| *id == last);
        let Some((_, Found::Chats(Ok(hits)))) = answers.next() else { panic!("no chats") };
        assert_eq!(hits[0].line, "message 299 about marigolds");
        let Some((_, Found::Notes(lines))) = answers.next() else { panic!("no notes") };
        let lines: Vec<&str> = lines.iter().map(|n| n.line.as_str()).collect();
        assert_eq!(lines, ["The message 299 is \u{dc}BER all", "Older message 299"]);
        // Moved from the log into the file, without the window.
        let end = Instant::now() + Duration::from_secs(10);
        let there = || std::fs::read(&file).unwrap().windows(11).any(|part| part == b"message 299");
        while !there() {
            assert!(Instant::now() < end, "it stays in the log");
            std::thread::sleep(Duration::from_millis(50));
        }
        drop((keeper, store));
        assert_eq!(Store::open(&file).unwrap().messages(a, None, 1000).unwrap().len(), 300);
    }

    /// Run it with --ignored --nocapture for the numbers.
    #[test]
    #[ignore = "only measures"]
    fn measure_100_000_messages() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("chats.db");
        let mut store = Store::open(&file).unwrap();
        let names = ["garden", "window", "agent", "memory", "folder", "search", "button", "picture", "colour", "number"];
        for n in 0..1000 {
            let id = chat(&store, &format!("Chat {n}"));
            let write = store.db.unchecked_transaction().unwrap();
            for m in 0..100_usize {
                let text: Vec<&str> = (0..60).map(|w| names[(n * 31 + m * 7 + w * w) % 10]).collect();
                store.add_message(id, Role::Agent, &format!("{} {n}x{m}", text.join(" ")), &[]).unwrap();
            }
            write.commit().unwrap();
        }
        let before = std::fs::metadata(&file).unwrap().len();
        let start = Instant::now();
        let mut longest = Duration::ZERO;
        loop {
            store.db.execute("UPDATE to_index SET since = 0 WHERE since > 0", []).unwrap();
            let part = Instant::now();
            let more = index_some(&mut store.db).unwrap().0;
            longest = longest.max(part.elapsed());
            if !more {
                break;
            }
        }
        store.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        println!("index: {:?}, the longest part {longest:?}, {} to {} MB", start.elapsed(), before / 1_000_000, std::fs::metadata(&file).unwrap().len() / 1_000_000);
        for term in ["777x55", "garden", "garden 999x9", "zebra", "x5"] {
            let start = Instant::now();
            let old = store.history(term).unwrap().len();
            let old_time = start.elapsed();
            let start = Instant::now();
            let new = find(&store.db, term, &|| true).unwrap().unwrap().len();
            println!("{term:?}: old {old} chats in {old_time:?}, new {new} in {:?}", start.elapsed());
        }
    }
}
