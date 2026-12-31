//! Going on from an earlier place of the chat: in its own place, or in a branch beside it.

use super::*;
use std::collections::HashSet;

/// How these lines of Vriksh begin. The next agent reads them, too.
const WENT_BACK: &str = "You went back to this place.";
const BRANCH: &str = "This is a branch of \u{201c}";
/// So long the look at the files after the last turn may take.
const LOOK: Duration = Duration::from_secs(2);

/// What agents changed from some message on, for the question before going back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Later {
    pub files: Vec<String>,
    /// Those that were changed once more after that, by somebody else.
    pub again: Vec<String>,
    /// Those that stay, because another chat worked in the same folder meanwhile.
    pub left: Vec<String>,
}

impl Tab {
    /// Whether the chat can go on from an earlier place now. The chats of a job work in copies that belong to one agreement.
    pub fn may_fork(&self) -> bool {
        self.side.is_none() && !self.busy && !self.in_job && self.copy.is_none() && self.unread.is_none() && !self.signing_in
    }

    /// What was changed from this place on and can be taken back, the newest first: the place, the change and its file. Where
    /// another chat worked in the folder at the same time, nobody can say whose a change is, so such files are only named.
    fn changed_from(&self, at: usize) -> (Vec<(usize, i64, PathBuf)>, Vec<String>) {
        let (mut all, mut shared) = (Vec::new(), BTreeMap::new());
        for place in (at..self.messages.len()).rev() {
            let Some(files) = &self.messages[place].files else { continue };
            for change in files.changes.all.iter().filter(|c| !c.undone && c.can_undo()) {
                if files.changes.shared {
                    shared.insert(change.file(), change.path.clone());
                }
                all.push((place, change.id, change.file()));
            }
        }
        all.retain(|(_, _, file)| !shared.contains_key(file));
        (all, shared.into_values().collect())
    }

    pub fn later(&mut self, at: usize) -> Later {
        if let Some(snapshots) = self.snapshots.clone() {
            // The last turn may have ended just now.
            snapshots.wait(LOOK);
            self.use_snapshots(Some(snapshots));
        }
        let (all, left) = self.changed_from(at);
        let (mut later, mut seen) = (Later { left, ..Later::default() }, HashSet::new());
        for (place, change, file) in all {
            // Only the newest state can be what is in the file now.
            if seen.insert(file) {
                let files = self.messages[place].files.iter().flat_map(|files| &files.changes.all);
                later.files.extend(files.filter(|c| c.id == change).map(|c| c.path.clone()));
                later.again.extend(self.changed_since(place, Some(change)));
            }
        }
        later.files.sort();
        later
    }

    /// Goes back to before this message of the user, which comes into the message box. All from there on goes to a chat of its
    /// own, with the conversation of the agent. With `files`, what agents changed since is taken back. Returns whether it was done.
    pub fn go_back(&mut self, store: &Store, at: usize, files: bool) -> bool {
        let Some(cut) = self.messages.get(at).filter(|m| m.is_request()).and_then(|m| m.id).filter(|_| self.may_fork()) else { return false };
        let (mut wrong, mut left) = (Vec::new(), Vec::new());
        if files {
            if self.snapshots.as_ref().is_some_and(|s| s.is_working_in(&self.paths())) {
                self.problem = Some("An agent is working in this folder. Wait until it is done, or stop it first.".into());
                return false;
            }
            let all;
            (all, left) = self.changed_from(at);
            for (place, change, _) in all {
                self.turn_back(store, place, Some(change), true);
                wrong.extend(self.problem.take());
            }
        }
        let title = format!("{} (before going back)", self.chat.title);
        // Most agents find a conversation only in the folder where it was, and one without a project has its own.
        let conversation = self.chat.conversation.clone().filter(|_| !self.chat.project.is_empty() || self.chat.agent == AgentKind::Codex);
        let later = Chat { id: 0, title: title.clone(), conversation, open: false, ..self.chat.clone() };
        self.disconnect();
        let Some(id) = self.keep(store.go_back(self.chat.id, cut, &later)) else { return false };
        if let Some(Err(error)) = self.snapshots.as_ref().map(|s| s.moved(self.chat.id, cut, id)) {
            wrong.push(format!("The changed files of the later messages can no longer be shown. {error}"));
        }

        let gone = self.messages.split_off(at);
        let asked = &gone[0];
        let images = asked.images.iter().map(PathBuf::from).filter(|path| path.is_file()).collect();
        if self.draft.trim().is_empty() && self.quote.is_none() && self.images.is_empty() {
            self.put_back(&asked.text, images);
        } else {
            // What was typed already is not lost.
            self.draft = format!("{}\n\n{}", asked.text, self.draft).trim().to_owned();
            self.images.splice(0..0, images);
        }
        self.chat.conversation = None;
        self.forgotten = true;
        (self.goes_on, self.earlier, self.handed, self.editing, self.look_at) = (None, None, None, None, None);
        (self.limit, self.last_failed, self.owes_notes, self.unwritten) = (None, false, false, None);
        self.plan.clear();
        self.known.clear();
        self.asked.clear();
        self.asked_images.clear();
        (self.given, self.telling_news) = (Prompt::default(), None);
        self.tell_again(store);
        self.plan_go_on(store, None);
        let about = match (files, left.is_empty()) {
            (false, _) => "The files were left as they are now, with later changes in them.".to_owned(),
            (true, true) => "The files are as they were here.".to_owned(),
            (true, false) => format!("The files are as they were here, except for {}.", left.join(", ")),
        };
        self.note(store, format!("{WENT_BACK} {about} What came after it is kept in the chat \u{201c}{title}\u{201d}, under \u{201c}Put away\u{201d}."));
        self.turn_from = self.messages.len();
        self.keep_unsent(store, true);
        self.save(store);
        if !wrong.is_empty() {
            self.problem = Some(wrong.join("\n"));
        }
        true
    }

    /// Whether a branch can begin after this message: a reply that is finished.
    pub fn may_branch(&self, at: usize) -> bool {
        self.side.is_none() && !self.in_job && self.copy.is_none() && self.unread.is_none() && !(self.busy && at >= self.turn_from)
    }

    /// A new chat with all up to this message, that can go on with any agent. Returns it as it is saved.
    pub fn branch(&mut self, store: &Store, programs: &Programs, at: usize) -> Option<Chat> {
        let upto = self.messages.get(at).filter(|_| self.may_branch(at))?.id?;
        let mut chat = Chat { id: 0, title: format!("{} (branch)", self.chat.title), conversation: None, open: true, ..self.chat.clone() };
        chat.id = self.keep(store.branch(self.chat.id, upto, &chat))?;
        // A chat without a project works in a folder of its own.
        let files = self.working_folder(programs).ok().filter(|folder| self.chat.project.is_empty() && folder.read_dir().is_ok_and(|mut all| all.next().is_some()));
        let files = files.map(|folder| format!(" The files of that chat are in {}.", folder.display())).unwrap_or_default();
        self.keep(store.add_message(chat.id, Role::Note, &format!("{BRANCH}{}\u{201d}.{files}", self.chat.title), &[]));
        Some(chat)
    }

    /// What the next agent has to know about it.
    pub(super) fn forked(&self, messages: &[Shown]) -> String {
        let since = messages.iter().rposition(|m| m.role == Role::Agent).map_or(0, |at| at + 1);
        let line = messages[since..].iter().rev().find(|m| m.role == Role::Note && (m.text.starts_with(WENT_BACK) || m.text.starts_with(BRANCH)));
        line.map(|m| match m.text.strip_prefix(WENT_BACK) {
            // Where the rest is does not matter to it.
            Some(rest) => format!("The user went back to this place of the chat, and what came after it does not count.{}", rest.split(" What came after it").next().unwrap_or_default()),
            None => m.text.clone(),
        }).unwrap_or_default()
    }
}
