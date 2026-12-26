//! What a chat brings to the memory of all projects: written after a task, or first asked about.

use crate::tab::{now, Tab};
use std::path::Path;
use vriksh_core::everywhere::{is_private, Everywhere, Kept, Saved, ABOUT, PROJECTS};
use vriksh_core::memory::{take_back, Notes};
use vriksh_core::store::{folder_key, Store};

/// The setting that says that the user took this project out of the memory.
pub(crate) fn taken_out(project: &str) -> String {
    format!("taken out {}", folder_key(project))
}

impl Tab {
    /// The memory, if this chat's project is not kept out of it.
    pub(crate) fn remembers(&self) -> Option<&Everywhere> {
        self.memory.as_deref().filter(|memory| !self.chat.project.is_empty() && !memory.is_kept_out(&self.chat.project))
    }

    /// Whether agents may look things up here. A project that is kept out neither gives nor takes.
    pub(crate) fn may_recall(&self) -> bool {
        if self.chat.project.is_empty() { self.memory.is_some() } else { self.remembers().is_some() }
    }

    /// Takes the parts that are for all projects out of an agent's notes.
    pub(crate) fn remember_everywhere(&mut self, store: &Store, notes: &mut Notes, worth: bool, asked: bool) {
        let about = std::mem::take(&mut notes.about_me);
        let elsewhere: Vec<String> = std::mem::take(&mut notes.elsewhere).into_iter().take(2).collect();
        // Lines about the user are not about the project, so they count in one that is kept out too.
        let Some(memory) = self.memory.clone() else { return };
        let (private, about): (Vec<String>, Vec<String>) = about.into_iter().partition(|line| is_private(line));
        for line in about.into_iter().filter(|line| !memory.knows(line)) {
            self.keep(store.propose(self.chat.id, &line, asked));
        }
        self.read_proposals(store);
        if !private.is_empty() {
            self.note(store, "Not kept about you: what looks like a password, a key or a mail address is never saved.".into());
        }
        if !worth || self.remembers().is_none() {
            return;
        }
        let kept = Kept {
            day: now().split(' ').next().unwrap_or_default().to_owned(),
            name: self.project_name(),
            folder: self.chat.project.clone(),
            summary: std::mem::take(&mut notes.summary),
            why: notes.why.clone(),
            site: notes.facts.iter().map(|(_, value)| value).find(|value| value.contains("https://") && !value.contains("https://github.com/")).cloned().unwrap_or_default(),
            worked: elsewhere,
            failed: Vec::new(),
            recipe: notes.recipe.clone(),
            about: Vec::new(),
            taken_out: matches!(store.setting(&taken_out(&self.chat.project)), Ok(Some(_))),
        };
        // Kept first, so nothing is lost if the folder cannot be written to.
        self.keep(store.add_kept(self.chat.id, &kept));
    }

    pub(crate) fn read_proposals(&mut self, store: &Store) {
        self.proposals = self.keep(store.proposals(self.chat.id)).unwrap_or_default();
    }

    /// The user said whether this line is for every project.
    pub fn answer_proposal(&mut self, store: &Store, id: i64, yes: bool) {
        let Some((_, line)) = self.proposals.iter().find(|p| p.0 == id).cloned() else { return };
        if yes && self.keep(store.add_kept(self.chat.id, &Kept { about: vec![line], why: "agreed".into(), ..Kept::default() })).is_none() {
            return;
        }
        self.keep(store.answered(id, yes));
        self.read_proposals(store);
        self.write_kept(store);
    }

    /// Writes what this chat has for the memory.
    pub fn write_kept(&mut self, store: &Store) {
        let Some(memory) = self.memory.clone() else { return };
        let Some(waiting) = self.keep(store.waiting_kept(self.chat.id)) else { return };
        self.unkept = None;
        for (id, kept) in waiting {
            match memory.save(&kept) {
                Err(error) => {
                    self.hidden.remove("memory");
                    self.unkept = Some(error.to_string());
                    return;
                }
                Ok(saved) => {
                    self.keep(store.drop_kept(id));
                    if let Some(saved) = saved {
                        for change in saved.changes.iter().filter(|change| change.file == ABOUT) {
                            self.wrote(store, |rules| rules.wrote_about(&change.lines().1));
                        }
                        self.tell_saved(store, &memory, saved);
                    }
                }
            }
        }
    }

    fn tell_saved(&mut self, store: &Store, memory: &Everywhere, saved: Saved) {
        if saved.new_folder {
            self.note(store, format!("Vriksh made the folder {} for its memory of all projects. You can read, change or clear it in Settings > Memory.", memory.folder().display()));
        }
        let left = match saved.left_out {
            0 => String::new(),
            1 => "1 line was left out, because it looks like a password, a key or a mail address.".into(),
            n => format!("{n} lines were left out, because they look like passwords, keys or mail addresses."),
        };
        if saved.changes.is_empty() {
            return self.note(store, format!("Not saved to memory: {left}"));
        }
        self.note(store, format!("Saved to memory. {left}").trim_end_matches([' ', '.']).to_owned());
        if let Some(message) = self.messages.last().and_then(|m| m.id) {
            if self.keep(store.set_saved(message, Some(&saved.changes))).is_some() {
                self.messages.last_mut().unwrap().undo = Some(saved.changes);
            }
        }
    }

    /// Takes back what the message at this place saved.
    pub fn undo_saved(&mut self, store: &Store, at: usize) {
        if let Some(saved) = self.messages.get(at).and_then(|m| m.page.clone()) {
            let words = match take_back(Path::new(&self.chat.project), &saved) {
                Ok(true) => format!("Taken back from {}", saved.file()),
                Ok(false) => format!("This is not in {} any more", saved.file()),
                Err(error) => return self.problem = Some(format!("project.md could not be changed. {error}")),
            };
            let shown = &mut self.messages[at];
            (shown.text, shown.page, shown.drawn) = (words, None, None);
            if let Some(message) = shown.id {
                self.keep(store.set_page_saved(message, None));
            }
            return self.save_message(store, at);
        }
        let (Some(memory), Some(shown)) = (self.memory.clone(), self.messages.get_mut(at)) else { return };
        let (Some(changes), Some(message)) = (shown.undo.clone(), shown.id) else { return };
        shown.text = match memory.undo(&changes) {
            Ok(true) => "Taken back from memory".into(),
            Ok(false) => "This is not in the memory any more".into(),
            Err(error) => return self.problem = Some(format!("The memory could not be changed. {error}")),
        };
        (shown.undo, shown.drawn) = (None, None);
        self.save_message(store, at);
        self.keep(store.set_saved(message, None));
        // Otherwise the next task would put its name and folder in again.
        let project = folder_key(&self.chat.project);
        let known = memory.projects().is_ok_and(|all| all.iter().any(|p| folder_key(&p.folder) == project));
        if !known && changes.iter().any(|c| c.file == PROJECTS) {
            self.keep(store.set_setting(&taken_out(&self.chat.project), "yes"));
        }
    }

    /// What a new conversation is told about the user, and that there is more to look up.
    pub(crate) fn told_everywhere(&self, project: String) -> String {
        let about = self.memory.as_ref().map(|m| m.about(Path::new(&self.chat.project))).unwrap_or_default();
        let hint = if self.recalls { vriksh_core::everywhere::HINT } else { "" };
        [about, hint.to_owned(), project].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n")
    }
}
