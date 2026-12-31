//! What every agent has in common: the messages the app sends, and the events it shows.
//!
//! An adapter does no reading or writing of its own. It turns lines from the agent's program into
//! [`Event`]s and requests into lines, so it can be tested without the program.

use crate::link::Link;
use crate::skills::Kept;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentKind {
    Claude,
    Codex,
    OpenCode,
    /// Was called Cursor until 30 November 2026.
    Grok,
}

impl AgentKind {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::OpenCode, Self::Grok];

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Grok => "grok",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Grok => "Grok Build",
        }
    }

    /// The name that many still know it by.
    pub fn former_name(self) -> Option<&'static str> {
        (self == Self::Grok).then_some("Cursor")
    }
}

/// A choice of what the agent may do without asking, in the agent's own terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Nothing is checked in this mode. The app must warn before it is chosen.
    pub unsafe_mode: bool,
}

/// The names that the first three modes of every agent have, so that the same words mean the same everywhere. What else an
/// agent offers comes after them, in its own words.
pub const LEVELS: [&str; 3] = ["Ask first", "Edit freely", "No checks"];

/// Nothing is checked in it.
pub const fn no_checks(id: &'static str) -> Mode {
    Mode { id, label: LEVELS[2], description: "Does everything without asking", unsafe_mode: true }
}

pub const fn mode(id: &'static str, label: &'static str, description: &'static str) -> Mode {
    Mode { id, label, description, unsafe_mode: false }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// `None` leaves the choice to the agent.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The `id` of one of the agent's modes.
    pub mode: String,
}

#[derive(Debug, Clone, Default)]
pub struct Launch {
    pub program: PathBuf,
    pub project: PathBuf,
    /// Carry on this saved conversation of the agent's own.
    pub resume: Option<String>,
    /// Added to the agent's own instructions.
    pub brief: String,
    pub settings: Settings,
    /// Where this account's sign-in is kept. `None` is the account the agent uses by default.
    pub account_home: Option<PathBuf>,
    /// Whether it also gets the PC's variables that send it to another server, key or model.
    pub keeps_variables: bool,
    /// How this agent reaches the tools of the app.
    pub link: Option<Link>,
    /// Skills of the user's that are on for this chat. Grok Build is told about them in a message instead.
    pub skills: Vec<Kept>,
    /// It only answers beside another chat: it reads, changes nothing, and gets as little as possible to read each time.
    pub side: bool,
    /// Its version did not pass the trial, so it may read and talk, and change nothing. See `trial.rs`.
    pub only_talks: bool,
    /// Models on this PC, which only OpenCode can use.
    pub local: Vec<crate::free::Local>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prompt {
    /// What Vriksh tells the agent first: the project, and the chat so far. The user did not write it.
    pub before: String,
    pub text: String,
    pub images: Vec<PathBuf>,
}

impl Prompt {
    /// Both in one, for an agent that takes only one text.
    pub fn whole(&self) -> String {
        match (self.before.as_str(), self.text.as_str()) {
            ("", text) => text.to_owned(),
            // A skill of Codex stays in front.
            (before, text) if text.starts_with('$') => format!("{text}\n\n{before}"),
            (before, text) => format!("{before}{}{text}", if before.ends_with(':') { "\n" } else { "\n\n" }),
        }
    }
}

/// Whether a message is one of the agent's commands, such as "/review now". Claude Code and OpenCode only
/// know it when nothing stands before it. A path such as "/src/a.rs" is not a command.
pub fn is_command(text: &str) -> bool {
    let name = text.strip_prefix('/').and_then(|rest| rest.split_whitespace().next()).unwrap_or_default();
    text.get(1..).is_some_and(|rest| rest.starts_with(name)) && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "-_:.".contains(c))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    /// The exact model behind the id, when the agent tells it.
    pub real: String,
    pub name: String,
    pub description: String,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    pub is_default: bool,
}

impl Model {
    /// Whether the agent means this model by `id`. Claude Code marks a long context with `[1m]`.
    pub fn is(&self, id: &str) -> bool {
        let plain = |id: &str| id.trim_end_matches("[1m]").to_owned();
        plain(&self.id) == plain(id) || (!self.real.is_empty() && plain(&self.real) == plain(id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
}

/// One point of the agent's own to-do list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    pub text: String,
    /// `None` is one it has not begun.
    pub status: Option<ToolStatus>,
}

/// What the agents call the states of a point.
pub(crate) fn point(text: String, status: &str) -> Point {
    let status = match status {
        "completed" => Some(ToolStatus::Done),
        "in_progress" | "inProgress" => Some(ToolStatus::Running),
        _ => None,
    };
    Point { text, status }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The key under which its answer is sent back.
    pub id: String,
    pub header: String,
    pub text: String,
    /// Label and description.
    pub options: Vec<(String, String)>,
    pub several: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// May the agent do this?
    Permission { title: String, detail: String, reason: String, can_remember: bool },
    Questions(Vec<Question>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Allow,
    /// Allow, and do not ask again for the same thing in this chat.
    AllowForChat,
    Deny,
    Answers(BTreeMap<String, Vec<String>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub label: String,
    /// 0 to 100.
    pub used_percent: f64,
    /// Unix time in seconds.
    pub resets_at: Option<i64>,
}

/// Tokens that an agent has used. No token is in two of these numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    /// What the model read for the first time.
    pub fresh: u64,
    /// What it had read before and took from the cache.
    pub again: u64,
    /// What it wrote, its thoughts included.
    pub written: u64,
    /// The agent may not report all that it used.
    pub partly: bool,
}

impl Tokens {
    pub fn all(&self) -> u64 {
        self.fresh + self.again + self.written
    }

    pub fn add(&mut self, more: Self) {
        self.fresh += more.fresh;
        self.again += more.again;
        self.written += more.written;
        self.partly |= more.partly;
    }

    /// What came to `before`, for an agent that tells a running total. A smaller total has begun anew.
    pub(crate) fn since(self, before: Self) -> Self {
        if self.fresh < before.fresh || self.again < before.again || self.written < before.written {
            return self;
        }
        let (fresh, again, written) = (self.fresh - before.fresh, self.again - before.again, self.written - before.written);
        Self { fresh, again, written, partly: self.partly }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The agent's own id for this conversation. Keep it, to carry on later.
    Conversation { id: String },
    Models(Vec<Model>),
    /// What the agent uses when the user picks no model.
    UsualModel { id: String },
    /// The effort it uses when the user picks none.
    UsualEffort { id: String },
    /// The model that answers in this chat.
    Using { model: String },
    Skills(Vec<Skill>),
    Account { signed_in: bool, label: String },
    /// Open this address so the user can sign in on the agent's own page.
    SignIn { url: String },
    /// More of the text of the message `item`.
    Text { item: String, delta: String },
    Thinking { item: String, delta: String },
    /// The whole message `item`, replacing the pieces that came before.
    Message { item: String, text: String },
    Tool { item: String, title: String, detail: String, status: ToolStatus },
    /// The end of what the command `item` said, when it worked. What a failed one said is in its detail.
    Output { item: String, text: String },
    /// What the command `item` says while it runs: more of it, or `all` of it so far.
    Saying { item: String, text: String, all: bool },
    /// What a helper did that the agent itself started, and the step that started it. It has no place among the agent's own.
    Within { step: String, event: Box<Event> },
    /// The agent's whole to-do list, as it is now.
    Plan(Vec<Point>),
    Ask { id: String, ask: Ask },
    /// The question no longer needs an answer.
    AskWithdrawn { id: String },
    /// The agent has read the message that was given to it with [`Adapter::add`]. When no turn is going on, one begins with it.
    Taken { id: String },
    /// It cannot take that message now, so it has to wait for the end of the turn.
    NotTaken { id: String },
    Usage(Vec<Usage>),
    /// Used since the last time this was told.
    Tokens(Tokens),
    /// So many tokens the whole conversation has now. Each step of the agent reads them again.
    Size(u64),
    /// The account has run out. The user chooses what happens next; nothing switches by itself.
    LimitReached { message: String, resets_at: Option<i64> },
    SignInNeeded { message: String },
    /// Signing in or out did not work.
    AccountProblem { message: String },
    Warning(String),
    /// The agent cannot go on right now and tries again by itself. Says why.
    Waiting(String),
    /// The agent shortened what it knows of the conversation, so the rules it was given at the beginning may be gone.
    Shortened,
    /// Something arrived that is not shown, such as a part of a long tool call.
    Alive,
    TurnEnded { outcome: Outcome, message: String },
    /// The program has ended. `stderr` is the last of what it said about itself.
    Exited { code: Option<i32>, stderr: String },
}

/// Variables of this PC that send an agent to another server, to another account or to other models. Tools that
/// put a local model behind Claude Code set them for the whole PC, and leave them when they are closed.
fn redirects(kind: AgentKind, name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    match kind {
        // https://code.claude.com/docs/en/env-vars
        AgentKind::Claude => {
            name.starts_with("ANTHROPIC_")
                || matches!(name.strip_prefix("CLAUDE_CODE_"), Some(
                    "USE_BEDROCK" | "USE_VERTEX" | "USE_FOUNDRY" | "USE_MANTLE" | "USE_ANTHROPIC_AWS" | "USE_ANTHROPIC_GOOGLE_CLOUD"
                    | "SUBAGENT_MODEL" | "SUBAGENT_MODEL_FORCE"
                ))
        }
        // OPENAI_API_KEY stays: a signed-in Codex does not use it, but the user's projects may.
        AgentKind::Codex => matches!(
            name.as_str(),
            "OPENAI_BASE_URL" | "CODEX_API_KEY" | "CODEX_ACCESS_TOKEN" | "CODEX_REFRESH_TOKEN_URL_OVERRIDE"
            | "CODEX_REVOKE_TOKEN_URL_OVERRIDE" | "CODEX_APP_SERVER_LOGIN_CLIENT_ID"
        ),
        // Keys stay: they are one of its ways to sign in.
        AgentKind::OpenCode => matches!(name.as_str(), "ANTHROPIC_BASE_URL" | "OPENAI_BASE_URL"),
        // Read in its source, github.com/xai-org/grok-build. GROK_HOME stays: it only says where its folder is.
        AgentKind::Grok => {
            name == "XAI_API_KEY"
                || ["AUTH", "OIDC_", "OAUTH2_", "WS_", "MODELS_", "CONFIG"].iter().any(|start| name.strip_prefix("GROK_").is_some_and(|rest| rest.starts_with(start)))
                || matches!(name.strip_prefix("GROK_"), Some(
                    "CLI_CHAT_PROXY_BASE_URL" | "XAI_API_BASE_URL" | "DEPLOYMENT_KEY" | "LOCAL_AUTH" | "DEFAULT_MODEL" | "MANAGED_CONFIG_URL"
                ))
        }
    }
}

/// The names, never the values, of the variables that this agent does not get.
pub fn left_out(kind: AgentKind) -> Vec<String> {
    let mut names: Vec<_> = std::env::vars_os().filter_map(|(name, _)| name.into_string().ok()).filter(|n| redirects(kind, n)).collect();
    names.sort();
    names
}

/// Gives an agent's program the sign-in that the user chose. The PC's settings stay as they are.
pub fn use_account(command: &mut Command, kind: AgentKind, home: Option<&Path>, keeps_variables: bool) {
    if !keeps_variables {
        for name in left_out(kind) {
            command.env_remove(name);
        }
    }
    let Some(home) = home else { return };
    // OpenCode's documents do not name its variable, but it follows the usual one for a data folder.
    let name = match kind {
        AgentKind::Claude => "CLAUDE_CONFIG_DIR",
        AgentKind::Codex => "CODEX_HOME",
        AgentKind::OpenCode => "XDG_DATA_HOME",
        AgentKind::Grok => "GROK_HOME",
    };
    command.env(name, home);
    if kind == AgentKind::Claude {
        // The PC's own token would be used instead of the sign-in in this folder.
        command.env_remove("CLAUDE_CODE_OAUTH_TOKEN");
    }
}

pub trait Adapter: Send {
    fn command(&self) -> Command;
    /// What to say as soon as the program runs.
    fn start(&mut self);
    fn line(&mut self, line: &str) -> Vec<Event>;
    fn send(&mut self, prompt: &Prompt);
    /// Gives the agent one more message while it works, to read before its next step. Only one can be on its way.
    /// Returns false if this agent cannot do that. Otherwise it says with [`Event::Taken`] or [`Event::NotTaken`]
    /// what became of it, unless the turn fails or is stopped.
    #[must_use]
    fn add(&mut self, _id: &str, _prompt: &Prompt) -> bool {
        false
    }
    /// Returns false if the change needs the program to be started again.
    #[must_use]
    fn change(&mut self, settings: &Settings) -> bool;
    fn answer(&mut self, id: &str, answer: &Answer);
    /// Ask the agent to stop its turn. It answers with [`Event::TurnEnded`].
    fn stop(&mut self);
    /// Whether every question for a permission is answered with no, before anybody sees it.
    fn only_talks(&self) -> bool {
        false
    }
    /// Whether something would be lost if the program ended between two turns, beside what it keeps itself: work that goes on in
    /// the background, a time at which it wakes up, or what the user allowed for this chat.
    fn must_stay(&self) -> bool {
        true
    }
    /// Lines waiting to be written to the program.
    fn outgoing(&mut self) -> Vec<String>;
}

/// What to keep of a command's output, if it said anything.
pub(crate) fn output(item: &str, said: &str) -> Option<Event> {
    let text = crate::said::readable(said);
    (!text.is_empty()).then(|| Event::Output { item: item.to_owned(), text })
}

/// Something of a helper, below the step of the agent that started it.
pub(crate) fn within(step: &str, event: Event) -> Event {
    Event::Within { step: step.to_owned(), event: Box::new(event) }
}

pub fn first_line(text: &str, limit: usize) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    match line.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_sends_an_agent_elsewhere_is_left_out() {
        let kept = ["PATH", "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN", "OPENAI_API_KEY", "GOOGLE_CLOUD_PROJECT", "HTTPS_PROXY"];
        for name in ["ANTHROPIC_BASE_URL", "anthropic_auth_token", "ANTHROPIC_API_KEY", "ANTHROPIC_DEFAULT_HAIKU_MODEL", "CLAUDE_CODE_USE_BEDROCK"] {
            assert!(redirects(AgentKind::Claude, name), "{name}");
        }
        for name in ["OPENAI_BASE_URL", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN"] {
            assert!(redirects(AgentKind::Codex, name), "{name}");
        }
        assert!(redirects(AgentKind::OpenCode, "ANTHROPIC_BASE_URL") && !redirects(AgentKind::OpenCode, "ANTHROPIC_API_KEY"));
        for name in ["XAI_API_KEY", "GROK_AUTH_PATH", "GROK_CONFIG", "GROK_OIDC_ISSUER", "GROK_CLI_CHAT_PROXY_BASE_URL"] {
            assert!(redirects(AgentKind::Grok, name), "{name}");
        }
        assert!(!redirects(AgentKind::Grok, "GROK_HOME"));
        for kind in AgentKind::ALL {
            assert!(kept.iter().all(|name| !redirects(kind, name)));
        }
    }
}
