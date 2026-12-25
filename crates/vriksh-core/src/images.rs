//! Pictures the user pastes. They are kept in the project, so every agent can open them later.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use time::{macros::format_description, OffsetDateTime};

pub const FOLDER: &str = "pasted-images";

/// Saves the picture under a new name in the project and returns its full path.
pub fn save(project: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let extension = kind(bytes).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "this is not a PNG, JPEG, GIF or WebP picture")
    })?;
    crate::memory::chosen(project).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let folder = project.join(FOLDER);
    fs::create_dir_all(&folder)?;
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let stamp = now
        .format(format_description!("[year]-[month]-[day]_[hour]-[minute]-[second]"))
        .map_err(io::Error::other)?;
    for number in 1.. {
        let path = folder.join(format!("image_{stamp}_{number}.{extension}"));
        // `create_new` never replaces a picture, even if two tabs paste in the same second.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("a free number is always found")
}

fn kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}
