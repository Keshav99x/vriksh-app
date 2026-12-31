//! Ends agents that nobody uses, and only when that costs nothing.
//!
//! Each agent holds 80 to 500 MB of memory, with its helper programs. One that starts again reads the whole conversation. While
//! the provider still has it ready, that is cheap, and it is as cheap for an agent that was started again as for one that
//! stayed (measured, see docs/decisions.md). So an agent is ended only when that time is over for both.

use super::*;

/// Anthropic keeps a conversation ready for an hour after its last use, on a plan. With an API key it is 5 minutes.
/// https://code.claude.com/docs/en/prompt-caching. OpenAI names no end for Codex, so it gets the same hour.
pub const REST_AFTER: Duration = Duration::from_secs(65 * 60);
/// Claude Code does the same in a terminal from this size on, about 54 minutes after the last message and by default, but not for
/// programs like Vriksh. https://claude.com/changelog/claude-code-idle-compaction
pub const LONG: u64 = 200_000;
/// So long after the last use a long chat is shortened. The model still has it ready then, so reading it once more costs a tenth.
/// Later it would cost all of it, and nothing would be saved.
const SHORTEN: std::ops::Range<Duration> = Duration::from_secs(51 * 60)..Duration::from_secs(57 * 60);
/// Vriksh tells its own rules again after that. This is for what was only said.
const ASK: &str = "/compact Keep every rule, decision, open task and open question of the user, and the names of the files that matter.";

/// An agent that got no message since it started was only looked at.
const LOOKED_AT: Duration = Duration::from_secs(10 * 60);

/// When an agent was last used.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Used {
    at: Instant,
    /// When it first answered since it was started. Its own helper programs run by then, and what starts later is work.
    answered: Option<SystemTime>,
    /// When the model last read this chat.
    read: Instant,
    /// When it was last looked whether something of it still runs.
    looked: Option<Instant>,
}

impl Default for Used {
    fn default() -> Self {
        Self { at: Instant::now(), answered: None, read: Instant::now(), looked: None }
    }
}

impl Used {
    pub fn now(&mut self) {
        self.at = Instant::now();
    }
    pub fn started(&mut self) {
        *self = Self::default();
    }
    pub fn answers(&mut self) {
        self.now();
        self.read = self.at;
        // Its first word may come with its first step.
        self.answered.get_or_insert_with(|| SystemTime::now() - Duration::from_millis(300));
    }
}

impl Tab {
    /// The next check looks at its programs at once. For tests.
    pub fn look_again(&mut self) {
        self.used.looked = None;
    }

    /// Whether the agent has something that only its program knows, and how many programs that it started still run.
    pub fn still_has(&self) -> (bool, Option<usize>) {
        let Some(session) = &self.session else { return (false, Some(0)) };
        (session.with(|agent| agent.must_stay()), self.used.answered.and_then(|then| session.since(then)))
    }

    /// Nothing is going on, and nothing waits.
    fn is_quiet(&self) -> bool {
        let asks = !self.asks.is_empty() || !self.own_asks.is_empty() || self.waiting.is_some() || self.helper.is_some();
        let waits = self.shortens.is_some() || !self.queue.is_empty() || self.goes_on_at.is_some() || self.begun.is_some() || self.unwritten.is_some();
        !(self.busy || self.signing_in || self.stopping.is_some() || asks || waits)
    }

    /// Lets Claude Code shorten a long chat that was quiet for almost an hour. When the user comes back later than that, their next
    /// message is cheaper: the model reads a short text anew and not the whole chat.
    pub fn shorten(&mut self, from: u64, when: Option<std::ops::Range<Duration>>) {
        let long = self.size.filter(|size| *size >= from);
        let fits = self.chat.agent == AgentKind::Claude && self.side.is_none() && !self.in_job && self.used.answered.is_some();
        // It may be at work in the background, which can wake it at any time.
        if !fits || long.is_none() || !self.is_quiet() || !when.unwrap_or(SHORTEN).contains(&self.used.read.elapsed()) {
            return;
        }
        let Some(session) = self.session.as_ref().filter(|session| !session.with(|agent| agent.must_stay())) else { return };
        session.with(|agent| agent.send(&Prompt { before: String::new(), text: ASK.into(), images: Vec::new() }));
        self.shortens = long;
        // Once is enough, also when it fails.
        self.size = None;
    }

    /// Its turn is over. Nothing of it was shown so far.
    pub(super) fn was_shortened(&mut self, store: &Store, before: u64) {
        // Until the user writes again, once is enough.
        if self.size.take().is_none_or(|now| now >= before) {
            return;
        }
        // Claude Code counts only the conversation here. What the next message really reads is known when it was sent.
        self.shorter = Some((before, None));
        self.note(store, format!("This long chat was quiet for almost an hour, so Claude Code shortened what it reads again with your next message, which was about {} tokens. All of it stays here to read, and your rules and decisions are told again.", thousands(before)));
    }

    /// The first message after that was answered.
    pub(super) fn tell_what_it_saved(&mut self, store: &Store) {
        let Some((before, Some(now))) = self.shorter else { return };
        self.shorter = None;
        if now < before {
            self.note(store, format!("Because this chat was shortened, your message read about {} tokens and not {}.", thousands(now), thousands(before)));
        }
    }

    /// Ends the agent if it was not used for so long and nothing is lost by that. Returns whether it did.
    pub fn rest(&mut self, after: Duration) -> bool {
        if self.session.is_none() {
            return false;
        }
        if !self.is_quiet() {
            self.used.now();
            return false;
        }
        // The others were not measured. Agents of a job belong together.
        if !matches!(self.chat.agent, AgentKind::Claude | AgentKind::Codex) || self.in_job {
            return false;
        }
        // Without its conversation it could not go on.
        if self.started() && self.chat.conversation.is_none() {
            return false;
        }
        let unused = self.used.at.elapsed();
        let long_ago = match (self.used.answered, self.messages.last()) {
            (Some(_), _) => unused >= after,
            (None, None) => unused >= LOOKED_AT,
            (None, Some(last)) => unused >= LOOKED_AT && u64::try_from(now_seconds() - last.at).unwrap_or(0) >= after.as_secs(),
        };
        if !long_ago || self.used.looked.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return false;
        }
        self.used.looked = Some(Instant::now());
        let (keeps, runs) = self.still_has();
        // If it cannot be known, it stays.
        if keeps || self.used.answered.is_some() && runs != Some(0) {
            return false;
        }
        self.disconnect();
        self.rests = true;
        true
    }
}

fn thousands(tokens: u64) -> String {
    match tokens.div_ceil(1000) {
        few @ 0..1000 => format!("{few},000"),
        many => format!("{},{:03},000", many / 1000, many % 1000),
    }
}
