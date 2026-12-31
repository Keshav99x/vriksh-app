//! Copies of a project's files from before and after each turn of an agent, so that the user can see what changed and
//! take it back. They are in a database of their own on this PC. The project, and its Git repository, get nothing.

pub(crate) mod lines;
pub(crate) mod look;

pub use lines::{Line, Sign};
pub use look::MOST_FILES;

use look::{hash, key, Look, Trouble, LARGEST};
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

pub const FILE: &str = "snapshots.db";
/// How long a change can be taken back, and how large all copies together may get.
pub const DAYS: i64 = 30;
const MOST_KEPT: i64 = 1 << 30;
/// Counting the lines of very many files is not worth waiting for.
const COUNTING: Duration = Duration::from_secs(4);

/// The name of a copy: the SHA-256 of what is in it.
type Kept = [u8; 32];

/// What a file was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It was not there.
    None,
    /// There is no copy, because it is large, holds keys or could not be read.
    Seen,
    Copy(Kept),
}

impl ToSql for State {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>> {
        Ok(match self {
            Self::None => ToSqlOutput::Borrowed(ValueRef::Null),
            Self::Seen => ToSqlOutput::Borrowed(ValueRef::Blob(&[])),
            Self::Copy(kept) => ToSqlOutput::Borrowed(ValueRef::Blob(kept)),
        })
    }
}

impl FromSql for State {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value {
            ValueRef::Null => Ok(Self::None),
            ValueRef::Blob([]) => Ok(Self::Seen),
            ValueRef::Blob(kept) => kept.try_into().map(Self::Copy).map_err(|_| FromSqlError::InvalidType),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

/// One file that a turn changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: i64,
    folder: String,
    /// In its folder, with forward slashes.
    pub path: String,
    before: State,
    after: State,
    /// How many lines came and went, if it is a text.
    pub lines: Option<(usize, usize)>,
    pub undone: bool,
}

impl Change {
    pub fn is_new(&self) -> bool {
        self.before == State::None
    }

    pub fn is_deleted(&self) -> bool {
        self.after == State::None
    }

    pub fn can_undo(&self) -> bool {
        self.before != State::Seen && self.after != State::Seen
    }

    pub fn file(&self) -> PathBuf {
        Path::new(&self.folder).join(&self.path)
    }
}

/// A file that was made elsewhere and comes into a folder.
#[derive(Debug, Clone)]
pub struct Taken {
    /// In the folder, with forward slashes.
    pub path: String,
    /// `None` if the file is to go.
    pub from: Option<PathBuf>,
    /// What stood in the folder when the user decided.
    pub seen: State,
}

/// What one turn changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    pub id: i64,
    pub chat: i64,
    pub message: i64,
    /// Another chat worked in the same folder meanwhile, so some of it may be from there.
    pub shared: bool,
    pub all: Vec<Change>,
    /// Folders that came with the turn.
    made: Vec<String>,
}

/// What became of a look.
#[derive(Debug)]
pub enum Told {
    Changes(Changes),
    /// The folder of this chat has too many files.
    TooMany(i64),
    Failed(i64, String),
}

type Tell = Box<dyn Fn(Told) + Send + Sync>;
type Job = Box<dyn FnOnce(&Snapshots) + Send>;

struct Working {
    turn: u64,
    folders: Vec<String>,
    shared: Arc<AtomicBool>,
}

pub struct Snapshots {
    db: Mutex<Connection>,
    /// Looks happen one after the other, in the order in which the turns began and ended.
    jobs: Mutex<Sender<Job>>,
    working: Mutex<Vec<Working>>,
    /// Folders with too many files. The user is told once.
    too_many: Mutex<HashSet<String>>,
    on: AtomicBool,
    /// Turns that have begun and were not looked at yet. The agent will not wait for long.
    hurry: AtomicUsize,
    tell: Tell,
}

/// A turn that goes on. Without [`Turn::end`] nothing is told about it.
pub struct Turn {
    snapshots: Arc<Snapshots>,
    id: u64,
    chat: i64,
    folders: Vec<PathBuf>,
    before: Arc<Mutex<Option<Vec<Look>>>>,
    shared: Arc<AtomicBool>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.snapshots.working().retain(|w| w.turn != self.id);
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pack(bytes: &[u8]) -> Vec<u8> {
    let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    packer.write_all(bytes).and_then(|()| packer.finish()).expect("memory can be written")
}

/// The same folder is written in one way, and one inside another is left to that.
fn roots(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut all: Vec<PathBuf> = folders.iter().map(|f| PathBuf::from(f.to_string_lossy().replace('\\', std::path::MAIN_SEPARATOR_STR))).collect();
    all.sort_by_key(|f| f.components().count());
    for folder in all {
        if !roots.iter().any(|root| within(&folder, root)) {
            roots.push(folder);
        }
    }
    roots
}

fn within(folder: &Path, root: &Path) -> bool {
    Path::new(&key(&folder.to_string_lossy())).starts_with(key(&root.to_string_lossy()))
}

impl Snapshots {
    pub fn open(file: &Path, on: bool, tell: impl Fn(Told) + Send + Sync + 'static) -> Result<Arc<Self>> {
        let db = Connection::open(file)?;
        db.busy_timeout(Duration::from_secs(5))?;
        // It counts only before the first table is made.
        db.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        // The last turn may be missing when the PC goes off. Nothing else is in danger.
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS copies (hash BLOB PRIMARY KEY, data BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS folders (folder TEXT PRIMARY KEY, used INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS files (
                folder TEXT NOT NULL, key TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL, changed INTEGER NOT NULL,
                settled INTEGER NOT NULL, state BLOB, PRIMARY KEY (folder, key)
            ) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS turns (
                id INTEGER PRIMARY KEY AUTOINCREMENT, chat INTEGER NOT NULL, message INTEGER NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()),
                shared INTEGER NOT NULL, made TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS changes (
                id INTEGER PRIMARY KEY, turn INTEGER NOT NULL REFERENCES turns (id) ON DELETE CASCADE, folder TEXT NOT NULL, path TEXT NOT NULL,
                before BLOB, after BLOB, added INTEGER, removed INTEGER, undone INTEGER NOT NULL DEFAULT 0, told INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS changes_by_turn ON changes (turn);",
        )?;
        let (jobs, work) = channel::<Job>();
        let snapshots = Arc::new(Self { db: Mutex::new(db), jobs: Mutex::new(jobs), working: Mutex::default(), too_many: Mutex::default(), on: AtomicBool::new(on), hurry: AtomicUsize::new(0), tell: Box::new(tell) });
        let weak = Arc::downgrade(&snapshots);
        std::thread::spawn(move || {
            for job in work {
                let Some(snapshots) = weak.upgrade() else { return };
                job(&snapshots);
            }
        });
        // Whatever fails here is tried again at the next start.
        snapshots.later(|s| _ = s.tidy(DAYS, MOST_KEPT));
        Ok(snapshots)
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        lock(&self.db)
    }

    fn working(&self) -> MutexGuard<'_, Vec<Working>> {
        lock(&self.working)
    }

    fn later(&self, job: impl FnOnce(&Self) + Send + 'static) {
        let _ = lock(&self.jobs).send(Box::new(job));
    }

    /// Waits until all looks so far are done, but not longer than this.
    pub fn wait(&self, most: Duration) -> bool {
        let (done, wait) = channel();
        self.later(move |_| _ = done.send(()));
        wait.recv_timeout(most).is_ok()
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    /// Gets to know a folder before anything happens in it, so that a turn need not wait for it.
    pub fn prepare(&self, folders: &[PathBuf]) {
        if self.is_on() {
            let folders = roots(folders);
            self.later(move |s| for folder in &folders {
                if !lock(&s.too_many).contains(&key(&folder.to_string_lossy())) {
                    // The turn itself tells what is wrong.
                    let _ = s.look(folder, None, &|| s.hurry.load(Ordering::Relaxed) > 0);
                }
            });
        }
    }

    /// A turn begins that may change files here.
    pub fn begin(self: &Arc<Self>, chat: i64, folders: &[PathBuf], begun: SystemTime) -> Option<Turn> {
        static TURNS: AtomicU64 = AtomicU64::new(0);
        let folders = roots(folders);
        if !self.is_on() || folders.is_empty() {
            return None;
        }
        let id = TURNS.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(AtomicBool::new(false));
        let mut working = self.working();
        for other in working.iter().filter(|w| overlap(&w.folders, &folders)) {
            other.shared.store(true, Ordering::Relaxed);
            shared.store(true, Ordering::Relaxed);
        }
        working.push(Working { turn: id, folders: folders.iter().map(|f| f.to_string_lossy().into_owned()).collect(), shared: shared.clone() });
        drop(working);
        let before = Arc::new(Mutex::new(None));
        let (put, looked) = (before.clone(), folders.clone());
        self.hurry.fetch_add(1, Ordering::Relaxed);
        self.later(move |s| {
            s.hurry.fetch_sub(1, Ordering::Relaxed);
            let looks: std::result::Result<Vec<Look>, _> = looked.iter().map(|folder| s.look(folder, Some(begun), &|| false)).collect();
            match looks {
                Ok(looks) => *lock(&put) = Some(looks),
                Err(trouble) => s.trouble(chat, &looked, trouble),
            }
        });
        Some(Turn { snapshots: self.clone(), id, chat, folders, before, shared })
    }

    fn trouble(&self, chat: i64, folders: &[PathBuf], trouble: Trouble) {
        match trouble {
            Trouble::Db(error) => (self.tell)(Told::Failed(chat, error.to_string())),
            Trouble::TooMany => {
                let mut known = lock(&self.too_many);
                // Not `any`, which would stop at the first.
                let new = folders.iter().filter(|folder| known.insert(key(&folder.to_string_lossy()))).count() > 0;
                drop(known);
                if new {
                    (self.tell)(Told::TooMany(chat));
                }
            }
        }
    }

    /// Whether an agent is at work in one of these folders.
    pub fn is_working_in(&self, folders: &[PathBuf]) -> bool {
        self.working().iter().any(|w| overlap(&w.folders, folders))
    }

    fn save(&self, turn: &Turn, message: i64, before: &[Look], after: &[Look]) -> Result<Option<Changes>> {
        let mut found = Changes { id: 0, chat: turn.chat, message, shared: turn.shared.load(Ordering::Relaxed), all: Vec::new(), made: Vec::new() };
        for ((folder, before), after) in turn.folders.iter().zip(before).zip(after) {
            let keys: BTreeSet<&String> = before.files.keys().chain(after.files.keys()).collect();
            for key in keys {
                let (old, new) = (before.files.get(key), after.files.get(key));
                if old.zip(new).is_some_and(|(old, new)| old.same(new)) {
                    continue;
                }
                let state = |seen: Option<&look::Seen>| seen.map_or(State::None, |seen| seen.state);
                let path = new.or(old).map(|seen| seen.path.clone()).unwrap_or_default();
                found.all.push(Change { id: 0, folder: folder.to_string_lossy().into_owned(), path, before: state(old), after: state(new), lines: None, undone: false });
            }
            found.made.extend(after.folders.difference(&before.folders).map(|made| folder.join(made).to_string_lossy().into_owned()));
        }
        if found.all.is_empty() {
            return Ok(None);
        }
        let end = Instant::now() + COUNTING;
        for change in &mut found.all {
            if Instant::now() < end {
                change.lines = self.sides(change)?.and_then(|(before, after)| lines::count(&before, &after));
            }
        }
        let mut db = self.db();
        let write = db.transaction()?;
        write_down(&write, &mut found)?;
        write.commit()?;
        Ok(Some(found))
    }

    /// What a copy holds. `None` if it is not kept any more.
    fn copy(&self, state: State) -> Result<Option<Vec<u8>>> {
        let State::Copy(kept) = state else { return Ok(Some(Vec::new())) };
        let packed: Option<Vec<u8>> = self.db().prepare_cached("SELECT data FROM copies WHERE hash = ?1")?.query_row([kept], |row| row.get(0)).optional()?;
        let mut bytes = Vec::new();
        Ok(packed.filter(|packed| flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut bytes).is_ok()).map(|_| bytes))
    }

    /// The file before and after.
    fn sides(&self, change: &Change) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
        if !change.can_undo() {
            return Ok(None);
        }
        Ok(self.copy(change.before)?.zip(self.copy(change.after)?))
    }

    /// The lines that changed and how many more there are, or why they cannot be shown.
    pub fn lines(&self, change: &Change) -> std::result::Result<(Vec<Line>, usize), String> {
        if !change.can_undo() {
            return Err("Vriksh has no copy of this file from before and after. It is large, holds keys, or could not be read in time.".into());
        }
        let sides = self.sides(change).map_err(|error| error.to_string())?;
        let (before, after) = sides.ok_or("The copies of this file are gone.")?;
        let (lines, more) = lines::lines(&before, &after).ok_or("This is not a text, or a very long one, so its lines cannot be shown.")?;
        if lines.is_empty() {
            return Err("The file is empty.".into());
        }
        Ok((lines, more))
    }

    /// What the turns of a chat changed.
    pub fn of(&self, chat: i64) -> Result<Vec<Changes>> {
        let db = self.db();
        let mut turns = db.prepare_cached("SELECT id, message, shared, made FROM turns WHERE chat = ?1 ORDER BY id")?;
        let mut all: Vec<Changes> = turns
            .query_map([chat], |row| Ok(Changes { id: row.get(0)?, chat, message: row.get(1)?, shared: row.get(2)?, made: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(), all: Vec::new() }))?
            .collect::<Result<_>>()?;
        let mut changes = db.prepare_cached("SELECT id, folder, path, before, after, added, removed, undone FROM changes WHERE turn = ?1 ORDER BY id")?;
        for turn in &mut all {
            let rows = changes.query_map([turn.id], |row| {
                let count = |at| row.get::<_, Option<i64>>(at).map(|n| n.and_then(|n| usize::try_from(n).ok()));
                Ok(Change { id: row.get(0)?, folder: row.get(1)?, path: row.get(2)?, before: row.get(3)?, after: row.get(4)?, lines: count(5)?.zip(count(6)?), undone: row.get(7)? })
            })?;
            turn.all = rows.collect::<Result<_>>()?;
        }
        Ok(all)
    }

    /// Of the files that would be taken back, those that were changed again after the turn.
    pub fn changed_since(&self, changes: &Changes, which: Option<i64>) -> Vec<String> {
        let one = |c: &&Change| which.is_none_or(|id| c.id == id) && !c.undone && c.can_undo();
        changes.all.iter().filter(one).filter(|c| now(&c.file()).map_or(true, |(state, _)| state != c.after)).map(|c| c.path.clone()).collect()
    }

    /// Makes one file, or all of them, what they were before the turn. What is in them now is kept, so it can be put
    /// back. Returns what could not be done.
    pub fn undo(&self, changes: &mut Changes, which: Option<i64>) -> Vec<String> {
        self.turn_back(changes, which, true)
    }

    /// Takes an undo back. A file that was changed since is left alone.
    pub fn redo(&self, changes: &mut Changes, which: Option<i64>) -> Vec<String> {
        self.turn_back(changes, which, false)
    }

    /// Brings files into a folder that were made elsewhere, as one change of this message that can be undone like any
    /// other. Each is its path in the folder and the file to take, or `None` if it is to go. A file is only written over
    /// if it still is what `seen` says. Returns also what could not be done.
    pub fn take(&self, chat: i64, message: i64, folder: &Path, files: &[Taken]) -> (Option<Changes>, Vec<String>) {
        let mut wrong = Vec::new();
        let mut changes = Changes { id: 0, chat, message, shared: false, all: Vec::new(), made: Vec::new() };
        let mut copies = Vec::new();
        for file in files {
            let sides = || -> std::io::Result<_> { Ok((now(&folder.join(&file.path))?, file.from.as_deref().map_or(Ok((State::None, Vec::new())), now)?)) };
            let (before, after) = match sides() {
                Ok(sides) => sides,
                Err(error) => {
                    wrong.push(format!("{}: it could not be read. {error}", file.path));
                    continue;
                }
            };
            if before.0 == State::Seen || after.0 == State::Seen {
                wrong.push(format!("{}: it is too large to be undone, so it was left alone.", file.path));
            } else if file.from.is_some() && after.0 == State::None {
                wrong.push(format!("{}: it is not there any more.", file.path));
            } else if before.0 != file.seen {
                wrong.push(format!("{}: it was changed just now, so it was left alone.", file.path));
            } else if before.0 != after.0 {
                let lines = lines::count(&before.1, &after.1);
                changes.all.push(Change { id: 0, folder: folder.to_string_lossy().into_owned(), path: file.path.clone(), before: before.0, after: after.0, lines, undone: true });
                copies.extend([before, after]);
                let above = Path::new(&file.path).ancestors().skip(1).map(|part| folder.join(part)).take_while(|part| !part.exists());
                changes.made.extend(above.map(|made| made.to_string_lossy().into_owned()));
            }
        }
        changes.made.sort();
        changes.made.dedup();
        if changes.all.is_empty() {
            return (None, wrong);
        }
        if let Err(error) = self.save_taken(&mut changes, &copies) {
            wrong.push(format!("Nothing was changed, because it could not be kept for an undo. {error}"));
            return (None, wrong);
        }
        // They are saved as undone, so all the care of putting them back counts here too.
        wrong.extend(self.redo(&mut changes, None));
        changes.all.retain(|change| {
            if change.undone {
                let _ = self.db().execute("DELETE FROM changes WHERE id = ?1", [change.id]);
            }
            !change.undone
        });
        if changes.all.is_empty() {
            let _ = self.db().execute("DELETE FROM turns WHERE id = ?1", [changes.id]);
            return (None, wrong);
        }
        (Some(changes), wrong)
    }

    fn save_taken(&self, changes: &mut Changes, copies: &[(State, Vec<u8>)]) -> Result<()> {
        let mut db = self.db();
        let write = db.transaction()?;
        for (state, bytes) in copies {
            if let State::Copy(kept) = state {
                write.execute("INSERT OR IGNORE INTO copies VALUES (?1, ?2)", params![kept, pack(bytes)])?;
            }
        }
        write_down(&write, changes)?;
        write.commit()
    }

    fn turn_back(&self, changes: &mut Changes, which: Option<i64>, undo: bool) -> Vec<String> {
        let mut wrong = Vec::new();
        let target = |c: &Change| if undo { c.before } else { c.after };
        // What goes makes room first: a file may have become a folder.
        for goes in [true, false] {
            for change in changes.all.iter_mut().filter(|c| which.is_none_or(|id| c.id == id) && c.undone != undo && c.can_undo()) {
                if (target(change) == State::None) != goes {
                    continue;
                }
                if let Err(why) = self.put(change, undo) {
                    wrong.push(format!("{}: {why}", change.path));
                }
            }
            if goes && undo {
                // The longest is the innermost. One with something in it stays.
                let mut made: Vec<&String> = changes.made.iter().collect();
                made.sort_by_key(|made| std::cmp::Reverse(made.len()));
                let gone = |made: &&String| changes.all.iter().any(|c| c.undone && c.is_new() && within(&c.file(), Path::new(made)));
                made.into_iter().filter(gone).for_each(|made| _ = fs::remove_dir(made));
            }
        }
        wrong
    }

    fn put(&self, change: &mut Change, undo: bool) -> std::result::Result<(), String> {
        let file = change.file();
        if !Path::new(&change.folder).is_dir() {
            return Err("its project folder is not there any more.".into());
        }
        if leads_away(Path::new(&change.folder), &change.path) {
            return Err("its folder is a link to another place now, so it was left alone.".into());
        }
        let (from, to) = if undo { (change.after, change.before) } else { (change.before, change.after) };
        let bytes = self.copy(to).map_err(|error| error.to_string())?.ok_or("the copy of it is gone.")?;
        let (state, content) = now(&file).map_err(|error| format!("it could not be read. {error}"))?;
        if state == State::Seen {
            return Err("it is too large now to keep a copy, so it was left alone.".into());
        }
        if !undo && state != from && state != to {
            return Err("it was changed again, so it was left alone.".into());
        }
        // Kept before anything is written over.
        let kept = if undo && state != to { state } else { change.after };
        let save = || -> Result<()> {
            let mut db = self.db();
            let write = db.transaction()?;
            if let State::Copy(kept) = state {
                write.execute("INSERT OR IGNORE INTO copies VALUES (?1, ?2)", params![kept, pack(&content)])?;
            }
            write.execute("UPDATE changes SET after = ?2 WHERE id = ?1", params![change.id, kept])?;
            write.commit()
        };
        save().map_err(|error| format!("a copy of it could not be kept, so it was left alone. {error}"))?;
        change.after = kept;
        if state != to {
            let done = match to {
                State::None => fs::remove_file(&file),
                _ => write_over(&file, &bytes),
            };
            done.map_err(|error| format!("it could not be changed. {error}"))?;
        }
        change.undone = undo;
        self.db().execute("UPDATE changes SET undone = ?2 WHERE id = ?1", params![change.id, undo]).map(drop).map_err(|error| error.to_string())
    }

    /// What was taken back or put back since the agent of this chat was last told. Empty if there is nothing.
    pub fn news(&self, chat: i64) -> Result<String> {
        let db = self.db();
        let mut query = db.prepare_cached("SELECT DISTINCT path, undone FROM changes JOIN turns ON turns.id = turn WHERE chat = ?1 AND undone != told ORDER BY changes.id")?;
        let all: Vec<(String, bool)> = query.query_map([chat], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_>>()?;
        let list = |undone: bool| names(all.iter().filter(|c| c.1 == undone).map(|c| c.0.as_str()));
        let mut said = String::new();
        if let Some(files) = list(true) {
            said.push_str(&format!(" The user undid your changes to {files}. These files are as they were before. Do not make the same changes again unless the user asks."));
        }
        if let Some(files) = list(false) {
            said.push_str(&format!(" The user put back your changes to {files}."));
        }
        Ok(if said.is_empty() { said } else { format!("\n\n[Vriksh:{said}]") })
    }

    pub fn told(&self, chat: i64) -> Result<()> {
        self.db().execute("UPDATE changes SET told = undone WHERE undone != told AND turn IN (SELECT id FROM turns WHERE chat = ?1)", [chat]).map(drop)
    }

    /// The messages from this one on are in another chat now, and what was changed with them can be taken back there.
    pub fn moved(&self, chat: i64, from: i64, to: i64) -> Result<()> {
        self.db().execute("UPDATE turns SET chat = ?3 WHERE chat = ?1 AND message >= ?2", [chat, from, to]).map(drop)
    }

    /// Its chat is deleted.
    pub fn forget(&self, chat: i64) -> Result<()> {
        self.db().execute("DELETE FROM turns WHERE chat = ?1", [chat])?;
        self.later(|s| _ = s.tidy(DAYS, MOST_KEPT));
        Ok(())
    }

    /// Deletes all copies. Nothing from before can be taken back then.
    pub fn clear(&self) -> Result<()> {
        self.db().execute_batch("BEGIN; DELETE FROM turns; DELETE FROM files; DELETE FROM folders; DELETE FROM copies; COMMIT; PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);")
    }

    /// How much room the copies take, in bytes.
    pub fn size(&self) -> Result<u64> {
        self.db().query_row("SELECT (SELECT page_count FROM pragma_page_count) * (SELECT page_size FROM pragma_page_size)", [], |row| row.get::<_, i64>(0)).map(|n| n.unsigned_abs())
    }

    /// Lets go of what is old, and of the oldest while there is too much.
    fn tidy(&self, days: i64, most: i64) -> Result<()> {
        // A turn holds copies that nothing in the database names yet.
        if !self.working().is_empty() {
            return Ok(());
        }
        let db = self.db();
        db.execute("DELETE FROM turns WHERE at < unixepoch() - ?1 * 86400", [days])?;
        db.execute("DELETE FROM files WHERE folder IN (SELECT folder FROM folders WHERE used < unixepoch() - ?1 * 86400)", [days])?;
        db.execute("DELETE FROM folders WHERE used < unixepoch() - ?1 * 86400", [days])?;
        loop {
            db.execute(
                "DELETE FROM copies WHERE hash NOT IN (SELECT state FROM files WHERE state IS NOT NULL UNION SELECT before FROM changes WHERE before IS NOT NULL UNION SELECT after FROM changes WHERE after IS NOT NULL)",
                [],
            )?;
            let all: i64 = db.query_row("SELECT coalesce(sum(length(data)), 0) FROM copies", [], |row| row.get(0))?;
            // A tenth of the turns at a time.
            if all <= most || db.execute("DELETE FROM turns WHERE id IN (SELECT id FROM turns ORDER BY id LIMIT (SELECT count(*) / 10 + 1 FROM turns))", [])? == 0 {
                break;
            }
        }
        db.execute_batch("PRAGMA incremental_vacuum")
    }
}

/// Gives the changes of a turn their place in the database.
fn write_down(write: &Connection, found: &mut Changes) -> Result<()> {
    let made = serde_json::to_string(&found.made).unwrap_or_default();
    write.execute("INSERT INTO turns (chat, message, shared, made) VALUES (?1, ?2, ?3, ?4)", params![found.chat, found.message, found.shared, made])?;
    found.id = write.last_insert_rowid();
    for change in &mut found.all {
        let count = |n: Option<usize>| n.and_then(|n| i64::try_from(n).ok());
        write.prepare_cached("INSERT INTO changes (turn, folder, path, before, after, added, removed, undone) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
            .execute(params![found.id, change.folder, change.path, change.before, change.after, count(change.lines.map(|l| l.0)), count(change.lines.map(|l| l.1)), change.undone])?;
        change.id = write.last_insert_rowid();
    }
    Ok(())
}

impl Turn {
    /// The turn is over. What it changed belongs to this message, and is told when it is known.
    pub fn end(self, message: i64) {
        let snapshots = self.snapshots.clone();
        snapshots.later(move |s| {
            let Some(before) = lock(&self.before).take() else { return };
            let after: std::result::Result<Vec<Look>, _> = self.folders.iter().map(|folder| s.look(folder, None, &|| false)).collect();
            match after.and_then(|after| Ok(s.save(&self, message, &before, &after)?)) {
                Ok(Some(changes)) => {
                    // The user may take something back as soon as it is told.
                    drop(self);
                    (s.tell)(Told::Changes(changes));
                }
                Ok(None) => {}
                Err(trouble) => s.trouble(self.chat, &self.folders, trouble),
            }
        });
    }
}

fn overlap(some: &[String], others: &[PathBuf]) -> bool {
    some.iter().map(Path::new).any(|a| others.iter().any(|b| within(a, b) || within(b, a)))
}

/// "a.txt, b.txt and 3 more"
fn names<'a>(all: impl Iterator<Item = &'a str>) -> Option<String> {
    const MOST: usize = 20;
    let all: Vec<&str> = all.collect();
    let more = all.len().saturating_sub(MOST);
    (!all.is_empty()).then(|| format!("{}{}", all[..all.len() - more].join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }))
}

/// What a file is now, with what is in it.
pub(crate) fn now(file: &Path) -> std::io::Result<(State, Vec<u8>)> {
    match fs::symlink_metadata(file) {
        // One of its folders may be a file now.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok((State::None, Vec::new())),
        Err(error) => Err(error),
        // A folder with its name is another thing.
        Ok(about) if about.is_dir() => Ok((State::None, Vec::new())),
        Ok(about) if !about.is_file() || about.len() > LARGEST => Ok((State::Seen, Vec::new())),
        Ok(_) => fs::read(file).map(|bytes| (State::Copy(hash(&bytes)), bytes)),
    }
}

/// Whether a folder on the way to a file is a link.
pub(crate) fn leads_away(folder: &Path, path: &str) -> bool {
    let mut at = folder.to_owned();
    let Some((folders, _)) = path.rsplit_once('/') else { return false };
    folders.split('/').any(|name| {
        at.push(name);
        fs::symlink_metadata(&at).is_ok_and(|about| about.is_symlink())
    })
}

/// The file itself stays, with all that Windows knows about it.
fn write_over(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::OpenOptions::new().write(true).create(true).truncate(true).open(file)?.write_all(bytes)
}
