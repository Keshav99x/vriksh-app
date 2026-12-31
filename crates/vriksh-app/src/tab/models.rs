//! The models and efforts of a chat, and what it used.

use super::*;

impl Tab {
    pub fn model(&self) -> Option<&Model> {
        match &self.chat.model {
            Some(id) => self.models.iter().find(|m| m.id == *id).or_else(|| self.models.iter().find(|m| m.is(id))),
            // The user's own settings may name another one than Claude Code's default.
            None => self.models.iter().find(|m| m.is_default && m.id != "default"),
        }
    }

    /// What the closed list of models shows.
    pub fn model_shown(&self) -> String {
        let known = |id: &String| self.known_names.get(id.trim_end_matches("[1m]")).cloned().unwrap_or_else(|| tidy(id));
        let named = |id: &String| self.models.iter().find(|m| m.is(id)).map_or_else(|| known(id), |m| plain_name(m).to_owned());
        match (&self.using, &self.chat.model) {
            (Some(using), _) => named(using),
            (None, chosen) => self.model().map(|m| plain_name(m).to_owned()).or(chosen.as_ref().map(known)).unwrap_or("Model".into()),
        }
    }

    /// Reads the names that this kind of agent gave its models before.
    pub(crate) fn recall_names(&mut self, store: &Store) {
        self.known_names = self.keep(store.model_names(self.chat.agent)).unwrap_or_default();
    }

    /// Keeps the names for the next start. Only what is new is written.
    fn keep_names(&mut self, store: &Store) {
        let ids = |m: &Model| [m.id.clone(), m.real.clone()].map(|id| (id.trim_end_matches("[1m]").to_owned(), plain_name(m).to_owned()));
        let told: Vec<_> = self.models.iter().filter(|m| m.id != "default").flat_map(ids).filter(|(id, _)| !id.is_empty()).collect();
        for (id, name) in told {
            if self.known_names.get(&id) != Some(&name) {
                self.keep(store.set_model_name(self.chat.agent, &id, &name));
                self.known_names.insert(id, name);
            }
        }
    }

    /// The models to choose from. Claude Code's "default" is one of the others, so it only counts if that one is missing.
    pub fn choices(&self) -> impl Iterator<Item = &Model> {
        let named = |real: &str| self.models.iter().any(|m| m.id != "default" && m.is(real));
        self.models.iter().filter(move |m| m.id != "default" || (!m.real.is_empty() && !named(&m.real)))
    }

    /// Whether this model costs nothing.
    pub fn is_free(&self, model: &Model) -> bool {
        self.chat.agent == AgentKind::OpenCode && (vriksh_core::free::is_here(&model.id) || self.free.contains(&model.id))
    }

    /// The effort that counts, if the model has any to choose from.
    pub fn effort_shown(&self) -> Option<&str> {
        let model = self.model().filter(|m| !m.efforts.is_empty())?;
        self.chat.effort.as_deref().or(model.default_effort.as_deref())
    }

    /// A chat for which no model was chosen goes on with the one that its agent really uses, by its own name.
    pub(super) fn settle(&mut self, store: &Store, model: Option<&str>, effort: Option<&str>) {
        let (old_model, old_effort) = (self.chat.model.clone(), self.chat.effort.clone());
        if let Some(id) = model.filter(|_| old_model.as_deref().is_none_or(|m| m == "default")) {
            // The list may name it without the long context that was set for it.
            let same = |m: &&Model| m.id != "default" && (m.id == id || m.real == id || (m.is(id) && !id.ends_with("[1m]")));
            let listed = self.models.iter().find(same);
            self.chat.model = Some(listed.map_or(id, |m| &m.id).to_owned());
        }
        if let Some(effort) = effort.filter(|_| old_effort.is_none()) {
            self.chat.effort = Some(effort.to_owned());
        }
        if (&old_model, &old_effort) != (&self.chat.model, &self.chat.effort) {
            self.keep(store.set_model(&self.chat));
        }
    }

    /// Takes in which models there are. A new chat may begin with one that is gone: then its agent chooses.
    pub(super) fn take_models(&mut self, store: &Store, models: Vec<Model>) {
        self.models = models;
        self.keep_names(store);
        let real = self.models.iter().find(|m| m.id == "default" && !m.real.is_empty()).map(|m| m.real.clone());
        if self.chat.model.as_deref() == Some("default") {
            self.settle(store, real.as_deref(), None);
        }
        if self.side.as_mut().is_some_and(|side| std::mem::take(&mut side.lightest)) {
            self.take_lightest(store);
        }
        let gone = |id: &String| !self.models.is_empty() && !self.models.iter().any(|m| m.is(id));
        if !self.started() && self.chat.model.as_ref().is_some_and(gone) {
            (self.chat.model, self.chat.effort) = (None, None);
            self.keep(store.set_model(&self.chat));
            // It begins again, without that model.
            self.disconnect();
            self.again = true;
        }
    }

    /// The model that uses the least, for quick questions. If none is known to be light, the chosen one stays.
    fn take_lightest(&mut self, store: &Store) {
        if self.busy && !self.may_try_again() {
            // It answers already, and a change could end it.
            return;
        }
        const LIGHT: [&str; 7] = ["haiku", "nano", "mini", "luna", "flash", "lite", "sol"];
        let is = |m: &Model, word: &str| [&m.id, &m.name].iter().any(|name| name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|part| part == word));
        let light = LIGHT.iter().find_map(|word| self.models.iter().find(|m| m.id != "default" && is(m, word)));
        if let Some(light) = light {
            self.chat.model = Some(light.id.clone());
        }
        if self.model().is_some_and(|m| m.efforts.iter().any(|effort| effort == "low")) {
            self.chat.effort = Some("low".into());
        }
        let ran = self.connected();
        self.changed(store);
        // Some choices need a new start. A question that waits goes with it, see `event`.
        self.again |= ran && !self.connected();
    }

    /// The next new chat with this agent begins with the same model and effort.
    pub fn keep_choice(&mut self, store: &Store) {
        let account = if self.side.is_some() { super::side::choice(&self.chat.account) } else { self.chat.account.clone() };
        let kept = store.set_last_model(&account, self.chat.model.as_deref(), self.chat.effort.as_deref());
        self.keep(kept);
    }

    pub(crate) fn count(&mut self, store: &Store, used: Tokens) {
        let before = &self.messages[..self.turn_from.min(self.messages.len())];
        let since = before.iter().any(|m| m.role == Role::Agent).then(now_seconds);
        let counted = self.tokens.get_or_insert(Counted { tokens: Tokens::default(), since });
        counted.tokens.add(used);
        let counted = *counted;
        self.keep(store.set_tokens(self.chat.id, &counted));
    }

    /// Asks the agent how much of its limits is used, if it runs and can tell. No model is asked.
    pub fn read_limits(&self) {
        if let Some(session) = &self.session {
            session.with(|agent| match agent {
                Agent::Claude(claude) => claude.read_limits(),
                Agent::Codex(codex) => codex.read_limits(),
                Agent::OpenCode(_) | Agent::Grok(_) => {}
            });
        }
    }
}

/// A name to read for an id whose agent has not told one: "Opus 5.6" for "claude-opus-5-6-20260901".
pub(crate) fn tidy(id: &str) -> String {
    let id = id.trim_end_matches("[1m]");
    let id = id.rsplit('/').next().unwrap_or(id);
    if id.is_empty() || id == "default" {
        return "Model".into();
    }
    let number = |part: &str| part.starts_with(|c: char| c.is_ascii_digit());
    let is_date = |part: &str| part.len() == 8 && part.bytes().all(|b| b.is_ascii_digit());
    let mut name = String::new();
    let mut before = "";
    for part in id.trim_start_matches("claude-").split(['-', '_']).filter(|part| !part.is_empty() && !is_date(part)) {
        if !name.is_empty() {
            name.push(match (before, number(part)) {
                ("gpt", true) => '-',
                (before, true) if number(before) => '.',
                _ => ' ',
            });
        }
        if part == "gpt" {
            name.push_str("GPT");
        } else {
            let mut letters = part.chars();
            name.extend(letters.next().into_iter().flat_map(char::to_uppercase));
            name.push_str(letters.as_str());
        }
        before = part;
    }
    name
}

#[test]
fn an_id_is_never_shown_as_it_is() {
    for (id, name) in [
        ("opus", "Opus"),
        ("claude-opus-5-6", "Opus 5.6"),
        ("claude-haiku-4-5-20251001", "Haiku 4.5"),
        ("claude-fable-5[1m]", "Fable 5"),
        ("anthropic/claude-sonnet-5.6", "Sonnet 5.6"),
        ("gpt-5.6-codex", "GPT-5.6 Codex"),
        ("default", "Model"),
    ] {
        assert_eq!(tidy(id), name);
    }
}

/// "Sonnet 5" for "Sonnet 5 (recommended)".
pub fn plain_name(model: &Model) -> &str {
    model.name.trim_end_matches(" (recommended)")
}
