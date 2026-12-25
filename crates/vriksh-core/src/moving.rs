//! This app was called CombiAgent before. Its folder with chats and sign-ins gets the new name, once.

use rusqlite::{Connection, OpenFlags};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

/// Gives the old folder its new name. It is never copied, because it holds sign-ins.
///
/// An error means that nothing was changed, and that the app must not start: it would look as if all chats were
/// gone. A text is something the user should know.
pub fn move_in(old: &Path, new: &Path) -> Result<Option<String>, String> {
    let there = |folder: &Path| match folder.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Windows did not let Vriksh look at {}: {error}", folder.display())),
    };
    let mut told = None;
    match (there(old)?, there(new)?) {
        (true, true) if new.join("chats.db").is_file() => {
            told = Some(format!(
                "There is still a folder of CombiAgent, the old name of this app. It may be there because the old program was \
                 opened again. Chats in it are not shown here. Vriksh uses its own chats and leaves that folder alone:\n\n{}",
                old.display()
            ));
        }
        (true, true) => {
            return Err(format!(
                "Your chats and accounts are still in the folder of CombiAgent, the old name of this app. They cannot be moved, \
                 because Vriksh's folder is there already, without any chats in it.\n\nOld: {}\nNew: {}",
                old.display(),
                new.display()
            ));
        }
        (true, false) => rename(old, new)?,
        (false, _) => {}
    }
    // Every time, so that it is also done after a start that was cut short.
    if correct_codex(old, new).is_err() {
        let more = "Older Codex conversations may not go on until Vriksh is opened again. Your chats are all there.";
        told = Some(told.map_or_else(|| more.to_owned(), |told| format!("{told}\n\n{more}")));
    }
    Ok(told)
}

fn rename(old: &Path, new: &Path) -> Result<(), String> {
    if in_use(&old.join("chats.db")) {
        return Err("CombiAgent, the old name of this app, is still open. Close it, then open Vriksh again. Your chats and accounts \
                    will then move over."
            .into());
    }
    let mut tries = 0;
    while let Err(error) = fs::rename(old, new) {
        tries += 1;
        // An agent that has just ended, or a virus scanner, may hold a file for a moment.
        if tries == 20 {
            return Err(format!(
                "Your chats and accounts could not be moved from CombiAgent, the old name of this app. A program may still use \
                 them. Close CombiAgent and its agents, then open Vriksh again.\n\n{}\n{error}",
                old.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(())
}

/// Whether another program has this file open.
fn in_use(file: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARING_VIOLATION: i32 = 32;
        let alone = OpenOptions::new().read(true).share_mode(0).open(file);
        alone.is_err_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
    }
    #[cfg(not(windows))]
    {
        OpenOptions::new().read(true).open(file).is_err_and(|error| error.kind() != ErrorKind::NotFound)
    }
}

/// Codex keeps a list with the full path of each conversation. With the old path, it says that there is none.
fn correct_codex(old: &Path, new: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let Ok(accounts) = fs::read_dir(new.join("accounts")) else { return Ok(()) };
    for account in accounts {
        let Ok(files) = fs::read_dir(account?.path()) else { continue };
        for file in files {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("state_") && name.ends_with(".sqlite") {
                correct_list(&file.path(), old, new)?;
            }
        }
    }
    Ok(())
}

fn correct_list(list: &Path, old: &Path, new: &Path) -> rusqlite::Result<()> {
    let mut db = Connection::open_with_flags(list, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::from_secs(2))?;
    if !db.column_exists(None, "threads", "rollout_path")? {
        return Ok(());
    }
    let moved: Vec<(i64, String)> = {
        let mut query = db.prepare("SELECT rowid, rollout_path FROM threads WHERE rollout_path IS NOT NULL")?;
        let all = query.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        all.into_iter().filter_map(|(row, path)| Some((row, moved_path(&path, old, new)?))).collect()
    };
    if moved.is_empty() {
        return Ok(());
    }
    let change = db.transaction()?;
    for (row, path) in moved {
        change.execute("UPDATE threads SET rollout_path = ?2 WHERE rowid = ?1", (row, path))?;
    }
    change.commit()
}

/// The new place of a file in the old folder. `None` for any other file.
fn moved_path(path: &str, old: &Path, new: &Path) -> Option<String> {
    let (start, plain) = path.strip_prefix(r"\\?\").map_or(("", path), |plain| (r"\\?\", plain));
    let old = old.to_str()?;
    let rest = plain.get(old.len()..).filter(|rest| rest.starts_with(['\\', '/']))?;
    plain[..old.len()].eq_ignore_ascii_case(old).then(|| format!("{start}{}{rest}", new.display()))
}
