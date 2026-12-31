//! The Agent Client Protocol: JSON-RPC messages as lines both ways. What every agent that speaks it has in common.
//! What only one of them does is its [`Maker`], such as the one in `opencode.rs`.

use crate::agent::*;
use crate::claude::{array, text};
use crate::link::SERVER;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::process::Command;

/// What is different from one agent to the next.
pub trait Maker: Default + Send + 'static {
    /// Starts the agent, with what it may do without asking.
    fn command(&self, launch: &Launch) -> Command;

    /// The choices to make in a session, by the ids that the agent gives them and in this order.
    fn choices(&self) -> &'static [&'static str];

    /// What to choose there. Nothing leaves it as the agent has it.
    fn choice(&self, id: &str, settings: &Settings) -> Option<String>;

    /// Whether it must start again to follow another approval mode.
    fn starts_again(&self, old: &str, new: &str) -> bool;

    /// What to tell the user when a turn ends with nothing said.
    fn no_reply(&self) -> &'static str;

    /// Extra words for `session/new` and `session/resume`, in `_meta`. Instructions there are called `rules`.
    fn session(&self, _launch: &Launch) -> Value {
        Value::Null
    }

    /// The id of the choice that holds the efforts.
    fn effort(&self) -> &'static str {
        "effort"
    }

    /// The mode to be in, for an agent that has `session/set_mode` for it.
    fn session_mode(&self, _settings: &Settings) -> Option<&'static str> {
        None
    }

    /// What to say when nobody is signed in, if the agent's own words are of no help.
    fn sign_in(&self) -> Option<&'static str> {
        None
    }

    /// Whether this error means that the account has run out, in words for the user.
    fn limit(&self, _error: &Value, _detail: &str) -> Option<String> {
        None
    }

    /// Whether this answer to a permission request may be given at all.
    fn offers(&self, _option: &Value) -> bool {
        true
    }

    /// Whether it keeps a text for the agent alone out of what it shows.
    fn hides(&self) -> bool {
        false
    }

    /// Whether this is a tool of Vriksh itself, which needs no question.
    fn is_own_tool(&self, _call: &Value) -> bool {
        false
    }

    /// A question of the agent's own that the protocol does not have.
    fn asked(&self, _method: &str, _params: &Value) -> Option<Ask> {
        None
    }

    /// The answer to it. `None` is no answer, because the turn was stopped.
    fn answered(&self, _method: &str, _params: &Value, _answer: Option<&Answer>) -> Value {
        Value::Null
    }
}

enum Request {
    Initialize,
    Session,
    /// A choice of model, effort or plan mode.
    Choice,
    /// Into this mode, before the next prompt.
    Mode(&'static str),
    Prompt,
}

/// What a question was, for the answer to it.
enum Asked {
    Permission(Vec<Value>),
    Own { method: String, params: Value },
}

pub struct Acp<M> {
    maker: M,
    launch: Launch,
    out: Vec<String>,
    next: u64,
    requests: HashMap<u64, Request>,
    asks: HashMap<String, (Value, Asked)>,
    session: Option<String>,
    options: Value,
    /// Choices still to be made, one at a time: the model decides which efforts there are.
    choices: VecDeque<&'static str>,
    /// The mode that the agent is in.
    session_mode: String,
    waiting: VecDeque<Prompt>,
    tools: HashMap<String, (String, String)>,
    /// The step that began or went on last.
    last_step: Option<String>,
    working: bool,
    replied: bool,
    stopping: bool,
    brief_given: bool,
}

impl<M: Maker> Acp<M> {
    pub fn new(launch: Launch) -> Self {
        let brief_given = launch.resume.is_some() || launch.brief.is_empty();
        Self {
            maker: M::default(),
            launch,
            out: Vec::new(),
            next: 0,
            requests: HashMap::new(),
            asks: HashMap::new(),
            session: None,
            options: Value::Null,
            choices: VecDeque::new(),
            session_mode: "default".into(),
            waiting: VecDeque::new(),
            tools: HashMap::new(),
            last_step: None,
            working: false,
            replied: false,
            stopping: false,
            brief_given,
        }
    }

    fn push(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.out.push(message.to_string());
    }

    fn request(&mut self, method: &str, params: Value, kind: Request) {
        self.next += 1;
        self.requests.insert(self.next, kind);
        self.push(json!({ "id": self.next, "method": method, "params": params }));
    }

    fn open(&mut self) {
        let servers: Vec<Value> = self
            .launch
            .link
            .iter()
            .map(|link| {
                let token = json!({ "name": "Authorization", "value": format!("Bearer {}", link.token) });
                json!({ "type": "http", "name": SERVER, "url": link.url, "headers": [token] })
            })
            .collect();
        let mut params = json!({ "cwd": self.launch.project, "mcpServers": servers });
        let meta = self.maker.session(&self.launch);
        if meta.is_object() {
            self.brief_given |= meta["rules"].is_string();
            params["_meta"] = meta;
        }
        let method = match &self.launch.resume {
            Some(id) => {
                params["sessionId"] = id.as_str().into();
                "session/resume"
            }
            None => "session/new",
        };
        self.request(method, params, Request::Session);
    }

    fn option(&self, id: &str) -> Option<&Value> {
        array(&self.options).iter().find(|option| option["id"] == id)
    }

    fn wanted(&self, id: &str) -> Option<String> {
        self.maker.choice(id, &self.launch.settings)
    }

    /// Makes the next choice, or sends the next prompt once all are made.
    fn go_on(&mut self) {
        let Some(session) = self.session.clone() else { return };
        if self.requests.values().any(|kind| matches!(kind, Request::Choice | Request::Mode(_))) {
            return;
        }
        while let Some(id) = self.choices.pop_front() {
            let Some(value) = self.wanted(id) else { continue };
            let offered = self.option(id).is_some_and(|option| {
                option["currentValue"] != value.as_str()
                    && offers(option).any(|choice| choice["value"] == value.as_str())
            });
            if offered {
                let params = json!({ "sessionId": session, "configId": id, "value": value });
                self.request("session/set_config_option", params, Request::Choice);
                return;
            }
        }
        if self.working || self.waiting.is_empty() {
            return;
        }
        // The agent may have left the mode by itself, after a plan. The window still shows the one that was chosen.
        if let Some(mode) = self.maker.session_mode(&self.launch.settings).filter(|mode| *mode != self.session_mode) {
            self.request("session/set_mode", json!({ "sessionId": session, "modeId": mode }), Request::Mode(mode));
            return;
        }
        let Some(prompt) = self.waiting.pop_front() else { return };
        let hides = self.maker.hides();
        let mut said = if hides { prompt.text.clone() } else { prompt.whole() };
        if !prompt.images.is_empty() {
            said.push_str("\n\nImages I pasted, open them with the read tool:");
            for image in &prompt.images {
                said.push_str(&format!("\n- {}", image.display()));
            }
        }
        let mut blocks = Vec::new();
        // The agent may only know a command at the very start, so the instructions wait for the next message.
        if !is_command(&said) && !std::mem::replace(&mut self.brief_given, true) {
            blocks.push(json!({ "type": "text", "text": self.launch.brief }));
        }
        if hides && !prompt.before.is_empty() {
            blocks.push(json!({ "type": "text", "text": prompt.before }));
        }
        if hides {
            // Only the agent reads these. The conversation shows, and is named after, what the user wrote.
            blocks.iter_mut().for_each(|block| block["annotations"] = json!({ "audience": ["assistant"] }));
        }
        blocks.push(json!({ "type": "text", "text": said }));
        self.working = true;
        self.replied = false;
        self.stopping = false;
        self.request("session/prompt", json!({ "sessionId": session, "prompt": blocks }), Request::Prompt);
    }

    fn take_options(&mut self, result: &Value) -> Vec<Event> {
        if !result["configOptions"].is_array() {
            return Vec::new();
        }
        self.options = result["configOptions"].clone();
        let Some(models) = self.option("model") else { return Vec::new() };
        let current = &models["currentValue"];
        // Only the efforts of the chosen model are known.
        let efforts: Vec<String> = self
            .option(self.maker.effort())
            .map(|effort| offers(effort).map(|choice| text(choice, "value")).collect())
            .unwrap_or_default();
        let models = offers(models)
            .map(|choice| {
                let chosen = choice["value"] == *current;
                Model {
                    id: text(choice, "value"),
                    real: String::new(),
                    name: text(choice, "name"),
                    description: text(choice, "description"),
                    efforts: if chosen { efforts.clone() } else { Vec::new() },
                    default_effort: None,
                    is_default: chosen,
                }
            });
        let mut events = vec![Event::Models(models.collect())];
        if let (Some(current), None) = (current.as_str(), &self.launch.settings.model) {
            events.push(Event::UsualModel { id: current.to_owned() });
        }
        let effort = self.option(self.maker.effort()).and_then(|effort| effort["currentValue"].as_str());
        if let (Some(effort), None) = (effort, &self.launch.settings.effort) {
            events.push(Event::UsualEffort { id: effort.to_owned() });
        }
        events
    }

    fn response(&mut self, kind: Request, result: &Value) -> Vec<Event> {
        match kind {
            Request::Initialize => {
                self.open();
                Vec::new()
            }
            Request::Session => {
                let id = match &self.launch.resume {
                    Some(id) => id.clone(),
                    None => text(result, "sessionId"),
                };
                self.session = Some(id.clone());
                self.session_mode = result["modes"]["currentModeId"].as_str().unwrap_or("default").to_owned();
                let mut events = vec![Event::Conversation { id }];
                events.extend(self.take_options(result));
                self.choices = self.maker.choices().iter().copied().collect();
                self.go_on();
                events
            }
            Request::Choice => {
                let events = self.take_options(result);
                self.go_on();
                events
            }
            Request::Mode(mode) => {
                self.session_mode = mode.to_owned();
                self.go_on();
                Vec::new()
            }
            Request::Prompt => {
                self.working = false;
                let used = tokens(&result["usage"]);
                let event = if self.stopping || result["stopReason"] == "cancelled" {
                    ended(Outcome::Stopped, "")
                } else if result["stopReason"] == "refusal" {
                    ended(Outcome::Failed, "The model refused this request.")
                } else if !self.replied {
                    // A provider's error can come as an ordinary, empty turn.
                    ended(Outcome::Failed, self.maker.no_reply())
                } else {
                    ended(Outcome::Finished, "")
                };
                self.go_on();
                used.into_iter().chain([event]).collect()
            }
        }
    }

    fn failed(&mut self, kind: Request, error: &Value) -> Vec<Event> {
        let detail = error["data"].as_str().map_or_else(|| text(&error["data"], "message"), str::to_owned);
        let message = if detail.is_empty() { text(error, "message") } else { detail };
        // The protocol's own code for "sign in first".
        if error["code"] == -32000 {
            let message = self.maker.sign_in().map_or(message, str::to_owned);
            self.working = false;
            self.waiting.clear();
            return vec![
                Event::SignInNeeded { message: message.clone() },
                ended(Outcome::Failed, &message),
            ];
        }
        if let Some(message) = self.maker.limit(error, &message) {
            self.working = false;
            self.waiting.clear();
            return vec![Event::LimitReached { message: message.clone(), resets_at: None }, ended(Outcome::Failed, &message)];
        }
        match kind {
            Request::Choice => {
                self.go_on();
                vec![Event::Warning(message)]
            }
            // Nothing is sent in another mode than the one that was chosen.
            _ => {
                self.working = false;
                self.waiting.clear();
                vec![ended(Outcome::Failed, &message)]
            }
        }
    }

    /// Whether the agent says that it has shortened this conversation, not that of a helper.
    /// The first form is that of the protocol: https://agentclientprotocol.com/rfds/session-compaction
    /// The others are what OpenCode sends to an app that did not ask for the first, and what Grok Build sends.
    fn shortened(&self, params: &Value) -> bool {
        let update = &params["update"];
        let ours = params["sessionId"].is_null() || params["sessionId"].as_str() == self.session.as_deref();
        ours && match update["sessionUpdate"].as_str() {
            Some("compaction_update") => update["status"] == "completed",
            Some("auto_compact_completed") => true,
            _ => update["_meta"]["opencode/compaction"]["status"] == "completed",
        }
    }

    /// Some agents tell what their helpers do under the name of another conversation.
    fn of_a_helper(&self, params: &Value) -> bool {
        params["sessionId"].as_str().zip(self.session.as_deref()).is_some_and(|(of, ours)| of != ours)
    }

    /// It is shown with the step that goes on right now. Without one, nobody can say where it belongs.
    fn helped(&mut self, update: &Value) -> Vec<Event> {
        let Some(step) = self.last_step.clone().filter(|step| self.tools.contains_key(step)) else { return vec![Event::Alive] };
        let events = match update["sessionUpdate"].as_str() {
            Some("tool_call" | "tool_call_update") => self.tool(update),
            _ => return vec![Event::Alive],
        };
        self.last_step = Some(step.clone());
        events.into_iter().filter(|event| matches!(event, Event::Tool { .. })).map(|event| within(&step, event)).collect()
    }

    fn update(&mut self, update: &Value) -> Vec<Event> {
        let item = || text(update, "messageId");
        let delta = || text(&update["content"], "text");
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                self.replied = true;
                vec![Event::Text { item: item(), delta: delta() }]
            }
            Some("agent_thought_chunk") => vec![Event::Thinking { item: item(), delta: delta() }],
            Some("tool_call" | "tool_call_update") => {
                self.replied = true;
                self.tool(update)
            }
            Some("plan") => vec![Event::Plan(array(&update["entries"]).iter().map(|p| point(text(p, "content"), &text(p, "status"))).collect())],
            Some("available_commands_update") => {
                let skills = array(&update["availableCommands"]).iter().map(|command| Skill {
                    name: text(command, "name"),
                    description: text(command, "description"),
                });
                vec![Event::Skills(skills.collect())]
            }
            Some("current_mode_update") => {
                self.session_mode = text(update, "currentModeId");
                Vec::new()
            }
            Some("config_option_update") => self.take_options(update),
            _ => Vec::new(),
        }
    }

    fn tool(&mut self, update: &Value) -> Vec<Event> {
        let item = text(update, "toolCallId");
        let (mut title, mut detail) = self.tools.remove(&item).unwrap_or_default();
        if update["kind"].is_string() {
            title = title_of(update).to_owned();
        }
        let input = detail_of(update);
        if !input.is_empty() {
            detail = input;
        }
        let status = match update["status"].as_str() {
            Some("completed") => ToolStatus::Done,
            Some("failed") => ToolStatus::Failed,
            _ => ToolStatus::Running,
        };
        if status == ToolStatus::Running {
            self.tools.insert(item.clone(), (title.clone(), detail.clone()));
            self.last_step = Some(item.clone());
        }
        let said = Some(output_of(update)).filter(|said| title == "Run a command" && !said.trim().is_empty());
        let said = match status {
            ToolStatus::Done => said.and_then(|said| output(&item, &said)),
            // Why it failed is worth a look, too.
            ToolStatus::Running | ToolStatus::Failed => said.map(|text| Event::Saying { item: item.clone(), text, all: true }),
        };
        std::iter::once(Event::Tool { item, title, detail, status }).chain(said).collect()
    }

    fn asked(&mut self, id: &Value, method: &str, params: &Value) -> Vec<Event> {
        let key = id.to_string();
        if method != "session/request_permission" {
            if let Some(ask) = self.maker.asked(method, params) {
                self.replied = true;
                self.asks.insert(key.clone(), (id.clone(), Asked::Own { method: method.to_owned(), params: params.clone() }));
                return vec![Event::Ask { id: key, ask }];
            }
            let error = json!({ "code": -32601, "message": "Not supported by Vriksh" });
            self.push(json!({ "id": id, "error": error }));
            return Vec::new();
        }
        let call = &params["toolCall"];
        let choices: Vec<Value> = array(&params["options"]).iter().filter(|option| self.maker.offers(option)).cloned().collect();
        if self.launch.link.is_some() && self.maker.is_own_tool(call) {
            self.push(json!({ "id": id, "result": { "outcome": chosen(&choices, "allow_once") } }));
            return Vec::new();
        }
        let ask = Ask::Permission {
            title: title_of(call).to_owned(),
            detail: detail_of(call),
            reason: String::new(),
            can_remember: choices.iter().any(|choice| choice["kind"] == "allow_always"),
        };
        self.asks.insert(key.clone(), (id.clone(), Asked::Permission(choices)));
        vec![Event::Ask { id: key, ask }]
    }
}

impl<M: Maker> Adapter for Acp<M> {
    fn command(&self) -> Command {
        self.maker.command(&self.launch)
    }

    fn start(&mut self) {
        let params = json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": {
                "name": "vriksh", "title": "Vriksh", "version": env!("CARGO_PKG_VERSION"),
            },
        });
        self.request("initialize", params, Request::Initialize);
    }

    fn line(&mut self, line: &str) -> Vec<Event> {
        let Ok(message) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        match (message["method"].as_str(), message.get("id")) {
            (Some(method), Some(id)) => self.asked(id, method, &message["params"]),
            (Some(_), None) if self.shortened(&message["params"]) => vec![Event::Shortened],
            (Some("session/update"), None) if self.of_a_helper(&message["params"]) => self.helped(&message["params"]["update"]),
            (Some("session/update"), None) => self.update(&message["params"]["update"]),
            (Some(_), None) | (None, None) => Vec::new(),
            (None, Some(id)) => {
                let Some(kind) = id.as_u64().and_then(|id| self.requests.remove(&id)) else {
                    return Vec::new();
                };
                match message.get("error") {
                    Some(error) => self.failed(kind, error),
                    None => self.response(kind, &message["result"]),
                }
            }
        }
    }

    fn send(&mut self, prompt: &Prompt) {
        self.waiting.push_back(prompt.clone());
        let opening = |kind: &Request| matches!(kind, Request::Initialize | Request::Session);
        if self.session.is_none() && !self.requests.values().any(opening) {
            self.open();
        }
        self.go_on();
    }

    fn change(&mut self, settings: &Settings) -> bool {
        let old = std::mem::replace(&mut self.launch.settings, settings.clone());
        let to_usual = old.model.is_some() && settings.model.is_none();
        if to_usual || self.maker.starts_again(&old.mode, &settings.mode) {
            return false;
        }
        self.choices = self.maker.choices().iter().copied().collect();
        self.go_on();
        true
    }

    fn answer(&mut self, id: &str, answer: &Answer) {
        let Some((id, asked)) = self.asks.remove(id) else { return };
        let choices = match asked {
            Asked::Permission(choices) => choices,
            Asked::Own { method, params } => {
                let result = self.maker.answered(&method, &params, Some(answer));
                return self.push(json!({ "id": id, "result": result }));
            }
        };
        let kind = match answer {
            Answer::Allow => "allow_once",
            Answer::AllowForChat => "allow_always",
            _ => "reject_once",
        };
        self.push(json!({ "id": id, "result": { "outcome": chosen(&choices, kind) } }));
    }

    fn stop(&mut self) {
        self.waiting.clear();
        self.stopping = true;
        // The protocol wants open questions closed when a turn is cancelled.
        for (_, (id, asked)) in std::mem::take(&mut self.asks) {
            let result = match asked {
                Asked::Permission(_) => json!({ "outcome": { "outcome": "cancelled" } }),
                Asked::Own { method, params } => self.maker.answered(&method, &params, None),
            };
            self.push(json!({ "id": id, "result": result }));
        }
        if let Some(session) = self.session.clone() {
            self.push(json!({ "method": "session/cancel", "params": { "sessionId": session } }));
        }
    }

    fn only_talks(&self) -> bool {
        self.launch.only_talks
    }

    fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }
}

/// What there is to choose. It may come in groups, such as one for each provider of models.
fn offers(option: &Value) -> impl Iterator<Item = &Value> {
    array(&option["options"]).iter().flat_map(|choice| match choice["options"].as_array() {
        Some(group) => group.as_slice(),
        None => std::slice::from_ref(choice),
    })
}

fn chosen(choices: &[Value], kind: &str) -> Value {
    match choices.iter().find(|choice| choice["kind"] == kind) {
        Some(choice) => json!({ "outcome": "selected", "optionId": choice["optionId"] }),
        None => json!({ "outcome": "cancelled" }),
    }
}

/// OpenCode tells only those of the last step of a turn, so there may be more.
fn tokens(told: &Value) -> Option<Event> {
    let names = ["inputTokens", "cachedWriteTokens", "cachedReadTokens", "outputTokens", "thoughtTokens"];
    let [read, kept, again, written, thought] = names.map(|name| told[name].as_u64().unwrap_or(0));
    let used = Tokens { fresh: read + kept, again, written: written + thought, partly: true };
    (used.all() > 0).then_some(Event::Tokens(used))
}

fn ended(outcome: Outcome, message: &str) -> Event {
    Event::TurnEnded { outcome, message: message.to_owned() }
}

fn title_of(call: &Value) -> &'static str {
    match call["kind"].as_str() {
        Some("execute") => "Run a command",
        Some("edit") => "Change a file",
        Some("delete") => "Delete a file",
        Some("move") => "Move a file",
        Some("read") => "Read a file",
        Some("search") => "Search the project",
        Some("fetch") => "Go online",
        _ => "Use a tool",
    }
}

/// What a command said, as text blocks or as the agent's own raw answer.
fn output_of(call: &Value) -> String {
    let blocks: Vec<String> = array(&call["content"]).iter().filter(|part| part["type"] == "content").map(|part| text(&part["content"], "text")).collect();
    let raw = &call["rawOutput"];
    if blocks.iter().any(|block| !block.trim().is_empty()) { blocks.join("\n") } else { raw.as_str().map_or_else(|| text(raw, "output"), str::to_owned) }
}

fn detail_of(call: &Value) -> String {
    let input = &call["rawInput"];
    let command = text(input, "command");
    if !command.is_empty() {
        return command;
    }
    let mut detail = text(call, "title");
    for change in array(&call["content"]).iter().filter(|part| part["type"] == "diff") {
        let (path, old, new) = (text(change, "path"), text(change, "oldText"), text(change, "newText"));
        detail.push_str(&format!("\n{path}\n- {old}\n+ {new}"));
    }
    // What a tool of an MCP server is given, as Grok Build tells it.
    if input["tool_input"].as_object().is_some_and(|given| !given.is_empty()) {
        detail.push_str(&format!("\n{:#}", input["tool_input"]));
    }
    detail
}
