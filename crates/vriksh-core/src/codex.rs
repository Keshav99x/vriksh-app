//! Codex, run as `codex app-server` with JSON-RPC messages as lines both ways.
//!
//! Each account has its own `CODEX_HOME` folder, where Codex keeps its sign-in. This only names
//! the folder: it never reads what is inside, and never moves a chat to another account by itself.

use crate::agent::*;
use crate::claude::{array, strings, text, HELPER};
use crate::link::{PATIENCE, SERVER, TOKEN_VARIABLE};
use crate::skills::Kept;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::process::Command;

pub const MODES: &[Mode] = &[
    mode("ask-first", LEVELS[0], "Asks before changing files, going outside the project or online"),
    mode("ask", LEVELS[1], "Changes files in the project without asking, asks before going outside it or online"),
    no_checks("full-access"),
    mode("read-only", "Read only", "Looks at files, asks before anything else. Gets no added tools"),
    mode("auto", "Auto review", "Changes files in the project without asking, and Codex reviews most other requests itself"),
];

enum Request {
    Initialize,
    Account,
    Models(Vec<Model>),
    Skills,
    Limits,
    Login(u64),
    Logout,
    /// What Vriksh says first is in the conversation, and this comes next.
    Told(String, Box<Prompt>),
    /// Whether the conversation is new.
    Thread(bool),
    Turn,
    /// One more message for the running turn, by our name for it.
    Add(String),
    Other,
}

enum Asked {
    Command,
    File,
    Access(Value),
    Questions,
    Tool,
}

pub struct Codex {
    launch: Launch,
    /// Codex settings for this run only, as `key=value`.
    config: Vec<String>,
    out: Vec<String>,
    next: u64,
    requests: HashMap<u64, Request>,
    asks: HashMap<String, (Value, Asked)>,
    /// The user allowed something for this chat, which only this program knows.
    keeps: bool,
    thread: Option<String>,
    turn: Option<String>,
    /// Prompts sent before the conversation was open.
    waiting: Vec<Prompt>,
    /// A message for the running turn, before Codex had named it.
    early: Option<(String, Prompt)>,
    limit_told: bool,
    /// The user pressed Stop before Codex had named the turn.
    stop_soon: bool,
    /// Only the account is looked at. No conversation is opened.
    only_account: bool,
    defer_thread: bool,
    /// Codex's name for the sign-in that waits for the user's browser.
    login: Option<String>,
    /// Counts the sign-ins, so that only the latest one counts.
    logins: u64,
    /// The model Codex uses when none is chosen.
    usual: Option<String>,
    /// The conversations of its helpers, and the step that started each.
    helpers: HashMap<String, String>,
    /// What helpers did before Codex told which step they belong to.
    unplaced: Vec<(String, Event)>,
    /// All tokens of the conversation so far. Unknown at first in one that goes on.
    counted: Option<Tokens>,
}

/// What the user reads when Codex's own words are only about web requests.
const NOT_SIGNED_IN: &str = "Codex could not use this account. Its sign-in is missing or has expired.";

/// Codex was refused by its own service, because of the account.
fn refused(message: &str) -> bool {
    message.contains("401 Unauthorized") && ["api.openai.com", "chatgpt.com"].iter().any(|host| message.contains(host))
}

impl Codex {
    pub fn new(launch: Launch) -> Self {
        let counted = launch.resume.is_none().then(Tokens::default);
        Self {
            counted,
            launch,
            keeps: false,
            config: Vec::new(),
            out: Vec::new(),
            next: 0,
            requests: HashMap::new(),
            asks: HashMap::new(),
            thread: None,
            turn: None,
            waiting: Vec::new(),
            early: None,
            limit_told: false,
            stop_soon: false,
            only_account: false,
            defer_thread: false,
            login: None,
            logins: 0,
            usual: None,
            helpers: HashMap::new(),
            unplaced: Vec::new(),
        }
    }

    /// Overrides one of the user's Codex settings for this run. Their settings file is not touched.
    pub fn config(mut self, setting: &str) -> Self {
        self.config.push(setting.to_owned());
        self
    }

    /// Begin Codex's own sign-in. Its page arrives as [`Event::SignIn`].
    /// An earlier one that still waits is given up.
    pub fn sign_in(&mut self) {
        self.cancel_sign_in();
        self.request("account/login/start", json!({ "type": "chatgpt" }), Request::Login(self.logins));
    }

    pub fn cancel_sign_in(&mut self) {
        self.logins += 1;
        if let Some(id) = self.login.take() {
            self.request("account/login/cancel", json!({ "loginId": id }), Request::Other);
        }
    }

    /// Codex's own sign-out. It ends in [`Event::Account`].
    pub fn sign_out(&mut self) {
        self.cancel_sign_in();
        self.request("account/logout", Value::Null, Request::Logout);
    }

    pub fn read_account(&mut self) {
        self.request("account/read", json!({}), Request::Account);
    }

    /// For looking at the account and signing in, without a project.
    pub fn only_account(mut self) -> Self {
        self.only_account = true;
        self
    }

    pub fn defer_thread(mut self) -> Self {
        self.defer_thread = true;
        self
    }

    pub fn read_limits(&mut self) {
        self.request("account/rateLimits/read", Value::Null, Request::Limits);
    }

    fn request(&mut self, method: &str, params: Value, kind: Request) {
        self.next += 1;
        self.requests.insert(self.next, kind);
        let mut message = json!({ "id": self.next, "method": method });
        if !params.is_null() {
            message["params"] = params;
        }
        self.out.push(message.to_string());
    }

    /// One beside another chat cannot change anything, so it need not ask either.
    fn policy(&self) -> (&'static str, &'static str, &'static str) {
        if self.launch.side || self.launch.only_talks { ("never", "user", "read-only") } else { policy(&self.launch.settings.mode) }
    }

    fn open_thread(&mut self) {
        let (approval, reviewer, sandbox) = self.policy();
        let mut params = json!({
            "cwd": self.launch.project,
            "approvalPolicy": approval,
            "approvalsReviewer": reviewer,
            "sandbox": sandbox,
        });
        if let Some(model) = &self.launch.settings.model {
            params["model"] = model.as_str().into();
        }
        if !self.launch.brief.is_empty() {
            params["developerInstructions"] = self.launch.brief.as_str().into();
        }
        let method = match &self.launch.resume {
            Some(id) => {
                params["threadId"] = id.as_str().into();
                params["excludeTurns"] = true.into();
                "thread/resume"
            }
            None => "thread/start",
        };
        self.request(method, params, Request::Thread(self.launch.resume.is_none()));
    }

    /// What Vriksh says first goes into the conversation by itself. So the chat in the user's Codex account begins with
    /// their own words, and is named after them. The agent sees both, one after the other.
    fn tell(&mut self, thread: &str, prompt: Prompt) {
        if prompt.before.is_empty() {
            return self.start_turn(thread, &prompt);
        }
        let item = json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": prompt.before }] });
        self.request("thread/inject_items", json!({ "threadId": thread, "items": [item] }), Request::Told(thread.to_owned(), Box::new(prompt)));
    }

    fn start_turn(&mut self, thread: &str, prompt: &Prompt) {
        let (approval, reviewer, sandbox) = self.policy();
        let sandbox = match sandbox {
            "read-only" => json!({ "type": "readOnly" }),
            "danger-full-access" => json!({ "type": "dangerFullAccess" }),
            _ => json!({ "type": "workspaceWrite" }),
        };
        let mut params = json!({
            "threadId": thread,
            "input": input(prompt),
            "approvalPolicy": approval,
            "approvalsReviewer": reviewer,
            "sandboxPolicy": sandbox,
        });
        // Codex would go on with the model of the turn before.
        if let Some(model) = self.launch.settings.model.as_ref().or(self.usual.as_ref()) {
            params["model"] = model.as_str().into();
        }
        if let Some(effort) = &self.launch.settings.effort {
            params["effort"] = effort.as_str().into();
        }
        self.limit_told = false;
        self.request("turn/start", params, Request::Turn);
    }

    fn response(&mut self, kind: Request, result: &Value) -> Vec<Event> {
        match kind {
            Request::Initialize => {
                self.out.push(json!({ "method": "initialized" }).to_string());
                self.request("account/read", json!({}), Request::Account);
                self.request("model/list", json!({}), Request::Models(Vec::new()));
                if self.only_account {
                    return Vec::new();
                }
                if !self.launch.skills.is_empty() {
                    let roots: Vec<_> = self.launch.skills.iter().map(Kept::root).collect();
                    self.request("skills/extraRoots/set", json!({ "extraRoots": roots }), Request::Other);
                }
                let skills = json!({ "cwds": [self.launch.project] });
                self.request("skills/list", skills, Request::Skills);
                if !self.defer_thread || !self.waiting.is_empty() {
                    self.open_thread();
                }
                Vec::new()
            }
            Request::Account => {
                let account = &result["account"];
                let signed_in = !account.is_null() || result["requiresOpenaiAuth"] == false;
                if account["type"] == "chatgpt" {
                    self.read_limits();
                }
                let label = match account["email"].as_str() {
                    Some(email) => format!("{email} ({})", text(account, "planType")),
                    None => text(account, "type"),
                };
                vec![Event::Account { signed_in, label }]
            }
            Request::Models(mut models) => {
                models.extend(array(&result["data"]).iter().filter(|m| m["hidden"] != true).map(model));
                match result["nextCursor"].as_str() {
                    Some(cursor) => {
                        let params = json!({ "cursor": cursor });
                        self.request("model/list", params, Request::Models(models));
                        Vec::new()
                    }
                    None => vec![Event::Models(models)],
                }
            }
            Request::Skills => {
                let skills = array(&result["data"])
                    .iter()
                    .flat_map(|folder| array(&folder["skills"]))
                    .filter(|skill| skill["enabled"] != false)
                    .map(|skill| Skill {
                        name: text(skill, "name"),
                        description: text(skill, "description"),
                    });
                vec![Event::Skills(skills.collect())]
            }
            Request::Limits => vec![Event::Usage(usage(&result["rateLimits"]))],
            Request::Login(number) => {
                let id = text(result, "loginId");
                if number != self.logins {
                    // The user cancelled, or tried again, before Codex had answered.
                    self.request("account/login/cancel", json!({ "loginId": id }), Request::Other);
                    return Vec::new();
                }
                match result["authUrl"].as_str() {
                    Some(url) => {
                        self.login = Some(id);
                        vec![Event::SignIn { url: url.to_owned() }]
                    }
                    None => vec![Event::AccountProblem { message: "Codex gave no page to sign in on.".into() }],
                }
            }
            Request::Logout => {
                self.read_account();
                Vec::new()
            }
            Request::Thread(new) => {
                let id = text(&result["thread"], "id");
                let model = text(result, "model");
                self.thread = Some(id.clone());
                for prompt in std::mem::take(&mut self.waiting) {
                    self.tell(&id, prompt);
                }
                let mut events = vec![Event::Conversation { id }];
                if !model.is_empty() {
                    // An old conversation goes on with its own model.
                    if new && self.launch.settings.model.is_none() {
                        self.usual = Some(model.clone());
                        events.push(Event::UsualModel { id: model.clone() });
                    }
                    events.push(Event::Using { model });
                }
                if let Some(effort) = result["reasoningEffort"].as_str().filter(|_| self.launch.settings.effort.is_none()) {
                    events.push(Event::UsualEffort { id: effort.to_owned() });
                }
                events
            }
            Request::Told(thread, prompt) => {
                self.start_turn(&thread, &prompt);
                Vec::new()
            }
            Request::Turn => {
                self.turn_started(text(&result["turn"], "id"));
                Vec::new()
            }
            Request::Add(id) => vec![Event::Taken { id }],
            Request::Other => Vec::new(),
        }
    }

    fn failed(&mut self, kind: Request, error: &Value) -> Vec<Event> {
        let message = text(error, "message");
        match kind {
            // A version that does not know this gets all of it in one message.
            Request::Told(thread, prompt) => {
                let whole = Prompt { text: prompt.whole(), before: String::new(), images: prompt.images };
                self.start_turn(&thread, &whole);
                Vec::new()
            }
            // Something this version of Codex cannot tell us is no reason to stop.
            Request::Skills | Request::Limits | Request::Other => Vec::new(),
            Request::Thread(_) | Request::Turn => {
                self.waiting.clear();
                self.stop_soon = false;
                self.early = None;
                vec![Event::TurnEnded { outcome: Outcome::Failed, message }]
            }
            // The turn was over already, or it is one that takes no messages, such as a review.
            Request::Add(id) => vec![Event::NotTaken { id }],
            Request::Login(number) if number != self.logins => Vec::new(),
            Request::Login(_) => vec![Event::AccountProblem { message: format!("The sign-in could not be started. {message}") }],
            Request::Logout => vec![Event::AccountProblem { message: format!("Codex could not sign out. {message}") }],
            _ => vec![Event::Warning(message)],
        }
    }

    fn turn_started(&mut self, id: String) {
        self.turn = Some(id);
        if std::mem::take(&mut self.stop_soon) {
            self.stop();
        }
        if let Some((id, prompt)) = self.early.take() {
            self.add_to_turn(id, &prompt);
        }
    }

    fn add_to_turn(&mut self, id: String, prompt: &Prompt) {
        let params = json!({ "threadId": self.thread, "expectedTurnId": self.turn, "input": input(prompt) });
        self.request("turn/steer", params, Request::Add(id));
    }

    fn asked(&mut self, id: &Value, method: &str, params: &Value) -> Vec<Event> {
        let reason = text(params, "reason");
        let permission = |title: &str, detail: String, can_remember| Ask::Permission {
            title: title.to_owned(),
            detail,
            reason: reason.clone(),
            can_remember,
        };
        let (kind, ask) = match method {
            "item/commandExecution/requestApproval" => {
                let host = text(&params["networkApprovalContext"], "host");
                let ask = if host.is_empty() {
                    permission("Run a command", text(params, "command"), true)
                } else {
                    permission("Go online", host, true)
                };
                (Asked::Command, ask)
            }
            "item/fileChange/requestApproval" => {
                (Asked::File, permission("Change files", text(params, "grantRoot"), true))
            }
            "item/permissions/requestApproval" => {
                let wanted = params["permissions"].clone();
                let ask = permission("Get more access", wanted.to_string(), true);
                (Asked::Access(wanted), ask)
            }
            "item/tool/requestUserInput" => {
                let questions = array(&params["questions"]).iter().map(|question| Question {
                    id: text(question, "id"),
                    header: text(question, "header"),
                    text: text(question, "question"),
                    options: array(&question["options"])
                        .iter()
                        .map(|option| (text(option, "label"), text(option, "description")))
                        .collect(),
                    several: false,
                });
                (Asked::Questions, Ask::Questions(questions.collect()))
            }
            // A connected tool asks for a plain yes. One that wants a form filled in is declined.
            "mcpServer/elicitation/request"
                if params["requestedSchema"]["properties"].as_object().is_some_and(Map::is_empty) =>
            {
                let detail = text(params, "message");
                (Asked::Tool, permission(&text(params, "serverName"), detail, false))
            }
            "mcpServer/elicitation/request" => {
                let answer = json!({ "id": id, "result": { "action": "decline", "content": null } });
                self.out.push(answer.to_string());
                let server = text(params, "serverName");
                return vec![Event::Warning(format!(
                    "{server} asked for details that Vriksh cannot show yet, so it was declined."
                ))];
            }
            _ => {
                let error = json!({ "code": -32601, "message": "Not supported by Vriksh" });
                self.out.push(json!({ "id": id, "error": error }).to_string());
                return Vec::new();
            }
        };
        let key = id.to_string();
        self.asks.insert(key.clone(), (id.clone(), kind));
        vec![Event::Ask { id: key, ask }]
    }

    fn notified(&mut self, method: &str, params: &Value) -> Vec<Event> {
        let item = || text(params, "itemId");
        let delta = || text(params, "delta");
        // Helpers that Codex starts have conversations of their own.
        if let Some(thread) = params["threadId"].as_str().filter(|thread| self.thread.as_deref().is_some_and(|ours| ours != *thread)) {
            return self.helped(thread, method, params);
        }
        match method {
            "turn/started" => {
                self.turn_started(text(&params["turn"], "id"));
                Vec::new()
            }
            "item/agentMessage/delta" => vec![Event::Text { item: item(), delta: delta() }],
            "item/reasoning/summaryTextDelta" => {
                vec![Event::Thinking { item: item(), delta: delta() }]
            }
            "turn/plan/updated" => vec![Event::Plan(array(&params["plan"]).iter().map(|p| point(text(p, "step"), &text(p, "status"))).collect())],
            // Older versions tell it in a message of its own.
            "item/completed" if params["item"]["type"] == "contextCompaction" => vec![Event::Shortened],
            "thread/compacted" => vec![Event::Shortened],
            "item/started" | "item/completed" => {
                let mut events = show(&params["item"], method == "item/completed");
                let started = started_by(&params["item"]);
                let step = text(&params["item"], "id");
                self.helpers.extend(started.into_iter().map(|helper| (helper, step.clone())));
                events.extend(self.placed());
                events
            }
            "item/commandExecution/outputDelta" => vec![Event::Saying { item: item(), text: delta(), all: false }],
            "account/rateLimits/updated" => vec![Event::Usage(usage(&params["rateLimits"]))],
            "thread/tokenUsage/updated" => self.tokens(&params["tokenUsage"]),
            "account/updated" => {
                self.request("account/read", json!({}), Request::Account);
                Vec::new()
            }
            "account/login/completed" => {
                if params["success"] == true {
                    self.login = None;
                    self.read_account();
                    return Vec::new();
                }
                // One that was cancelled ends here too, and is no news.
                let ours = self.login.is_some() && (params["loginId"].is_null() || params["loginId"].as_str() == self.login.as_deref());
                if !ours {
                    return Vec::new();
                }
                self.login = None;
                vec![Event::AccountProblem { message: format!("The sign-in did not finish. {}", text(params, "error")) }]
            }
            "serverRequest/resolved" => {
                let id = params["requestId"].to_string();
                match self.asks.remove(&id) {
                    Some(_) => vec![Event::AskWithdrawn { id }],
                    None => Vec::new(),
                }
            }
            "error" if params["willRetry"] != true || refused(&text(&params["error"], "message")) => self.trouble(&params["error"]),
            "error" => vec![Event::Waiting(text(&params["error"], "message"))],
            "warning" | "configWarning" => {
                let said = text(params, if method == "warning" { "message" } else { "summary" });
                if refused(&said) {
                    vec![Event::SignInNeeded { message: NOT_SIGNED_IN.into() }]
                } else if said.starts_with("Falling back from WebSockets to HTTPS") {
                    // It goes on working, only over another kind of connection.
                    Vec::new()
                } else {
                    vec![Event::Warning(said)]
                }
            }
            "turn/completed" => {
                self.turn = None;
                self.stop_soon = false;
                let turn = &params["turn"];
                let mut events = self.trouble(&turn["error"]);
                let outcome = match turn["status"].as_str() {
                    Some("completed") => Outcome::Finished,
                    Some("interrupted") => Outcome::Stopped,
                    _ => Outcome::Failed,
                };
                events.push(Event::TurnEnded { outcome, message: text(&turn["error"], "message") });
                events.extend(self.early.take().map(|(id, _)| Event::NotTaken { id }));
                events
            }
            _ => Vec::new(),
        }
    }

    /// Something in the conversation of a helper. A helper of a helper is shown with the first one.
    fn helped(&mut self, thread: &str, method: &str, params: &Value) -> Vec<Event> {
        let item = &params["item"];
        let done = match method {
            "item/started" => false,
            "item/completed" => true,
            _ => return if self.helpers.contains_key(thread) { vec![Event::Alive] } else { Vec::new() },
        };
        let shown = show(item, done).into_iter().filter(|event| matches!(event, Event::Tool { .. } | Event::Message { .. }));
        self.unplaced.extend(shown.map(|event| (thread.to_owned(), event)));
        if let Some(step) = self.helpers.get(thread).cloned() {
            self.helpers.extend(started_by(item).into_iter().map(|helper| (helper, step.clone())));
        }
        self.placed()
    }

    /// What can be shown now below the step that it belongs to.
    fn placed(&mut self) -> Vec<Event> {
        const MOST: usize = 200;
        let (known, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.unplaced).into_iter().partition(|(thread, _)| self.helpers.contains_key(thread));
        rest.drain(..rest.len().saturating_sub(MOST));
        self.unplaced = rest;
        known.into_iter().map(|(thread, event)| within(&self.helpers[&thread], event)).collect()
    }

    /// Errors that need the user to do something. The rest are told when the turn ends.
    /// The same total can come twice, so only what came to it counts.
    fn tokens(&mut self, told: &Value) -> Vec<Event> {
        let read = |told: &Value| {
            let [all, again, written] = ["inputTokens", "cachedInputTokens", "outputTokens"].map(|name| told[name].as_u64().unwrap_or(0));
            Tokens { fresh: all.saturating_sub(again), again, written, partly: false }
        };
        let last = read(&told["last"]);
        let size = (last.fresh + last.again > 0).then(|| Event::Size(last.all()));
        let total = read(&told["total"]);
        let used = match self.counted.replace(total) {
            Some(before) => total.since(before),
            None if self.turn.is_some() => read(&told["last"]),
            // It only tells what was used before.
            None => return size.into_iter().collect(),
        };
        (used.all() > 0).then_some(Event::Tokens(used)).into_iter().chain(size).collect()
    }

    fn trouble(&mut self, error: &Value) -> Vec<Event> {
        let message = text(error, "message");
        if refused(&message) {
            return vec![Event::SignInNeeded { message: NOT_SIGNED_IN.into() }];
        }
        match error["codexErrorInfo"].as_str() {
            Some("usageLimitExceeded" | "rateLimitExceeded") if !self.limit_told => {
                self.limit_told = true;
                vec![Event::LimitReached { message, resets_at: None }]
            }
            Some("unauthorized") => vec![Event::SignInNeeded { message }],
            _ => Vec::new(),
        }
    }
}

impl Adapter for Codex {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.launch.program);
        use_account(&mut command, AgentKind::Codex, self.launch.account_home.as_deref(), self.launch.keeps_variables);
        command.arg("app-server").current_dir(&self.launch.project);
        for setting in &self.config {
            command.args(["-c", setting]);
        }
        if let Some(link) = &self.launch.link {
            for setting in [
                format!("url={:?}", link.url),
                format!("bearer_token_env_var={TOKEN_VARIABLE:?}"),
                format!("tool_timeout_sec={}", PATIENCE.as_secs()),
                // The app asks the user itself, so Codex need not ask as well.
                "default_tools_approval_mode=\"approve\"".to_owned(),
            ] {
                command.args(["-c", &format!("mcp_servers.{SERVER}.{setting}")]);
            }
            command.env(TOKEN_VARIABLE, &link.token);
        }
        command
    }

    fn start(&mut self) {
        let client = json!({
            "name": "vriksh", "title": "Vriksh", "version": env!("CARGO_PKG_VERSION"),
        });
        self.request("initialize", json!({ "clientInfo": client }), Request::Initialize);
    }

    fn line(&mut self, line: &str) -> Vec<Event> {
        let Ok(message) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        match (message["method"].as_str(), message.get("id")) {
            (Some(method), Some(id)) => self.asked(id, method, &message["params"]),
            (Some(method), None) => self.notified(method, &message["params"]),
            (None, Some(id)) => {
                let Some(kind) = id.as_u64().and_then(|id| self.requests.remove(&id)) else {
                    return Vec::new();
                };
                match message.get("error") {
                    Some(error) => self.failed(kind, error),
                    None => self.response(kind, &message["result"]),
                }
            }
            (None, None) => Vec::new(),
        }
    }

    fn send(&mut self, prompt: &Prompt) {
        if self.only_account {
            return;
        }
        self.stop_soon = false;
        match self.thread.clone() {
            Some(thread) => self.tell(&thread, prompt.clone()),
            None => {
                // The first try failed, for example because nobody was signed in yet.
                let opening = self
                    .requests
                    .values()
                    .any(|kind| matches!(kind, Request::Thread(_) | Request::Initialize));
                self.waiting.push(prompt.clone());
                if !opening {
                    self.open_thread();
                }
            }
        }
    }

    fn add(&mut self, id: &str, prompt: &Prompt) -> bool {
        if self.only_account {
            return false;
        }
        if self.turn.is_some() {
            self.add_to_turn(id.to_owned(), prompt);
        } else {
            self.early = Some((id.to_owned(), prompt.clone()));
        }
        true
    }

    fn change(&mut self, settings: &Settings) -> bool {
        let old = std::mem::replace(&mut self.launch.settings, settings.clone());
        old.model.is_none() || settings.model.is_some() || self.usual.is_some()
    }

    fn answer(&mut self, id: &str, answer: &Answer) {
        let Some((id, kind)) = self.asks.remove(id) else { return };
        let yes = matches!(answer, Answer::Allow | Answer::AllowForChat);
        let result = match kind {
            Asked::Command | Asked::File => json!({ "decision": match answer {
                Answer::Allow => "accept",
                Answer::AllowForChat => "acceptForSession",
                _ => "decline",
            }}),
            Asked::Access(wanted) => json!({
                "permissions": if yes { granted(&wanted) } else { json!({}) },
                "scope": if *answer == Answer::AllowForChat { "session" } else { "turn" },
            }),
            Asked::Tool if yes => json!({ "action": "accept", "content": {} }),
            Asked::Tool => json!({ "action": "decline", "content": null }),
            Asked::Questions => {
                let mut answers = Map::new();
                if let Answer::Answers(given) = answer {
                    for (question, chosen) in given {
                        answers.insert(question.clone(), json!({ "answers": chosen }));
                    }
                }
                json!({ "answers": answers })
            }
        };
        self.keeps |= *answer == Answer::AllowForChat;
        self.out.push(json!({ "id": id, "result": result }).to_string());
    }

    /// A command that goes on in the background is seen as a program of its own.
    fn must_stay(&self) -> bool {
        self.keeps
    }

    fn stop(&mut self) {
        match (self.thread.clone(), self.turn.clone()) {
            (Some(thread), Some(turn)) => {
                let params = json!({ "threadId": thread, "turnId": turn });
                self.request("turn/interrupt", params, Request::Other);
            }
            _ => {
                self.waiting.clear();
                self.early = None;
                self.stop_soon = true;
            }
        }
    }

    fn only_talks(&self) -> bool {
        self.launch.only_talks
    }

    fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }
}

/// The user's words and pictures, as Codex wants them.
fn input(prompt: &Prompt) -> Vec<Value> {
    let mut input = vec![json!({ "type": "text", "text": prompt.text })];
    input.extend(prompt.images.iter().map(|path| json!({ "type": "localImage", "path": path })));
    input
}

/// When Codex asks, who answers, and what it can reach on its own.
fn policy(mode: &str) -> (&'static str, &'static str, &'static str) {
    match mode {
        "ask-first" | "read-only" => ("on-request", "user", "read-only"),
        "auto" => ("on-request", "auto_review", "workspace-write"),
        "full-access" => ("never", "user", "danger-full-access"),
        _ => ("on-request", "user", "workspace-write"),
    }
}

/// Codex wants back only the kinds of access that are given.
fn granted(wanted: &Value) -> Value {
    let kinds = wanted.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null());
    Value::Object(kinds.map(|(key, value)| (key.clone(), value.clone())).collect())
}

fn model(value: &Value) -> Model {
    Model {
        id: text(value, "model"),
        real: String::new(),
        name: text(value, "displayName"),
        description: text(value, "description"),
        efforts: array(&value["supportedReasoningEfforts"])
            .iter()
            .map(|effort| text(effort, "reasoningEffort"))
            .collect(),
        default_effort: value["defaultReasoningEffort"].as_str().map(str::to_owned),
        is_default: value["isDefault"] == true,
    }
}

fn usage(limits: &Value) -> Vec<Usage> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|key| {
            let window = &limits[key];
            Some(Usage {
                used_percent: window["usedPercent"].as_f64()?,
                resets_at: window["resetsAt"].as_i64(),
                label: match window["windowDurationMins"].as_i64() {
                    Some(10_080) => "Weekly limit".into(),
                    Some(minutes) if minutes >= 1440 => format!("{}-day limit", minutes / 1440),
                    Some(minutes) => format!("{}-hour limit", minutes / 60),
                    None => "Limit".into(),
                },
            })
        })
        .collect()
}

fn show(item: &Value, done: bool) -> Vec<Event> {
    let id = text(item, "id");
    let tool = |title: &str, detail: String| {
        let status = match item["status"].as_str() {
            Some("failed" | "declined") => ToolStatus::Failed,
            _ if done => ToolStatus::Done,
            _ => ToolStatus::Running,
        };
        let failed = status == ToolStatus::Failed;
        let said = if failed { crate::said::readable(&text(item, "aggregatedOutput")) } else { String::new() };
        // Why it failed is worth a look. The end says it, as a rule.
        let from = said.ceil_char_boundary(said.len().saturating_sub(1500));
        let detail = if failed && !said.trim().is_empty() { format!("{detail}\n\n{}", said[from..].trim()) } else { detail };
        vec![Event::Tool { item: id.clone(), title: title.to_owned(), detail, status }]
    };
    match item["type"].as_str() {
        Some("agentMessage") if done => {
            vec![Event::Message { item: id.clone(), text: text(item, "text") }]
        }
        Some("commandExecution") => {
            let mut events = tool("Run a command", text(item, "command"));
            if done && !matches!(item["status"].as_str(), Some("failed" | "declined")) {
                events.extend(output(&id, &text(item, "aggregatedOutput")));
            }
            events
        }
        Some("fileChange") => {
            let changes: Vec<_> = array(&item["changes"])
                .iter()
                .map(|change| format!("{}\n{}", text(change, "path"), text(change, "diff")))
                .collect();
            let title = if changes.len() > 1 { format!("Change {} files", changes.len()) } else { "Change files".into() };
            tool(&title, changes.join("\n"))
        }
        Some("mcpToolCall") => {
            tool(&format!("{}: {}", text(item, "server"), text(item, "tool")), item["arguments"].to_string())
        }
        Some("webSearch") => tool("Search the web", text(item, "query")),
        Some("imageView") => tool("Look at an image", text(item, "path")),
        Some("collabAgentToolCall") => {
            let title = match item["tool"].as_str() {
                Some("wait") => "Wait for helpers",
                Some("sendInput" | "sendMessage" | "followupTask" | "resumeAgent") => "Write to a helper",
                Some("closeAgent" | "interruptAgent") => "Stop a helper",
                Some("listAgents") => "Look at the helpers",
                _ => HELPER,
            };
            tool(title, text(item, "prompt"))
        }
        // Newer versions tell of a helper only that it is there.
        Some("subAgentActivity") if item["kind"] == "started" => tool(HELPER, text(item, "agentPath").trim_start_matches("/root/").to_owned()),
        _ => Vec::new(),
    }
}

/// The conversations of the helpers that this step has started.
fn started_by(item: &Value) -> Vec<String> {
    match item["type"].as_str() {
        Some("collabAgentToolCall") if matches!(item["tool"].as_str(), None | Some("spawnAgent")) => strings(&item["receiverThreadIds"]),
        Some("subAgentActivity") if item["kind"] == "started" => vec![text(item, "agentThreadId")],
        _ => Vec::new(),
    }
}
