//! A small text editor for files the user selects inside the project.
use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, FILE_SHARE_DELETE, FILE_SHARE_READ};

const MAX: u64 = 256 * 1024;

pub(super) struct Editor {
    project: PathBuf,
    path: PathBuf,
    original: String,
    text: String,
    crlf: bool,
    bom: bool,
    editable: bool,
    editing: bool,
    problem: Option<String>,
}

fn in_project(project: &Path, path: &Path) -> Result<PathBuf, String> {
    let root = project.canonicalize().map_err(|e| e.to_string())?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let relative = path.strip_prefix(&root).map_err(|_| "Choose a file inside this project.")?;
    if relative.iter().any(|part| {
        let name = part.to_string_lossy().to_ascii_lowercase();
        matches!(
            name.as_str(),
            ".git"
                | ".vriksh"
                | ".combiagent"
                | ".aws"
                | ".ssh"
                | ".codex"
                | ".claude"
                | "project.md"
                | "context.md"
                | "state-archive.md"
                | "credentials"
                | "auth.json"
                | "secrets.json"
                | ".npmrc"
                | ".netrc"
        ) || name == ".env"
            || name.starts_with(".env.")
            || name.ends_with(".pem")
            || name.ends_with(".key")
            || name.ends_with(".pfx")
    }) {
        return Err("This file is reserved for private data or settings.".into());
    }
    Ok(path)
}

fn read(file: &File) -> Result<String, String> {
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX {
        return Err("Choose a text file up to 256 KB.".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX || bytes.contains(&0) {
        return Err("Choose a UTF-8 text file up to 256 KB.".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "Choose a UTF-8 text file.")?;
    if vriksh_core::secrets::surely_holds_one(&text) {
        return Err("This file appears to contain credentials.".into());
    }
    Ok(text)
}

impl Editor {
    fn open(project: &Path, path: &Path) -> Result<Self, String> {
        let path = in_project(project, path)?;
        let original = read(&File::open(&path).map_err(|e| e.to_string())?)?;
        let text = original.strip_prefix('\u{feff}').unwrap_or(&original);
        let bom = text.len() != original.len();
        let crlf = text.contains("\r\n");
        let normal = text.replace("\r\n", "\n");
        let editable = !normal.contains('\r') && (!crlf || text.matches("\r\n").count() == text.matches('\n').count());
        Ok(Self { project: project.into(), path, original, text: normal, crlf, bom, editable, editing: false, problem: None })
    }

    fn save(&mut self) -> Result<(), String> {
        let path = in_project(&self.project, &self.path)?;
        if path != self.path || !self.editable || self.text.contains('\r') || self.text.contains('\0') {
            return Err("The file or its line endings changed. Reopen it to edit.".into());
        }
        let mut text = if self.crlf { self.text.replace('\n', "\r\n") } else { self.text.clone() };
        if self.bom {
            text.insert(0, '\u{feff}');
        }
        if text.len() as u64 > MAX || vriksh_core::secrets::surely_holds_one(&text) {
            return Err("The new text is too large or appears to contain credentials.".into());
        }
        // Deny in-place writers until Windows replaces the file.
        let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(&path).map_err(|e| e.to_string())?;
        if read(&held)? != self.original {
            return Err("The file changed on disk. Copy your edits before closing, then reopen it.".into());
        }
        let staging = tempfile::tempdir_in(path.parent().ok_or("The folder is missing.")?).map_err(|e| e.to_string())?;
        let new = staging.path().join("new");
        let backup = staging.path().join("original");
        let mut file = File::create(&new).map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
        drop(file);
        let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        // ReplaceFile preserves the original file's Windows permissions.
        if unsafe { ReplaceFileW(wide(&path).as_ptr(), wide(&new).as_ptr(), wide(&backup).as_ptr(), 0, std::ptr::null_mut(), std::ptr::null_mut()) }
            == 0
        {
            let error = std::io::Error::last_os_error();
            if backup.exists() {
                let kept = staging.keep().join("original");
                return Err(format!("Could not save. The original is backed up at {}. {error}", kept.display()));
            }
            return Err(format!("Could not save the file. {error}"));
        }
        self.original = text;
        self.editing = false;
        Ok(())
    }
}

impl VrikshApp {
    pub(super) fn choose_file(&mut self, project: &Path) {
        let Some(path) = rfd::FileDialog::new().set_directory(project).set_title("Open a project file").pick_file() else { return };
        match Editor::open(project, &path) {
            Ok(editor) => self.editor = Some(editor),
            Err(error) => self.tell_problem(error),
        }
    }

    pub(super) fn editor_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.editor.take() else { return };
        let busy = self.tabs.iter().chain(self.sides.values()).any(|tab| tab.busy && Path::new(&tab.chat.project) == editor.project);
        let title = editor.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut close = false;
        egui::Modal::new(egui::Id::unique("file editor")).frame(Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 100.).clamp(240., 760.));
            ui.heading(title);
            ScrollArea::both().max_height((ctx.content_rect().height() - 220.).max(100.)).overlay(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut editor.text)
                        .font(egui::TextStyle::Monospace)
                        .code_editor()
                        .desired_width(ui.available_width().max(250.))
                        .desired_rows(16)
                        .interactive(editor.editing),
                );
            });
            if !editor.editable {
                ui.label("This file has mixed or unsupported line endings.");
            }
            if let Some(why) = &editor.problem {
                ui.add(Label::new(why).wrap());
            }
            ui.horizontal(|ui| {
                if editor.editing {
                    if ui
                        .add_enabled(!busy, look::primary("Save file"))
                        .on_disabled_hover_text("Wait for the agents in this project to finish.")
                        .clicked()
                    {
                        editor.problem = editor.save().err();
                    }
                    close = ui.button("Discard and close").clicked();
                } else {
                    if ui.add_enabled(editor.editable, Button::new("Edit file")).clicked() {
                        editor.editing = true;
                    }
                    close = ui.button("Close").clicked();
                }
            });
        });
        if !close {
            self.editor = Some(editor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn editor_shows_a_file_and_keeps_unsaved_edits_on_screen() {
        use crate::app::step_five_tests::{sample, shot};
        use egui_kittest::kittest::Queryable;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("planting.txt");
        fs::write(&path, "Plant peas in March.\nWater every two days.\n").unwrap();
        let editor = Editor::open(folder.path(), &path).unwrap();
        let mut h = sample(folder.path(), move |app| app.editor = Some(editor));
        shot(&mut h, "file-viewer");
        h.get_by_label("Edit file").click();
        h.run_steps(6);
        h.get_by_label("Save file");
        shot(&mut h, "file-edit");
    }

    #[test]
    fn saves_crlf_and_refuses_to_overwrite_newer_text() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sample.txt");
        fs::write(&path, "\u{feff}before\r\n").unwrap();
        let mut editor = Editor::open(folder.path(), &path).unwrap();
        editor.text = "after\n".into();
        editor.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}after\r\n");
        fs::write(&path, "newer").unwrap();
        editor.text = "another edit".into();
        assert!(editor.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "newer");
    }
}
