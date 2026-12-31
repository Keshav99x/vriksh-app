//! Projects in the sidebar: their lines, the box that makes a new one, and the box with the settings of one.
use super::*;
use crate::controls::{caption, FOLDER, context_menu, cross_at, hint, icon_at, is_open, folder_line, popup, HEIGHT, PAD, TEXT_AT};
use vriksh_core::projects::{folder_name, Project};
use egui::{pos2, Popup, Rect, RectAlign};

/// The side of a button at the end of a line, and the room for two of them.
const SMALL: f32 = 26.0;
const ENDS: f32 = 2.0 * SMALL + 4.0;
const WIDTH: f32 = 300.0;

/// What is typed and chosen in a box. `project.id` is 0 for a new one.
pub struct Draft {
    pub project: Project,
    problem: Option<String>,
    /// Its name gets the keyboard when the box has just been opened.
    new: bool,
    popup: egui::Id,
}

/// What a click in the list of folders wants.
enum Folder {
    Primary(String),
    Remove(String),
}

fn end(rect: Rect, n: f32) -> Rect {
    Rect::from_center_size(pos2(rect.right() - 4.0 - SMALL / 2.0 - n * SMALL, rect.center().y), vec2(SMALL, SMALL))
}

impl VrikshApp {
    pub(super) fn load_projects(&mut self) {
        // If they cannot be read, the last list stays.
        if let (Ok(all), Ok(of)) = (self.store.projects(), self.store.chat_projects()) {
            (self.projects, self.chat_projects) = (all, of);
        }
        // A drive that is not there can take its time, so nothing waits for the answer.
        let remembered = self.page.iter().flat_map(|p| &p.known).map(|k| k.folder.clone()).filter(|f| !f.is_empty());
        let folders: HashSet<String> = self.projects.iter().flat_map(|p| p.folders.clone()).chain(remembered).collect();
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::Missing(folders.into_iter().filter(|f| !Path::new(f).is_dir()).collect()));
            ctx.request_repaint();
        });
    }

    /// The line “Projects” with its arrow and its plus. Returns whether the list was opened or closed.
    pub(super) fn projects_line(&mut self, ui: &mut Ui, closed: bool, compact: bool) -> bool {
        // A click beside the settings closes them. A name that was being typed counts then too.
        if let Some(draft) = self.draft.take_if(|d| d.project.id != 0 && !d.new && !Popup::is_id_open(ui.ctx(), d.popup)) {
            let old = self.projects.iter().find(|p| p.id == draft.project.id);
            if let Some(old) = old.filter(|p| !draft.project.name.trim().is_empty() && p.name != draft.project.name.trim()) {
                self.acts.push(Act::SaveProject(Project { name: draft.project.name, ..old.clone() }));
            }
        }
        let r = Row::new("Projects").icon(Icon::Folder).fill().only_icon(compact).arrow(Some(!closed)).room(if compact { 0.0 } else { SMALL }).show(ui);
        if compact {
            return r.clicked();
        }
        let plus = icon_at(ui, end(r.rect, 0.0), Icon::Plus, "New project", true);
        if std::mem::take(&mut self.layout.open_new_project) {
            Popup::open_id(ui.ctx(), Popup::default_response_id(&plus));
        }
        if is_open(&plus) && self.draft.as_ref().is_none_or(|d| d.project.id != 0) {
            let project = Project { id: 0, name: String::new(), folders: Vec::new(), primary: String::new(), pinned: false };
            self.draft = Some(Draft { project, problem: None, new: true, popup: Popup::default_response_id(&plus) });
        }
        popup(&plus, RectAlign::BOTTOM_START, WIDTH, true, |ui| self.new_box(ui));
        r.clicked()
    }

    /// One project. Its two buttons have their room also when they are not shown, so its name never moves.
    pub(super) fn project_line(&mut self, ui: &mut Ui, project: &Project) -> bool {
        let gone = self.missing.contains(&project.primary);
        let row = Row::new(&project.name).fill().room(ENDS).indent(if project.pinned { 0.0 } else { TEXT_AT - PAD });
        let row = if project.pinned { row.icon(Icon::Pin) } else { row };
        let r = if gone { row.dim() } else { row }.show(ui);
        let id = r.id.with("options");
        let near = ui.rect_contains_pointer(r.rect) || r.has_focus() || Popup::is_id_open(ui.ctx(), id.with("popup")) || ui.memory(|m| m.has_focus(id));
        if near {
            let options = icon_at_id(ui, id, end(r.rect, 1.0), Icon::Dots, "Project settings");
            if is_open(&options) && self.draft.as_ref().is_none_or(|d| d.project.id != project.id) {
                self.draft = Some(Draft { project: project.clone(), problem: None, new: false, popup: Popup::default_response_id(&options) });
            }
            popup(&options, RectAlign::BOTTOM_START, WIDTH, true, |ui| self.settings_box(ui, project));
            if icon_at(ui, end(r.rect, 0.0), Icon::NewChat, &format!("New chat in {}", project.name), true).clicked() {
                self.acts.push(Act::NewIn(project.id));
            }
        }
        context_menu(&r, |ui| {
            if Row::new(if project.pinned { "Unpin project" } else { "Pin project" }).show(ui).clicked() {
                self.acts.push(Act::SaveProject(Project { pinned: !project.pinned, ..project.clone() }));
                ui.close();
            }
        });
        let clicked = r.clicked();
        if gone {
            hint(r, format!("Its folder was not found: {}", project.primary));
        }
        clicked
    }

    fn new_box(&mut self, ui: &mut Ui) {
        ui.set_width(WIDTH);
        caption(ui, "New project");
        let Some(draft) = &mut self.draft else { return };
        let r = name_field(ui, &mut draft.project.name);
        if std::mem::take(&mut draft.new) {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        self.folder_list(ui);
        let Some(draft) = &mut self.draft else { return };
        if !draft.project.folders.is_empty() && draft.project.folders.len() < 2 {
            caption(ui, "Agents work in this folder.");
        }
        if let Some(problem) = &draft.problem {
            inside(ui, |ui| ui.add(Label::new(RichText::new(problem).small().color(amber())).wrap()));
        }
        ui.add_space(6.0);
        let mut close = false;
        inside(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!draft.project.folders.is_empty(), look::primary("Create")).clicked() || enter {
                    self.acts.push(Act::CreateProject);
                }
                close = ui.button("Cancel").clicked();
            })
        });
        if close {
            self.draft = None;
            ui.close();
        }
    }

    fn settings_box(&mut self, ui: &mut Ui, project: &Project) {
        ui.set_width(WIDTH);
        caption(ui, "Project");
        let Some(draft) = &mut self.draft else { return };
        let r = name_field(ui, &mut draft.project.name);
        if r.lost_focus() && draft.project.name.trim() != project.name {
            self.acts.push(Act::SaveProject(Project { name: draft.project.name.clone(), ..project.clone() }));
        }
        self.folder_list(ui);
        if let Some(problem) = self.draft.as_ref().and_then(|d| d.problem.as_ref()) {
            inside(ui, |ui| ui.add(Label::new(RichText::new(problem).small().color(amber())).wrap()));
        }
        ui.separator();
        if Row::new(if project.pinned { "Unpin project" } else { "Pin project" }).icon(Icon::Pin).fill().show(ui).clicked() {
            self.acts.push(Act::SaveProject(Project { pinned: !project.pinned, ..project.clone() }));
            ui.close();
        }
        if let Some(memory) = &self.memory {
            let mut out = memory.is_kept_out(&project.primary);
            let about = "Nothing about this project is written to the memory of all projects, and agents of other projects find nothing about it. Its own agents look up nothing from there. Its project.md and your rules in about-me.md stay.";
            if inside(ui, |ui| hint(look::switch(ui, &mut out, "Keep out of Vriksh's memory"), about)).clicked() {
                self.acts.push(Act::KeepOut(project.primary.clone(), out));
            }
        }
        if Row::new("Remove project").icon(Icon::Close).fill().show(ui).clicked() {
            self.acts.push(Act::AskRemoveProject(project.id));
            ui.close();
        }
    }

    /// The folders of the open box, and the line that adds more. A click on a folder makes it the primary one.
    fn folder_list(&mut self, ui: &mut Ui) {
        let Some(draft) = &self.draft else { return };
        let project = &draft.project;
        caption(ui, "Folders");
        let mut wish = None;
        use crate::look::OverlayScroll;
        let most = (ui.ctx().content_rect().height() * 0.32).clamp(96.0, 240.0);
        ScrollArea::vertical().id_salt("folders").max_height(most).overlay(ui, |ui| {
            // Beside the scrollbar, the crosses keep a distance from it.
            let bar = if project.folders.len() as f32 * (FOLDER + ui.spacing().item_spacing.y) > most { 10.0 } else { 0.0 };
            ui.set_max_width(ui.available_width() - bar);
            for folder in &project.folders {
                ui.push_id(folder, |ui| {
                    let primary = folder_key(folder) == folder_key(&project.primary);
                    let gone = self.missing.contains(folder);
                    let r = folder_line(ui, &folder_name(folder), folder, gone, if primary { "Primary" } else { "Make primary" }, primary);
                    let alone = project.folders.len() == 1 && project.id != 0;
                    if !alone && cross_at(ui, end(r.rect, 0.0), &format!("Take {} out", folder_name(folder))) {
                        wish = Some(Folder::Remove(folder.clone()));
                    } else if r.clicked() && !primary {
                        wish = Some(Folder::Primary(folder.clone()));
                    }
                });
            }
        });
        if Row::new("Add folders").icon(Icon::Plus).fill().show(ui).clicked() {
            self.acts.push(Act::PickFolders);
        }
        let mut changed = project.clone();
        match wish {
            None => return,
            Some(Folder::Primary(folder)) => changed.primary = folder,
            Some(Folder::Remove(folder)) => {
                changed.folders.retain(|f| *f != folder);
                if folder_key(&folder) == folder_key(&changed.primary) {
                    changed.primary = changed.folders.first().cloned().unwrap_or_default();
                }
            }
        }
        self.change_draft(changed);
    }

    /// A new project is only saved when it is made. The changes of an existing one are saved at once.
    fn change_draft(&mut self, project: Project) {
        if project.id == 0 {
            if let Some(draft) = &mut self.draft {
                (draft.project, draft.problem) = (project, None);
            }
        } else {
            self.acts.push(Act::SaveProject(project));
        }
    }

    /// Adds folders that the user chose to the open box.
    pub fn add_folders(&mut self, folders: Vec<PathBuf>) {
        let Some(draft) = &self.draft else { return };
        let mut project = draft.project.clone();
        for folder in folders.iter().map(|f| f.display().to_string()) {
            if !project.folders.iter().any(|f| folder_key(f) == folder_key(&folder)) {
                project.folders.push(folder);
            }
        }
        if project.primary.is_empty() {
            project.primary = project.folders.first().cloned().unwrap_or_default();
        }
        if project.name.trim().is_empty() && project.id == 0 {
            project.name = folder_name(&project.primary);
        }
        // Their windows may have closed the box.
        Popup::open_id(&self.ctx, draft.popup);
        if project.id == 0 { self.change_draft(project) } else { self.save_project(project) }
    }

    pub(super) fn pick_folders(&mut self) {
        let start = self.draft.as_ref().and_then(|d| Path::new(&d.project.primary).parent()).filter(|p| p.is_dir()).map(Path::to_owned);
        let dialog = rfd::FileDialog::new().set_title("Add folders to the project");
        let dialog = if let Some(start) = start { dialog.set_directory(start) } else { dialog };
        self.add_folders(dialog.pick_folders().unwrap_or_default());
    }

    pub(super) fn create_project(&mut self) {
        let Some(draft) = &mut self.draft else { return };
        if draft.project.folders.is_empty() {
            return;
        }
        draft.problem = draft.project.problem(&self.projects);
        if draft.problem.is_some() {
            return;
        }
        let popup = draft.popup;
        match self.store.add_project(&draft.project) {
            Ok(id) => {
                let primary = draft.project.primary.clone();
                self.draft = None;
                Popup::close_id(&self.ctx, popup);
                self.layout.open_project(id);
                self.load_projects();
                // An empty chat that has no folder yet goes into it.
                if self.tabs.get(self.active).is_some_and(|t| !t.started() && t.chat.project.is_empty()) {
                    self.put_into(self.active, id, &primary);
                }
            }
            Err(error) => draft.problem = Some(format!("The project could not be saved: {error}")),
        }
    }

    /// Gives a chat that has not begun its project.
    pub(super) fn put_into(&mut self, at: usize, project: i64, primary: &str) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        // A sign-in that waits goes on. The agent starts again in the folder after it.
        if !tab.signing_in {
            tab.disconnect();
        }
        tab.chat.project = primary.to_owned();
        tab.problem = None;
        tab.write_notes(&self.store);
        tab.save(&self.store);
        tab.keep(self.store.set_chat_project(tab.chat.id, project));
        self.load_projects();
        self.mark_projects();
        self.connect();
    }

    pub(super) fn save_project(&mut self, project: Project) {
        let problem = self.try_save(&project).err();
        if let (Some(problem), None) = (&problem, &self.draft) {
            self.tell_problem(problem.clone());
        }
        self.load_projects();
        // The box shows what is saved now, but keeps what was typed when that was the problem.
        if let Some(draft) = self.draft.as_mut().filter(|d| d.project.id == project.id) {
            draft.problem = problem;
            if let Some(saved) = self.projects.iter().find(|p| p.id == project.id) {
                draft.project = saved.clone();
            }
        }
        self.mark_projects();
        self.connect();
    }

    fn try_save(&mut self, project: &Project) -> Result<(), String> {
        if let Some(problem) = project.problem(&self.projects) {
            return Err(problem);
        }
        let old = self.projects.iter().find(|p| p.id == project.id).map(|p| p.primary.clone()).unwrap_or_default();
        let moves = folder_key(&old) != folder_key(&project.primary);
        let of = &self.chat_projects;
        let mine = |t: &&mut Tab| of.get(&t.chat.id) == Some(&project.id);
        if moves {
            if self.tabs.iter_mut().filter(mine).any(|t| t.busy) {
                return Err("A chat of this project is working. Change the primary folder when it is done.".into());
            }
            if !Path::new(&project.primary).is_dir() {
                return Err(format!("This folder was not found: {}", project.primary));
            }
            memory::carry_over(Path::new(&old), Path::new(&project.primary)).map_err(|error| error.to_string())?;
        }
        self.store.save_project(project).map_err(|error| format!("The project could not be saved: {error}"))?;
        if moves {
            self.tabs.iter_mut().filter(mine).for_each(|t| t.moved_to(&project.primary));
            self.reload();
        }
        if let Some(Err(error)) = self.memory.as_ref().map(|m| m.renamed(&old, &project.name, &project.primary)) {
            self.tell_problem(format!("The project is saved, but the memory of all projects still has it as it was. {error}"));
        }
        Ok(())
    }

    pub(super) fn remove_project(&mut self, id: i64) {
        if let Err(error) = self.store.remove_project(id) {
            self.tell_problem(format!("The project could not be removed: {error}"));
        }
        self.draft = None;
        self.load_projects();
        self.mark_projects();
    }

    /// Tells each chat the other folders of its project, for its agent.
    pub(super) fn mark_projects(&mut self) {
        for tab in &mut self.tabs {
            let id = self.chat_projects.get(&tab.chat.id);
            tab.project = self.projects.iter().find(|p| Some(&p.id) == id).cloned();
        }
    }

    /// Whether a box is open, and which project it is about.
    pub fn draft(&self) -> Option<&Project> {
        self.draft.as_ref().map(|d| &d.project)
    }
}

/// A button that keeps its place in the window's memory while it comes and goes.
fn icon_at_id(ui: &mut Ui, id: egui::Id, rect: Rect, icon: Icon, label: &str) -> egui::Response {
    controls::icon_with(ui, id, rect, icon, label, true)
}

fn name_field(ui: &mut Ui, name: &mut String) -> egui::Response {
    let r = inside(ui, |ui| ui.add(controls::field(name, "Name")));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label("Name"));
    r
}

/// In one column with the words of the lines above and below.
fn inside<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width() - 2.0 * PAD;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(PAD);
        ui.allocate_ui_with_layout(vec2(width, HEIGHT), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // A menu makes its buttons flat, and these are not lines of it.
            ui.spacing_mut().button_padding = vec2(PAD, 4.0);
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}
