//! What each turn changed in the project, and taking it back.

use super::*;
use vriksh_core::snapshots::{Changes, Line, Snapshots, Told, Turn, DAYS, MOST_FILES};

/// The lines of one file that changed and how many more there are, or why they cannot be shown.
pub type Lines = Arc<Result<(Vec<Line>, usize), String>>;

/// What the turn that ends with a message changed.
pub struct Files {
    pub changes: Changes,
    /// The user opened the list.
    pub open: bool,
    /// The files that the user opened.
    pub shown: HashMap<i64, Lines>,
}

impl From<Changes> for Files {
    fn from(changes: Changes) -> Self {
        Self { changes, open: false, shown: HashMap::new() }
    }
}

impl Files {
    /// The files that would be taken back, or put back.
    pub fn left(&self, undone: bool) -> usize {
        self.changes.all.iter().filter(|c| c.can_undo() && c.undone == undone).count()
    }

    /// "3 files changed", and what became of that.
    pub fn words(&self) -> String {
        let (all, undone) = (self.changes.all.len(), self.left(true));
        let files = if all == 1 { "1 file changed".to_owned() } else { format!("{all} files changed") };
        match undone {
            0 => files,
            _ if undone == all => format!("{files}, undone"),
            _ => format!("{files}, {undone} undone"),
        }
    }

    /// "+182 −47" for all files whose lines were counted.
    pub fn count(&self) -> String {
        let counted: Vec<_> = self.changes.all.iter().filter_map(|c| c.lines).collect();
        if counted.is_empty() { String::new() } else { count(counted.iter().map(|c| c.0).sum(), counted.iter().map(|c| c.1).sum()) }
    }
}

pub fn count(added: usize, removed: usize) -> String {
    format!("+{added} \u{2212}{removed}")
}

impl Tab {
    /// The changes of this chat come from here, also those of earlier.
    pub fn use_snapshots(&mut self, snapshots: Option<Arc<Snapshots>>) {
        self.snapshots = snapshots;
        let Some(snapshots) = &self.snapshots else { return };
        for changes in snapshots.of(self.chat.id).unwrap_or_default() {
            self.show_files(changes);
        }
    }

    fn show_files(&mut self, changes: Changes) {
        if let Some(at) = self.messages.iter().rposition(|m| m.id == Some(changes.message)) {
            self.messages[at].files = Some(changes.into());
            self.redraw(at);
        }
    }

    /// Steps in a row are drawn by the first one.
    pub(crate) fn redraw(&mut self, at: usize) {
        self.messages[at].drawn = None;
        self.steps_changed(at);
    }

    pub fn told_files(&mut self, told: Told) {
        match told {
            Told::Changes(changes) => self.show_files(changes),
            Told::TooMany(_) => self.problem = Some(format!("This folder has more than {MOST_FILES} files, so Vriksh cannot show or undo what agents change here. Everything else works as usual.")),
            Told::Failed(_, why) => self.problem = Some(format!("Vriksh could not see which files changed, so they cannot be undone here. {why}")),
        }
    }

    pub(super) fn paths(&self) -> Vec<PathBuf> {
        self.folders().into_iter().map(PathBuf::from).collect()
    }

    /// Before the agent can change anything.
    pub(super) fn begin_files(&mut self) {
        // Out of planning an agent can go on to work in the same turn.
        let looks = self.side.is_none() && self.mode().id != "read-only";
        self.turn = self.snapshots.as_ref().filter(|_| looks).and_then(|s| s.begin(self.chat.id, &self.paths(), self.begun_at));
    }

    pub(super) fn end_files(&mut self) {
        let Some(turn) = self.turn.take() else { return };
        if !self.this_turn().iter().any(|m| m.role == Role::Tool) {
            return;
        }
        if let Some(message) = self.messages.last().and_then(|m| m.id) {
            turn.end(message);
        }
    }

    /// The files that were changed again after the turn, so an undo would take that back too.
    pub fn changed_since(&self, at: usize, which: Option<i64>) -> Vec<String> {
        let files = self.messages.get(at).and_then(|m| m.files.as_ref());
        self.snapshots.as_ref().zip(files).map(|(snapshots, files)| snapshots.changed_since(&files.changes, which)).unwrap_or_default()
    }

    /// Takes one file back to before the turn, or all of them, or puts them back.
    pub fn turn_back(&mut self, store: &Store, at: usize, which: Option<i64>, undo: bool) {
        let paths = self.paths();
        let Some((snapshots, shown)) = self.snapshots.clone().zip(self.messages.get_mut(at)) else { return };
        let Some(files) = &mut shown.files else { return };
        if snapshots.is_working_in(&paths) {
            self.problem = Some("An agent is working in this folder. Wait until it is done, or stop it first.".into());
            return;
        }
        let wrong = if undo { snapshots.undo(&mut files.changes, which) } else { snapshots.redo(&mut files.changes, which) };
        // What is in a file now may be the new side.
        files.shown.clear();
        self.redraw(at);
        self.problem = (!wrong.is_empty()).then(|| {
            const MOST: usize = 5;
            let more = wrong.len().saturating_sub(MOST);
            let more = if more > 0 { format!("\nand {more} more") } else { String::new() };
            format!("Not everything could be done:\n{}{more}", wrong[..wrong.len().min(MOST)].join("\n"))
        });
        self.memory_follows(store, at);
    }

    /// The message of the user that began the turn before this place.
    pub(super) fn asked_in(&self, at: usize) -> Option<i64> {
        self.messages[..at.min(self.messages.len())].iter().rev().find(|m| m.role == Role::User)?.id
    }

    /// Where the chat says what the project's memory got to know about the files of this message.
    fn pages_of(&self, at: usize) -> Vec<usize> {
        let nothing_else = |m: &&Shown| m.role == Role::Note && m.files.is_none();
        let after = at..at + 1 + self.messages[at + 1..].iter().take_while(nothing_else).count();
        let page = |at: &usize| self.messages[*at].page.is_some();
        // Files out of a copy come one after another, each time with a note of their own.
        if crate::app::jobs::is_taken(&self.messages[at]) {
            return after.filter(page).collect();
        }
        let asked = self.asked_in(at);
        let from = at - self.messages[..at].iter().rev().take_while(nothing_else).count();
        (0..self.messages.len()).filter(page).filter(|place| match self.messages[*place].page.as_ref().and_then(|page| page.message) {
            Some(message) => Some(message) == asked,
            // Saved by an earlier version.
            None => (from..after.end).contains(place),
        }).collect()
    }

    /// The project's memory says of the files of this message what is true now: that they changed, or nothing.
    pub(super) fn memory_follows(&mut self, store: &Store, at: usize) {
        let Some(files) = self.messages[at].files.as_ref().filter(|_| !self.chat.project.is_empty()) else { return };
        let paths = |undone: bool| files.changes.all.iter().filter(|c| c.undone == undone).map(|c| c.path.clone()).collect::<Vec<_>>();
        let (undone, kept) = (paths(true), paths(false));
        for place in self.pages_of(at) {
            let others: Vec<&memory::Saved> = self.messages.iter().enumerate().filter(|(other, _)| *other != place).filter_map(|(_, m)| m.page.as_ref()).collect();
            let Some(saved) = &self.messages[place].page else { continue };
            match memory::follow(Path::new(&self.chat.project), saved, &undone, &kept, &others, &self.chat.title) {
                Ok(now) if now == *saved => {}
                Ok(now) => {
                    if let Some(message) = self.messages[place].id {
                        self.keep(store.set_page_saved(message, Some(&now)));
                    }
                    self.messages[place].page = Some(now);
                    self.redraw(place);
                }
                Err(error) => {
                    let why = format!("The project's memory could not follow. {error}");
                    self.problem = Some(self.problem.take().map_or(why.clone(), |known| format!("{known}\n{why}")));
                }
            }
        }
    }

    /// Shows the lines of one file, or hides them.
    pub fn look_into(&mut self, at: usize, change: i64) {
        let Some((snapshots, shown)) = self.snapshots.clone().zip(self.messages.get_mut(at)) else { return };
        let Some(files) = &mut shown.files else { return };
        if files.shown.remove(&change).is_none() {
            if let Some(one) = files.changes.all.iter().find(|c| c.id == change) {
                files.shown.insert(change, Arc::new(snapshots.lines(one)));
            }
        }
    }

    /// What the user took back since the agent was last told.
    pub(super) fn undone(&self) -> String {
        self.snapshots.as_ref().and_then(|s| s.news(self.chat.id).ok()).unwrap_or_default()
    }

    pub(super) fn undone_told(&mut self) {
        let told = self.snapshots.as_ref().map(|s| s.told(self.chat.id));
        told.and_then(|told| self.keep(told));
    }

    /// For another agent that takes over: it reads of these files that they were changed.
    pub(super) fn undone_files(&self) -> String {
        let mut last: BTreeMap<&str, bool> = BTreeMap::new();
        for change in self.messages.iter().filter_map(|m| m.files.as_ref()).flat_map(|f| &f.changes.all) {
            last.insert(&change.path, change.undone);
        }
        let all: Vec<&str> = last.into_iter().filter(|(_, undone)| *undone).map(|(path, _)| path).take(20).collect();
        if all.is_empty() { String::new() } else { format!("The user took the last changes to these files back: {}", all.join(", ")) }
    }
}

/// For the settings.
pub fn about_copies() -> String {
    format!("For this, Vriksh keeps packed copies of the files in your projects, on this PC only: all of them once, and later only what changed. Your project and its Git repository are not touched. Large files, files that hold keys and what Git ignores are not copied. A change can be undone for {DAYS} days, or until all copies together are more than 1 GB.")
}

pub(super) type Now = Option<Turn>;
