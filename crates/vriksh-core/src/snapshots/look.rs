//! What the files of a folder are now, without reading again what is known.

use super::{Kept, Snapshots, State};
use rusqlite::{params, OptionalExtension, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A larger file is only seen to change. No copy of it is kept.
pub(crate) const LARGEST: u64 = 10 << 20;
/// The copies of one folder are at most this large before they are packed. The largest files are left out first.
const MOST_BYTES: u64 = 300 << 20;
/// A folder with more files than this is left alone.
pub const MOST_FILES: usize = 60_000;
/// A file that was written this shortly before it was read may be written again without getting another time.
const SETTLES: Duration = Duration::from_secs(2);
/// So much is read before it is written into the database.
const AT_ONCE: usize = 8 << 20;

/// Folders that programs make for themselves, and that can be made again.
const MADE: [&str; 19] = [
    ".git", ".hg", ".svn", ".vriksh", ".combiagent", ".idea", ".vs", ".cache", ".next", ".venv", "venv", "node_modules", "target", "__pycache__", ".pytest_cache", ".mypy_cache",
    ".ruff_cache", ".gradle", "$RECYCLE.BIN",
];

/// One file as it was at a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seen {
    pub path: String,
    pub size: u64,
    changed: i64,
    settled: bool,
    pub state: State,
    /// It was written after the turn began and before it was looked at, so what it was is not known.
    late: bool,
}

#[derive(Debug, Default)]
pub(super) struct Look {
    pub files: BTreeMap<String, Seen>,
    pub folders: BTreeSet<String>,
}

pub(super) enum Trouble {
    TooMany,
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for Trouble {
    fn from(error: rusqlite::Error) -> Self {
        Self::Db(error)
    }
}

impl Seen {
    pub fn same(&self, other: &Self) -> bool {
        match (&self.state, &other.state) {
            (State::Copy(a), State::Copy(b)) => a == b,
            _ => !self.late && !other.late && (self.size, self.changed) == (other.size, other.changed),
        }
    }
}

/// Windows takes "A.txt" and "a.txt" for one file.
pub(crate) fn key(path: &str) -> String {
    if cfg!(windows) { path.to_lowercase() } else { path.to_owned() }
}

pub(super) fn nanos(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
}

pub(crate) fn changed(about: &Metadata) -> i64 {
    about.modified().map_or(0, nanos)
}

/// Whether the name alone says that a file holds keys. No copy is made of those.
pub(crate) fn holds_keys(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default().to_lowercase();
    name.starts_with(".env") || ["id_rsa", "id_ed25519", "auth.json", ".credentials.json", ".npmrc", ".netrc"].contains(&name.as_str()) || [".pem", ".key", ".pfx", ".p12", ".kdbx", ".env"].iter().any(|end| name.ends_with(end))
}

/// What Vriksh itself writes into a project. It has an Undo of its own.
pub(crate) fn own_files(folder: &Path) -> Vec<&'static str> {
    use crate::memory::{CONTEXT, FILE, RECIPES};
    let mut own = vec![FILE, "project.md.new", CONTEXT, "context.md.new", crate::images::FOLDER];
    // Someone else's folder may have this name too.
    if fs::read_to_string(folder.join(FILE)).is_ok_and(|page| page.contains(&format!("]({RECIPES}/"))) {
        own.push(RECIPES);
    }
    own
}

pub(crate) type Met = (String, PathBuf, Metadata);

/// All files that count, and all folders. What Git ignores is left out.
pub(crate) fn walk(folder: &Path) -> Option<(Vec<Met>, BTreeSet<String>)> {
    let own = own_files(folder);
    let walk = ignore::WalkBuilder::new(folder)
        .hidden(false)
        .ignore(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |e| {
            let is = |name: &&str| e.file_name().eq_ignore_ascii_case(name);
            // Git has a file with this name in a work tree and in a submodule.
            let made = (e.file_type().is_some_and(|t| t.is_dir()) || is(&".git")) && MADE.iter().any(|name| is(name));
            e.depth() == 0 || !(made || e.depth() == 1 && own.iter().any(|name| is(name)))
        })
        .build();
    let (mut files, mut folders) = (Vec::new(), BTreeSet::new());
    for entry in walk.flatten() {
        let Some(kind) = entry.file_type() else { continue };
        let Some(path) = entry.path().strip_prefix(folder).ok().and_then(Path::to_str).filter(|p| !p.is_empty()) else { continue };
        let path = path.replace('\\', "/");
        if kind.is_dir() {
            folders.insert(path);
        } else if kind.is_file() {
            let Ok(about) = entry.metadata() else { continue };
            files.push((path, entry.path().to_owned(), about));
        }
        if files.len() > MOST_FILES || folders.len() > MOST_FILES {
            return None;
        }
    }
    Some((files, folders))
}

/// The size up to which files are copied, so that all of them together are not too much.
fn largest(files: &[Met]) -> u64 {
    let mut sizes: Vec<u64> = files.iter().map(|f| f.2.len()).filter(|size| *size <= LARGEST).collect();
    sizes.sort_unstable();
    let mut all = 0;
    sizes.into_iter().take_while(|size| { all += size; all <= MOST_BYTES }).last().unwrap_or(0)
}

pub(crate) fn hash(bytes: &[u8]) -> Kept {
    Sha256::digest(bytes).into()
}

impl Snapshots {
    /// Looks at a folder and keeps a copy of what is new in it. `begun` is when a turn began that may have changed
    /// something already. A look that nobody waits for can `give_way`.
    pub(super) fn look(&self, folder: &Path, begun: Option<SystemTime>, give_way: &dyn Fn() -> bool) -> std::result::Result<Look, Trouble> {
        let name = folder.to_string_lossy();
        let place = key(&name);
        let mut known = self.known(&place)?;
        let Some((met, folders)) = walk(folder) else { return Err(Trouble::TooMany) };
        let most = largest(&met);
        let begun = begun.map(nanos);
        let (mut files, mut new, mut waiting, mut waits) = (BTreeMap::new(), Vec::new(), Vec::new(), 0);
        for (path, full, about) in met {
            let at = key(&path);
            let before = known.remove(&at);
            // Nobody can say what it was. An older copy may lack something that the user wrote.
            let late = |about: &Metadata| {
                let changed = changed(about);
                begun.is_some_and(|begun| changed >= begun).then(|| Seen { path: path.clone(), size: about.len(), changed, settled: false, state: State::Seen, late: true })
            };
            if let Some(seen) = late(&about) {
                files.insert(at, seen);
                continue;
            }
            if let Some(seen) = before.filter(|seen| seen.settled && (seen.size, seen.changed) == (about.len(), changed(&about))) {
                files.insert(at, seen);
                continue;
            }
            if begun.is_none() && give_way() {
                self.write(&place, &mut new, &mut waiting, &[])?;
                return Ok(Look::default());
            }
            let now = SystemTime::now();
            let mut seen = Seen { path: path.clone(), size: about.len(), changed: changed(&about), settled: true, state: State::Seen, late: false };
            if about.len() <= most && !holds_keys(&path) {
                // One that another program holds is only seen.
                if let Ok(bytes) = fs::read(&full) {
                    if let Some(seen) = fs::metadata(&full).ok().as_ref().and_then(late) {
                        files.insert(at, seen);
                        continue;
                    }
                    let kept = hash(&bytes);
                    (seen.size, seen.state) = (bytes.len() as u64, State::Copy(kept));
                    if !self.has(&kept)? {
                        waits += bytes.len();
                        waiting.push((kept, super::pack(&bytes)));
                    }
                }
                seen.settled = nanos(now) - seen.changed > SETTLES.as_nanos() as i64;
            }
            new.push((at.clone(), seen.clone()));
            files.insert(at, seen);
            if waits > AT_ONCE {
                self.write(&place, &mut new, &mut waiting, &[])?;
                waits = 0;
            }
        }
        let gone: Vec<String> = known.into_keys().collect();
        self.write(&place, &mut new, &mut waiting, &gone)?;
        Ok(Look { files, folders })
    }

    fn known(&self, place: &str) -> Result<HashMap<String, Seen>> {
        let db = self.db();
        let mut query = db.prepare_cached("SELECT key, path, size, changed, settled, state FROM files WHERE folder = ?1")?;
        let rows = query.query_map([place], |row| {
            let size = u64::try_from(row.get::<_, i64>(2)?).unwrap_or(0);
            Ok((row.get(0)?, Seen { path: row.get(1)?, size, changed: row.get(3)?, settled: row.get(4)?, state: row.get(5)?, late: false }))
        })?;
        rows.collect()
    }

    fn has(&self, kept: &Kept) -> Result<bool> {
        self.db().prepare_cached("SELECT 1 FROM copies WHERE hash = ?1")?.query_row([kept], |_| Ok(())).optional().map(|found| found.is_some())
    }

    /// The copies and what refers to them come in together, so none is taken for unused.
    fn write(&self, place: &str, new: &mut Vec<(String, Seen)>, copies: &mut Vec<(Kept, Vec<u8>)>, gone: &[String]) -> Result<()> {
        let mut db = self.db();
        let change = db.transaction()?;
        change.execute("INSERT OR REPLACE INTO folders VALUES (?1, unixepoch())", [place])?;
        for (kept, packed) in copies.drain(..) {
            change.prepare_cached("INSERT OR IGNORE INTO copies VALUES (?1, ?2)")?.execute(params![kept, packed])?;
        }
        for (key, seen) in new.drain(..) {
            change.prepare_cached("INSERT OR REPLACE INTO files VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
                .execute(params![place, key, seen.path, i64::try_from(seen.size).unwrap_or(i64::MAX), seen.changed, seen.settled, seen.state])?;
        }
        for key in gone {
            change.prepare_cached("DELETE FROM files WHERE folder = ?1 AND key = ?2")?.execute([place, key])?;
        }
        change.commit()
    }
}
