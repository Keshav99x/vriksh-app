//! One agent asks another for help, inside the chat of the one that asks.
//!
//! The user is asked every time, unless they made calls automatic for that chat. The helper runs
//! with checks on, shows its own questions in the same chat, and cannot call anyone itself.

use crate::programs::Programs;
use crate::tab::{asks_first, first_mode, Agent, Asking, Tab, Tell};
use std::path::Path;
use vriksh_core::accounts::Account;
use vriksh_core::agent::*;
use vriksh_core::link::{Call, Reply};
use vriksh_core::{manners, memory};
use vriksh_core::secrets::hide;
use vriksh_core::session::{Jobs, Session};
use vriksh_core::store::{Role, Store};

/// The question whether one agent may ask another.
const CALL: &str = "vriksh:call";
/// In front of the ids of a helper's own questions.
const HELPER: &str = "vriksh:helper:";
/// The longest answer that is passed on.
const MOST: usize = 40_000;

const BRIEF: &str = "Another AI agent asked you for help with this project, inside the app Vriksh. Do only the \
    task you are given, and keep to the user's rules that come with it. Open project.md only if the task needs to know what was done before, and do not change it. \
    Your last message is your answer to that agent: say what you did or found, and which files you changed.";

pub struct Choice {
    pub model: String,
    pub effort: String,
    pub known: Vec<(String, String)>,
}

pub struct Helper {
    account: String,
    name: String,
    kind: AgentKind,
    session: Session<Agent>,
    run: u64,
    /// The name of its row in the chat.
    item: String,
    task: String,
    /// What was asked for, until the helper has told which models it has.
    wanted: Option<(Option<String>, Option<String>)>,
    settings: Settings,
    steps: Vec<(String, String)>,
    said: Vec<(String, String)>,
    limit: Option<String>,
    reply: Reply,
}

/// The one-line form of a list, for an agent to read.
fn list<'a>(items: impl Iterator<Item = &'a str>) -> String {
    items.collect::<Vec<_>>().join(", ")
}

/// The model and effort the helper really has for what was asked.
fn resolve(name: &str, models: &[Model], (model, effort): &(Option<String>, Option<String>)) -> Result<(Option<String>, Option<String>), String> {
    let found = match model {
        Some(wanted) => {
            let same = |m: &&Model| {
                // "Fable" also means "Fable 5".
                let name = m.name.to_lowercase();
                let wanted = wanted.to_lowercase();
                m.is(&wanted) || m.id.eq_ignore_ascii_case(&wanted) || name == wanted || name.starts_with(&format!("{wanted} "))
            };
            let known = || list(models.iter().map(|m| m.id.as_str()));
            Some(models.iter().find(same).ok_or_else(|| format!("{name} has no model “{wanted}”. It has: {}.", known()))?)
        }
        None => models.iter().find(|m| m.is_default),
    };
    let efforts = found.map(|m| m.efforts.as_slice()).unwrap_or_default();
    let effort = match effort {
        // Without a list there is nothing to choose.
        Some(_) if efforts.is_empty() => None,
        Some(wanted) => {
            let known = || list(efforts.iter().map(String::as_str));
            let found = efforts.iter().find(|e| e.eq_ignore_ascii_case(wanted));
            Some(found.cloned().ok_or_else(|| format!("{name} has no effort “{wanted}” here. It has: {}.", known()))?)
        }
        None => None,
    };
    Ok((model.as_ref().and(found).map(|m| m.id.clone()), effort))
}

/// The agents whose whole names stand after an @ in a message.
pub(crate) fn called_in(text: &str, all: &[Account]) -> Vec<Account> {
    let text = text.to_lowercase();
    let mut names: Vec<(String, &Account)> = all.iter().map(|a| (a.name.to_lowercase(), a)).collect();
    // "Codex 12" is not "Codex 1".
    names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut found: Vec<Account> = Vec::new();
    for (at, _) in text.match_indices('@').filter(|(at, _)| !text[..*at].ends_with(char::is_alphanumeric)) {
        let rest = &text[at + 1..];
        let whole = |name: &str| rest.strip_prefix(name).is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || "/-_@".contains(c)));
        if let Some((_, account)) = names.iter().find(|(name, _)| whole(name)).filter(|(_, a)| found.iter().all(|f| f.id != a.id)) {
            found.push((*account).clone());
        }
    }
    found
}

impl Tab {
    /// The agent that is helping right now.
    pub fn helping(&self) -> Option<&str> {
        self.helper.as_ref().map(|h| h.name.as_str())
    }

    /// Whether this chat uses an account right now, for itself or for its helper.
    pub fn uses(&self, account: &str) -> bool {
        self.busy && (self.chat.account == account || self.helper.as_ref().is_some_and(|h| h.account == account))
    }

    /// Whom the user has named and nobody has asked yet.
    pub fn called_in(&self) -> &[String] {
        &self.called_in
    }

    /// Whether agents may ask each other in this chat without asking the user first.
    pub fn set_auto_calls(&mut self, store: &Store, auto: bool) {
        self.auto_calls = auto;
        let saved = store.set_calls(self.chat.id, if auto { "auto" } else { "ask" });
        self.keep(saved);
    }

    /// This chat's agent asks for another one.
    pub fn called(&mut self, store: &Store, programs: &Programs, tell: &Tell, call: Call) {
        let account = self.accounts.find(&call.agent);
        let refused = if !self.busy || self.stopping.is_some() {
            Some("This chat is not working on anything, so nobody was asked.".to_owned())
        } else if self.waiting.is_some() || self.helper.is_some() {
            Some("Another call is still open. Ask one agent at a time.".to_owned())
        } else if account.is_none() {
            Some(format!("There is no agent “{}”. There are: {}.", call.agent, list(self.accounts.all().iter().map(|a| a.id.as_str()))))
        } else if call.task.is_empty() {
            Some("The task is empty.".to_owned())
        } else {
            None
        };
        let (None, Some(Account { id, kind, name, .. })) = (&refused, account) else {
            return call.reply.send(Err(refused.unwrap_or_default()));
        };
        // Once an account has run out, using another one of its kind is always the user's choice.
        let must_ask = self.automated || self.ran_out.contains(&kind);
        let changes_freely = self.asks_first() && !asks_first(kind, first_mode(kind));
        // The user has named it themselves, so a second yes would say nothing new.
        let called_in = self.called_in.iter().position(|called| *called == id).filter(|_| !must_ask && !changes_freely);
        if let Some(at) = called_in {
            self.called_in.remove(at);
        }
        if self.auto_calls && !must_ask || called_in.is_some() {
            return self.help(store, programs, tell, call);
        }
        let free = if changes_freely { format!(" {name} changes files in this project without asking.") } else { String::new() };
        let ask = Ask::Permission {
            title: format!("Let {} ask {name} for help", self.agent_name()),
            detail: call.task.clone(),
            reason: format!("This uses {name}'s limit.{free}"),
            can_remember: !must_ask,
        };
        let mut known: Vec<_> = store.model_names(kind).unwrap_or_default().into_iter().collect();
        known.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        let mut asking = Asking::new(CALL.into(), ask);
        asking.helper_choice = Some(Choice {
            model: call.model.clone().unwrap_or_default(),
            effort: call.effort.clone().unwrap_or_default(),
            known,
        });
        self.asks.push(asking);
        self.waiting = Some(call);
    }

    pub(crate) fn choose_helper(&mut self, id: &str, model: &str, effort: &str) {
        if id == CALL {
            if let Some(call) = &mut self.waiting {
                call.model = (!model.trim().is_empty()).then(|| model.trim().to_owned());
                call.effort = (!effort.trim().is_empty()).then(|| effort.trim().to_owned());
            }
        }
    }

    /// Answers a question that belongs to a call. Returns false if it belongs to the chat's own agent.
    pub(crate) fn answer_call(&mut self, store: &Store, programs: &Programs, tell: &Tell, id: &str, answer: &Answer) -> bool {
        if id == CALL {
            let Some(call) = self.waiting.take() else { return true };
            match answer {
                Answer::Allow => self.help(store, programs, tell, call),
                Answer::AllowForChat => {
                    self.set_auto_calls(store, true);
                    self.help(store, programs, tell, call);
                }
                _ => {
                    self.note(store, "You said no to asking another agent.".into());
                    call.reply.send(Err("The user said no to this call. Carry on without it.".into()));
                }
            }
            return true;
        }
        let Some(id) = id.strip_prefix(HELPER) else { return false };
        if let Some(helper) = &self.helper {
            helper.session.with(|a| a.answer(id, answer));
        }
        true
    }

    fn start_helper(&mut self, programs: &Programs, tell: &Tell, account: &str, settings: &Settings) -> Result<(Session<Agent>, u64), String> {
        // It may search the project, but not call anyone.
        let link = self.link(false).unwrap_or_default();
        let agent = self.agent(programs, account, settings, None, &[BRIEF, "\n\n", manners::short(programs.short_style), manners::small(programs.short_style)].concat(), link, false)?;
        self.calls += 1;
        // Far from the numbers of the chat's own agent.
        let (tell, chat, run) = (tell.clone(), self.chat.id, u64::MAX / 2 + self.calls);
        let session = Session::start(agent, &Jobs, move |event| tell(chat, run, event));
        session.map(|s| (s, run)).map_err(|error| format!("{} could not be started: {error}", self.accounts.name(account)))
    }

    fn help(&mut self, store: &Store, programs: &Programs, tell: &Tell, call: Call) {
        let Some(Account { id: account, kind, name, .. }) = self.accounts.find(&call.agent) else { return };
        // A chat that may only look cannot have someone else make changes for it.
        let mode = match kind {
            _ if self.may_write() => first_mode(kind),
            AgentKind::Codex => "read-only",
            _ => "plan",
        };
        let settings = Settings { model: None, effort: None, mode: mode.into() };
        let (session, run) = match self.start_helper(programs, tell, &account, &settings) {
            Ok(started) => started,
            Err(error) => {
                self.note(store, error.clone());
                return call.reply.send(Err(error));
            }
        };
        let wanted = (call.model.is_some() || call.effort.is_some()).then_some((call.model, call.effort));
        if wanted.is_none() {
            let errand = self.errand(&call.task);
            session.with(|a| a.send(&errand));
        }
        let item = format!("{HELPER}{run}");
        self.helper = Some(Helper {
            account,
            name,
            kind,
            session,
            run,
            item,
            task: call.task,
            wanted,
            settings,
            steps: Vec::new(),
            said: Vec::new(),
            limit: None,
            reply: call.reply,
        });
        self.show_helper(store, ToolStatus::Running, "");
    }

    /// Updates the helper's row in the chat.
    fn show_helper(&mut self, store: &Store, status: ToolStatus, end: &str) {
        let Some(helper) = &self.helper else { return };
        let mut text = format!("Asked {}\n{}", helper.name, helper.task);
        if !helper.steps.is_empty() {
            text.push_str("\n\nSteps:");
            for (_, step) in &helper.steps {
                text.push_str(&format!("\n- {step}"));
            }
        }
        if !end.is_empty() {
            text.push_str(&format!("\n\nAnswer:\n{end}"));
        }
        let new = helper.steps.is_empty();
        let at = self.message(store, helper.item.clone(), Role::Tool);
        self.messages[at].text = hide(&text);
        self.messages[at].status = Some(status);
        self.messages[at].drawn = None;
        if new || status != ToolStatus::Running {
            self.save_message(store, at);
        }
    }

    /// The task, with the rules of the project that hold for whoever works on it.
    fn errand(&self, task: &str) -> Prompt {
        Prompt { before: memory::for_helper(Path::new(&self.chat.project)), text: task.to_owned(), images: Vec::new() }
    }

    /// Ends the helper and everything it started, and answers the agent that asked.
    pub(crate) fn end_call(&mut self, store: &Store, answer: Result<String, String>) {
        self.asks.retain(|a| a.id != CALL && !a.id.starts_with(HELPER));
        if let Some(call) = self.waiting.take() {
            call.reply.send(answer.clone());
        }
        let (status, text) = match &answer {
            Ok(text) => (ToolStatus::Done, text),
            Err(text) => (ToolStatus::Failed, text),
        };
        self.show_helper(store, status, text);
        if let Some(helper) = self.helper.take() {
            helper.session.end();
            helper.reply.send(answer);
        }
    }

    /// Ends a call that the agent no longer waits for. Returns whether one is still open.
    pub fn check_call(&mut self, store: &Store) -> bool {
        let reply = self.waiting.as_ref().map(|c| &c.reply).or(self.helper.as_ref().map(|h| &h.reply));
        if reply.is_some_and(Reply::gone) {
            self.end_call(store, Err("The call was given up.".into()));
        }
        self.waiting.is_some() || self.helper.is_some()
    }

    /// Something the helper said or did.
    pub(crate) fn helped(&mut self, store: &Store, programs: &Programs, tell: &Tell, run: u64, event: Event) {
        let Some(helper) = self.helper.as_mut().filter(|h| h.run == run) else { return };
        let name = helper.name.clone();
        let name = name.as_str();
        match event {
            Event::Models(models) => {
                let Some(wanted) = helper.wanted.take() else { return };
                match resolve(name, &models, &wanted) {
                    Ok((model, effort)) => self.set_helper(store, programs, tell, model, effort),
                    Err(error) => self.end_call(store, Err(error)),
                }
            }
            Event::Text { item, delta } => match helper.said.iter_mut().find(|s| s.0 == item) {
                Some(said) => said.1.push_str(&delta),
                None => helper.said.push((item, delta)),
            },
            Event::Message { item, text } => match helper.said.iter_mut().find(|s| s.0 == item) {
                Some(said) => said.1 = text,
                None => helper.said.push((item, text)),
            },
            Event::Tool { item, title, detail, status } => {
                let (title, detail) = crate::find::readable(title, detail);
                let failed = if status == ToolStatus::Failed { " (did not finish)" } else { "" };
                let step = format!("{title}: {}{failed}", first_line(vriksh_core::secrets::covered(&format!("{title}\n{detail}")).split_once('\n').map_or("", |parts| parts.1), 120));
                match helper.steps.iter_mut().find(|s| s.0 == item) {
                    Some(old) => old.1 = step,
                    None => helper.steps.push((item, step)),
                }
                self.show_helper(store, ToolStatus::Running, "");
            }
            Event::Ask { id, ask } => {
                let ask = match ask {
                    Ask::Permission { title, detail, reason, can_remember } => {
                        Ask::Permission { title: format!("{name}: {title}"), detail, reason, can_remember }
                    }
                    Ask::Questions(mut questions) => {
                        questions.iter_mut().for_each(|q| q.text = format!("{name}: {}", q.text));
                        Ask::Questions(questions)
                    }
                };
                self.asks.push(Asking::new(format!("{HELPER}{id}"), ask));
            }
            Event::AskWithdrawn { id } => self.asks.retain(|a| a.id.strip_prefix(HELPER) != Some(&id)),
            Event::LimitReached { message, .. } => {
                helper.limit = Some(message);
                self.ran_out.push(helper.kind);
            }
            Event::SignInNeeded { .. } | Event::Account { signed_in: false, .. } => {
                let error = format!("{name} is not signed in. The user can sign in by picking {name} in a new chat.");
                self.end_call(store, Err(error));
            }
            Event::TurnEnded { outcome: Outcome::Finished, .. } => {
                let said = helper.said.iter().rev().map(|s| memory::split_notes(&s.1).0).find(|s| !s.trim().is_empty());
                let mut said = said.unwrap_or_else(|| format!("{name} finished without an answer."));
                if let Some((end, _)) = said.char_indices().nth(MOST) {
                    said.truncate(end);
                    said.push_str("\n(The rest was too long.)");
                }
                self.end_call(store, Ok(said.trim().to_owned()));
            }
            Event::TurnEnded { message, .. } => {
                let error = match &helper.limit {
                    Some(limit) => format!("{name} has reached its limit: {limit} Tell the user, who decides what happens next."),
                    None if message.is_empty() => format!("{name} could not finish."),
                    None => format!("{name} could not finish: {message}"),
                };
                self.end_call(store, Err(error));
            }
            Event::Tokens(used) => {
                // It counts for the chat, and for the account that the helper uses.
                let saved = store.add_used(&helper.account, helper.kind, helper.settings.model.as_deref().unwrap_or_default(), used);
                self.count(store, used);
                self.keep(saved);
            }
            Event::Exited { stderr, .. } => self.end_call(store, Err(format!("{name} ended early. {stderr}"))),
            // The step of the helper has its own row, and only its answer goes on.
            Event::Size(_) | Event::Output { .. } | Event::Saying { .. } | Event::Within { .. } | Event::Plan(_) | Event::Taken { .. } | Event::NotTaken { .. } => {}
            Event::Conversation { .. }
            | Event::Skills(_)
            | Event::Account { .. }
            | Event::SignIn { .. }
            | Event::AccountProblem { .. }
            | Event::UsualModel { .. }
            | Event::UsualEffort { .. }
            | Event::Using { .. }
            | Event::Thinking { .. }
            | Event::Usage(_)
            | Event::Waiting(_)
            | Event::Shortened
            | Event::Alive
            | Event::Warning(_) => {}
        }
    }

    /// Gives the helper its model and effort, then its task.
    fn set_helper(&mut self, store: &Store, programs: &Programs, tell: &Tell, model: Option<String>, effort: Option<String>) {
        let Some(helper) = &mut self.helper else { return };
        helper.settings.model = model;
        helper.settings.effort = effort;
        let (account, settings) = (helper.account.clone(), helper.settings.clone());
        if !helper.session.with(|a| a.change(&settings)) {
            // Some choices only count from the start.
            match self.start_helper(programs, tell, &account, &settings) {
                Ok((session, run)) => {
                    if let Some(helper) = &mut self.helper {
                        (helper.session, helper.run) = (session, run);
                    }
                }
                Err(error) => return self.end_call(store, Err(error)),
            }
        }
        if let Some(helper) = &self.helper {
            let errand = self.errand(&helper.task);
            helper.session.with(|a| a.send(&errand));
        }
    }
}

#[test]
fn only_whole_names_call_someone_in() {
    let one = |id: &str, name: &str| Account { id: id.into(), name: name.into(), kind: AgentKind::Codex, folder: None, program: None, leaves_out: false, removed: false };
    let all = [one("codex-1", "Codex 1"), one("codex-12", "Codex 12"), one("open", "OpenCode")];
    let named = |text: &str| called_in(text, &all).into_iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(named("Let @codex 12 and @Codex 1, then @Codex 1 look"), ["codex-12", "codex-1"]);
    assert_eq!(named("@OpenCode."), ["open"]);
    for text in ["me@opencode", "@opencode/sdk", "@opencodes", "@codex", "Codex 1", "@"] {
        assert!(named(text).is_empty(), "{text}");
    }
}
