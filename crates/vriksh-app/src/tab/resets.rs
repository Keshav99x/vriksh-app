//! At a limit the user can let the chat go on by itself once the limit starts anew. Always with the same account.

use super::*;

/// The clocks of the services are not exactly like that of this PC.
const MARGIN: i64 = 60;
pub const GO_ON: &str = "Go on where you stopped.";

pub(crate) fn go_on_setting(chat: i64) -> String {
    format!("go on {chat}")
}

/// The chat goes on by itself at this time, in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoesOn {
    pub at: i64,
    /// Vriksh was not open then, so it waits for a word of the user.
    pub missed: bool,
}

impl Tab {
    pub(super) fn read_go_on(&mut self, store: &Store) {
        let at = self.keep(store.setting(&go_on_setting(self.chat.id))).flatten().and_then(|at| at.parse().ok());
        self.goes_on_at = at.map(|at| GoesOn { at, missed: now_seconds() > at + MARGIN });
    }

    /// The user wants it to go on when the limit starts anew, or no longer.
    pub fn plan_go_on(&mut self, store: &Store, at: Option<i64>) {
        let setting = go_on_setting(self.chat.id);
        self.goes_on_at = at.map(|at| GoesOn { at, missed: false });
        match at {
            Some(at) => self.keep(store.set_setting(&setting, &at.to_string())),
            None => self.keep(store.drop_setting(&setting)),
        };
    }

    /// Whether it is time, and nothing speaks against it.
    pub fn is_time_to_go_on(&self) -> bool {
        !self.busy && self.goes_on_at.is_some_and(|on| !on.missed && now_seconds() >= on.at + MARGIN)
    }

    /// Tells the agent to go on. What is in the message box stays there, and messages that wait come after it. If the limit is
    /// reached once more, the user decides again.
    pub fn go_on_now(&mut self, store: &Store, programs: &Programs, tell: &Tell) -> bool {
        if self.busy {
            return false;
        }
        self.plan_go_on(store, None);
        // A request that was turned down before the first word is sent again, because the agent may not have it.
        let last = self.messages.iter().rposition(Shown::is_request);
        let unanswered = last.filter(|at| !self.messages[*at..].iter().any(|m| matches!(m.role, Role::Agent | Role::Tool))).map(|at| &self.messages[at]);
        let (text, images) = unanswered.map_or((GO_ON.to_owned(), Vec::new()), |m| (m.text.clone(), m.images.iter().map(PathBuf::from).filter(|path| path.is_file()).collect()));
        let sent = self.send_apart(store, programs, tell, text, images);
        if sent {
            self.queue.iter_mut().filter(|w| w.place == queue::Place::Held).for_each(|w| w.place = queue::Place::Next);
        }
        sent
    }
}
