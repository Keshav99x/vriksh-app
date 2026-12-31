//! The page about the memory of all projects, and the card that asks before something goes into `about-me.md`.

use super::*;
use super::settings::group;
use crate::controls::{caption, cross_at, folder_line};
use crate::remember::taken_out;
use egui::{pos2, Rect};
use vriksh_core::everywhere::{Known, ABOUT, MOST_ABOUT, PROJECTS};

pub(super) fn sent(ui: &mut Ui, parts: &[(String, String)], open: &mut bool) {
    use crate::tab::own::tokens;
    let total: u64 = parts.iter().map(|(_, text)| tokens(text)).sum();
    let amount = if parts.is_empty() { "No new notes".into() } else { format!("About {total} tokens") };
    if fold::line(ui, "Memory sent", &[("Memory", dim()), (&amount, dim())], *open, false).clicked() {
        *open = !*open;
    }
    if !*open { return }
    if parts.is_empty() {
        ui.label("Vriksh added no project notes or handover to this request.");
        return;
    }
    ScrollArea::vertical().id_salt("sent").max_height(300.).overlay(ui, |ui| {
        for (label, text) in parts {
            ui.label(RichText::new(format!("{label} · about {} tokens", tokens(text))).strong());
            ui.add(Label::new(text).wrap().selectable(true));
            ui.add_space(6.);
        }
    });
}

impl VrikshApp {
    pub(super) fn review_memory(&mut self, ctx: &egui::Context, project: &Path, rows: &[memory::review::Suggestion], status: &str) {
        let mut selected = None;
        let mut close = false;
        let shown = egui::Modal::new(egui::Id::unique("review-memory")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(240., 570.));
            ui.label(RichText::new("Review memory").heading());
            ui.add(Label::new(RichText::new("Check each suggestion. Archive moves a line to context.md. Shared rules apply across the project.").color(dim())).wrap());
            ui.add_space(6.);
            ScrollArea::vertical().id_salt("suggestions").max_height((ctx.content_rect().height() - 235.).max(80.)).overlay(ui, |ui| {
                if rows.is_empty() { ui.label("No suggestions for this project."); }
                for (i, row) in rows.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.separator();
                        ui.add(Label::new(RichText::new(&row.source).small().color(dim())).wrap());
                        ui.add(Label::new(row.line.trim_start_matches("- ")).wrap());
                        ui.add(Label::new(RichText::new(&row.reason).color(dim())).wrap());
                        if ui.button(row.action()).clicked() { selected = Some(row); }
                        ui.add_space(6.);
                    });
                }
            });
            ui.separator();
            if !status.is_empty() { ui.add(Label::new(status).wrap()); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.add(look::primary("Close")).clicked());
        });
        if close || shown.should_close() {
            self.modal = None;
        } else if let Some(row) = selected {
            let status = match memory::review::apply(project, row) {
                Ok(()) => {
                    for tab in &mut self.tabs {
                        if Path::new(&tab.chat.project) == project { tab.look_at_length() }
                    }
                    "Saved. Use Memory → Undo the last change to reverse it.".to_owned()
                }
                Err(error) => error,
            };
            self.modal = Some(match memory::review::scan(project) {
                Ok(items) => Modal::Review(project.into(), Arc::new(items), status),
                Err(error) => Modal::Review(project.into(), Arc::default(), error),
            });
        }
    }
}

pub struct Page {
    /// What is typed for `about-me.md`, and what the file held when it was read.
    pub about: String,
    file: String,
    pub known: Vec<Known>,
    problem: Option<String>,
}

pub enum Wish {
    Save,
    /// Back to what the file has.
    Discard,
    Open(PathBuf),
    TakeOut(String),
    AddMine,
    Clear,
}

impl Page {
    /// Something was typed and not saved.
    pub fn changed(&self) -> bool {
        self.about != self.file
    }
}

impl VrikshApp {
    /// Reads the memory again. What was typed the last time and not saved is still there.
    pub(super) fn open_memory(&mut self) {
        let typed = self.page.as_ref().is_some_and(Page::changed);
        if !typed {
            self.page = Some(Page { about: String::new(), file: String::new(), known: Vec::new(), problem: None });
        }
        self.read_memory(!typed);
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

    pub(super) fn memory_part(&mut self, ui: &mut Ui) {
        let new = self.not_known();
        let (Some(memory), Some(mut page)) = (self.memory.clone(), self.page.take()) else { return };
        let mut wish = None;
        group(ui, "About me", "Your rules and likes for every project. Each new conversation begins with this page.", |ui| {
            Frame::new().fill(look::sunken(90)).stroke(look::edge()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                let text = egui::TextEdit::multiline(&mut page.about).desired_width(f32::INFINITY).desired_rows(7).frame(Frame::new());
                let r = ui.add(text);
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_label("About me"));
            });
            ui.horizontal(|ui| {
                // The same rough measure as everywhere: three and a half letters a token.
                let own: usize = page.about.lines().filter(|l| !l.starts_with(['#', '_'])).map(|l| l.len() + 1).sum();
                let (used, most) = (own.saturating_sub(1) * 10 / 35, 600);
                let (words, colour) = if own > MOST_ABOUT { ("Only the newest lines fit".to_owned(), amber()) } else { (format!("About {used} of {most} tokens"), dim()) };
                ui.label(RichText::new(words).small().color(colour));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(page.changed(), look::primary("Save")).clicked() {
                        wish = Some(Wish::Save);
                    }
                    if page.changed() && ui.button("Discard changes").clicked() {
                        wish = Some(Wish::Discard);
                    }
                });
            });
            if let Some(problem) = &page.problem {
                ui.add(Label::new(RichText::new(problem).color(amber())).wrap());
            }
        });
        group(ui, "Projects", "Agents look here only when a task needs it. Click a project to read its notes.", |ui| {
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
        group(ui, "Files", "The memory is plain text on this PC. Clearing it leaves your chats and each project's own notes as they are.", |ui| {
            let there = memory.folder().is_dir();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(there, Button::new("Open folder")).clicked() {
                        wish = Some(Wish::Open(memory.folder().to_owned()));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(memory.folder().display().to_string()).color(dim())));
                });
            });
            if ui.add_enabled(there, Button::new("Clear everything")).clicked() {
                wish = Some(Wish::Clear);
            }
        });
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
            Wish::Discard => self.read_memory(true),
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
    look::pane(ui, look::raised(), Margin::same(16), false, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("Remember this for all projects?").strong());
        ui.add(Label::new(line).wrap());
        ui.add(Label::new(RichText::new("It goes into about-me.md, which each new conversation gets. You can change it in Settings.").color(dim())).wrap());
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
