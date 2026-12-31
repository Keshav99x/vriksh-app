//! What is inside a step: the words of a command, and what a helper of the agent did. The chat itself, its handover and the
//! memory do not have it.

use super::*;
use serde::{Deserialize, Serialize};
use vriksh_core::said::Said;

/// So many of the last things that a helper did are kept, and so much of each, in bytes.
const MOST: usize = 200;
const MOST_WORDS: usize = 3000;

/// One thing that a helper did or said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
    #[serde(skip)]
    item: String,
    /// Empty for what it said.
    pub title: String,
    pub about: String,
    #[serde(default)]
    pub failed: bool,
    #[serde(skip)]
    pub running: bool,
}

/// It is read from the saved chats only when the user opens the step.
#[derive(Debug, Default)]
pub struct Inside {
    pub said: Said,
    pub did: Vec<Did>,
    /// How many things before those are not kept.
    pub left_out: usize,
    read: bool,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    did: Vec<Did>,
    #[serde(default)]
    left_out: usize,
}

impl Inside {
    /// What the helper does right now, or did last.
    pub fn last(&self) -> Option<&Did> {
        self.did.iter().rev().find(|did| did.running).or(self.did.last())
    }

    fn heard(&mut self, event: Event) {
        let did = match event {
            Event::Tool { item, title, detail, status } => {
                let (title, detail) = crate::find::readable(title, detail);
                let words = covered(&format!("{title}\n{detail}"));
                let (title, about) = words.split_once('\n').unwrap_or((&words, ""));
                Did { item, title: title.to_owned(), about: cut(about), failed: status == ToolStatus::Failed, running: status == ToolStatus::Running }
            }
            Event::Message { item, text } if !text.trim().is_empty() => Did { item, about: cut(&hide(text.trim())), ..Did::default() },
            _ => return,
        };
        // Its answer may be there already as the last thing that it said.
        if did.title.is_empty() && self.did.last().is_some_and(|last| last.title.is_empty() && last.about == did.about) {
            return;
        }
        match self.did.iter_mut().rfind(|known| !did.item.is_empty() && known.item == did.item) {
            Some(known) => *known = did,
            None => self.did.push(did),
        }
        let more = self.did.len().saturating_sub(MOST);
        self.did.drain(..more);
        self.left_out += more;
    }
}

fn cut(text: &str) -> String {
    let end = text.floor_char_boundary(MOST_WORDS);
    if end < text.len() { format!("{}\u{2026}", &text[..end]) } else { text.to_owned() }
}

impl Tab {
    /// The step of this turn with the agent's own name for it.
    fn step_of(&self, item: &str) -> Option<usize> {
        let from = self.turn_from.min(self.messages.len());
        self.messages[from..].iter().rposition(|m| m.item == item && m.role == Role::Tool).map(|at| from + at).or_else(|| self.past_step(item))
    }

    /// The command goes on and says more.
    pub(super) fn saying(&mut self, item: &str, text: &str, all: bool) {
        let Some(at) = self.step_of(item) else { return };
        let shown = &mut self.messages[at];
        let said = &mut shown.inside.said;
        if all { said.set(text) } else { said.add(text) }
        if shown.status != Some(ToolStatus::Running) {
            said.end();
        }
        self.steps_changed(at);
    }

    /// The command is over. What it said is kept for the user, and for an agent that looks it up later.
    pub(super) fn said_all(&mut self, store: &Store, item: &str, text: String) {
        let Some(at) = self.step_of(item) else { return };
        self.messages[at].inside.said = Said::kept(hide(&text));
        self.keep_said(store, at);
        self.steps_changed(at);
    }

    /// A step ended. One that failed often tells in its own row what it said, and once is enough.
    pub(super) fn step_ended(&mut self, store: &Store, at: usize) {
        let shown = &mut self.messages[at];
        shown.inside.said.end();
        let last = shown.inside.said.last(1).trim().to_owned();
        if !last.is_empty() && shown.text.split_once('\n').is_some_and(|(_, detail)| detail.contains(&last)) {
            shown.inside.said = Said::default();
        }
        self.keep_said(store, at);
    }

    fn keep_said(&mut self, store: &Store, at: usize) {
        let shown = &self.messages[at];
        if let Some(id) = shown.id.filter(|_| !shown.inside.said.text().is_empty()) {
            let kept = store.set_output(id, shown.inside.said.text());
            self.keep(kept);
        }
    }

    /// A helper of the agent did something.
    pub(super) fn inside(&mut self, store: &Store, step: &str, event: Event) {
        let Some(at) = self.step_of(step) else { return };
        let inside = &mut self.messages[at].inside;
        inside.read = true;
        inside.heard(event);
        // One that works in the background goes on after its step.
        if self.messages[at].status != Some(ToolStatus::Running) {
            self.keep_did(store, at);
        }
        self.steps_changed(at);
    }

    pub(super) fn keep_did(&mut self, store: &Store, at: usize) {
        let shown = &self.messages[at];
        let Some(id) = shown.id.filter(|_| !shown.inside.did.is_empty()) else { return };
        let kept = Kept { did: shown.inside.did.clone(), left_out: shown.inside.left_out };
        if let Ok(steps) = serde_json::to_string(&kept) {
            self.keep(store.set_helper_steps(id, &steps));
        }
    }

    /// Whatever still ran in it has ended with the turn.
    pub(super) fn inside_ended(&mut self, store: &Store, at: usize) {
        self.messages[at].inside.said.end();
        let mut cut_off = false;
        for did in self.messages[at].inside.did.iter_mut().filter(|did| did.running) {
            (did.running, did.failed, cut_off) = (false, true, true);
        }
        if cut_off || self.messages[at].status == Some(ToolStatus::Failed) {
            self.keep_did(store, at);
            self.keep_said(store, at);
        }
    }

    /// The user opened a step, so what is inside is read now.
    pub fn look_inside(&mut self, store: &Store, at: usize) {
        let Some(shown) = self.messages.get(at).filter(|m| m.is_step() && !m.inside.read) else { return };
        let Some(id) = shown.id else { return };
        let (said, did) = (self.keep(store.output(id)).flatten(), self.keep(store.helper_steps(id)).flatten());
        let inside = &mut self.messages[at].inside;
        inside.read = true;
        if let Some(said) = said.filter(|_| inside.said.text().is_empty()) {
            inside.said = Said::kept(hide(&said));
        }
        if let Some(kept) = did.and_then(|did| serde_json::from_str::<Kept>(&did).ok()).filter(|_| inside.did.is_empty()) {
            (inside.did, inside.left_out) = (kept.did, kept.left_out);
        }
    }
}
