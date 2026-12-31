//! Going back to an earlier message, and a new chat that branches off a reply.

use super::*;
use crate::tab::forks::Later;

impl VrikshApp {
    pub(super) fn ask_go_back(&mut self, at: usize) {
        if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| t.may_fork()) {
            let later = tab.later(at);
            self.modal = Some(Modal::GoBack(at, later));
        }
    }

    pub(super) fn go_back_question(&self, later: &Later) -> (&'static str, String, &'static str) {
        let mut said = "Your message comes back into the message box. All that came after it is kept in a chat of its own, under \u{201c}Put away\u{201d}. The agent begins a new conversation and gets what was said before.".to_owned();
        if !later.files.is_empty() {
            let one = later.files.len() == 1;
            said.push_str(&format!("\n\nSince then agents changed {}: {}. \u{201c}Chat and files\u{201d} takes that back, and the project's memory forgets what it says about these changes. What you decided stays in it, and so does the log. The other chat can put it all back.", if one { "a file".into() } else { format!("{} files", later.files.len()) }, some(&later.files)));
        }
        if !later.again.is_empty() {
            said.push_str(&format!("\n\nChanged again after the agent's last turn: {}. These changes would go too.", some(&later.again)));
        }
        if !later.left.is_empty() {
            said.push_str(&format!("\n\nAnother chat worked in this folder at the same time, so these files stay as they are: {}.", some(&later.left)));
        }
        ("Go back to this message?", said, if later.files.is_empty() { "Go back" } else { "Chat and files" })
    }

    pub(super) fn go_back(&mut self, at: usize, files: bool) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        if !tab.go_back(&self.store, at, files) {
            return;
        }
        let id = tab.chat.id;
        tab.steady = 4;
        if let Some(side) = self.sides.get_mut(&id) {
            // It has read messages that are no longer there.
            side.tell_again(&self.store);
        }
        self.beside.focus = Some(id);
        self.reload();
        self.load_projects();
        self.connect();
    }

    pub(super) fn branch(&mut self, at: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(chat) = tab.branch(&self.store, &self.programs, at) else { return };
        let id = chat.id;
        self.open_tab(chat);
        self.beside.focus = Some(id);
        self.reload();
        self.load_projects();
        self.connect();
    }
}

fn some(files: &[String]) -> String {
    const MOST: usize = 8;
    let more = if files.len() > MOST { format!(" and {} more", files.len() - MOST) } else { String::new() };
    format!("{}{more}", files[..files.len().min(MOST)].join(", "))
}
