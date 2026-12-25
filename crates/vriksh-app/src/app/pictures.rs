//! Pictures and files that are pasted, dropped or added to a message.

use super::*;

impl VrikshApp {
    pub(super) fn pictures(&mut self, ctx: &egui::Context) {
        let (pasted, dropped) = ctx.input(|i| {
            let pasted: Vec<_> = i
                .events
                .iter()
                .filter_map(|e| if let egui::Event::PasteImage(image) = e { Some(image.clone()) } else { None })
                .collect();
            let dropped: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect();
            (pasted, dropped)
        });
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        for picture in pasted {
            match png(&picture) {
                Some(bytes) => add_picture(tab, &bytes),
                None => tab.problem = Some("The pasted picture could not be read.".into()),
            }
        }
        for path in dropped {
            add_file(tab, &path);
        }
    }
}

pub(super) fn png(picture: &egui::ColorImage) -> Option<Vec<u8>> {
    let [w, h] = picture.resolution();
    let pixels: Vec<u8> = picture.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let picture = image::RgbaImage::from_raw(w.try_into().ok()?, h.try_into().ok()?, pixels)?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

pub(super) fn add_picture(tab: &mut Tab, bytes: &[u8]) {
    if tab.chat.project.is_empty() {
        tab.problem = Some("Choose a project folder first, so the picture has a place.".into());
        return;
    }
    match images::save(Path::new(&tab.chat.project), bytes) {
        Ok(path) => tab.images.push(path),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => tab.problem = Some(format!("The picture could not be added: {error}")),
        Err(error) => {
            let folder = Path::new(&tab.chat.project).join("pasted-images");
            tab.problem = Some(format!("The picture could not be added. {}", Trouble::new("write in", &folder, error)));
        }
    }
}

pub(super) fn add_file(tab: &mut Tab, path: &Path) {
    if !path.is_file() {
        tab.problem = Some("Choose a file to attach.".into());
        return;
    }
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
        // Non-image documents are shared by reference, never as image bytes.
        tab.draft.push_str(&format!("\nAttached file: \"{}\"", path.display()));
        return;
    }
    match std::fs::read(path) {
        Ok(bytes) => add_picture(tab, &bytes),
        Err(error) => tab.problem = Some(format!("The file could not be read: {error}")),
    }
}

/// Three slashes: with two, Windows takes the drive for the name of another computer.
pub fn picture_uri(path: &str) -> String {
    format!("file:///{}", path.replace('\\', "/"))
}

/// Pictures named in a reply become links. Loading them could reach other computers.
pub fn no_remote_pictures(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut code = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        let mut rest = line;
        while let Some(at) = rest.find("![").filter(|_| !code) {
            let after = &rest[at + 2..];
            let picture = after.find(']').is_some_and(|end| after[end + 1..].starts_with(['(', '[']));
            out.push_str(&rest[..at]);
            out.push_str(if picture { "[" } else { "![" });
            rest = after;
        }
        out.push_str(rest);
    }
    out
}
