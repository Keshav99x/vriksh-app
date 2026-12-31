//! Messages that wait until the agent can take them, and what is typed but not sent. Both outlive the window.

use super::*;
use serde::{Deserialize, Serialize};

/// What is typed is written down this often, so at most this much is lost when Vriksh or the PC ends suddenly.
const KEEP_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// It is sent when the agent has finished.
    Next,
    /// The agent has it, and reads it before its next step.
    Going,
    /// The turn before it did not finish, or Vriksh was closed. Only the user sends it.
    Held,
}

/// A message that was written while the agent worked.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub id: i64,
    pub text: String,
    pub images: Vec<PathBuf>,
    pub place: Place,
}

#[derive(Serialize, Deserialize)]
struct Written {
    text: String,
    #[serde(default)]
    images: Vec<PathBuf>,
}

/// What is in the message box, and an older message that is being changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Unsent {
    text: String,
    images: Vec<PathBuf>,
    quote: Option<String>,
    /// The message, and its new words.
    edit: Option<(i64, String)>,
    /// The user's version of a handover.
    #[serde(default)]
    handed: Option<String>,
}

impl Tab {
    /// Reads what was not sent when this chat was last open.
    pub(super) fn read_unsent(&mut self, store: &Store) {
        let saved = self.keep(store.draft(self.chat.id)).flatten();
        if let Some(unsent) = saved.and_then(|saved| serde_json::from_str::<Unsent>(&saved).ok()) {
            self.draft.clone_from(&unsent.text);
            self.images = unsent.images.iter().filter(|path| path.is_file()).cloned().collect();
            self.quote = unsent.quote.clone().map(|text| Quote { text, at: None });
            self.editing = unsent.edit.as_ref().and_then(|(id, text)| {
                let at = self.messages.iter().position(|m| m.id == Some(*id))?;
                Some(Edit { at, text: text.clone(), new: false })
            });
            self.handed = unsent.handed.clone().filter(|_| self.lacks_the_chat());
            self.unsent = unsent;
        }
        for (id, saved) in self.keep(store.waiting(self.chat.id)).unwrap_or_default() {
            if let Ok(Written { text, images }) = serde_json::from_str(&saved) {
                self.queue.push(Waiting { id, text, images, place: Place::Held });
            }
        }
    }

    /// Writes down what is typed. Unless it has to be `now`, that happens only now and then. Returns whether something
    /// is still to be written.
    pub fn keep_unsent(&mut self, store: &Store, now: bool) -> bool {
        let edit = self.editing.as_ref().and_then(|edit| Some((self.messages.get(edit.at)?.id?, &edit.text)));
        let same = self.draft == self.unsent.text
            && self.images == self.unsent.images
            && self.quote.as_ref().map(|quote| &quote.text) == self.unsent.quote.as_ref()
            && self.handed == self.unsent.handed
            && edit == self.unsent.edit.as_ref().map(|(id, text)| (*id, text));
        if same {
            return false;
        }
        if !now && self.unsent_at.elapsed() < KEEP_EVERY {
            return true;
        }
        let edit = edit.map(|(id, text)| (id, text.clone()));
        self.unsent = Unsent { text: self.draft.clone(), images: self.images.clone(), quote: self.quote.as_ref().map(|quote| quote.text.clone()), edit, handed: self.handed.clone() };
        self.unsent_at = Instant::now();
        let saved = (self.unsent != Unsent::default()).then(|| serde_json::to_string(&self.unsent).unwrap_or_default());
        self.keep(store.set_draft(self.chat.id, saved.as_deref()));
        false
    }

    /// A chat that was closed before anything was sent is found again by the words that wait in it.
    pub fn name_unsent(&mut self, store: &Store) {
        let words = self.draft.trim();
        if !self.started() && self.side.is_none() && !words.is_empty() {
            self.chat.title = first_line(words, 48);
            self.save(store);
        }
    }

    /// Puts an earlier message of the user into the empty box, or with `back` off a later one. Returns whether the box changed.
    pub fn recall(&mut self, back: bool) -> bool {
        // What was changed is a new message, and is not lost for an old one.
        let now = self.recalled.take().filter(|(_, text)| *text == self.draft);
        if now.is_none() && (!self.draft.is_empty() || !back) {
            return false;
        }
        let mut own: Vec<&str> = Vec::new();
        for shown in self.messages.iter().rev().filter(|m| m.role == Role::User) {
            let words = side::quote_of(&shown.text).1.trim();
            if !words.is_empty() && own.last() != Some(&words) {
                own.push(words);
            }
        }
        let at = match (&now, back) {
            (None, _) => Some(0),
            (Some((at, _)), true) => Some((at + 1).min(own.len().saturating_sub(1))),
            // After the latest one the box is empty again.
            (Some((at, _)), false) => at.checked_sub(1),
        };
        match at.map(|at| (at, own.get(at).map(|text| (*text).to_owned()))) {
            Some((at, Some(text))) => {
                self.draft.clone_from(&text);
                self.recalled = Some((at, text));
            }
            Some((_, None)) => return false,
            None => self.draft.clear(),
        }
        true
    }

    /// All that was not sent, for another chat that goes on in place of this one.
    pub fn take_unsent(&mut self, store: &Store) -> (String, Vec<PathBuf>, Option<Quote>) {
        let mut images = std::mem::take(&mut self.images);
        let mut texts: Vec<String> = Vec::new();
        for waiting in std::mem::take(&mut self.queue) {
            self.keep(store.drop_waiting(waiting.id));
            texts.push(waiting.text);
            images.extend(waiting.images);
        }
        texts.push(std::mem::take(&mut self.draft));
        texts.retain(|text| !text.trim().is_empty());
        let quote = self.quote.take();
        self.keep_unsent(store, true);
        (texts.join("\n\n"), images, quote)
    }

    /// Whether the agent of this chat can read a message in the middle of its work.
    pub fn can_add(&self) -> bool {
        matches!(self.chat.agent, AgentKind::Claude | AgentKind::Codex)
    }

    /// Puts what is in the message box in line behind the others. With `at_once` the agent gets it now, if it can.
    pub fn wait(&mut self, store: &Store, at_once: bool) {
        let text = side::with_quote(self.quote.as_ref(), self.draft.trim());
        if text.is_empty() && self.images.is_empty() {
            return;
        }
        let Some(id) = self.keep(store.add_waiting(self.chat.id, &written(&text, &self.images))) else { return };
        let images = std::mem::take(&mut self.images);
        self.queue.push(Waiting { id, text, images, place: Place::Next });
        self.draft.clear();
        self.quote = None;
        self.keep_unsent(store, true);
        if at_once {
            self.add(id);
        }
    }

    /// Gives the running agent a waiting message now. Where that cannot be, it goes on waiting.
    pub fn add(&mut self, id: i64) {
        let Some(at) = self.queue.iter().position(|w| w.id == id) else { return };
        if !self.may_add(&self.queue[at]) {
            return;
        }
        let Waiting { mut text, images, .. } = self.queue[at].clone();
        text = self.wired(&text);
        if self.side.is_none() && memory::may_be_wish(&text) {
            text.push_str(memory::WISH);
        }
        let prompt = Prompt { before: String::new(), text, images };
        if self.session.as_ref().is_some_and(|session| session.with(|agent| agent.add(&id.to_string(), &prompt))) {
            self.queue[at].place = Place::Going;
        }
    }

    /// A command is no command in the middle of a turn, and one message at a time is on its way.
    pub fn may_add(&self, waiting: &Waiting) -> bool {
        self.busy && self.stopping.is_none() && self.can_add() && waiting.place != Place::Going && !self.is_command(&waiting.text) && !self.on_its_way()
    }

    fn on_its_way(&self) -> bool {
        self.queue.iter().any(|w| w.place == Place::Going)
    }

    /// The user wants a message that was held back to be sent after this turn.
    pub fn wait_again(&mut self, id: i64) {
        if let Some(waiting) = self.queue.iter_mut().find(|w| w.id == id && w.place == Place::Held) {
            waiting.place = Place::Next;
        }
    }

    pub fn drop_waiting(&mut self, store: &Store, id: i64) -> Option<Waiting> {
        let at = self.queue.iter().position(|w| w.id == id && w.place != Place::Going)?;
        self.keep(store.drop_waiting(id))?;
        Some(self.queue.remove(at))
    }

    /// Takes a waiting message back into the message box. What is there takes its place.
    pub fn change_waiting(&mut self, store: &Store, id: i64) {
        let Some(at) = self.queue.iter().position(|w| w.id == id && w.place != Place::Going) else { return };
        let typed = side::with_quote(self.quote.as_ref(), self.draft.trim());
        let images = std::mem::take(&mut self.images);
        let taken = self.queue[at].clone();
        if typed.is_empty() && images.is_empty() {
            self.put_back(&taken.text, taken.images);
            // First where it goes, so that it is never in neither place.
            self.keep_unsent(store, true);
            self.drop_waiting(store, id);
        } else {
            self.keep(store.set_waiting(id, &written(&typed, &images)));
            (self.queue[at].text, self.queue[at].images) = (typed, images);
            self.put_back(&taken.text, taken.images);
            self.keep_unsent(store, true);
        }
    }

    /// A message as it was before it was sent.
    pub(super) fn put_back(&mut self, message: &str, images: Vec<PathBuf>) {
        let (quote, words) = side::quote_of(message);
        (self.quote, self.draft) = (quote.map(|text| Quote { text, at: None }), words.to_owned());
        self.images = images;
    }

    /// The message that is to be sent now, if the agent is done and nothing speaks against it.
    pub fn next_waiting(&self) -> Option<i64> {
        let free = !self.busy && !self.on_its_way() && self.unread.is_none();
        self.queue.iter().find(|w| w.place == Place::Next).filter(|_| free).map(|w| w.id)
    }

    /// Sends a waiting message like any other. What is in the message box stays there.
    pub fn send_waiting(&mut self, store: &Store, programs: &Programs, tell: &Tell, id: i64) -> bool {
        let Some(waiting) = self.queue.iter().find(|w| w.id == id).cloned().filter(|_| !self.busy) else { return false };
        let images = waiting.images.into_iter().filter(|path| path.is_file()).collect();
        // It has its selected part in it already.
        let sent = self.send_apart(store, programs, tell, waiting.text, images);
        if sent {
            self.keep(store.drop_waiting(id));
            self.queue.retain(|w| w.id != id);
        } else {
            self.hold();
        }
        sent
    }

    /// Sends this and leaves the message box as it is.
    pub(super) fn send_apart(&mut self, store: &Store, programs: &Programs, tell: &Tell, text: String, images: Vec<PathBuf>) -> bool {
        let box_ = (std::mem::replace(&mut self.draft, text), std::mem::replace(&mut self.images, images), self.quote.take());
        let sent = self.send(store, programs, tell);
        (self.draft, self.images, self.quote) = box_;
        self.keep_unsent(store, true);
        sent
    }

    /// Nothing goes to the agent by itself any more.
    pub fn hold(&mut self) {
        self.queue.iter_mut().for_each(|w| w.place = Place::Held);
    }

    /// The agent has read a message that waited: in the middle of a turn, or as the beginning of the next.
    pub(super) fn taken(&mut self, store: &Store, id: &str) {
        let Some(at) = self.queue.iter().position(|w| w.place == Place::Going && w.id.to_string() == id) else { return };
        let Waiting { id, text, images, .. } = self.queue.remove(at);
        if self.busy {
            let message = self.show_own(store, &text, &images);
            self.messages.last_mut().unwrap().added = true;
            if let Some(message) = message {
                self.keep(store.set_added(message));
            }
            // It belongs to the request now: for the notes, after Stop, and when all of it is sent again.
            let wired = self.wired(&text);
            for (all, text) in [(&mut self.asked, &text), (&mut self.given.text, &wired)] {
                *all = format!("{all}\n\n{text}").trim_start().to_owned();
            }
            self.asked_images.extend(images.iter().cloned());
            self.given.images.extend(images);
        } else {
            self.begun_at = SystemTime::now();
            self.begin(store, text, images);
        }
        // Only now, so that it is never in neither place.
        self.keep(store.drop_waiting(id));
    }

    pub(super) fn not_taken(&mut self, id: &str) {
        if let Some(waiting) = self.queue.iter_mut().find(|w| w.place == Place::Going && w.id.to_string() == id) {
            waiting.place = Place::Next;
        }
    }

    /// The agent that had a message on its way is gone.
    pub(super) fn lost(&mut self) {
        let place = if self.busy { Place::Next } else { Place::Held };
        self.queue.iter_mut().filter(|w| w.place == Place::Going).for_each(|w| w.place = place);
    }

    /// After a turn that did not finish, waiting messages stay where they are. One that the agent has, but did not read, must
    /// not be read later without the user knowing, so the agent is ended.
    pub(super) fn hold_after(&mut self, outcome: Outcome) {
        if outcome == Outcome::Finished {
            return;
        }
        if self.on_its_way() {
            self.disconnect();
        }
        self.hold();
    }
}

fn written(text: &str, images: &[PathBuf]) -> String {
    serde_json::to_string(&Written { text: text.to_owned(), images: images.to_vec() }).unwrap_or_default()
}
