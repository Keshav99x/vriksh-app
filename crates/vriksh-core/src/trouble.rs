//! What to tell the user when a file in their project cannot be written.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Windows kept this program out of a folder that is there.
    Blocked,
    /// Windows says that this is not allowed.
    Refused,
    /// The folder is gone.
    Missing,
    /// A file has the name that a folder needs.
    FileInTheWay,
    /// Some of its letters are not UTF-8.
    Letters,
    Other,
}

#[derive(Debug)]
pub struct Trouble {
    /// For example "make".
    step: &'static str,
    path: PathBuf,
    pub why: Why,
    error: io::Error,
}

impl Trouble {
    /// For a step that writes.
    pub fn new(step: &'static str, path: &Path, error: io::Error) -> Self {
        let folder = path.parent().is_some_and(Path::is_dir);
        let why = match error.kind() {
            // Controlled folder access answers "not found" when it blocks a new file.
            io::ErrorKind::NotFound if folder => Why::Blocked,
            io::ErrorKind::NotFound => Why::Missing,
            io::ErrorKind::PermissionDenied => Why::Refused,
            _ => Why::Other,
        };
        // Windows has several answers for this, and none of them is plain.
        let file = path.ancestors().skip(usize::from(error.kind() != io::ErrorKind::AlreadyExists)).find(|part| part.is_file());
        if let Some(file) = file {
            return Self { step, path: file.to_owned(), why: Why::FileInTheWay, error };
        }
        Self { step, path: path.to_owned(), why, error }
    }

    /// For a step that only reads, where "not found" means just that.
    pub fn reading(path: &Path, error: io::Error) -> Self {
        let why = match error.kind() {
            io::ErrorKind::PermissionDenied => Why::Refused,
            io::ErrorKind::InvalidData => Why::Letters,
            _ => Why::Other,
        };
        Self { step: "read", path: path.to_owned(), why, error }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { step, path, why, error } = self;
        let path = path.display();
        match why {
            Why::Blocked => write!(
                f,
                "Windows did not let Vriksh {step} {path}. The folder is there, so this is most likely “Controlled folder \
                 access”, which keeps unknown programs out of folders such as Documents. To allow Vriksh, open Windows \
                 Security > Virus & threat protection > Manage ransomware protection > Allow an app through Controlled folder \
                 access > Add an allowed app > Recently blocked apps{}.",
                std::env::current_exe().map(|exe| format!(", and pick {}", exe.display())).unwrap_or_default()
            ),
            Why::Refused => write!(
                f,
                "Windows did not let Vriksh {step} {path}: access was denied. It may be read-only, open in another program, \
                 or protected by Windows Security."
            ),
            Why::Missing => write!(f, "Vriksh could not {step} {path}, because its folder is not there. It may have been moved."),
            Why::FileInTheWay => write!(f, "Vriksh needs a folder at {path}, but a file with that name is there. Rename or move that file, then try again."),
            Why::Letters => write!(f, "Vriksh does not write to {path}, because some of its letters are not saved as UTF-8 and could be damaged. Open it in Notepad, choose Save as, and pick UTF-8 as the encoding."),
            Why::Other => write!(f, "Vriksh could not {step} {path}: {error}"),
        }
    }
}

impl std::error::Error for Trouble {}

/// Names the step and the file when a write fails.
pub(crate) fn at<T>(step: &'static str, path: &Path, result: io::Result<T>) -> Result<T, Trouble> {
    result.map_err(|error| Trouble::new(step, path, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_the_way_of_a_folder_is_said_plainly() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(".vriksh");
        std::fs::write(&file, "").unwrap();
        for wanted in [file.clone(), file.join("projects")] {
            let trouble = at("make the folder", &wanted, std::fs::create_dir_all(&wanted)).unwrap_err();
            let said = trouble.to_string();
            assert!(said.contains(&format!("a folder at {}, but a file", file.display())) && !said.contains("os error"), "{said}");
        }
    }

    #[test]
    fn a_blocked_folder_is_told_apart_from_a_missing_one() {
        let folder = tempfile::tempdir().unwrap();
        // What Windows really answered: "The system cannot find the file specified. (os error 2)".
        let blocked = || io::Error::from_raw_os_error(2);
        let file = folder.path().join("project.md.new");
        let trouble = Trouble::new("make", &file, blocked());
        assert_eq!(trouble.why, Why::Blocked);
        let said = trouble.to_string();
        assert!(said.contains(&file.display().to_string()) && said.contains("make") && said.contains("Controlled folder access"), "{said}");
        assert_eq!(Trouble::new("make", &folder.path().join("gone/project.md"), blocked()).why, Why::Missing);
        assert_eq!(Trouble::new("make", &file, io::ErrorKind::PermissionDenied.into()).why, Why::Refused);
        assert_eq!(Trouble::reading(&file, blocked()).why, Why::Other);
    }
}
