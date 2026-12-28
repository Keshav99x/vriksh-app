//! A new version waits in the folder `update` beside the app, and is taken at the next start. The app
//! starts again for it only when the user clicks Restart.
//!
//! The old version does the work: it checks the new one, copies the chats, puts it in place and starts it. It ends only
//! when the new one has drawn its window. Otherwise it puts everything back and goes on itself.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use vriksh_core::store;

pub(crate) const FOLDER: &str = "update";
const NEXT: &str = "Vriksh.exe";
/// Written last, so without it nothing is ready. It holds the SHA-256 of the new version.
const SUM: &str = "Vriksh.sha256";
const BEFORE: &str = "previous.exe";
const REFUSED: &str = "did-not-start.exe";
/// Held by the old version until the new one runs or everything is back.
const EXCHANGE: &str = "exchange.lock";
/// In front of the file that a new version makes to say that it has started.
pub const STARTED: &str = "--started";
/// How long a new version may take until its window is there.
pub const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// There is nothing to take now.
    Nothing,
    /// The new version runs. This one must end.
    Runs,
    /// It was not taken, for this reason. This version goes on.
    Not(String),
}

/// Whether a new version is ready beside this app.
pub fn waits(app: &Path) -> bool {
    app.parent().is_some_and(|folder| folder.join(FOLDER).join(SUM).is_file() && folder.join(FOLDER).join(NEXT).is_file())
}

/// Puts a version that was loaded and checked in the folder. The sum comes last, so a half finished one is never taken.
pub fn make_ready(app: &Path, file: &Path, sum: &str) -> io::Result<()> {
    let folder = app.with_file_name(FOLDER);
    if let Err(error) = fs::remove_file(folder.join(SUM)) {
        if error.kind() != io::ErrorKind::NotFound {
            return Err(error);
        }
    }
    fs::rename(file, folder.join(NEXT))?;
    fs::write(folder.join(SUM), sum)
}

/// The entry that the installer makes in the apps of Windows. The number is the AppId in `scripts/installer.iss`.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C2B0E-5E0B-4C8C-9E1D-7A9F2D3B8C41}_is1";

/// Tells the list of apps in Windows which version this is, if the installer has put it there. An update by Vriksh itself
/// does not go through the installer.
pub fn tell_windows(app: &Path) {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, place, version) = (wide(ENTRY), wide("InstallLocation"), wide(env!("CARGO_PKG_VERSION")));
    let (mut text, mut size) = ([0u16; 1024], 2048u32);
    // SAFETY: the texts end with a zero, and the sizes are those of the buffers in bytes.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), place.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
    let installed = String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap_or(0)]);
    // A copy in another folder is not the one in the list.
    if read != 0 || app.parent() != Some(Path::new(installed.trim_end_matches('\\'))) {
        return;
    }
    let bytes = size_of_val(version.as_slice()) as u32;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("DisplayVersion").as_ptr(), REG_SZ, version.as_ptr().cast(), bytes) };
}

/// Held as long as Vriksh runs, with or without a window, so that nothing is exchanged below it.
pub fn hold(data: &Path) -> io::Result<File> {
    lock(data, "open.lock")
}

fn lock(data: &Path, name: &str) -> io::Result<File> {
    fs::create_dir_all(data)?;
    File::options().write(true).create(true).truncate(false).share_mode(0).open(data.join(name))
}

/// What a start may do.
pub enum Alone {
    /// No other Vriksh has this folder. This is held until it ends. It is empty if the folder allows no such file.
    Yes(Option<File>),
    /// Another one does, and `shown` was heard by it.
    Shown,
    /// Another one does, and does not answer.
    Silent,
}

/// Finds out whether another Vriksh has this data folder. While one starts, ends or is exchanged, this waits for it.
/// `new` is the version that was just put in place: the one before waits for it.
pub fn alone(data: &Path, new: bool, patience: Duration, shown: impl Fn() -> bool) -> Alone {
    let since = Instant::now();
    let busy = |error: &io::Error| error.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32);
    loop {
        if !new && shown() {
            return Alone::Shown;
        }
        let exchanged = !new && lock(data, EXCHANGE).is_err_and(|error| busy(&error));
        if !exchanged {
            match hold(data) {
                Ok(held) => return Alone::Yes(Some(held)),
                Err(error) if !busy(&error) => return Alone::Yes(None),
                Err(_) => {}
            }
        }
        if since.elapsed() > patience {
            return Alone::Silent;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Takes the version that waits, if there is one.
pub fn take(app: &Path, data: &Path, patience: Duration) -> Taken {
    if !waits(app) {
        return Taken::Nothing;
    }
    let (Ok(_exchange), Ok(open)) = (lock(data, EXCHANGE), hold(data)) else { return Taken::Nothing };
    match exchange(app, data, patience, open) {
        Ok(()) => Taken::Runs,
        Err(why) => Taken::Not(why),
    }
}

fn exchange(app: &Path, data: &Path, patience: Duration, open: File) -> Result<(), String> {
    let folder = app.with_file_name(FOLDER);
    let (next, sum, before, refused) = (folder.join(NEXT), folder.join(SUM), folder.join(BEFORE), folder.join(REFUSED));
    let good = "Nothing was changed, and this version goes on.";
    let wanted = fs::read_to_string(&sum).map_err(|error| format!("The new version could not be read. {good}\n\n{error}"))?;
    let bytes = fs::read(&next).map_err(|error| format!("The new version could not be read. {good}\n\n{error}"))?;
    if !wanted.trim().eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&bytes))) {
        // Without the sum it is not looked at again.
        let _ = fs::remove_file(&sum);
        return Err(format!("The new version is not the one that was made ready, so it was not used. {good}"));
    }
    let chats = data.join("chats.db");
    let copy = if chats.is_file() { Some(store::copy_for_update(&chats).map_err(|error| format!("The chats could not be copied first, so the new version waits. {good}\n\n{error}"))?) } else { None };
    // A program that runs can be renamed, but not written over.
    fs::rename(app, &before).map_err(|error| format!("The new version could not be put in place. {good}\n\n{error}"))?;
    if let Err(error) = fs::rename(&next, app) {
        fs::rename(&before, app).map_err(|worse| format!("Vriksh.exe is now {}. Put it back by hand.\n\n{worse}", before.display()))?;
        return Err(format!("The new version could not be put in place. {good}\n\n{error}"));
    }
    let _ = fs::remove_file(&sum);
    let marker = data.join("started");
    let _ = fs::remove_file(&marker);
    // The new version holds it from now on.
    drop(open);
    let Err(why) = runs(app, &marker, patience) else {
        let _ = fs::remove_file(&marker);
        return Ok(());
    };
    let back = fs::rename(app, &refused).and_then(|()| fs::rename(&before, app));
    back.map_err(|error| format!("The new version did not start: {why}. The one before is {}. Put it back by hand.\n\n{error}", before.display()))?;
    if let Some(copy) = copy {
        // The new version may have changed how the chats are kept. Nobody could write in it, so nothing is lost.
        put_back(&chats, &copy).map_err(|error| format!("The new version did not start, and the one before is back. The chats as they were are in {}.\n\n{error}", copy.display()))?;
    }
    Err(format!("The new version did not start: {why}. The one before is back, and your chats are as they were."))
}

fn runs(app: &Path, marker: &Path, patience: Duration) -> Result<(), String> {
    let mut new = Command::new(app).arg(STARTED).arg(marker).spawn().map_err(|error| error.to_string())?;
    let since = Instant::now();
    loop {
        if marker.exists() {
            return Ok(());
        }
        match new.try_wait() {
            Ok(Some(_)) if marker.exists() => return Ok(()),
            Ok(Some(status)) => return Err(format!("it ended at once ({status})")),
            _ if since.elapsed() > patience => {
                let _ = new.kill();
                let _ = new.wait();
                return Err("its window did not come".into());
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn put_back(chats: &Path, copy: &Path) -> io::Result<()> {
    let aside = |end: &str| (PathBuf::from(format!("{}{end}", chats.display())), chats.with_file_name(format!("chats.after-failed-update.db{end}")));
    for end in ["", "-wal", "-shm"] {
        let (from, to) = aside(end);
        if from.exists() {
            fs::rename(from, to)?;
        } else if to.exists() {
            // A part of an older one would not fit to it.
            fs::remove_file(to)?;
        }
    }
    fs::copy(copy, chats).map(drop)
}
