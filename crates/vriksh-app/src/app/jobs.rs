//! Several agents on one job, side by side. Each is a normal chat that works in a copy of the project. The user compares
//! what they made and takes it file by file. Until then nothing in the project changes.

use super::*;
use crate::controls::{icon, quiet, HEIGHT};
use crate::tab::files::{count, Lines};
use egui::{pos2, Rect, Stroke};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use vriksh_core::copies::{self, Copy, Kind, Offer, Stands};
use vriksh_core::snapshots::State;
use vriksh_core::store::held_notes;

/// So many agents fit side by side, and use the limits of the user at the same time.
const MOST: usize = 4;
/// A column is never narrower. With less room the user moves them sideways.
const NARROWEST: f32 = 340.;
const GAP: f32 = 8.;
/// More files than this are only counted.
const MOST_ROWS: usize = 300;
pub(super) const NAME: &str = "Several agents on one job";

/// A file, by the folder of the project and its path there.
type Which = (usize, String);

#[derive(Debug, Clone)]
pub(super) enum Wish {
    /// One more agent.
    Add,
    /// The task goes to all.
    Start,
    /// Shows the box for a message to all, or hides it.
    Write(bool),
    StopAll,
    /// Shows what they made, or their chats again.
    Compare(bool),
    /// Whose version of a file comes into the project.
    Choose(Which, Option<i64>),
    /// Everything of this agent that does not need a decision.
    All(i64),
    Look(Which),
    Take,
    AskEnd,
}

pub enum Copied {
    Part(usize, usize),
    Done(Result<Copy, String>),
}

/// What each agent made, or why that is not known.
pub type Found = Vec<(i64, Result<Vec<Offer>, String>)>;

struct Copying {
    part: Option<(usize, usize)>,
    stop: Arc<AtomicBool>,
    /// What is sent when it is done.
    then: What,
}

#[derive(Default)]
struct Compare {
    found: Option<Found>,
    chosen: BTreeMap<Which, i64>,
    open: BTreeSet<Which>,
    lines: HashMap<(i64, Which), Lines>,
    problems: Vec<String>,
    run: u64,
}

#[derive(Default)]
struct Job {
    task: String,
    writes: bool,
    compare: Option<Compare>,
    /// Only one of them uses the browser at a time.
    browser: Arc<Mutex<()>>,
}

#[derive(Default)]
pub(super) struct Jobs {
    /// The job of each chat, and its place in it.
    of: HashMap<i64, (i64, i64)>,
    all: HashMap<i64, Job>,
    copying: HashMap<i64, Copying>,
    runs: u64,
}

impl Jobs {
    pub fn load(store: &Store, data: Option<&Path>) -> Self {
        // If they cannot be read, nothing may be deleted either.
        let Ok(of) = store.jobs() else { return Self::default() };
        if let Some(data) = data.map(Path::to_owned) {
            let needed: Vec<i64> = of.keys().copied().collect();
            std::thread::spawn(move || copies::tidy(&data, &needed));
        }
        Self { of, ..Self::default() }
    }

    pub fn of(&self, chat: i64) -> Option<i64> {
        self.of.get(&chat).map(|job| job.0)
    }

    /// All chats of a job, also closed ones, in their order.
    pub fn chats(&self, job: i64) -> Vec<i64> {
        let mut all: Vec<(i64, i64)> = self.of.iter().filter(|(_, of)| of.0 == job).map(|(chat, of)| (of.1, *chat)).collect();
        all.sort_unstable();
        all.into_iter().map(|(_, chat)| chat).collect()
    }

    pub fn browser(&self, chat: i64) -> Option<Arc<Mutex<()>>> {
        Some(self.all.get(&self.of(chat)?)?.browser.clone())
    }
}

fn mode(kind: AgentKind) -> &'static str {
    // In a copy nothing of the user can be lost, so it need not ask for each file. Commands are another thing.
    modes(kind)[1].id
}

/// The note under which files of a copy came into the project.
pub fn is_taken(shown: &Shown) -> bool {
    shown.role == Role::Note && (shown.text.ends_with(" file of this copy is in the project now") || shown.text.ends_with(" files of this copy are in the project now"))
}

impl VrikshApp {
    /// The open chats of a job, by their places among the tabs.
    fn mates(&self, job: i64) -> Vec<usize> {
        self.jobs.chats(job).into_iter().filter_map(|chat| self.tabs.iter().position(|t| t.chat.id == chat)).collect()
    }

    /// The job of the chat on screen.
    pub(super) fn job(&self) -> Option<i64> {
        self.jobs.of(self.tabs.get(self.active)?.chat.id)
    }

    /// What a chat that is opened has to know of its job.
    pub(super) fn into_job(&self, tab: &mut Tab) {
        tab.in_job = self.jobs.of(tab.chat.id).is_some();
        if tab.in_job {
            tab.copy = self.programs.data.as_ref().and_then(|data| Copy::open(&copies::place(data, tab.chat.id))).map(Arc::new);
        }
    }

    /// The other chats of a job are opened with the first.
    pub(super) fn open_mates(&mut self) {
        let Some(job) = self.job() else { return };
        let shown = self.tabs[self.active].chat.id;
        for chat in self.jobs.chats(job) {
            if self.tabs.iter().any(|t| t.chat.id == chat) {
                continue;
            }
            if let Some(mut chat) = self.saved.iter().find(|c| c.id == chat).cloned() {
                chat.open = true;
                let saved = self.store.save_chat(&chat);
                self.open_tab(chat).keep(saved);
            }
        }
        self.show_chat(shown);
    }

    fn show_chat(&mut self, chat: i64) {
        if let Some(at) = self.tabs.iter().position(|t| t.chat.id == chat) {
            self.active = at;
        }
    }

    /// Begins a job in the project of the chat on screen. A chat that has begun stays as it is.
    pub(super) fn begin_job(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active).filter(|t| !t.in_job) else { return };
        let Some(project) = self.chat_projects.get(&tab.chat.id).copied().filter(|_| !tab.chat.project.is_empty()) else {
            tab.problem = Some("Choose a project first. Each agent gets a copy of its folder.".into());
            return;
        };
        let job = self.jobs.of.values().map(|of| of.0).max().unwrap_or(0) + 1;
        let first = tab.chat.account.clone();
        if tab.started() || tab.busy {
            if !self.add_mate(job, project, &first) {
                return;
            }
        } else {
            self.jobs.all.entry(job).or_default().task = std::mem::take(&mut tab.draft);
            let chat = tab.chat.id;
            self.join(job, chat);
        }
        let begun = self.tabs[self.active].chat.id;
        let next = self.next_account(job);
        self.add_mate(job, project, &next);
        self.show_chat(begun);
        self.connect();
    }

    /// Another kind of agent first, then another account.
    fn next_account(&self, job: i64) -> String {
        let used: Vec<&Chat> = self.mates(job).into_iter().map(|at| &self.tabs[at].chat).collect();
        let all = self.store.accounts.all();
        let new = all.iter().find(|a| used.iter().all(|c| c.agent != a.kind)).or(all.iter().find(|a| used.iter().all(|c| c.account != a.id)));
        new.or(all.first()).map(|a| a.id.clone()).unwrap_or_default()
    }

    fn add_mate(&mut self, job: i64, project: i64, account: &str) -> bool {
        let images = self.mates(job).first().map(|at| self.tabs[*at].images.clone()).unwrap_or_default();
        let before = self.tabs.len();
        if let Err(error) = self.new_tab(Some(account), Some(project)) {
            self.tell_problem(format!("A new chat could not be saved: {error}"));
            return false;
        }
        if self.tabs.len() == before {
            return false;
        }
        let tab = &mut self.tabs[self.active];
        if tab.chat.project.is_empty() {
            tab.problem = Some("The folder of this project was not found.".into());
            return false;
        }
        tab.images = images;
        let chat = tab.chat.id;
        self.join(job, chat);
        true
    }

    fn join(&mut self, job: i64, chat: i64) {
        let place = self.jobs.of.values().filter(|of| of.0 == job).map(|of| of.1 + 1).max().unwrap_or(0);
        self.jobs.all.entry(job).or_default();
        self.jobs.of.insert(chat, (job, place));
        let saved = self.store.set_job(chat, Some((job, place)));
        let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) else { return };
        tab.keep(saved);
        tab.in_job = true;
        tab.chat.mode = mode(tab.chat.agent).into();
        tab.changed(&self.store);
    }

    /// Another agent takes over a column that has not begun.
    pub(super) fn mode_in_job(&mut self, at: usize) {
        if let Some(tab) = self.tabs.get_mut(at).filter(|t| t.in_job && !t.started()) {
            tab.chat.mode = mode(tab.chat.agent).into();
            tab.changed(&self.store);
            tab.connect(&self.programs, &self.tell);
        }
    }

    /// Makes the copy of this chat, if it has none, and sends then. Returns whether the message has to wait for that.
    pub(super) fn copy_first(&mut self, at: usize, then: What) -> bool {
        let Some(tab) = self.tabs.get_mut(at).filter(|t| t.in_job && t.copy.is_none()) else { return false };
        let chat = tab.chat.id;
        if self.jobs.copying.contains_key(&chat) {
            return true;
        }
        let Some(data) = &self.programs.data else {
            tab.problem = Some("Vriksh has no data folder for the copy.".into());
            return true;
        };
        tab.problem = None;
        let (to, project, stop) = (copies::place(data, chat), tab.folders(), Arc::new(AtomicBool::new(false)));
        self.jobs.copying.insert(chat, Copying { part: None, stop: stop.clone(), then });
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let tell = |said| {
                let _ = sender.send(News::Copied(chat, said));
                ctx.request_repaint();
            };
            let made = Copy::make(&to, &project, &|done, all| tell(Copied::Part(done, all)), &stop);
            if made.is_ok() && stop.load(Ordering::Relaxed) {
                let _ = copies::remove(&to);
                return;
            }
            tell(Copied::Done(made));
        });
        true
    }

    pub(super) fn copied(&mut self, chat: i64, said: Copied) {
        let made = match said {
            Copied::Part(done, all) => {
                if let Some(copying) = self.jobs.copying.get_mut(&chat) {
                    copying.part = Some((done, all));
                }
                return;
            }
            Copied::Done(made) => made,
        };
        let Some(copying) = self.jobs.copying.remove(&chat) else { return };
        let Some(at) = self.tabs.iter().position(|t| t.chat.id == chat && t.in_job) else { return };
        let tab = &mut self.tabs[at];
        match made {
            Ok(copy) => {
                tab.copy = Some(Arc::new(copy));
                self.send_in(at, copying.then);
            }
            Err(error) => tab.problem = Some(format!("This agent got no copy of the project, so nothing was sent. {error}")),
        }
    }

    /// Sends in a chat that need not be the one on screen.
    fn send_in(&mut self, at: usize, what: What) {
        let tab = &mut self.tabs[at];
        if let Some(why) = tab.missing_rules() {
            tab.problem = Some(format!("Some of your rules cannot be read, so nothing was sent. {why}"));
            return;
        }
        let (store, programs, tell) = (&self.store, &self.programs, &self.tell);
        match what {
            What::Draft => _ = tab.send(store, programs, tell),
            What::Edit => tab.send_edit(store, programs, tell),
            What::Waiting(id) => _ = tab.send_waiting(store, programs, tell, id),
        }
        self.reload();
    }

    pub(super) fn job_wish(&mut self, job: i64, wish: Wish) {
        if !matches!(wish, Wish::AskEnd) && !self.jobs.all.contains_key(&job) {
            self.jobs.all.insert(job, Job::default());
        }
        let mates = self.mates(job);
        match wish {
            Wish::Add if mates.len() < MOST => {
                let Some(project) = mates.first().and_then(|at| self.chat_projects.get(&self.tabs[*at].chat.id)).copied() else { return };
                let next = self.next_account(job);
                self.add_mate(job, project, &next);
                self.connect();
            }
            Wish::Add => {}
            Wish::Start => {
                let task = self.jobs.all.get_mut(&job).map(|j| (std::mem::take(&mut j.task), std::mem::take(&mut j.writes)).0).unwrap_or_default();
                for at in mates {
                    let tab = &mut self.tabs[at];
                    // What stands in a column is only for that agent.
                    let own = tab.draft.trim();
                    let both = [task.trim(), own].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
                    if both.is_empty() && tab.images.is_empty() {
                        continue;
                    }
                    tab.draft = both;
                    // Its copy is still being made, and then all of it is sent.
                    if self.jobs.copying.contains_key(&tab.chat.id) {
                        continue;
                    }
                    if tab.busy {
                        tab.wait(&self.store, false);
                    } else if !self.copy_first(at, What::Draft) {
                        self.send_in(at, What::Draft);
                    }
                }
            }
            Wish::Write(on) => {
                if let Some(job) = self.jobs.all.get_mut(&job) {
                    job.writes = on;
                }
            }
            Wish::StopAll => {
                for at in mates {
                    self.added.runner.stop(self.tabs[at].chat.id);
                    self.tabs[at].stop(&self.store);
                }
            }
            Wish::Compare(true) => {
                if let Some(job) = self.jobs.all.get_mut(&job) {
                    job.compare = Some(Compare::default());
                }
                self.look_at_copies(job);
            }
            Wish::Compare(false) => {
                if let Some(job) = self.jobs.all.get_mut(&job) {
                    job.compare = None;
                }
            }
            Wish::Take => self.take(job),
            Wish::AskEnd => self.modal = Some(Modal::EndJob(job)),
            Wish::Choose(..) | Wish::All(_) | Wish::Look(_) => {
                let copies: HashMap<i64, Arc<Copy>> = mates.iter().filter_map(|at| Some((self.tabs[*at].chat.id, self.tabs[*at].copy.clone()?))).collect();
                let Some(compare) = self.jobs.all.get_mut(&job).and_then(|job| job.compare.as_mut()) else { return };
                match wish {
                    Wish::Choose(which, Some(chat)) => _ = compare.chosen.insert(which, chat),
                    Wish::Choose(which, None) => _ = compare.chosen.remove(&which),
                    Wish::All(chat) => {
                        let theirs = compare.of(chat).filter(|o| o.stands == Stands::Free).map(|o| ((o.folder, o.path.clone()), chat)).collect::<Vec<_>>();
                        compare.chosen.extend(theirs);
                    }
                    Wish::Look(which) if compare.open.remove(&which) => {}
                    Wish::Look(which) => {
                        for (chat, found) in compare.found.iter().flatten() {
                            let offer = found.iter().flatten().find(|o| (o.folder, &o.path) == (which.0, &which.1));
                            if let Some((copy, offer)) = copies.get(chat).zip(offer) {
                                compare.lines.insert((*chat, which.clone()), Arc::new(copy.lines(offer)));
                            }
                        }
                        compare.open.insert(which);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Finds out what each agent changed, if the user compares them.
    pub(super) fn look_at_copies(&mut self, job: i64) {
        let copies: Vec<(i64, Arc<Copy>, String)> = self.mates(job).into_iter().filter_map(|at| {
            let tab = &self.tabs[at];
            Some((tab.chat.id, tab.copy.clone()?, tab.chat.project.clone()))
        }).collect();
        self.jobs.runs += 1;
        let run = self.jobs.runs;
        let Some(compare) = self.jobs.all.get_mut(&job).and_then(|job| job.compare.as_mut()) else { return };
        compare.run = run;
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let look = |copy: &Copy, project: &str| {
                if folder_key(copy.project()) != folder_key(project) {
                    return Err("The project has another folder since the copies were made. End this job and begin a new one.".to_owned());
                }
                copy.offers()
            };
            let found = copies.iter().map(|(chat, copy, project)| (*chat, look(copy, project))).collect();
            let _ = sender.send(News::Compared(job, run, found));
            ctx.request_repaint();
        });
    }

    pub(super) fn compared(&mut self, job: i64, run: u64, found: Found) {
        let Some(compare) = self.jobs.all.get_mut(&job).and_then(|job| job.compare.as_mut()).filter(|c| c.run == run) else { return };
        compare.found = Some(found);
        let old = std::mem::take(&mut compare.chosen);
        // A choice that cannot be carried out any more is dropped.
        compare.chosen = old.into_iter().filter(|(which, chat)| compare.of(*chat).any(|o| (o.folder, &o.path) == (which.0, &which.1) && matches!(o.stands, Stands::Free | Stands::Conflict))).collect();
        compare.open.clear();
        compare.lines.clear();
    }

    /// Brings the chosen files into the project. Each agent's chat gets a line with its files, where they can be undone.
    fn take(&mut self, job: i64) {
        let mates = self.mates(job);
        let Some(compare) = self.jobs.all.get(&job).and_then(|job| job.compare.as_ref()) else { return };
        let mut problems = Vec::new();
        let mut chosen: Vec<(usize, Vec<Offer>)> = Vec::new();
        for at in mates {
            let chat = self.tabs[at].chat.id;
            let files: Vec<Offer> = compare.of(chat).filter(|o| compare.chosen.get(&(o.folder, o.path.clone())) == Some(&chat)).cloned().collect();
            if files.is_empty() {
                continue;
            }
            if self.tabs[at].busy {
                problems.push(format!("{} is still working. Its files can be taken when it is done.", self.tabs[at].agent_name()));
            } else {
                chosen.push((at, files));
            }
        }
        let snapshots = self.snapshots.clone();
        let mut project = None;
        let mut taken_from: Vec<(usize, Vec<Offer>)> = Vec::new();
        for (at, files) in chosen {
            let tab = &mut self.tabs[at];
            let (Some(copy), Some(snapshots)) = (tab.copy.clone(), &snapshots) else {
                problems.push("Vriksh cannot keep what is needed for an undo, so nothing was taken.".into());
                break;
            };
            let folders: BTreeSet<usize> = files.iter().map(|o| o.folder).collect();
            for folder in folders {
                let (to, files) = copy.to_take(folder, &files);
                if snapshots.is_working_in(std::slice::from_ref(&to)) {
                    problems.push("An agent is working in the project itself. Wait until it is done, or stop it first.".into());
                    continue;
                }
                tab.note(&self.store, String::new());
                let Some(message) = tab.messages.last().and_then(|m| m.id) else { continue };
                let (changes, wrong) = snapshots.take(tab.chat.id, message, &to, &files);
                let came = changes.iter().flat_map(|changes| &changes.all).filter_map(|c| compare.of(tab.chat.id).find(|o| (o.folder, &o.path) == (folder, &c.path)));
                taken_from.push((at, came.cloned().collect()));
                let taken = changes.as_ref().map_or(0, |changes| changes.all.len());
                problems.extend(wrong);
                let last = tab.messages.len() - 1;
                tab.messages[last].text = match taken {
                    0 => "No file of this copy came into the project".into(),
                    1 => "1 file of this copy is in the project now".into(),
                    _ => format!("{taken} files of this copy are in the project now"),
                };
                tab.save_message(&self.store, last);
                if let Some(changes) = changes {
                    tab.told_files(vriksh_core::snapshots::Told::Changes(changes));
                    project = Some(tab.chat.project.clone());
                }
            }
        }
        // What is true of the project now, its memory may have too. What is about other files waits for them.
        let all: Vec<Offer> = taken_from.iter().flat_map(|(_, files)| files.clone()).collect();
        let mut agents: Vec<usize> = taken_from.iter().filter(|(_, files)| !files.is_empty()).map(|(at, _)| *at).collect();
        agents.dedup();
        for at in agents {
            let chat = self.tabs[at].chat.id;
            // Two agents may have made the same file.
            let there = |o: &Offer| o.stands == Stands::There || all.iter().any(|a| (a.folder, &a.path, a.made) == (o.folder, &o.path, o.made) && a.made != State::Seen);
            let (taken, left): (Vec<&Offer>, Vec<&Offer>) = compare.of(chat).partition(|o| there(o) || taken_from.iter().any(|(from, files)| *from == at && files.contains(o)));
            let paths = |offers: Vec<&Offer>| offers.into_iter().map(|o| o.path.clone()).collect::<Vec<_>>();
            let moved = self.store.part_notes(&held_notes(chat), &self.tabs[at].chat.project, &paths(taken), &paths(left));
            let tab = &mut self.tabs[at];
            tab.keep(moved);
            tab.write_waiting(&self.store);
        }
        if let Some(compare) = self.jobs.all.get_mut(&job).and_then(|job| job.compare.as_mut()) {
            compare.problems = problems;
            compare.chosen.clear();
        }
        self.look_at_copies(job);
        if let Some(project) = project {
            let ctx = self.ctx.clone();
            self.update_search(&project, &ctx);
        }
    }

    /// The copies go. The chat on screen stays open and works in the project itself from now on, and the others are closed.
    pub(super) fn end_job(&mut self, job: i64) {
        let shown = self.tabs.get(self.active).map(|t| t.chat.id);
        let chats = self.jobs.chats(job);
        for &chat in &chats {
            let kept = self.store.move_notes(&held_notes(chat), None).and_then(|()| self.store.set_job(chat, None));
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) {
                tab.keep(kept);
                tab.end(&self.store);
                tab.leave_copy(&self.store);
            } else if let Ok(Some(mut closed)) = self.store.chat(chat) {
                // It has to begin anew in the other folder when it is opened again.
                closed.conversation = closed.conversation.filter(|_| closed.agent == AgentKind::Codex);
                closed.mode = first_mode(closed.agent).into();
                let _ = self.store.save_chat(&closed);
            }
            self.forget_copy(chat);
        }
        // A task that was never sent stays in the message box.
        let task = self.jobs.all.remove(&job).map(|job| job.task).unwrap_or_default();
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.draft.trim().is_empty() && !task.trim().is_empty()) {
            tab.draft = task;
        }
        for chat in chats.into_iter().filter(|chat| Some(*chat) != shown) {
            self.close_tab(chat);
        }
        if let Some(shown) = shown {
            self.show_chat(shown);
        }
        self.reload();
        self.connect();
    }

    /// Its chat is gone, or needs the copy no more.
    pub(super) fn forget_copy(&mut self, chat: i64) {
        if let Some(copying) = self.jobs.copying.remove(&chat) {
            copying.stop.store(true, Ordering::Relaxed);
        }
        if self.jobs.of.remove(&chat).is_none() {
            return;
        }
        if let Some(at) = self.programs.data.as_ref().map(|data| copies::place(data, chat)) {
            std::thread::spawn(move || {
                // A program of the agent may need a moment to let go. What is left then goes at the next start.
                for _ in 0..5 {
                    if copies::remove(&at).is_ok() {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
    }

    /// An agent of a job has ended its turn. What is compared may be something else now.
    pub(super) fn worked_in_job(&mut self, chat: i64) {
        if let Some(job) = self.jobs.of(chat).filter(|job| self.jobs.all.get(job).is_some_and(|job| job.compare.is_some())) {
            self.look_at_copies(job);
        }
    }

    /// The job in the place of a single chat: one line and the task above, and the agents or their files below.
    pub(super) fn job_page(&mut self, ui: &mut Ui, job: i64) {
        let area = ui.max_rect().with_min_y(ui.max_rect().top() + 46.);
        let mates = self.mates(job);
        // Whoever writes in a column means that one.
        if let Some(at) = mates.iter().find(|at| ui.memory(|m| m.has_focus(composer::draft_id(self.tabs[**at].chat.id)))) {
            self.active = *at;
        }
        self.jobs.all.entry(job).or_default();
        let mut head = ui.new_child(egui::UiBuilder::new().id_salt(("job", job)).max_rect(area.shrink2(vec2(12., 6.))));
        self.job_head(&mut head, job, &mates);
        let below = area.with_min_y(head.min_rect().bottom() + 6.);
        if self.jobs.all[&job].compare.is_some() {
            workspace::region(ui, "compare", below, |ui| self.compare_page(ui, job, &mates));
        } else {
            self.columns(ui, below, &mates);
        }
    }

    fn job_head(&mut self, ui: &mut Ui, job: i64, mates: &[usize]) {
        let working = mates.iter().filter(|at| self.tabs[**at].busy).count();
        let started = mates.iter().any(|at| self.tabs[*at].started());
        let copied = mates.iter().any(|at| self.tabs[*at].copy.is_some());
        let Some(this) = self.jobs.all.get_mut(&job) else { return };
        let mut wishes = Vec::new();
        let comparing = this.compare.is_some();
        ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            if comparing {
                let chosen = this.compare.as_ref().map_or(0, |c| c.chosen.len());
                let words = if chosen == 1 { "Take 1 file".to_owned() } else { format!("Take {chosen} files") };
                if hint(ui.add_enabled(chosen > 0, look::primary(&words)), "Writes the chosen files into your project. You can undo it.").clicked() {
                    wishes.push(Wish::Take);
                }
                if ui.add(quiet("Back to the agents")).clicked() {
                    wishes.push(Wish::Compare(false));
                }
            } else {
                if hint(ui.add_enabled(copied, Button::new("Compare")), "Shows what each agent changed, so that you can take what you like.").clicked() {
                    wishes.push(Wish::Compare(true));
                }
                if started && ui.add(quiet("Write to all").selected(this.writes)).clicked() {
                    wishes.push(Wish::Write(!this.writes));
                }
                if working > 1 && ui.add(quiet("Stop all")).clicked() {
                    wishes.push(Wish::StopAll);
                }
                if mates.len() < MOST && hint(ui.add(quiet("Add agent")), "Up to four can work side by side.").clicked() {
                    wishes.push(Wish::Add);
                }
            }
            if hint(ui.add(quiet("End job")), "Deletes the copies. The chats stay.").clicked() {
                wishes.push(Wish::AskEnd);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let words = if comparing {
                    "Choose whose version of each file comes into your project".to_owned()
                } else if working > 0 {
                    format!("{working} of {} agents working", mates.len())
                } else if mates.len() == 1 {
                    "One agent, in its own copy".to_owned()
                } else {
                    format!("{} agents, each in its own copy", mates.len())
                };
                controls::cut(ui, RichText::new(words).color(dim()));
            });
        });
        if !comparing && (!started || this.writes) {
            ui.add_space(4.);
            Frame::new().fill(look::field()).stroke(Stroke::new(1., look::veil(36))).corner_radius(look::CARD_CORNER).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                // As high as its words, up to a few lines.
                let shown = if this.task.ends_with('\n') { format!("{} ", this.task) } else { this.task.clone() };
                let words = ui.painter().layout(shown, egui::TextStyle::Body.resolve(ui.style()), ink(), ui.available_width() - 110.).size().y;
                // A little more, so that rounding brings no scroll bar.
                let words = (words.max(ui.text_style_height(&egui::TextStyle::Body)).ceil() + 2.).min(110.);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), words.max(HEIGHT)), Layout::right_to_left(Align::Center), |ui| {
                    let id = egui::Id::unique(("task", job));
                    let enter = composer::enter(ui, id);
                    let ready = !this.task.trim().is_empty() || mates.iter().any(|at| !self.tabs[*at].busy && !self.tabs[*at].draft.trim().is_empty());
                    let label = if started { "Send to all" } else { "Start all" };
                    if ui.add_enabled(ready, look::primary(label)).clicked() || enter && ready {
                        wishes.push(Wish::Start);
                    }
                    let space = ui.available_rect_before_wrap();
                    let place = Rect::from_center_size(pos2(space.center().x, ui.min_rect().center().y), vec2(space.width(), words));
                    let mut field = ui.new_child(egui::UiBuilder::new().id_salt("task").max_rect(place).layout(Layout::top_down(Align::Min)));
                    ScrollArea::vertical().id_salt("task").max_height(words).min_scrolled_height(words).overlay(&mut field, |ui| {
                        ui.spacing_mut().interact_size.y = 0.;
                        let about = if started { "A message to all of them…" } else { "The job for all of them. What you write in a column is only for that agent…" };
                        ui.add(
                            egui::TextEdit::multiline(&mut this.task).id(id).hint_text(about).desired_rows(1).desired_width(ui.available_width()).frame(Frame::new())
                                .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
                        );
                    });
                });
            });
        }
        self.acts.extend(wishes.into_iter().map(|wish| Act::Job(job, wish)));
    }

    fn columns(&mut self, ui: &mut Ui, area: Rect, mates: &[usize]) {
        let gaps = GAP * (mates.len() as f32 + 1.);
        let wide = ((area.width() - gaps) / mates.len().max(1) as f32).max(NARROWEST);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("columns").max_rect(area));
        child.set_clip_rect(area);
        ScrollArea::horizontal().id_salt("columns").auto_shrink([false, false]).overlay(&mut child, |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(wide * mates.len() as f32 + gaps, area.height() - 2.), Sense::hover());
            let shown = self.active;
            let mut marks = None;
            let names = self.names(mates);
            for (n, &at) in mates.iter().enumerate() {
                let left = all.left() + GAP + n as f32 * (wide + GAP);
                let rect = Rect::from_min_max(pos2(left, all.top()), pos2(left + wide, all.bottom() - GAP));
                let chat = self.tabs[at].chat.id;
                let mut column = ui.new_child(egui::UiBuilder::new().id_salt(("column", chat)).max_rect(rect));
                column.set_clip_rect(rect.intersect(ui.clip_rect()));
                column.painter().rect(rect, look::CARD_CORNER, look::veil(6), Stroke::new(1., look::veil(if at == shown { 70 } else { 24 })), egui::StrokeKind::Inside);
                self.column_head(&mut column, rect.with_max_y(rect.top() + 38.), at, &names[n].1);
                let from = self.acts.len();
                let below = rect.with_min_y(rect.top() + 38.);
                let mut inner = column.new_child(egui::UiBuilder::new().id_salt("chat").max_rect(below));
                inner.set_clip_rect(below.intersect(ui.clip_rect()));
                self.active = at;
                self.chat(&mut inner, Some(at == shown));
                self.active = shown;
                if at == shown {
                    marks = Some((std::mem::take(&mut self.beside.marks), self.beside.over));
                }
                let mine = self.acts.split_off(from);
                self.acts.extend(mine.into_iter().map(|act| Act::In(chat, Box::new(act))));
            }
            (self.beside.marks, self.beside.over) = marks.unwrap_or((Vec::new(), Rect::NOTHING));
        });
    }

    /// Who works in this column, how it stands and what it has used.
    fn column_head(&mut self, ui: &mut Ui, rect: Rect, at: usize, name: &str) {
        let tab = &self.tabs[at];
        let status = self.sign(ui, ui.painter(), pos2(rect.left() + 21., rect.center().y), tab);
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("head").max_rect(rect.shrink2(vec2(6., 0.))).layout(Layout::right_to_left(Align::Center)));
        let chat = tab.chat.id;
        if icon(&mut row, Icon::Close, "Close this column").clicked() {
            self.acts.push(Act::CloseTab(chat));
        }
        let mut said = vec![match self.jobs.copying.get(&chat) {
            Some(Copying { part: Some((done, all)), .. }) => format!("Copying the project, {} %", done * 100 / (*all).max(1)),
            Some(_) => "Copying the project".into(),
            None => match tab.since.filter(|_| tab.busy) {
                Some(since) => format!("{status} {}", crate::tab::side::lasted(since.elapsed().as_secs())),
                None => status.to_owned(),
            },
        }];
        if tab.busy {
            row.ctx().request_repaint_after(Duration::from_secs(1));
        }
        if let Some(used) = tab.tokens.as_ref().map(|c| c.tokens.all()).filter(|used| *used > 0) {
            said.push(format!("{} tokens", usage_box::number(used)));
        }
        let fullest = self.limits.get(&tab.chat.account).and_then(|l| l.current(now_seconds()).map(|u| u.used_percent).reduce(f64::max));
        said.extend(fullest.map(|used| format!("{used:.0} % of its limit")));
        row.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(36.);
            ui.spacing_mut().item_spacing.x = 8.;
            ui.add(Label::new(RichText::new(name).strong()).selectable(false));
            let words = said.join(" · ");
            hint(controls::cut(ui, RichText::new(&words).small().color(dim())), &words);
        });
    }

    fn compare_page(&mut self, ui: &mut Ui, job: i64, mates: &[usize]) {
        let names = self.names(mates);
        let Some(compare) = self.jobs.all.get(&job).and_then(|job| job.compare.as_ref()) else { return };
        let mut wishes = Vec::new();
        ScrollArea::vertical().id_salt("compare").auto_shrink([false, false]).overlay(ui, |ui| centred(ui, 16., |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            let words = |ui: &mut Ui, text: &str, colour: Color32| ui.add(Label::new(RichText::new(text).color(colour)).wrap());
            for problem in &compare.problems {
                words(ui, problem, amber());
            }
            let Some(found) = &compare.found else {
                ui.horizontal(|ui| {
                    ui.add(look::Spinner(14.));
                    ui.label(RichText::new("Looking at the copies").color(dim()));
                });
                return;
            };
            for (chat, name) in &names {
                if self.tabs.iter().any(|t| t.chat.id == *chat && t.busy) {
                    words(ui, &format!("{name} is still working, so its files may change. They can be taken when it is done."), dim());
                }
                if let Some((_, Err(error))) = found.iter().find(|f| f.0 == *chat) {
                    words(ui, &format!("{name}: {error}"), amber());
                }
            }
            let mut rows: BTreeMap<Which, Vec<(i64, &Offer)>> = BTreeMap::new();
            for (chat, offers) in found {
                for offer in offers.iter().flatten() {
                    rows.entry((offer.folder, offer.path.clone())).or_default().push((*chat, offer));
                }
            }
            if rows.is_empty() {
                words(ui, "No agent has changed a file in its copy yet.", dim());
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (chat, name) in &names {
                    let free = compare.of(*chat).filter(|o| o.stands == Stands::Free).count();
                    if free > 0 && hint(ui.button(format!("All from {name}")), "Chooses its version of every file that you have not changed meanwhile.").clicked() {
                        wishes.push(Wish::All(*chat));
                    }
                }
            });
            for (which, offers) in rows.iter().take(MOST_ROWS) {
                ui.push_id(which, |ui| row(ui, compare, which, offers, &names, &mut wishes));
            }
            if rows.len() > MOST_ROWS {
                words(ui, &format!("{} more files are not listed here. “All from” takes them too.", rows.len() - MOST_ROWS), dim());
            }
            words(ui, "Files that Git ignores, such as installed packages, are not compared.", dim());
            ui.add_space(12.);
        }));
        self.acts.extend(wishes.into_iter().map(|wish| Act::Job(job, wish)));
    }

    /// What each agent is called. Two of the same account get their number.
    fn names(&self, mates: &[usize]) -> Vec<(i64, String)> {
        let all: Vec<String> = mates.iter().map(|at| self.tabs[*at].agent_name()).collect();
        mates.iter().enumerate().map(|(n, at)| {
            let same = all.iter().filter(|name| **name == all[n]).count() > 1;
            let before = all[..n].iter().filter(|name| **name == all[n]).count();
            (self.tabs[*at].chat.id, if same { format!("{} ({})", all[n], before + 1) } else { all[n].clone() })
        }).collect()
    }
}

impl Compare {
    fn of(&self, chat: i64) -> impl Iterator<Item = &Offer> {
        self.found.iter().flatten().filter(move |f| f.0 == chat).flat_map(|f| f.1.iter().flatten())
    }
}

/// One file, with a button for the version of each agent.
fn row(ui: &mut Ui, compare: &Compare, which: &Which, offers: &[(i64, &Offer)], names: &[(i64, String)], wishes: &mut Vec<Wish>) {
    let open = compare.open.contains(which);
    let chosen = compare.chosen.get(which);
    Frame::new().fill(look::card()).corner_radius(look::CARD_CORNER).inner_margin(Margin::same(6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.;
        if fold::line(ui, &which.1, &[(&which.1, ink())], open, true).clicked() {
            wishes.push(Wish::Look(which.clone()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(20.);
            for (chat, offer) in offers {
                let name = names.iter().find(|n| n.0 == *chat).map_or("", |n| n.1.as_str());
                let what = match (offer.kind, offer.lines) {
                    (Kind::Deleted, _) => "deletes it".to_owned(),
                    (Kind::New, Some((added, _))) if offer.stands != Stands::There => format!("new, {}", count(added, 0)),
                    (Kind::New, _) => "new".to_owned(),
                    (Kind::Changed, Some((added, removed))) if offer.stands != Stands::There => count(added, removed),
                    (Kind::Changed, _) => "changed".to_owned(),
                };
                let on = chosen == Some(chat);
                match offer.stands {
                    Stands::There => _ = hint(ui.add_enabled(false, Button::new(format!("{name}: in the project"))), "Your project has exactly this version."),
                    Stands::Not(why) => _ = ui.add_enabled(false, Button::new(format!("{name}: {what}"))).on_disabled_hover_text(why),
                    Stands::Free | Stands::Conflict => {
                        if ui.add(Button::new(format!("{name}: {what}")).selected(on)).clicked() {
                            wishes.push(Wish::Choose(which.clone(), (!on).then_some(*chat)));
                        }
                    }
                }
            }
        });
        if offers.iter().any(|(_, offer)| offer.stands == Stands::Conflict) {
            controls::under(ui, 24., RichText::new("Your project has another version of this file since the copies were made. A version you choose here replaces that one, and you can undo it.").small().color(amber()));
        }
        if open {
            for (chat, _) in offers {
                let Some(lines) = compare.lines.get(&(*chat, which.clone())) else { continue };
                if offers.len() > 1 {
                    let name = names.iter().find(|n| n.0 == *chat).map_or("", |n| n.1.as_str());
                    controls::under(ui, 24., RichText::new(name).strong());
                }
                ui.push_id(chat, |ui| files::lines(ui, lines, &which.1, None, &mut None));
            }
        }
    });
}
