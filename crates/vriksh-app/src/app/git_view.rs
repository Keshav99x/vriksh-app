//! The Git of the project, beside the chat: what changed, saving it, and sending it.
//!
//! Git itself runs on threads of its own (`git.rs` in the core), because it can take long in a large project.
use super::*;
use crate::controls::{context_menu, popup, quiet, Row, HEIGHT, PAD};
use crate::tab::files::Lines;
use egui::RectAlign;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use vriksh_core::git::{File, Kind, Repo, Save, State, Trouble};

/// How often Git is asked while the view is open. In a slow project it is asked less often.
const OFTEN: Duration = Duration::from_secs(3);
/// More files than this are only counted.
const MOST: usize = 300;

/// What Git is told to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Work {
    Look,
    Start,
    Save { files: Vec<String>, words: String, sure: bool },
    Send { sure: bool },
    Get,
    Aside { files: Vec<String>, words: String },
    Back(String),
    TakeBack(String),
    GoTo(String, bool),
    Connect(String),
    Name { name: String, address: String, then: Box<Work> },
    Lines(String),
    Of(String),
    LinesOf(String, String),
}

/// What came of it.
pub enum Did {
    Nothing,
    Done(String),
    Failed(Trouble),
    /// These files look like they hold keys, so it was not done.
    Worry(Vec<String>),
    Lines(String, Lines),
    Files(String, Result<Vec<File>, Trouble>),
}

pub struct Answer {
    work: Work,
    did: Did,
    /// How it stands now, if it was looked at.
    state: Option<Result<State, Trouble>>,
    took: Duration,
}

#[derive(Default)]
struct Place {
    state: Option<Result<State, Trouble>>,
    looked: Option<Instant>,
    took: Duration,
    /// Git is being asked how it stands.
    looking: bool,
    /// What it does for the user at the moment.
    doing: Option<&'static str>,
    /// Files that the next save leaves out.
    out: BTreeSet<String>,
    words: String,
    said: Option<(bool, String)>,
    /// Both sides have saves that the other does not have.
    apart: bool,
    /// It waits for a yes, because these files look like they hold keys.
    worry: Option<(Work, Vec<String>)>,
    /// It waits for the name of the user.
    nameless: Option<Work>,
    name: (String, String),
    branch: String,
    address: String,
    shown: HashMap<String, Lines>,
    /// The save that is open, and its files.
    open: Option<(String, Option<Vec<File>>)>,
}

/// The view of each project that was open since the start.
#[derive(Default)]
pub struct GitView(HashMap<String, Place>);

fn key(save: &str, path: &str) -> String {
    format!("{save}:{path}")
}

fn count(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

fn doing(work: &Work) -> Option<&'static str> {
    Some(match work {
        Work::Look | Work::Lines(_) | Work::Of(_) | Work::LinesOf(..) => return None,
        Work::Start | Work::Connect(_) => "Setting up",
        Work::Save { .. } | Work::Name { .. } => "Saving",
        Work::Send { .. } => "Sending",
        Work::Get => "Getting",
        Work::Aside { .. } => "Putting aside",
        Work::Back(_) | Work::TakeBack(_) => "Bringing back",
        Work::GoTo(..) => "Changing the branch",
    })
}

/// Runs on a thread of its own.
fn act(project: &Path, work: &Work) -> Result<Did, Trouble> {
    if *work == Work::Start {
        return Repo::start(project).map(|_| Did::Nothing);
    }
    let repo = Repo::of(project)?;
    Ok(match work {
        Work::Look | Work::Start => Did::Nothing,
        Work::Save { files, words, sure } => {
            let worries = if *sure { Vec::new() } else { repo.worries(files) };
            if !worries.is_empty() {
                return Ok(Did::Worry(worries));
            }
            repo.save(files, words)?;
            Did::Done(format!("{} on this PC.", count(files.len(), "file is saved", "files are saved")))
        }
        Work::Send { sure } => {
            let worries = if *sure { Vec::new() } else { repo.worries_to_send()? };
            if !worries.is_empty() {
                return Ok(Did::Worry(worries));
            }
            repo.send()?;
            Did::Done("Everything is sent.".into())
        }
        Work::Get => Did::Done(match repo.get()? {
            0 => "There is nothing new.".into(),
            n => format!("{} here now.", count(n, "new save is", "new saves are")),
        }),
        Work::Aside { files, words } => {
            repo.put_aside(files, words)?;
            Did::Done("The changes are aside. You can bring them back below.".into())
        }
        Work::Back(id) => {
            repo.bring_back(id)?;
            Did::Done("The changes are back.".into())
        }
        Work::TakeBack(id) => {
            repo.take_back(id)?;
            Did::Done("The save is taken back. Your files are as they were.".into())
        }
        Work::GoTo(name, new) => {
            repo.go_to(name, *new)?;
            Did::Done(format!("You are on {name} now."))
        }
        Work::Connect(address) => {
            repo.connect(address)?;
            return act(project, &Work::Send { sure: false });
        }
        Work::Name { name, address, then } => {
            repo.set_name(name, address)?;
            return act(project, then);
        }
        Work::Lines(path) => Did::Lines(path.clone(), std::sync::Arc::new(repo.lines(path))),
        Work::Of(save) => Did::Files(save.clone(), repo.files_of(save)),
        Work::LinesOf(save, path) => Did::Lines(key(save, path), std::sync::Arc::new(repo.lines_of(save, path))),
    })
}

impl Place {
    fn chosen(&self, state: &State) -> Vec<String> {
        state.files.iter().map(|f| f.path.clone()).filter(|path| !self.out.contains(path)).collect()
    }
}

/// Everything the user can do in a frame is collected here.
type Wishes = Vec<Work>;

impl VrikshApp {
    pub(super) fn git(&mut self, project: &str, work: Work) {
        let place = self.git.0.entry(project.to_owned()).or_default();
        match doing(&work) {
            Some(_) if place.doing.is_some() => return,
            Some(words) => {
                place.doing = Some(words);
                (place.said, place.worry, place.nameless, place.apart) = (None, None, None, false);
            }
            None if work == Work::Look => place.looking = true,
            None => {}
        }
        let (news, ctx, project) = (self.sender.clone(), self.ctx.clone(), project.to_owned());
        std::thread::spawn(move || {
            let begun = Instant::now();
            let did = act(Path::new(&project), &work).unwrap_or_else(Did::Failed);
            let looks = work == Work::Look || doing(&work).is_some();
            let state = looks.then(|| Repo::of(Path::new(&project)).and_then(|repo| repo.state()));
            let _ = news.send(News::Git(project, Box::new(Answer { work, did, state, took: begun.elapsed() })));
            ctx.request_repaint();
        });
    }

    pub(super) fn git_says(&mut self, project: &str, answer: Answer) {
        let place = self.git.0.entry(project.to_owned()).or_default();
        let Answer { work, did, state, took } = answer;
        if work == Work::Look {
            (place.looking, place.took) = (false, took);
        }
        if doing(&work).is_some() {
            place.doing = None;
        }
        let mut again: Vec<String> = Vec::new();
        if let Some(state) = state {
            place.looked = Some(Instant::now());
            // Something else may have been done since this look began.
            if work != Work::Look || place.doing.is_none() {
                // What is open may have other lines now.
                let there = |path: &String| state.as_ref().is_ok_and(|s| s.files.iter().any(|f| f.path == *path));
                again = place.shown.keys().filter(|key| there(key)).cloned().collect();
                place.shown.retain(|key, _| there(key) || place.open.as_ref().is_some_and(|(save, _)| key.starts_with(&format!("{save}:"))));
                place.state = Some(state);
            }
        }
        match did {
            Did::Nothing => {}
            Did::Done(words) => {
                place.said = Some((true, words));
                match work {
                    Work::Save { .. } | Work::Name { .. } => {
                        place.words.clear();
                        place.out.clear();
                    }
                    Work::GoTo(..) => place.branch.clear(),
                    _ => {}
                }
            }
            Did::Failed(trouble) => match trouble {
                // The view itself says these.
                Trouble::NotYet | Trouble::NoGit => {}
                Trouble::NoName => place.nameless = Some(work),
                Trouble::Apart => (place.apart, place.said) = (true, Some((false, trouble.to_string()))),
                Trouble::Other(_) if work == Work::Look => {}
                Trouble::Other(why) => place.said = Some((false, why)),
            },
            Did::Worry(files) => {
                let work = match work {
                    Work::Connect(_) => Work::Send { sure: false },
                    Work::Name { then, .. } => *then,
                    work => work,
                };
                place.worry = Some((work, files));
            }
            Did::Lines(key, lines) => _ = place.shown.insert(key, lines),
            Did::Files(save, files) => match files {
                Ok(files) if place.open.as_ref().is_some_and(|(open, _)| *open == save) => place.open = Some((save, Some(files))),
                Ok(_) => {}
                Err(trouble) => place.said = Some((false, trouble.to_string())),
            },
        }
        for path in again {
            self.git(project, Work::Lines(path));
        }
    }

    /// Adds words to what is being written in the chat. The user reads them and sends them.
    pub(super) fn into_draft(&mut self, words: &str) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let gap = if tab.draft.trim().is_empty() { "" } else { "\n\n" };
        tab.draft = format!("{}{gap}{words}", tab.draft.trim_end());
        self.beside.focus = Some(tab.chat.id);
    }

    pub(super) fn git_page(&mut self, ui: &mut Ui) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let (project, title) = (tab.chat.project.clone(), tab.chat.title.clone());
        let busy = self.tabs.iter().any(|t| t.busy && t.chat.project == project);
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let place = self.git.0.entry(project.clone()).or_default();
        let wait = OFTEN.max(place.took * 10);
        let due = place.looked.is_none_or(|at| at.elapsed() >= wait);
        let mut wishes: Wishes = Vec::new();
        if due && !place.looking && place.doing.is_none() {
            wishes.push(Work::Look);
        }
        // Without the window in front nobody looks.
        if self.focused {
            ui.ctx().request_repaint_after(wait);
        }
        let (mut ask, mut open_file, mut pulls) = (None, false, None);
        ScrollArea::vertical().id_salt(("git", &project)).auto_shrink(false).overlay(ui, |ui| {
            Frame::new().inner_margin(Margin { left: 16, right: 16, top: 8, bottom: 16 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                ui.horizontal_wrapped(|ui| {
                    open_file = ui.button("Open file").clicked();
                    if let Some(state) = place.state.as_ref().and_then(|state| state.as_ref().ok()) {
                        if let Some(repo) = state.page.as_deref().and_then(pull_requests::repository) {
                            if ui.button("Pull requests").clicked() {
                                pulls = Some((repo.to_owned(), state.branch.clone()));
                            }
                        }
                    }
                });
                match place.state.clone() {
                    None => _ = ui.label(RichText::new("Looking").color(dim())),
                    Some(Err(Trouble::NotYet)) => {
                        words(ui, "This project does not use Git yet. Git keeps each state that you save, so that you can always go back, and it can send the project to a place such as GitHub.");
                        if ui.add_enabled(place.doing.is_none(), look::primary("Start using Git here")).clicked() {
                            wishes.push(Work::Start);
                        }
                    }
                    Some(Err(Trouble::NoGit)) => {
                        words(ui, "Git is not on this PC. Install Git for Windows, then open Vriksh again.");
                        ui.hyperlink_to("Git for Windows", "https://git-scm.com/downloads/win");
                    }
                    Some(Err(trouble)) => words(ui, &trouble.to_string()),
                    Some(Ok(state)) => page(ui, place, &state, &title, busy, now, &mut wishes, &mut ask),
                }
            });
        });
        for wish in wishes {
            self.git(&project, wish);
        }
        if let Some(ask) = ask {
            self.into_draft(&ask);
        }
        if open_file { self.choose_file(Path::new(&project)); }
        if let Some((repo, branch)) = pulls { self.open_pulls(Path::new(&project), repo, branch); }
    }
}

fn words(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).color(dim())).wrap());
}

const JOIN: &str = "The branch here and the one on the web have both moved on. Please get the newest from the web and join both sides, so that nothing of either is lost. Tell me first if the same lines were changed on both sides. Do not send anything.";
const UNTANGLE: &str = "Git is in the middle of joining two versions here. Please end it: join the lines that were changed on both sides so that nothing of either is lost, and tell me where you had to choose. Do not send anything.";

#[allow(clippy::too_many_arguments)]
fn page(ui: &mut Ui, place: &mut Place, state: &State, title: &str, busy: bool, now: i64, wishes: &mut Wishes, ask: &mut Option<String>) {
    let free = place.doing.is_none();
    head(ui, place, state, free, busy, wishes);
    if let Some(doing) = place.doing {
        ui.horizontal(|ui| {
            ui.add(look::Spinner(14.));
            ui.label(RichText::new(doing).color(dim()));
        });
    }
    let mut hide = false;
    if let Some((good, said)) = &place.said {
        if *good {
            words(ui, said);
        } else {
            hide = notices::card(ui, look::card(), true, true, |ui| {
                ui.add(Label::new(said).wrap());
                if place.apart && ui.button("Let the agent join them").clicked() {
                    *ask = Some(JOIN.to_owned());
                }
            });
        }
    }
    if hide {
        (place.said, place.apart) = (None, false);
    }
    if let Some(amid) = state.amid {
        notices::card(ui, look::card(), true, false, |ui| {
            ui.add(Label::new(format!("Git is in the middle of a {amid}. When no file holds two versions any more, save all files to end it.")).wrap());
            if ui.button("Let the agent end it").clicked() {
                *ask = Some(UNTANGLE.to_owned());
            }
        });
    }
    worry(ui, place, free, wishes);
    name(ui, place, free, wishes);
    files(ui, place, state, title, free, busy, wishes, ask);
    if !state.aside.is_empty() {
        caption(ui, "Put aside");
        for aside in &state.aside {
            line(ui, &aside.title, |ui| {
                let r = ui.add_enabled(free && !busy, quiet("Bring back"));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Bring back {}", aside.title)));
                if r.on_disabled_hover_text(BUSY).clicked() {
                    wishes.push(Work::Back(aside.id.clone()));
                }
            });
        }
    }
    web(ui, place, state, free, wishes);
    saves(ui, place, state, free, busy, now, wishes, ask);
}

const BUSY: &str = "Wait until the agents in this project are done.";

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(text).small().color(dim()));
}

/// Words that are cut if they are too long, and buttons at the right of them.
fn line(ui: &mut Ui, text: &str, buttons: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        buttons(ui);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(text).truncate()));
    });
}

fn head(ui: &mut Ui, place: &mut Place, state: &State, free: bool, busy: bool, wishes: &mut Wishes) {
    ui.horizontal_wrapped(|ui| {
        let name = if state.branch.is_empty() { "No branch" } else { &state.branch };
        let r = hint(controls::picker(ui, &format!("Branch, {name}"), None, &format!("Branch: {name}"), true), "The branch that you are on");
        popup(&r, RectAlign::BOTTOM_START, 260., true, |ui| {
            for branch in state.branches.iter().take(20) {
                let chosen = *branch == state.branch;
                if ui.add_enabled_ui(free && !busy, |ui| Row::new(branch).chosen(chosen).fill().show(ui)).inner.on_disabled_hover_text(BUSY).clicked() && !chosen {
                    wishes.push(Work::GoTo(branch.clone(), false));
                    ui.close();
                }
            }
            ui.separator();
            let r = ui.add(controls::field(&mut place.branch, "Name of a new branch").desired_width(f32::INFINITY));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let new = place.branch.trim().replace(' ', "-");
            if (ui.add_enabled(free && !busy && !new.is_empty(), Button::new("Make this branch")).on_disabled_hover_text(if busy { BUSY } else { "Write a name first." }).clicked() || enter && !busy && !new.is_empty()) && free {
                wishes.push(Work::GoTo(new, true));
                ui.close();
            }
        });
        if state.remote.is_some() {
            let to_get = if state.behind > 0 { format!("Get {}", state.behind) } else { "Get".into() };
            if hint(ui.add_enabled(free && !busy, Button::new(to_get)), "Gets what is new on the web. Nothing of yours is overwritten. Git calls this a pull.").clicked() {
                wishes.push(Work::Get);
            }
            let to_send = if state.ahead > 0 { format!("Send {}", state.ahead) } else { "Send".into() };
            let ready = free && state.can_send();
            let button = if ready { look::primary(&to_send) } else { Button::new(&to_send) };
            let about = if state.can_send() { "Sends your saves to the web. Git calls this a push." } else { "Everything that is saved is there already." };
            if hint(ui.add_enabled(ready, button), about).on_disabled_hover_text(about).clicked() {
                wishes.push(Work::Send { sure: false });
            }
        }
        if let Some(page) = &state.page {
            ui.hyperlink_to("Open on the web", page);
        }
    });
}

fn worry(ui: &mut Ui, place: &mut Place, free: bool, wishes: &mut Wishes) {
    let Some((work, found)) = &place.worry else { return };
    let sends = matches!(work, Work::Send { .. });
    let (mut yes, mut no) = (false, false);
    notices::card(ui, look::card(), true, false, |ui| {
        let what = if sends { "Nothing was sent. What you want to send looks like it holds passwords or keys, maybe only in an older save. On the web others may read them:" } else { "Nothing was saved. These files look like they hold passwords or keys, and a save keeps them for good:" };
        ui.add(Label::new(what).wrap());
        found.iter().take(8).for_each(|path| _ = ui.add(Label::new(RichText::new(path).monospace()).truncate()));
        if found.len() > 8 {
            words(ui, &format!("and {} more", found.len() - 8));
        }
        ui.horizontal(|ui| {
            no = ui.add_enabled(free, look::primary(if sends { "Do not send" } else { "Leave them out" })).clicked();
            yes = ui.add_enabled(free, Button::new(if sends { "Send anyway" } else { "Save anyway" })).clicked();
        });
    });
    if yes || no {
        let (work, found) = place.worry.take().expect("it was there");
        match work {
            Work::Save { files, words, .. } if yes => wishes.push(Work::Save { files, words, sure: true }),
            Work::Send { .. } if yes => wishes.push(Work::Send { sure: true }),
            Work::Save { .. } => place.out.extend(found),
            _ => {}
        }
    }
}

fn name(ui: &mut Ui, place: &mut Place, free: bool, wishes: &mut Wishes) {
    if place.nameless.is_none() {
        return;
    }
    let mut go = false;
    notices::card(ui, look::card(), true, false, |ui| {
        ui.add(Label::new("Git writes a name and an address into each save. Whoever can see the project on the web can read both. They are used in this project only.").wrap());
        ui.add(controls::field(&mut place.name.0, "Your name").desired_width(f32::INFINITY));
        ui.add(controls::field(&mut place.name.1, "Your email address, or the no-reply one of GitHub").desired_width(f32::INFINITY));
        let ready = free && !place.name.0.trim().is_empty() && place.name.1.contains('@');
        go = ui.add_enabled(ready, look::primary("Use this and save")).clicked();
    });
    if let Some(then) = place.nameless.take_if(|_| go) {
        wishes.push(Work::Name { name: place.name.0.clone(), address: place.name.1.clone(), then: Box::new(then) });
    }
}

fn kind_of(file: &File) -> (&'static str, Color32) {
    match file.kind {
        Kind::Changed => ("", dim()),
        Kind::New => ("new", dim()),
        Kind::Deleted => ("deleted", dim()),
        Kind::Conflict => ("two versions", amber()),
    }
}

#[allow(clippy::too_many_arguments)]
fn files(ui: &mut Ui, place: &mut Place, state: &State, title: &str, free: bool, busy: bool, wishes: &mut Wishes, ask: &mut Option<String>) {
    if state.files.is_empty() {
        caption(ui, "Changed files");
        words(ui, "None. Everything is saved.");
        return;
    }
    let chosen = place.chosen(state);
    let mut all = chosen.len() == state.files.len();
    ui.add_space(8.);
    if ui.checkbox(&mut all, RichText::new(count(state.files.len(), "changed file", "changed files")).small().color(dim())).clicked() {
        place.out = if all { BTreeSet::new() } else { state.files.iter().map(|f| f.path.clone()).collect() };
    }
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::same(4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        for file in state.files.iter().take(MOST) {
            ui.push_id(&file.path, |ui| {
                let open = place.shown.contains_key(&file.path);
                let clicked = ui
                    .horizontal(|ui| {
                        ui.add_space(6.);
                        ui.spacing_mut().item_spacing.x = 0.;
                        let mut on = !place.out.contains(&file.path);
                        let r = ui.checkbox(&mut on, "");
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Save {}", file.path)));
                        if r.clicked() {
                            _ = if on { place.out.remove(&file.path) } else { place.out.insert(file.path.clone()) };
                        }
                        let (kind, colour) = kind_of(file);
                        fold::line(ui, &file.path, &[(&file.path, ink()), (kind, colour)], open, true).clicked()
                    })
                    .inner;
                if clicked && place.shown.remove(&file.path).is_none() {
                    wishes.push(Work::Lines(file.path.clone()));
                }
                if let Some(lines) = place.shown.get(&file.path) {
                    files::lines(ui, lines, &file.path, Some("working tree"), ask);
                }
            });
        }
    });
    if state.files.len() > MOST {
        words(ui, &format!("{} more files are not listed here, but they are saved too.", state.files.len() - MOST));
    }
    // The name of the chat says best what was done, and costs nothing.
    let usual = if title == "New chat" { "Save the changes" } else { title };
    ui.add(controls::field(&mut place.words, usual).desired_width(f32::INFINITY).char_limit(200));
    ui.horizontal(|ui| {
        let words = if place.words.trim().is_empty() { usual.to_owned() } else { place.words.trim().to_owned() };
        let ready = free && !chosen.is_empty();
        let r = ui.add_enabled(ready, look::primary(&format!("Save {}", count(chosen.len(), "file", "files"))));
        if hint(r, "Keeps these files as they are now, on this PC. Git calls this a commit.").clicked() {
            wishes.push(Work::Save { files: chosen.clone(), words: words.clone(), sure: false });
        }
        let r = ui.add_enabled(ready && !busy && state.amid.is_none() && !state.saves.is_empty(), quiet("Put aside"));
        if hint(r, "Takes these changes out of the files. They are kept, and you can bring them back.").on_disabled_hover_text(if busy { BUSY } else { "Save something first." }).clicked() {
            wishes.push(Work::Aside { files: chosen, words });
        }
    });
}

/// A project without a place on the web can get one. Vriksh needs no sign-in for that: Git asks in its own window.
fn web(ui: &mut Ui, place: &mut Place, state: &State, free: bool, wishes: &mut Wishes) {
    if state.remote.is_some() || state.saves.is_empty() {
        return;
    }
    caption(ui, "On the web");
    egui::CollapsingHeader::new("Put this project on GitHub").id_salt("web").show(ui, |ui| {
        words(ui, "1. Make an empty repository on GitHub. Leave out the read-me file, the licence and .gitignore. Private means that only you see it.");
        if ui.button("Make one on GitHub").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://github.com/new?visibility=private"));
        }
        words(ui, "2. Copy its address to here. If Git needs a sign-in, it asks in its own window, and Vriksh does not see it.");
        ui.add(controls::field(&mut place.address, "https://github.com/you/project").desired_width(f32::INFINITY));
        let ready = free && vriksh_core::git::page_of(&place.address).is_some();
        if ui.add_enabled(ready, look::primary("Send the project there")).on_disabled_hover_text("Write its address first.").clicked() {
            wishes.push(Work::Connect(place.address.trim().to_owned()));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn saves(ui: &mut Ui, place: &mut Place, state: &State, free: bool, busy: bool, now: i64, wishes: &mut Wishes, ask: &mut Option<String>) {
    if state.saves.is_empty() {
        return;
    }
    caption(ui, "Saves");
    for (at, save) in state.saves.iter().enumerate() {
        ui.push_id(&save.id, |ui| one_save(ui, place, save, at == 0 && free && !busy && state.amid.is_none(), now, state.remote.is_some(), wishes, ask));
    }
}

#[allow(clippy::too_many_arguments)]
fn one_save(ui: &mut Ui, place: &mut Place, save: &Save, newest: bool, now: i64, web: bool, wishes: &mut Wishes, ask: &mut Option<String>) {
    let open = place.open.as_ref().is_some_and(|(id, _)| *id == save.id);
    let when = message::ago(save.when, now);
    let about = if save.here && web { format!("{}, {when}, only here", save.who) } else { format!("{}, {when}", save.who) };
    let r = fold::line(ui, &save.title, &[(&save.title, ink()), (&about, dim())], open, true);
    context_menu(&r, |ui| {
        if Row::new("Copy its number").show(ui).clicked() {
            ui.ctx().copy_text(save.id.clone());
            ui.close();
        }
    });
    if r.clicked() {
        place.open = (!open).then(|| (save.id.clone(), None));
        if !open {
            wishes.push(Work::Of(save.id.clone()));
        }
    }
    let Some((_, Some(files))) = place.open.clone().filter(|_| open) else { return };
    egui::Frame::new().inner_margin(Margin { left: PAD as i8, ..Margin::ZERO }).show(ui, |ui| {
        for file in files.iter().take(MOST) {
            let key = key(&save.id, &file.path);
            let (kind, colour) = kind_of(file);
            if fold::line(ui, &file.path, &[(&file.path, dim()), (kind, colour)], place.shown.contains_key(&key), true).clicked() && place.shown.remove(&key).is_none() {
                wishes.push(Work::LinesOf(save.id.clone(), file.path.clone()));
            }
            if let Some(lines) = place.shown.get(&key) {
                ui.push_id(&file.path, |ui| files::lines(ui, lines, &file.path, Some(&save.id), ask));
            }
        }
        if newest && save.here && hint(ui.add(quiet("Take this save back")), "The files stay as they are, and count as changed again.").clicked() {
            wishes.push(Work::TakeBack(save.id.clone()));
        }
    });
}
