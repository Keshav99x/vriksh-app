//! The page about the memory of all projects, and the card that asks before something goes into `about-me.md`.

use super::*;
use crate::controls::{caption, cross_at, folder_line};
use crate::remember::taken_out;
use egui::{pos2, Rect};
use vriksh_core::everywhere::{Known, ABOUT, MOST_ABOUT, PROJECTS};

pub struct Page {
    /// What is typed for `about-me.md`, and what the file held when it was read.
    pub about: String,
    file: String,
    pub known: Vec<Known>,
    problem: Option<String>,
}

pub enum Wish {
    Save,
    Close,
    Open(PathBuf),
    TakeOut(String),
    AddMine,
    Clear,
}

impl VrikshApp {
    pub(super) fn open_memory(&mut self) {
        self.page = Some(Page { about: String::new(), file: String::new(), known: Vec::new(), problem: None });
        self.read_memory(true);
    }

    /// Reads the files again. What is being typed stays unless `all` is wanted.
    fn read_memory(&mut self, all: bool) {
        let (Some(memory), Some(page)) = (&self.memory, &mut self.page) else { return };
        if all {
            match memory.about_page() {
                Ok(text) => (page.about, page.file) = (text.clone(), text),
                Err(error) => page.problem = Some(error.to_string()),
            }
        }
        match memory.projects() {
            Ok(known) => page.known = known,
            Err(error) => page.problem = Some(error.to_string()),
        }
        // Looks which folders are missing.
        self.load_projects();
    }

    /// Projects on the list in the sidebar that the memory does not have.
    fn not_known(&self) -> Vec<(String, String)> {
        let known: HashSet<String> = self.page.iter().flat_map(|p| &p.known).map(|k| folder_key(&k.folder)).collect();
        let out = |folder: &str| self.memory.as_ref().is_none_or(|m| m.is_kept_out(folder));
        self.projects.iter().filter(|p| !known.contains(&folder_key(&p.primary)) && !out(&p.primary)).map(|p| (p.name.clone(), p.primary.clone())).collect()
    }

    pub(super) fn memory_dialog(&mut self, ctx: &egui::Context) {
        if self.page.is_none() {
            return;
        }
        let new = self.not_known();
        let (Some(memory), Some(mut page)) = (self.memory.clone(), self.page.take()) else { return };
        let changed = page.about != page.file;
        let mut wish = None;
        let size = ctx.content_rect().size();
        let shown = egui::Modal::new(egui::Id::unique("memory")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width((size.x - 80.).min(600.));
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(RichText::new("Memory of all projects").heading());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(memory.folder().is_dir(), Button::new("Open folder")).clicked() {
                        wish = Some(Wish::Open(memory.folder().to_owned()));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(memory.folder().display().to_string()).color(DIM)));
                });
            });
            ui.add_space(4.);
            // The title and the last buttons stay in view, however small the window is.
            ScrollArea::vertical().id_salt("page").max_height((size.y - 210.).max(120.)).overlay_beside(ui, 20., |ui| {
            ui.label(RichText::new("About me").strong());
            ui.add(Label::new(RichText::new("Your rules and likes for every project. Each new conversation begins with this page.").color(DIM)).wrap());
            Frame::new().fill(look::card()).stroke(look::edge()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                let text = egui::TextEdit::multiline(&mut page.about).desired_width(f32::INFINITY).desired_rows(5).frame(Frame::new());
                let r = ui.add(text);
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_label("About me"));
            });
            ui.horizontal(|ui| {
                // The same rough measure as everywhere: three and a half letters a token.
                let own: usize = page.about.lines().filter(|l| !l.starts_with(['#', '_'])).map(|l| l.len() + 1).sum();
                let (used, most) = (own.saturating_sub(1) * 10 / 35, 600);
                let (words, colour) = if own > MOST_ABOUT { ("Only the newest lines fit".to_owned(), AMBER) } else { (format!("About {used} of {most} tokens"), DIM) };
                ui.label(RichText::new(words).small().color(colour));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(page.about != page.file, look::primary("Save")).clicked() {
                        wish = Some(Wish::Save);
                    }
                });
            });
            ui.separator();
            ui.label(RichText::new("Projects").strong());
            ui.add(Label::new(RichText::new("Agents look here only when a task needs it. Click a project to read its notes.").color(DIM)).wrap());
            if page.known.is_empty() {
                caption(ui, "None yet. A project is added after its next finished task.");
            }
            for (n, known) in page.known.iter().enumerate() {
                ui.push_id(n, |ui| {
                    let missing = self.missing.contains(&known.folder);
                    let r = folder_line(ui, &known.name, &known.folder, missing, if known.note.is_some() { "Read notes" } else { "Open" }, false);
                    let end = Rect::from_center_size(pos2(r.rect.right() - 17., r.rect.center().y), vec2(26., 26.));
                    if cross_at(ui, end, &format!("Take {} out", known.name)) {
                        wish = Some(Wish::TakeOut(known.folder.clone()));
                    } else if r.clicked() {
                        wish = Some(Wish::Open(known.note.clone().unwrap_or_else(|| memory.folder().join(PROJECTS))));
                    }
                    if !known.summary.is_empty() {
                        hint(r, &known.summary);
                    }
                });
            }
            if !new.is_empty() {
                let words = if new.len() == 1 { "Add the project from your list".into() } else { format!("Add the {} projects from your list", new.len()) };
                if hint(ui.button(words), "Only their names, folders and links. This uses no tokens and reads no chats.").clicked() {
                    wish = Some(Wish::AddMine);
                }
            }
            });
            if let Some(problem) = &page.problem {
                ui.add(Label::new(RichText::new(problem).color(AMBER)).wrap());
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(memory.folder().is_dir(), Button::new("Clear everything")).clicked() {
                    wish = Some(Wish::Clear);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(if changed { "Close without saving" } else { "Close" }).clicked() {
                        wish = Some(Wish::Close);
                    }
                });
            });
        });
        // A click beside it must not throw away what was typed.
        if wish.is_none() && self.modal.is_none() && shown.should_close() && !changed {
            wish = Some(Wish::Close);
        }
        self.page = Some(page);
        if let Some(wish) = wish {
            self.memory_wish(wish, &new);
        }
    }

    fn memory_wish(&mut self, wish: Wish, new: &[(String, String)]) {
        let (Some(memory), Some(page)) = (self.memory.clone(), &mut self.page) else { return };
        page.problem = None;
        let mut said = |problem: String| page.problem = Some(problem);
        match wish {
            Wish::Close => self.page = None,
            Wish::Clear => self.modal = Some(Modal::ClearMemory),
            Wish::Open(path) => {
                if let Err(error) = programs::open(&path) {
                    said(format!("It could not be opened: {error}"));
                }
            }
            Wish::Save => {
                let now = memory.about_page();
                match now {
                    Ok(now) if now != page.file => {
                        // An editor or an agent was faster. Nothing is written over without a second click.
                        page.file = now;
                        page.problem = Some(format!("{ABOUT} was changed somewhere else meanwhile. Press Save again to replace it with what is here."));
                    }
                    _ => match memory.write_about(&page.about) {
                        Ok(()) => page.file.clone_from(&page.about),
                        Err(error) => page.problem = Some(error.to_string()),
                    },
                }
            }
            Wish::TakeOut(folder) => {
                let done = memory.set_aside(&folder).map_err(|e| e.to_string());
                if let Err(error) = done.and_then(|()| self.store.set_setting(&taken_out(&folder), "yes").map_err(|e| e.to_string())) {
                    said(error);
                }
                self.read_memory(false);
            }
            Wish::AddMine => {
                if let Err(error) = memory.add_projects(new) {
                    said(error.to_string());
                }
                self.read_memory(false);
            }
        }
    }

    pub(super) fn clear_memory(&mut self) {
        let Some(memory) = self.memory.clone() else { return };
        let done = memory.clear().map_err(|e| e.to_string()).and_then(|()| self.store.clear_memory().map_err(|e| e.to_string()));
        for tab in &mut self.tabs {
            (tab.proposals, tab.unkept) = (Vec::new(), None);
            tab.messages.iter_mut().for_each(|m| m.undo = None);
        }
        self.read_memory(true);
        if let (Err(error), Some(page)) = (done, &mut self.page) {
            page.problem = Some(format!("Not everything could be deleted. {error}"));
        }
    }

    pub(super) fn keep_out(&mut self, folder: &str, out: bool) {
        let Some(memory) = self.memory.clone() else { return };
        if let Err(error) = self.store.set_kept_out(folder, out) {
            return self.tell_problem(format!("This choice could not be saved: {error}"));
        }
        if let Err(error) = memory.keep_out(folder, out) {
            self.tell_problem(format!("The choice is saved, but the notes that were there could not be moved. {error}"));
        }
        if out {
            let key = folder_key(folder);
            self.tabs.iter_mut().filter(|t| folder_key(&t.chat.project) == key).for_each(|t| t.unkept = None);
        }
    }
}

/// Asks before a line goes to every agent.
pub(super) fn propose(ui: &mut Ui, id: i64, line: &str, acts: &mut Vec<Act>) {
    look::pane(ui, Color32::from_gray(37), Margin::same(16), false, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("Remember this for all projects?").strong());
        ui.add(Label::new(line).wrap());
        ui.add(Label::new(RichText::new("It goes into about-me.md, which each new conversation gets. You can change it in Settings.").color(DIM)).wrap());
        ui.horizontal(|ui| {
            if ui.add(look::primary("Remember")).clicked() {
                acts.push(Act::Remember(id, true));
            }
            if ui.button("Do not").clicked() {
                acts.push(Act::Remember(id, false));
            }
        });
    });
}
