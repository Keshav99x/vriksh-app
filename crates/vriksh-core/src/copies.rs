//! Copies of a project, so that several agents can do the same job at once without touching the project or each other.
//! Each chat has one of its own in the data folder of Vriksh. What an agent made there comes into the project only when
//! the user takes it, file by file.

use crate::snapshots::look::{changed, hash, holds_keys, key, own_files, walk, LARGEST};
use crate::snapshots::{leads_away, lines, now, Line, State, Taken, MOST_FILES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The folder for all of them, in the data folder.
pub const FOLDER: &str = "copies";
/// Written last. Without it a copy was never complete.
const ABOUT: &str = "about.json";
/// A larger history of Git stays behind.
const MOST_HISTORY: u64 = 1 << 30;

/// A file as it came from the project.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Came {
    path: String,
    size: u64,
    changed: i64,
    /// `None` for one that is too large to be read each time.
    hash: Option<[u8; 32]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Folder {
    /// Its folder in the project.
    from: String,
    at: String,
    files: BTreeMap<String, Came>,
}

/// The copy of all folders of a project for one chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Copy {
    folders: Vec<Folder>,
    /// It has the history of Git.
    pub git: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    New,
    Changed,
    Deleted,
}

/// How a file of the project stands to what the agent made of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// It is as it was when the copy was made.
    Free,
    /// It is something else by now. Taking the agent's file would lose that.
    Conflict,
    /// It is the same as the agent's already.
    There,
    /// Vriksh takes none like this one, because it could not be undone.
    Not(&'static str),
}

/// A file that the agent changed in its copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Which folder of the project.
    pub folder: usize,
    pub path: String,
    pub kind: Kind,
    pub stands: Stands,
    pub lines: Option<(usize, usize)>,
    /// What stands in the project now.
    seen: State,
    /// What the agent's file is. Two agents may have made the same.
    pub made: State,
}

/// Where the copy for a chat is.
pub fn place(data: &Path, chat: i64) -> PathBuf {
    data.join(FOLDER).join(chat.to_string())
}

fn words(what: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |error| format!("{} could not be copied. {error}", what.display())
}

/// Everything in a folder, and how large it is, without following links.
fn inside(folder: &Path) -> io::Result<(Vec<(PathBuf, bool)>, u64)> {
    let (mut all, mut size, mut look) = (Vec::new(), 0, vec![folder.to_owned()]);
    while let Some(folder) = look.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                look.push(entry.path());
            } else if kind.is_file() {
                size += entry.metadata()?.len();
            } else {
                continue;
            }
            all.push((entry.path(), kind.is_dir()));
        }
    }
    Ok((all, size))
}

/// One that another program holds for a moment is tried again.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(from, to).or_else(|_| {
        std::thread::sleep(std::time::Duration::from_millis(150));
        fs::copy(from, to)
    })?;
    // The agent may write into it, whatever the project says.
    let mut may = fs::metadata(to)?.permissions();
    if may.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        may.set_readonly(false);
        fs::set_permissions(to, may)?;
    }
    Ok(())
}

impl Copy {
    /// Copies the folders of a project. What Git ignores, folders such as `node_modules` and files that hold keys stay
    /// behind. `tell` hears how many files of how many are done.
    pub fn make(at: &Path, project: &[String], tell: &dyn Fn(usize, usize), stop: &AtomicBool) -> Result<Self, String> {
        remove(at).map_err(|error| format!("An older copy could not be deleted. {error}"))?;
        let made = Self::fill(at, project, tell, stop);
        if made.is_err() {
            // Whatever is left goes at the next start.
            let _ = remove(at);
        }
        made
    }

    fn fill(at: &Path, project: &[String], tell: &dyn Fn(usize, usize), stop: &AtomicBool) -> Result<Self, String> {
        let mut copy = Self { folders: Vec::new(), git: false };
        let mut found = Vec::new();
        for (n, from) in project.iter().enumerate() {
            let root = Path::new(from);
            if !root.is_dir() {
                return Err(format!("This folder was not found: {from}"));
            }
            let (files, folders) = walk(root).ok_or_else(|| format!("{from} has more than {MOST_FILES} files, which is too many to give each agent a copy."))?;
            // The names stay short, because some programs still cannot open long paths.
            let name = root.file_name().map_or_else(|| "project".into(), |name| name.to_string_lossy().into_owned());
            found.push((root, at.join(n.to_string()).join(name), files, folders));
        }
        let all = found.iter().map(|f| f.2.len()).sum();
        let mut done = 0;
        for (n, (root, to, files, folders)) in found.into_iter().enumerate() {
            fs::create_dir_all(&to).map_err(words(root))?;
            for folder in folders {
                fs::create_dir_all(to.join(&folder)).map_err(words(&root.join(folder)))?;
            }
            let mut came = BTreeMap::new();
            for (path, full, _) in files {
                if stop.load(Ordering::Relaxed) {
                    return Err("Stopped".into());
                }
                done += 1;
                if done % 50 == 0 || done == all {
                    tell(done, all);
                }
                if holds_keys(&path) {
                    continue;
                }
                let file = to.join(&path);
                match copy_file(&full, &file) {
                    // It went away meanwhile.
                    Err(error) if error.kind() == io::ErrorKind::NotFound && !full.exists() => continue,
                    done => done.map_err(words(&full))?,
                }
                let about = fs::metadata(&file).map_err(words(&full))?;
                let hash = if about.len() <= LARGEST { Some(hash(&fs::read(&file).map_err(words(&full))?)) } else { None };
                came.insert(key(&path), Came { path, size: about.len(), changed: changed(&about), hash });
            }
            for own in own_files(root) {
                let from = root.join(own);
                if from.is_file() {
                    copy_file(&from, &to.join(own)).map_err(words(&from))?;
                } else if from.is_dir() {
                    copy_all(&from, &to.join(own), stop).map_err(words(&from))?;
                }
            }
            // A file with this name leads to a history elsewhere, and a commit here would land there.
            let history = root.join(".git");
            if history.is_dir() && inside(&history).is_ok_and(|(_, size)| size <= MOST_HISTORY) {
                copy_all(&history, &to.join(".git"), stop).map_err(words(&history))?;
                copy.git |= n == 0;
            }
            copy.folders.push(Folder { from: root.to_string_lossy().into_owned(), at: to.to_string_lossy().into_owned(), files: came });
        }
        let about = serde_json::to_vec(&copy).map_err(|error| error.to_string())?;
        fs::write(at.join(ABOUT), about).map_err(words(at))?;
        Ok(copy)
    }

    /// The copy that was made before, if it is complete.
    pub fn open(at: &Path) -> Option<Self> {
        let copy: Self = serde_json::from_slice(&fs::read(at.join(ABOUT)).ok()?).ok()?;
        copy.folders.iter().all(|f| Path::new(&f.at).is_dir()).then_some(copy)
    }

    /// The folder of the project that it was made of, where the agents work.
    pub fn project(&self) -> &str {
        self.folders.first().map_or("", |f| &f.from)
    }

    /// The folders to work in, in the order of the project's.
    pub fn folders(&self) -> Vec<String> {
        self.folders.iter().map(|f| f.at.clone()).collect()
    }

    /// What the agent changed, beside what stands in the project now.
    pub fn offers(&self) -> Result<Vec<Offer>, String> {
        let mut all = Vec::new();
        for (n, folder) in self.folders.iter().enumerate() {
            let at = Path::new(&folder.at);
            let (files, _) = walk(at).ok_or_else(|| format!("The copy has more than {MOST_FILES} files now, which is too many to compare."))?;
            let mut there: BTreeMap<String, String> = BTreeMap::new();
            for (path, _, about) in files {
                let name = key(&path);
                let same = folder.files.get(&name).is_some_and(|came| (came.size, came.changed) == (about.len(), changed(&about)));
                if !same {
                    all.extend(offer(folder, n, &name, path.clone()));
                }
                there.insert(name, path);
            }
            for (name, came) in &folder.files {
                // One that Git ignores since then is still there.
                if !there.contains_key(name) && !at.join(&came.path).exists() {
                    all.extend(offer(folder, n, name, came.path.clone()));
                }
            }
        }
        all.sort_by(|a, b| (a.folder, &a.path).cmp(&(b.folder, &b.path)));
        Ok(all)
    }

    fn sides(&self, offer: &Offer) -> (PathBuf, PathBuf) {
        let folder = &self.folders[offer.folder];
        (Path::new(&folder.from).join(&offer.path), Path::new(&folder.at).join(&offer.path))
    }

    /// The file in the project beside the agent's, or why the lines cannot be shown.
    pub fn lines(&self, offer: &Offer) -> Result<(Vec<Line>, usize), String> {
        let (theirs, own) = self.sides(offer);
        let read = |file: &Path| match now(file) {
            Ok((State::Seen, _)) => Err("This file is too large to be shown.".to_owned()),
            Ok((_, bytes)) => Ok(bytes),
            Err(error) => Err(format!("The file could not be read. {error}")),
        };
        let (lines, more) = lines::lines(&read(&theirs)?, &read(&own)?).ok_or("This is not a text, or a very long one, so its lines cannot be shown.")?;
        if lines.is_empty() { Err("The file is empty, or the same.".into()) } else { Ok((lines, more)) }
    }

    /// The project's folder, and what the snapshots need to take these files into it.
    pub fn to_take(&self, folder: usize, offers: &[Offer]) -> (PathBuf, Vec<Taken>) {
        let take = |offer: &&Offer| offer.folder == folder && !matches!(offer.stands, Stands::Not(_) | Stands::There);
        let files = offers.iter().filter(take).map(|offer| Taken { path: offer.path.clone(), from: (offer.kind != Kind::Deleted).then(|| self.sides(offer).1), seen: offer.seen });
        (PathBuf::from(&self.folders[folder].from), files.collect())
    }

    pub fn is_there(&self, offer: &Offer) -> bool {
        now(&self.sides(offer).0).is_ok_and(|(state, _)| state == offer.made)
    }
}

/// What a file of the copy is to the project, or nothing if it is as it came.
fn offer(folder: &Folder, n: usize, name: &str, path: String) -> Option<Offer> {
    let came = folder.files.get(name);
    let root = Path::new(&folder.from);
    let (own, theirs) = (now(&Path::new(&folder.at).join(&path)), now(&root.join(&path)));
    let not = |kind, why| Some(Offer { folder: n, path: path.clone(), kind, stands: Stands::Not(why), lines: None, seen: State::Seen, made: State::Seen });
    let (Ok((made, own)), Ok((seen, theirs))) = (own, theirs) else { return not(Kind::Changed, "It could not be read.") };
    let was = came.map_or(State::None, |came| came.hash.map_or(State::Seen, State::Copy));
    if made == was && made != State::Seen {
        return None;
    }
    let kind = if came.is_none() { Kind::New } else if made == State::None { Kind::Deleted } else { Kind::Changed };
    if holds_keys(&path) {
        return not(kind, "It holds keys, so Vriksh keeps no copy of it and does not take it.");
    }
    if leads_away(root, &path) {
        return not(kind, "In the project its folder is a link to another place.");
    }
    if [made, seen, was].contains(&State::Seen) {
        return not(kind, "It is larger than 10 MB, so Vriksh could not undo it.");
    }
    let stands = if seen == made { Stands::There } else if seen == was { Stands::Free } else { Stands::Conflict };
    Some(Offer { folder: n, path, kind, stands, lines: lines::count(&theirs, &own), seen, made })
}

fn copy_all(from: &Path, to: &Path, stop: &AtomicBool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for (path, folder) in inside(from)?.0 {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("Stopped"));
        }
        let Ok(name) = path.strip_prefix(from) else { continue };
        // Git makes and removes such files all the time.
        if folder {
            fs::create_dir_all(to.join(name))?;
        } else if name.extension().is_none_or(|end| end != "lock") {
            match copy_file(&path, &to.join(name)) {
                Err(_) if !path.exists() => {}
                done => done?,
            }
        }
    }
    Ok(())
}

/// Deletes a copy. Links in it are removed, and what they lead to stays.
pub fn remove(at: &Path) -> io::Result<()> {
    match fs::remove_dir_all(at) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Deletes the copies of chats that are not there any more.
pub fn tidy(data: &Path, needed: &[i64]) {
    for entry in fs::read_dir(data.join(FOLDER)).into_iter().flatten().flatten() {
        let chat = entry.file_name().to_str().and_then(|name| name.parse::<i64>().ok());
        if chat.is_some_and(|chat| !needed.contains(&chat)) {
            let _ = remove(&entry.path());
        }
    }
}
