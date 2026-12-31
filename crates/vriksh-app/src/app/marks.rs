//! Two marks on the chats in the lists: news that the user has not seen, and chats that are put away.

use super::*;
use crate::controls::Row;
use vriksh_core::forks::Mark;

#[derive(Default)]
pub(super) struct Marks {
    unread: HashSet<i64>,
    away: HashSet<i64>,
    /// The chat that the user looks at, and whether they marked it themselves since they came to it.
    front: Option<i64>,
    on_purpose: bool,
}

impl Marks {
    pub fn is_unread(&self, chat: i64) -> bool {
        self.unread.contains(&chat)
    }

    pub fn is_away(&self, chat: i64) -> bool {
        self.away.contains(&chat)
    }

    /// The lines for the menu of a chat. One that works cannot be put away.
    pub fn menu(&self, ui: &mut Ui, acts: &mut Vec<Act>, chat: i64, busy: bool) {
        let (unread, away) = (self.is_unread(chat), self.is_away(chat));
        if Row::new(if unread { "Mark as read" } else { "Mark as unread" }).show(ui).clicked() {
            acts.push(Act::Mark(chat, Mark::Unread, !unread));
            ui.close();
        }
        if !busy && Row::new(if away { "Take back into the list" } else { PUT_AWAY }).show(ui).clicked() {
            acts.push(Act::Mark(chat, Mark::PutAway, !away));
            ui.close();
        }
    }
}

pub(super) const PUT_AWAY: &str = "Put away";

impl VrikshApp {
    pub(super) fn load_marks(&mut self) {
        // If they cannot be read, the last ones stay.
        if let Ok(unread) = self.store.marked(Mark::Unread) {
            self.marks_of.unread = unread;
        }
        if let Ok(away) = self.store.marked(Mark::PutAway) {
            self.marks_of.away = away;
        }
    }

    pub(super) fn mark(&mut self, chat: i64, mark: Mark, on: bool) {
        if let Err(error) = self.store.set_mark(chat, mark, on) {
            return self.tell_problem(format!("This choice could not be saved: {error}"));
        }
        let all = if mark == Mark::Unread { &mut self.marks_of.unread } else { &mut self.marks_of.away };
        if on { all.insert(chat) } else { all.remove(&chat) };
    }

    /// The user chose it in a menu.
    pub(super) fn mark_wish(&mut self, chat: i64, mark: Mark, on: bool) {
        self.mark(chat, mark, on);
        if mark == Mark::PutAway && on {
            self.mark(chat, Mark::Unread, false);
            self.close_tab(chat);
            self.reload();
        } else if self.marks_of.front == Some(chat) {
            // It would be read at once otherwise.
            self.marks_of.on_purpose = on;
        }
    }

    /// `ended` are the chats whose agents have just ended a turn.
    pub(super) fn update_marks(&mut self, ended: &[i64], ctx: &egui::Context) {
        let looks = ctx.input(|i| i.viewport().focused != Some(false) && i.viewport().minimized != Some(true)) && !self.is_hidden() && self.settings.is_none();
        let front = self.tabs.get(self.active).map(|t| t.chat.id).filter(|_| looks);
        if self.marks_of.front != front {
            (self.marks_of.front, self.marks_of.on_purpose) = (front, false);
        }
        for chat in ended {
            // With one that waits it goes on right away.
            let done = self.tabs.iter().any(|t| t.chat.id == *chat && !t.busy && t.next_waiting().is_none());
            if done && !self.is_beside_front(*chat) {
                self.mark(*chat, Mark::Unread, true);
            }
        }
        if let Some(chat) = front.filter(|chat| self.marks_of.is_unread(*chat) && !self.marks_of.on_purpose) {
            self.mark(chat, Mark::Unread, false);
        }
        // Whoever goes on with a chat is not done with it.
        let back: Vec<i64> = self.tabs.iter().filter(|t| (t.busy || ended.contains(&t.chat.id)) && self.marks_of.is_away(t.chat.id)).map(|t| t.chat.id).collect();
        for chat in back {
            self.mark(chat, Mark::PutAway, false);
        }
    }

    /// The chats of one job stand side by side, so all of them are seen.
    fn is_beside_front(&self, chat: i64) -> bool {
        self.marks_of.front.is_some() && self.job().is_some_and(|job| self.jobs.chats(job).contains(&chat))
    }
}
