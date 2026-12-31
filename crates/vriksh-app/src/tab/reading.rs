//! Files that are added to a message: agents cannot open a Word file or a photo of an iPhone, so Vriksh makes a copy that they can.
//! A file from somewhere else can be damaged on purpose, so a process of its own reads it.

use super::*;
use crate::rich;
use std::panic::catch_unwind;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use vriksh_core::office;

/// Starts this app as a reader of one file, without a window.
pub const READ_ONE: &str = "--read-file";
/// A file that takes longer than this is given up.
const LONGEST: Duration = Duration::from_secs(120);
/// The folder for the texts, in Vriksh's own folder of the project. The search looks there, too.
pub use vriksh_core::search::ATTACHED;

pub struct Reading {
    pub name: String,
    /// What stands in the message for it. A photo has nothing there, it is added when it is done.
    line: Option<String>,
    ended: Receiver<Result<PathBuf, String>>,
}

fn end(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

/// Whether it is a picture in a format that agents and this window cannot show.
pub fn is_photo(path: &Path) -> bool {
    is_heic(path) || matches!(end(path).as_str(), "tif" | "tiff" | "bmp" | "ico")
}

fn is_heic(path: &Path) -> bool {
    matches!(end(path).as_str(), "heic" | "heif" | "hif")
}

/// What stands in a message for a file.
fn mention(path: &Path) -> String {
    format!("Attached file: \"{}\"", path.display())
}

impl Tab {
    /// Files other than pictures are named in the message. If Vriksh can read one, the message soon also names a copy of its text.
    pub fn add_document(&mut self, programs: &Programs, path: &Path, tell: impl FnOnce() + Send + 'static) {
        let line = mention(path);
        self.draft.push_str(&format!("\n{line}"));
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !office::is_office(&name) && end(path) != "pdf" {
            return;
        }
        let folder = self.working_folder(programs).and_then(|folder| {
            let inside = path.starts_with(&folder);
            // The search reads those of the project itself.
            let own = memory::private_folder(&folder).map_err(|error| error.to_string())?.join(if inside { "read" } else { ATTACHED });
            std::fs::create_dir_all(&own).map_err(|error| error.to_string())?;
            Ok(own)
        });
        match folder {
            // The name of the file with a number, if another one of that name was added before.
            Ok(folder) => self.read_file(programs, path, free(&folder, &name, "md"), Some(line), tell),
            Err(why) => self.problem = Some(format!("The text of {name} could not be taken out, so the agent gets the file as it is. {why}")),
        }
    }

    /// A folder is named, and the agent looks into it by itself.
    pub fn add_folder(&mut self, path: &Path) {
        self.draft.push_str(&format!("\nAttached folder: \"{}\"", path.display()));
    }

    /// Writes a very long text that was pasted into a file, and names that in the message.
    pub fn add_paste(&mut self, programs: &Programs, text: &str) -> Result<(), String> {
        let folder = self.working_folder(programs)?;
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let own = memory::private_folder(&folder).map_err(|error| error.to_string())?.join(ATTACHED);
        std::fs::create_dir_all(&own).map_err(|error| error.to_string())?;
        let file = free(&own, "Pasted text", "txt");
        std::fs::write(&file, text).map_err(|error| error.to_string())?;
        let gap = if self.draft.is_empty() || self.draft.ends_with('\n') { "" } else { "\n" };
        self.draft.push_str(&format!("{gap}Pasted text, {} lines: \"{}\"\n", text.lines().count(), file.display()));
        Ok(())
    }

    pub fn add_photo(&mut self, programs: &Programs, path: &Path, tell: impl FnOnce() + Send + 'static) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.read_file(programs, path, free(&std::env::temp_dir(), &format!("vriksh-{}-{name}", std::process::id()), "jpg"), None, tell);
    }

    fn read_file(&mut self, programs: &Programs, path: &Path, to: PathBuf, line: Option<String>, tell: impl FnOnce() + Send + 'static) {
        let Some(own) = programs.own.clone() else { return };
        let (sender, ended) = channel();
        let from = path.to_owned();
        std::thread::spawn(move || {
            let mut command = Command::new(own);
            command.arg(READ_ONE).arg(from).arg(&to);
            let read = crate::find::run(&mut command, LONGEST, &AtomicBool::new(false), |_| {});
            let read = read.map(|_| to.clone()).inspect_err(|_| _ = std::fs::remove_file(&to));
            let _ = sender.send(read);
            tell();
        });
        self.reading.push(Reading { name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), line, ended });
    }

    /// Takes what was read into the message. Returns whether something ended, and gives the photos that are done to `add`.
    pub fn files_read(&mut self, add: impl Fn(&mut Self, &Path)) -> bool {
        let mut done = Vec::new();
        self.reading.retain(|reading| {
            let ended = match reading.ended.try_recv() {
                Ok(ended) => ended,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("The reader ended early.".into()),
            };
            done.push((reading.name.clone(), reading.line.clone(), ended));
            false
        });
        let any = !done.is_empty();
        for (name, line, ended) in done {
            match (line, ended) {
                (Some(line), Ok(text)) => {
                    // The user may have taken it out, or put something else there.
                    if let Some(at) = self.draft.rfind(&line).filter(|at| !self.draft[at + line.len()..].starts_with(" (its text")) {
                        self.draft.insert_str(at + line.len(), &format!(" (its text: \"{}\")", text.display()));
                    }
                }
                (None, Ok(photo)) => {
                    add(self, &photo);
                    let _ = std::fs::remove_file(photo);
                }
                // Agents have their own ways to look at a scan.
                (Some(_), Err(_)) if name.to_lowercase().ends_with(".pdf") => {}
                (Some(_), Err(why)) => self.problem = Some(format!("The agent gets {name} as it is, because its text could not be taken out. {why}")),
                (None, Err(why)) => self.problem = Some(format!("{name} could not be added. {why}")),
            }
        }
        any
    }
}

/// A name in the folder that is still free.
fn free(folder: &Path, name: &str, end: &str) -> PathBuf {
    (1..).map(|n| folder.join(if n == 1 { format!("{name}.{end}") } else { format!("{name} ({n}).{end}") })).find(|path| !path.exists()).unwrap_or_default()
}

/// What the reader process does: a photo becomes a JPEG, a diagram or a picture of a reply a PNG, and a document its text. Returns its exit code.
pub fn read_one(from: &Path, to: &Path) -> i32 {
    let kind = end(from);
    let picture = matches!(kind.as_str(), rich::DARK | rich::LIGHT | rich::ANY | "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "tif" | "tiff" | "bmp" | "ico");
    let made = catch_unwind(|| match picture {
        true => rich::read_picture(from),
        false if is_heic(from) => photo(from),
        false => vriksh_core::search::text_of(from).map(String::into_bytes),
    });
    let made = made.unwrap_or_else(|_| Err("It is damaged or of an unusual kind.".into()));
    match made.and_then(|bytes| std::fs::write(to, bytes).map_err(|error| format!("The copy could not be written: {error}"))) {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("{why}");
            2
        }
    }
}

/// The picture upright and not larger than agents look at. Where and when it was taken is left out.
fn photo(from: &Path) -> Result<Vec<u8>, String> {
    const LONGEST_SIDE: u32 = 3000;
    const BIGGEST: u64 = 200 << 20;
    if from.metadata().is_ok_and(|about| about.len() > BIGGEST) {
        return Err("It is too big.".into());
    }
    let bytes = std::fs::read(from).map_err(|error| format!("It could not be opened: {error}"))?;
    let unusual = |error: String| format!("It is damaged or of an unusual kind: {error}");
    let picture = pixels(&bytes).map_err(unusual)?;
    let picture = if picture.width().max(picture.height()) > LONGEST_SIDE { image::DynamicImage::ImageRgb8(picture).thumbnail(LONGEST_SIDE, LONGEST_SIDE).into_rgb8() } else { picture };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&picture).map_err(|error| unusual(error.to_string()))?;
    Ok(out)
}

fn pixels(bytes: &[u8]) -> Result<image::RgbImage, String> {
    let picture = heic_decoder::decode(bytes).and_then(|picture| picture.to_rgb8()).map_err(|error| error.to_string())?;
    let size = |side: usize| u32::try_from(side).unwrap_or_default();
    image::RgbImage::from_raw(size(picture.width as usize), size(picture.height as usize), picture.data).ok_or_else(|| "its size does not fit".into())
}
