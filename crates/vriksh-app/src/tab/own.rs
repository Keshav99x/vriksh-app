//! An agent that worked on this chat before goes on with its own conversation, and gets only what came since.

use super::*;
use vriksh_core::own_chats::OwnChat;

/// For so long an agent's service reads a conversation again at a tenth of the price. Some keep it longer, but none less.
const WARM: i64 = 5 * 60;
/// A new conversation looks around in the project before it begins, also where nothing was changed.
const LOOKS: u64 = 1000;
/// An agent does not read more of one file at a time, in bytes.
const MOST_OF_A_FILE: u64 = 60_000;

/// The conversation from before, and what each way costs with the next message, in tokens that are read for the first time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub(super) own: OwnChat,
    /// Its size, if the agent has told it.
    pub knows: Option<u64>,
    pub going_on: Option<u64>,
    pub fresh: u64,
}

impl Tab {
    /// The other agent goes on with this chat. What the last one has of it is kept for when it comes back.
    pub fn leave(&mut self, store: &Store) {
        self.handed = None;
        self.earlier = None;
        let went_on = self.goes_on.take();
        let Some(conversation) = self.chat.conversation.clone().filter(|_| self.side.is_none()) else { return };
        if went_on.is_some() && self.lacks_the_chat() {
            // It was never told what is new, so what is written down about it still holds.
            return;
        }
        // It may not have read the last request, as with a limit that was reached before.
        let ends = self.messages.iter().rposition(|m| matches!(m.role, Role::Agent | Role::Tool)).map_or(0, |at| {
            at + self.messages[at..].iter().position(|m| m.role == Role::User).unwrap_or(self.messages.len() - at)
        });
        let Some(upto) = self.messages[..ends].iter().rev().find_map(|m| m.id) else { return };
        let rules = self.rules.as_ref().and_then(|rules| serde_json::to_string(rules).ok());
        let own = OwnChat { conversation, folder: self.chat.project.clone(), upto, folders: self.told.clone(), rules, size: None };
        self.keep(store.set_own_chat(self.chat.id, &self.chat.account, &own));
    }

    /// An agent takes over. If it was here before, it goes on with its own conversation, unless a new one costs less.
    pub fn arrive(&mut self, store: &Store) {
        self.earlier = self.find_earlier(store);
        let better = self.earlier.as_ref().is_some_and(|earlier| earlier.going_on.is_some_and(|cost| cost <= earlier.fresh));
        self.go_on(store, better);
    }

    /// After a start of Vriksh, when the agent has not answered since it took over.
    pub(super) fn arrive_again(&mut self, store: &Store) {
        if self.side.is_none() && self.lacks_the_chat() {
            self.earlier = self.find_earlier(store);
            self.goes_on = self.earlier.as_ref().filter(|earlier| self.chat.conversation.as_ref() == Some(&earlier.own.conversation)).map(|earlier| earlier.own.upto);
        }
    }

    /// It goes on with its own conversation, or begins a new one. Its program has to start again after this.
    pub fn go_on(&mut self, store: &Store, on: bool) {
        self.handed = None;
        self.tell_again(store);
        let own = self.earlier.as_ref().filter(|_| on).map(|earlier| earlier.own.clone());
        self.goes_on = own.as_ref().map(|own| own.upto);
        self.chat.conversation = own.as_ref().map(|own| own.conversation.clone());
        if let Some(own) = own {
            self.told = own.folders;
            self.keep(store.set_told_folders(self.chat.id, self.told.as_deref()));
            self.rules = own.rules.and_then(|rules| serde_json::from_str(&rules).ok());
            self.save_rules(store);
        }
        self.save(store);
    }

    fn find_earlier(&mut self, store: &Store) -> Option<Earlier> {
        let own = self.keep(store.own_chat(self.chat.id, &self.chat.account)).flatten()?;
        if own.folder != self.chat.project && self.chat.agent != AgentKind::Codex || self.after(own.upto).is_none() {
            return None;
        }
        // Without the brief and the tools, which each conversation has.
        let knows = own.size.map(|size| size.now.saturating_sub(size.first));
        let warm = own.size.is_some_and(|size| now_seconds() - size.at < WARM);
        let news = tokens(&self.news_since(&self.messages, own.upto, ""));
        let going_on = knows.map(|knows| if warm { knows / 10 } else { knows } + news);
        // A new one looks first at the files that were changed.
        let all = self.turns(&self.messages, "");
        let fresh = tokens(&self.handover_of(&self.messages, &all)) + self.to_look_at() + LOOKS;
        Some(Earlier { own, knows, going_on, fresh })
    }

    fn to_look_at(&self) -> u64 {
        let folder = Path::new(&self.chat.project);
        let mut files: BTreeSet<&str> = BTreeSet::new();
        for m in self.messages.iter().filter(|m| m.is_step()) {
            let (title, detail) = m.text.split_once('\n').unwrap_or((&m.text, ""));
            if crate::steps::changes_files(title) {
                files.extend(detail.lines().next());
            }
        }
        files.iter().rev().take(20).filter_map(|file| folder.join(file).metadata().ok()).filter(|about| about.is_file()).map(|about| about.len().min(MOST_OF_A_FILE) * 2 / 7).sum()
    }

    /// Where the messages after this one begin.
    pub(super) fn after(&self, upto: i64) -> Option<usize> {
        self.messages.iter().position(|m| m.id == Some(upto)).map(|at| at + 1)
    }

    /// What came into the chat since the agent was here last.
    pub(super) fn news_since(&self, before: &[Shown], upto: i64, now: &str) -> String {
        let Some(from) = self.after(upto).map(|from| from.min(before.len())) else { return String::new() };
        let since = &before[from..];
        let turns = self.turns_since(from, since, now);
        self.told_of(format!(
            "You worked on this chat before, up to #{}. Since then others carried on. What is new follows. Files may be different from what you read, so read one again before you change it.",
            self.left_out + from
        ), since, &turns)
    }
}

pub(super) fn tokens(text: &str) -> u64 {
    text.len() as u64 * 2 / 7
}
