//! Files from the browser: the question where one goes, how far it is, and where it is now.

use super::browsing::Browsing;
use super::*;
use vriksh_core::browse::{size, Download, Stage};

/// The folder that is offered first, in the project.
const FOLDER: &str = "downloads";
/// Endings of files that do something when they are opened.
const RUNS: [&str; 16] = ["exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "msix"];

/// What the user has picked for a file, before it is saved.
#[derive(Default)]
pub struct Place {
    folder: Option<PathBuf>,
    always: bool,
}

pub enum Wish {
    Pick,
    Save(PathBuf, bool),
    /// Not wanted, or no longer.
    Drop,
    Show(PathBuf),
    Close,
}

/// The name of the setting with the folder for the files of a chat.
fn setting(chat: i64) -> String {
    format!("downloads of chat {chat}")
}

impl VrikshApp {
    /// Where the files of this chat go without a question, if the user has said so.
    pub(super) fn usual_folder(&self, chat: i64) -> Option<PathBuf> {
        self.store.setting(&setting(chat)).ok().flatten().filter(|folder| !folder.is_empty()).map(PathBuf::from)
    }

    pub(super) fn download_says(&mut self, download: Download) {
        if !self.tabs.iter().any(|t| t.chat.id == download.chat) {
            return;
        }
        // The folder for this chat did not work, so it is asked about again.
        if matches!(&download.stage, Stage::Asking { problem, .. } if !problem.is_empty()) {
            self.browsing.places.remove(&download.id);
            let _ = self.store.set_setting(&setting(download.chat), "");
        }
        let all = &mut self.browsing.downloads;
        match (all.iter().position(|d| d.id == download.id && d.chat == download.chat), &download.stage) {
            (Some(at), Stage::Dropped) => drop(all.remove(at)),
            (Some(at), _) => all[at] = download,
            (None, _) => all.push(download),
        }
    }

    pub(super) fn download_wish(&mut self, id: u64, wish: Wish) {
        let browser = self.browsing.running();
        match wish {
            Wish::Pick => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Choose the folder for this file").pick_folder() {
                    self.browsing.places.entry(id).or_default().folder = Some(folder);
                }
            }
            Wish::Save(folder, always) => {
                let chat = self.browsing.downloads.iter().find(|d| d.id == id).map(|d| d.chat);
                if let Some(chat) = chat.filter(|_| always) {
                    if let Err(error) = self.store.set_setting(&setting(chat), &folder.display().to_string()) {
                        self.tell_problem(format!("This choice could not be saved: {error}"));
                    }
                }
                if let Some(browser) = browser {
                    browser.save(id, &folder, always);
                }
            }
            Wish::Drop => {
                if let Some(browser) = browser {
                    browser.drop_download(id);
                }
            }
            Wish::Show(file) => {
                if let Err(error) = programs::show_file(&file) {
                    self.tell_problem(format!("The folder could not be opened: {error}"));
                }
            }
            Wish::Close => self.browsing.downloads.retain(|d| d.id != id),
        }
    }
}

impl Browsing {
    /// Whether a file of this chat waits for its folder.
    pub fn asks(&self, chat: i64) -> bool {
        self.downloads.iter().any(|d| d.chat == chat && matches!(d.stage, Stage::Asking { .. }))
    }

    /// A card for each file of this chat.
    pub(super) fn files(&mut self, ui: &mut Ui, chat: &Chat, downloads: Option<&Path>, acts: &mut Vec<Act>) {
        for file in self.downloads.iter().filter(|d| d.chat == chat.id) {
            ui.push_id(("download", file.id), |ui| {
                look::pane(ui, look::raised(), Margin::same(if file.is_asking() { 16 } else { 12 }), false, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let place = self.places.entry(file.id).or_default();
                    file.draw(ui, place, chat, downloads, acts);
                });
            });
        }
    }
}

trait Card {
    fn is_asking(&self) -> bool;
    fn about(&self) -> String;
    fn draw(&self, ui: &mut Ui, place: &mut Place, chat: &Chat, downloads: Option<&Path>, acts: &mut Vec<Act>);
}

impl Card for Download {
    fn is_asking(&self) -> bool {
        matches!(self.stage, Stage::Asking { .. })
    }

    /// Its size and where it comes from.
    fn about(&self) -> String {
        let much = if self.total > 0 { size(self.total) } else { String::new() };
        [much, self.site.clone()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
    }

    fn draw(&self, ui: &mut Ui, place: &mut Place, chat: &Chat, downloads: Option<&Path>, acts: &mut Vec<Act>) {
        let mut act = |wish| acts.push(Act::Download(self.id, wish));
        match &self.stage {
            Stage::Asking { wish, problem } => {
                controls::cut(ui, RichText::new(format!("Where should “{}” go?", self.name)).strong());
                let runs = Path::new(&self.name).extension().is_some_and(|end| RUNS.iter().any(|r| end.eq_ignore_ascii_case(r)));
                let about = self.about() + if runs { " · This is a program. Vriksh saves it and does not start it." } else { "" };
                ui.add(Label::new(RichText::new(about.trim_start_matches(" · ")).color(dim())).wrap());
                if !problem.is_empty() {
                    ui.add(Label::new(RichText::new(problem).color(amber())).wrap());
                }
                let own = Some(Path::new(&chat.project)).filter(|p| !p.as_os_str().is_empty()).map(|p| p.join(FOLDER));
                let named = wish.clone().filter(|w| Some(w) != own.as_ref() && Some(w.as_path()) != downloads);
                let known: Vec<(PathBuf, &str)> = [named.map(|w| (w, "The folder you named")), own.map(|o| (o, "In this project")), downloads.map(|d| (d.to_owned(), "Downloads"))].into_iter().flatten().collect();
                if place.folder.is_none() {
                    place.folder = known.first().map(|k| k.0.clone());
                }
                ui.horizontal_wrapped(|ui| {
                    for (folder, name) in &known {
                        if ui.add(Button::new(*name).selected(place.folder.as_ref() == Some(folder))).clicked() {
                            place.folder = Some(folder.clone());
                        }
                    }
                    let other = place.folder.as_ref().is_some_and(|f| known.iter().all(|k| k.0 != *f));
                    if ui.add(Button::new("Choose folder").selected(other)).clicked() {
                        act(Wish::Pick);
                    }
                });
                if let Some(folder) = &place.folder {
                    ui.add(Label::new(RichText::new(folder.display().to_string()).monospace()).wrap());
                }
                look::switch(ui, &mut place.always, "Use this folder for this chat");
                ui.horizontal(|ui| {
                    if ui.add_enabled(place.folder.is_some(), look::primary("Save")).clicked() {
                        if let Some(folder) = place.folder.clone() {
                            act(Wish::Save(folder, place.always));
                        }
                    }
                    if ui.button("Do not save").clicked() {
                        act(Wish::Drop);
                    }
                });
            }
            Stage::Loading(_) => {
                let much = if self.total > 0 { format!("{} of {}", size(self.got.min(self.total)), size(self.total)) } else { size(self.got) };
                self.line(ui, &format!("Saving “{}”", self.name), &much, None, "Cancel this download", |_| act(Wish::Drop));
                if self.total > 0 {
                    look::bar(ui, self.got as f32 / self.total as f32, accent());
                }
            }
            Stage::Saved(file) => {
                let place = file.display().to_string();
                self.line(ui, &format!("Saved “{}”", file.file_name().unwrap_or_default().to_string_lossy()), &place, Some("Show in folder"), "Close this message", |show| {
                    act(if show { Wish::Show(file.clone()) } else { Wish::Close });
                });
            }
            Stage::Failed(why) => self.line(ui, &format!("“{}” was not saved", self.name), why, None, "Close this message", |_| act(Wish::Close)),
            Stage::Dropped => {}
        }
    }
}

trait Line {
    fn line(&self, ui: &mut Ui, title: &str, below: &str, button: Option<&str>, cross: &str, act: impl FnMut(bool));
}

impl Line for Download {
    /// Two short lines, with a button and a cross at their end. `act` learns whether it was the button.
    fn line(&self, ui: &mut Ui, title: &str, below: &str, button: Option<&str>, cross: &str, mut act: impl FnMut(bool)) {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if controls::icon(ui, Icon::Close, cross).clicked() {
                    act(false);
                }
                if button.is_some_and(|words| ui.button(words).clicked()) {
                    act(true);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    controls::cut(ui, RichText::new(title).strong());
                    controls::cut(ui, RichText::new(below).small().color(dim()));
                });
            });
        });
    }
}
