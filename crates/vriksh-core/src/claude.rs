//! Claude Code, run as `claude -p` with messages as lines of JSON both ways.
//!
//! Permission questions and changes of model use the same control messages as Anthropic's own
//! Agent SDK. Signing in stays with Claude Code: this never sees or stores a credential.

use crate::agent::*;
use crate::link::{PATIENCE, SERVER};
use crate::todo;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Command;

pub const MODES: &[Mode] = &[
    mode("default", LEVELS[0], "Asks before changing files or running commands"),
    mode("acceptEdits", LEVELS[1], "Changes files freely, asks before most commands"),
    no_checks("bypassPermissions"),
    mode("plan", "Plan", "Looks and plans, changes nothing"),
    mode("auto", "Auto", "Claude Code checks each step itself and asks when unsure"),
];

/// The step that starts a helper.
pub(crate) const HELPER: &str = "Start a helper";

pub struct Claude {
    launch: Launch,
    out: Vec<String>,
    next: u64,
    /// Permission questions waiting for an answer: the input, and the rules Claude Code suggests.
    asks: HashMap<String, (String, Value, Value)>,
    tools: HashMap<String, (String, String)>,
    /// The steps of helpers, and the step of the agent itself that each belongs to.
    under: HashMap<String, String>,
    /// Its to-do list, by the numbers that it gives the points.
    points: Vec<(String, Point)>,
    /// Points it has just written down, by the id of the step. Their number comes with the result.
    new_points: HashMap<String, String>,
    message: String,
    conversation: Option<String>,
    stopping: bool,
    /// The message that came while it works and that it has not read yet: our name for it, and Claude Code's.
    added: Option<(String, String)>,
    limit: Option<Option<i64>>,
    using: String,
    /// The helpers and commands that go on in the background.
    background: HashSet<String>,
    /// It wakes up by itself, or the user allowed something for this chat. Only this program knows of it.
    keeps: bool,
    /// All tokens that this run has told of. Unknown at first in a conversation that goes on.
    counted: Option<Tokens>,
}

/// The question for the limits. It asks no model, and older versions do not know it.
const LIMITS: &str = "app-usage";
/// The question for the settings that are in effect. Older versions do not know it.
const SETTINGS: &str = "app-settings";
const TOOLS: &str = "app-tools";
/// Its tools that do something later, when no turn goes on.
const WAKES: [&str; 3] = ["CronCreate", "ScheduleWakeup", "Monitor"];

impl Claude {
    pub fn new(launch: Launch) -> Self {
        let conversation = launch.resume.clone();
        let resumed = conversation.is_some();
        Self {
            launch,
            background: HashSet::new(),
            keeps: false,
            out: Vec::new(),
            next: 0,
            asks: HashMap::new(),
            tools: HashMap::new(),
            points: Vec::new(),
            new_points: HashMap::new(),
            under: HashMap::new(),
            message: String::new(),
            conversation,
            stopping: false,
            added: None,
            limit: None,
            using: String::new(),
            counted: (!resumed).then(Tokens::default),
        }
    }

    fn control(&mut self, request: Value) {
        self.next += 1;
        let id = format!("app-{}", self.next);
        self.push(json!({ "type": "control_request", "request_id": id, "request": request }));
    }

    /// Asks how much of the account's limits is used.
    pub fn read_limits(&mut self) {
        let request = json!({ "subtype": "get_usage", "skip_behaviors": true });
        self.push(json!({ "type": "control_request", "request_id": LIMITS, "request": request }));
    }

    fn read_settings(&mut self) {
        self.push(json!({ "type": "control_request", "request_id": SETTINGS, "request": { "subtype": "get_settings" } }));
    }

    /// The tokens of a finished turn. The list by model is a running total and has the helpers in it.
    fn tokens(&mut self, result: &Value) -> Option<Event> {
        let mut turn = Tokens::default();
        add_tokens(&mut turn, &result["usage"], ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]);
        let used = match result["modelUsage"].as_object() {
            Some(models) if !models.is_empty() => {
                let mut total = Tokens::default();
                for model in models.values() {
                    add_tokens(&mut total, model, ["inputTokens", "cacheCreationInputTokens", "cacheReadInputTokens", "outputTokens"]);
                }
                // The total of a conversation that goes on may begin with what was used before.
                self.counted.replace(total).map_or(turn, |before| total.since(before))
            }
            _ => turn,
        };
        (used.all() > 0).then_some(Event::Tokens(used))
    }

    fn push(&mut self, value: Value) {
        self.out.push(value.to_string());
    }

    fn say(&mut self, prompt: &Prompt, name: Option<&str>) {
        let mut said = prompt.whole();
        if !prompt.images.is_empty() {
            said.push_str("\n\nImages I pasted, open them with the Read tool:");
            for image in &prompt.images {
                said.push_str(&format!("\n- {}", image.display()));
            }
        }
        let mut message = json!({
            "type": "user",
            "message": { "role": "user", "content": said },
            "parent_tool_use_id": null,
        });
        if let Some(name) = name {
            message["uuid"] = name.into();
        }
        self.push(message);
    }

    fn respond(&mut self, id: &str, response: Value) {
        self.push(json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": response },
        }));
    }

    fn control_request(&mut self, message: &Value) -> Vec<Event> {
        let id = text(message, "request_id");
        let request = &message["request"];
        if request["subtype"] != "can_use_tool" {
            self.push(json!({
                "type": "control_response",
                "response": { "subtype": "error", "request_id": id, "error": "Not supported by Vriksh" },
            }));
            return Vec::new();
        }
        let tool = text(request, "tool_name");
        let input = request["input"].clone();
        let suggestions = session_rules(&request["permission_suggestions"]);
        let ask = if tool == "AskUserQuestion" {
            Ask::Questions(array(&input["questions"]).iter().map(question).collect())
        } else {
            let (title, detail) = describe(&tool, &input);
            Ask::Permission {
                title,
                detail,
                reason: text(request, "decision_reason"),
                can_remember: !array(&suggestions).is_empty(),
            }
        };
        self.asks.insert(id.clone(), (tool, input, suggestions));
        vec![Event::Ask { id, ask }]
    }

    fn stream_event(&mut self, event: &Value) -> Vec<Event> {
        match event["type"].as_str() {
            Some("message_start") => {
                self.message = text(&event["message"], "id");
                Vec::new()
            }
            Some("content_block_delta") => {
                let item = self.item(&event["index"]);
                let delta = &event["delta"];
                match delta["type"].as_str() {
                    Some("text_delta") => vec![Event::Text { item, delta: text(delta, "text") }],
                    Some("thinking_delta") => {
                        vec![Event::Thinking { item, delta: text(delta, "thinking") }]
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn item(&self, index: &Value) -> String {
        format!("{}/{}", self.message, index.as_u64().unwrap_or(0))
    }

    /// Finished blocks. The text was already streamed, so only the tools are news here.
    fn assistant(&mut self, message: &Value) -> Vec<Event> {
        let mut events = Vec::new();
        for block in array(&message["message"]["content"]) {
            if block["type"] == "tool_use" {
                let item = text(block, "id");
                self.keeps |= WAKES.contains(&text(block, "name").as_str());
                events.extend(self.planned(&item, &text(block, "name"), &block["input"]));
                if todo::is_ours(&text(block, "name")) {
                    // The list itself is shown, so there is no step to show.
                    continue;
                }
                let (title, detail) = describe(&text(block, "name"), &block["input"]);
                self.tools.insert(item.clone(), (title.clone(), detail.clone()));
                events.push(Event::Tool { item, title, detail, status: ToolStatus::Running });
            }
        }
        match message["error"].as_str() {
            Some("rate_limit") => self.limit = Some(self.limit.flatten()),
            Some("authentication_failed" | "oauth_org_not_allowed") => {
                events.push(Event::SignInNeeded { message: blocks_text(&message["message"]["content"]) })
            }
            _ => {}
        }
        events
    }

    /// What a helper did. A helper of a helper is shown with the first one.
    fn helped(&mut self, message: &Value) -> Vec<Event> {
        let from = text(message, "parent_tool_use_id");
        let first = self.under.get(&from).cloned().unwrap_or(from);
        let mut events = Vec::new();
        for block in array(&message["message"]["content"]) {
            match block["type"].as_str() {
                Some("tool_use") if !todo::is_ours(&text(block, "name")) => {
                    let item = text(block, "id");
                    let (title, detail) = describe(&text(block, "name"), &block["input"]);
                    self.under.insert(item.clone(), first.clone());
                    self.tools.insert(item.clone(), (title.clone(), detail.clone()));
                    events.push(within(&first, Event::Tool { item, title, detail, status: ToolStatus::Running }));
                }
                Some("text") if message["type"] == "assistant" => {
                    let item = format!("{}/{}", text(&message["message"], "id"), events.len());
                    events.push(within(&first, Event::Message { item, text: text(block, "text") }));
                }
                Some("tool_result") => {
                    let item = text(block, "tool_use_id");
                    if let Some((title, detail)) = self.tools.remove(&item) {
                        let status = if block["is_error"] == true { ToolStatus::Failed } else { ToolStatus::Done };
                        events.push(within(&first, Event::Tool { item, title, detail, status }));
                    }
                }
                _ => {}
            }
        }
        if events.is_empty() { vec![Event::Alive] } else { events }
    }

    /// Its to-do list, if this step changes it. Older models write all of it at once, others point by point.
    fn planned(&mut self, item: &str, tool: &str, input: &Value) -> Option<Event> {
        match tool {
            "TodoWrite" => {
                self.points = array(&input["todos"]).iter().map(|p| (String::new(), point(text(p, "content"), &text(p, "status")))).collect();
            }
            ours if todo::is_ours(ours) => {
                self.points = todo::read(&text(input, "points")).into_iter().map(|p| (String::new(), p)).collect();
                if self.points.is_empty() {
                    return None;
                }
            }
            "TaskCreate" => {
                self.new_points.insert(item.to_owned(), text(input, "subject"));
                return None;
            }
            "TaskUpdate" => {
                let number = text(input, "taskId");
                let at = self.points.iter().position(|(known, _)| *known == number)?;
                if input["status"] == "deleted" {
                    self.points.remove(at);
                } else {
                    let old = &mut self.points[at].1;
                    let words = input["subject"].as_str().map_or_else(|| old.text.clone(), str::to_owned);
                    *old = match input["status"].as_str() {
                        Some(status) => point(words, status),
                        None => Point { text: words, status: old.status },
                    };
                }
            }
            _ => return None,
        }
        Some(self.plan())
    }

    fn plan(&self) -> Event {
        Event::Plan(self.points.iter().map(|(_, point)| point.clone()).collect())
    }

    fn tool_results(&mut self, message: &Value) -> Vec<Event> {
        let mut events = Vec::new();
        for block in array(&message["message"]["content"]) {
            if block["type"] != "tool_result" {
                continue;
            }
            let item = text(block, "tool_use_id");
            if let Some(new) = self.new_points.remove(&item) {
                // "Task #3 created successfully: ..."
                let said = blocks_text(&block["content"]);
                let number: String = said.split_once('#').map_or("", |(_, rest)| rest).chars().take_while(char::is_ascii_digit).collect();
                if !number.is_empty() {
                    self.points.push((number, Point { text: new, status: None }));
                    events.push(self.plan());
                }
            }
            if let Some((title, detail)) = self.tools.remove(&item) {
                let failed = block["is_error"] == true;
                let detail = if failed {
                    format!("{detail}\n{}", crate::said::readable(&blocks_text(&block["content"]))).trim().to_owned()
                } else {
                    detail
                };
                let status = if failed { ToolStatus::Failed } else { ToolStatus::Done };
                let said = match title.as_str() {
                    "Run a command" if !failed => output(&item, &blocks_text(&block["content"])),
                    // One that works on in the background has not answered yet.
                    HELPER if !failed => Some(answer_of(&blocks_text(&block["content"]))).filter(|said| !said.is_empty() && !said.starts_with("Async agent launched")).map(|text| within(&item, Event::Message { item: "answer".into(), text })),
                    _ => None,
                };
                events.push(Event::Tool { item, title, detail, status });
                events.extend(said);
            }
        }
        events
    }

    fn result(&mut self, message: &Value) -> Vec<Event> {
        let failed = message["is_error"] == true || message["subtype"] != "success";
        let mut said = text(message, "result");
        if said.is_empty() {
            let errors: Vec<_> = array(&message["errors"]).iter().filter_map(Value::as_str).collect();
            said = errors.join("\n");
        }
        let limit = self.limit.take();
        let mut events: Vec<Event> = self.tokens(message).into_iter().collect();
        self.read_limits();
        let outcome = if std::mem::take(&mut self.stopping) {
            Outcome::Stopped
        } else if failed {
            if let Some(resets_at) = limit {
                events.push(Event::LimitReached { message: said.clone(), resets_at });
            }
            Outcome::Failed
        } else {
            Outcome::Finished
        };
        let message = if outcome == Outcome::Failed { said } else { String::new() };
        let goes_on = outcome == Outcome::Finished;
        events.push(Event::TurnEnded { outcome, message });
        if let Some((id, _)) = self.added.take().filter(|_| goes_on) {
            // It came too late for this turn, so Claude Code begins the next one with it by itself.
            events.push(Event::Taken { id });
        }
        events
    }

    fn initialized(&mut self, response: &Value) -> Vec<Event> {
        let mut events = Vec::new();
        let models: Vec<Model> = array(&response["models"])
            .iter()
            .map(|model| Model {
                id: text(model, "value"),
                real: text(model, "resolvedModel"),
                name: model_name(model),
                description: text(model, "description"),
                efforts: strings(&model["supportedEffortLevels"]),
                default_effort: None,
                is_default: model["value"] == "default",
            })
            .collect();
        if !models.is_empty() {
            events.push(Event::Models(models));
            self.read_settings();
            self.read_limits();
        }
        if response["commands"].is_array() {
            // The user's own come first. Newer versions mark the ones that come with Claude Code.
            let (own, included): (Vec<&Value>, Vec<&Value>) = array(&response["commands"])
                .iter()
                .filter(|command| command["name"].as_str().is_some_and(|name| !name.starts_with("__") && !CONTROLS.contains(&name)))
                .partition(|command| command["builtin"] != true);
            let skills = own
                .into_iter()
                .chain(included)
                .map(|command| Skill {
                    name: text(command, "name"),
                    description: text(command, "description"),
                })
                .collect();
            events.push(Event::Skills(skills));
        }
        events
    }
}

impl Claude {
    /// Tells the exact model when it is news.
    fn uses(&mut self, model: &Value) -> Option<Event> {
        // Messages that Claude Code writes itself say "<synthetic>".
        let model = model.as_str().filter(|m| !m.is_empty() && !m.starts_with('<') && *m != self.using)?;
        self.using = model.to_owned();
        Some(Event::Using { model: model.to_owned() })
    }
}

/// Commands for the terminal window or for something the app has its own button for. They are not listed as skills.
const CONTROLS: [&str; 20] = [
    "agents", "autocompact", "clear", "color", "config", "design-consent", "design-revoke", "effort", "extra-usage", "fast", "focus",
    "heapdump", "mcp", "model", "output-style", "reload-plugins", "reload-skills", "rename", "usage-credits", "workflow-launch-exec",
];

/// Why the server gave no answer. Claude Code tries again by itself.
fn retrying(message: &Value) -> String {
    let why = match message["error_status"].as_u64() {
        None => "Cannot reach its server".to_owned(),
        Some(429) => "Its server asks to slow down".into(),
        Some(status @ 500..) => format!("Its server has trouble ({status})"),
        Some(status) => format!("Its server refused ({status})"),
    };
    match (message["attempt"].as_u64(), message["max_retries"].as_u64()) {
        (Some(attempt), Some(all)) => format!("{why}, trying again ({attempt} of {all})"),
        _ => format!("{why}, trying again"),
    }
}

/// The name with its number, in Claude Code's own words, such as "Opus 4.8".
fn model_name(model: &Value) -> String {
    let (name, about, real) = (text(model, "displayName"), text(model, "description"), text(model, "resolvedModel"));
    let numbered = |s: &str| s.len() < 40 && s.contains(|c: char| c.is_ascii_digit());
    let about = about.split(" · ").next().unwrap_or_default();
    let full = match () {
        () if numbered(&name) => name.clone(),
        () if numbered(about) => about.to_owned(),
        () if !real.is_empty() => format!("{name} ({real})"),
        () => return name,
    };
    if model["value"] == "default" && full != name { format!("{full} (recommended)") } else { full }
}

impl Adapter for Claude {
    fn command(&self) -> Command {
        let launch = &self.launch;
        let mut command = Command::new(&launch.program);
        use_account(&mut command, AgentKind::Claude, launch.account_home.as_deref(), launch.keeps_variables);
        command
            .current_dir(&launch.project)
            .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json"])
            .args(["--verbose", "--include-partial-messages", "--replay-user-messages", "--permission-prompt-tool", "stdio"])
            .args(["--permission-mode", mode_or_default(&launch.settings.mode)])
            // Set by a Claude Code that started this app; it would make the new one think it is nested.
            .env_remove("CLAUDECODE")
            // This copy was tested. The user decides when it changes.
            .env("DISABLE_AUTOUPDATER", "1")
            // Vriksh has the memory for all agents. Files named CLAUDE.md still count.
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
        if launch.settings.mode == "bypassPermissions" {
            command.arg("--allow-dangerously-skip-permissions");
        }
        if let Some(model) = &launch.settings.model {
            command.arg(format!("--model={model}"));
        }
        if let Some(effort) = &launch.settings.effort {
            command.arg(format!("--effort={effort}"));
        }
        if let Some(id) = &self.conversation {
            command.arg(format!("--resume={id}"));
        }
        if launch.side {
            // Its own instructions and tools are about 10,000 tokens of every message, for work that it does not do here.
            command
                .args(["--tools=Read,Grep,Glob", "--strict-mcp-config", "--disable-slash-commands"])
                .arg(format!("--system-prompt={}", launch.brief));
        } else {
            if launch.only_talks {
                command.args(["--tools=Read,Grep,Glob", "--strict-mcp-config"]);
            }
            // They have no use in a window of Vriksh, and their descriptions are about 3,700 tokens at the start of each chat.
            command.arg("--disallowedTools=Workflow,ScheduleWakeup,ListAgents,ReportFindings");
            if !launch.brief.is_empty() {
                command.arg(format!("--append-system-prompt={}", launch.brief));
            }
        }
        for skill in &launch.skills {
            command.arg("--plugin-dir").arg(skill.plugin());
        }
        if launch.link.is_some() {
            command
                // The app asks the user itself, so Claude Code need not ask as well.
                .arg(format!("--allowedTools=mcp__{SERVER}"))
                .env("MCP_TOOL_TIMEOUT", PATIENCE.as_millis().to_string());
        }
        command
    }

    fn start(&mut self) {
        self.control(json!({ "subtype": "initialize", "hooks": null }));
        // With `--mcp-config`, the first message waits until every server of the user has connected or given up. One that cannot be
        // reached takes up to 30 seconds. Said here, only this one is waited for, and the token is on no command line.
        // https://code.claude.com/docs/en/agent-sdk/typescript, setMcpServers
        if let Some(link) = &self.launch.link {
            let server = json!({ "type": "http", "url": link.url, "headers": { "Authorization": format!("Bearer {}", link.token) } });
            let request = json!({ "subtype": "mcp_set_servers", "servers": { SERVER: server } });
            self.push(json!({ "type": "control_request", "request_id": TOOLS, "request": request }));
        }
    }

    fn line(&mut self, line: &str) -> Vec<Event> {
        let Ok(message) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        // Steps of a helper belong to the step that started it.
        let nested = message["parent_tool_use_id"].is_string();
        match message["type"].as_str() {
            Some("system") if message["subtype"] == "init" => {
                let mut events: Vec<_> = self.uses(&message["model"]).into_iter().collect();
                let id = text(&message, "session_id");
                if id.is_empty() || self.conversation.as_deref() == Some(&id) {
                    return events;
                }
                self.conversation = Some(id.clone());
                events.push(Event::Conversation { id });
                events
            }
            // https://code.claude.com/docs/en/agent-sdk/typescript, SDKCompactBoundaryMessage
            Some("system") if message["subtype"] == "compact_boundary" && !nested => {
                let left = message["compact_metadata"]["post_tokens"].as_u64().filter(|left| *left > 0);
                std::iter::once(Event::Shortened).chain(left.map(Event::Size)).collect()
            }
            // https://code.claude.com/docs/en/agent-sdk/typescript, SDKBackgroundTasksChangedMessage. It is always the whole list.
            Some("system") if message["subtype"] == "background_tasks_changed" => {
                self.background = array(&message["tasks"]).iter().filter(|t| t["ambient"] != true).map(|t| text(t, "task_id")).collect();
                Vec::new()
            }
            // Older versions tell only these two.
            Some("system") if message["subtype"] == "task_started" => {
                if message["is_backgrounded"] != false {
                    self.background.insert(text(&message, "task_id"));
                }
                Vec::new()
            }
            Some("system") if message["subtype"] == "task_notification" => {
                self.background.remove(&text(&message, "task_id"));
                Vec::new()
            }
            Some("system") if message["subtype"] == "api_retry" => vec![Event::Waiting(retrying(&message))],
            Some("stream_event") if !nested => {
                let events = self.stream_event(&message["event"]);
                if events.is_empty() { vec![Event::Alive] } else { events }
            }
            Some("assistant" | "user") if nested => self.helped(&message),
            Some("stream_event") => vec![Event::Alive],
            Some("tool_progress") => vec![Event::Alive],
            Some("assistant") if !nested => {
                let using = self.uses(&message["message"]["model"]);
                let mut read = Tokens::default();
                add_tokens(&mut read, &message["message"]["usage"], ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]);
                // A message that Claude Code made itself was read by nobody.
                let size = (read.fresh + read.again > 0).then(|| Event::Size(read.all()));
                using.into_iter().chain(self.assistant(&message)).chain(size).collect()
            }
            // It repeats each message of the user when it reads it.
            Some("user") if message["isReplay"] == true => {
                let read = self.added.take_if(|(_, name)| message["uuid"] == **name);
                read.map(|(id, _)| Event::Taken { id }).into_iter().collect()
            }
            Some("user") if !nested => self.tool_results(&message),
            Some("result") => self.result(&message),
            Some("control_request") => self.control_request(&message),
            Some("control_cancel_request") => {
                let id = text(&message, "request_id");
                match self.asks.remove(&id) {
                    Some(_) => vec![Event::AskWithdrawn { id }],
                    None => Vec::new(),
                }
            }
            Some("control_response") => {
                let response = &message["response"];
                if response["request_id"] == SETTINGS {
                    // Only the model and the effort are looked at. The rest of the settings is not kept.
                    let applied = &response["response"]["applied"];
                    let mut events = Vec::new();
                    if let Some(id) = applied["model"].as_str().filter(|id| !id.is_empty() && self.launch.settings.model.is_none()) {
                        self.launch.settings.model = Some(id.to_owned());
                        events.push(Event::UsualModel { id: id.to_owned() });
                    }
                    if let Some(id) = applied["effort"].as_str().filter(|id| !id.is_empty() && self.launch.settings.effort.is_none()) {
                        self.launch.settings.effort = Some(id.to_owned());
                        events.push(Event::UsualEffort { id: id.to_owned() });
                    }
                    return events;
                }
                if response["request_id"] == TOOLS {
                    let failed = response["subtype"] == "error" || response["response"]["errors"][SERVER].is_string();
                    let said = "Claude Code could not connect to the tools of Vriksh, so it cannot ask other agents or look things up here.";
                    return if failed { vec![Event::Warning(said.into())] } else { Vec::new() };
                }
                if response["request_id"] == LIMITS {
                    let limits = limits(&response["response"]["rate_limits"]);
                    return if limits.is_empty() { Vec::new() } else { vec![Event::Usage(limits)] };
                }
                if response["subtype"] == "error" {
                    return vec![Event::Warning(text(response, "error"))];
                }
                self.initialized(&response["response"])
            }
            Some("rate_limit_event") => {
                let info = &message["rate_limit_info"];
                if info["status"] == "rejected" {
                    self.limit = Some(info["resetsAt"].as_i64());
                }
                match info["utilization"].as_f64() {
                    Some(used) => vec![Event::Usage(vec![Usage {
                        label: limit_name(&text(info, "rateLimitType")),
                        used_percent: (used * 100.0).clamp(0.0, 100.0),
                        resets_at: info["resetsAt"].as_i64(),
                    }])],
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn send(&mut self, prompt: &Prompt) {
        self.stopping = false;
        self.say(prompt, None);
    }

    fn add(&mut self, id: &str, prompt: &Prompt) -> bool {
        if self.stopping || self.added.is_some() {
            return false;
        }
        // The same name twice in a conversation would be taken for the same message.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let name = format!("{:08x}-{:04x}-4000-8000-{:012x}", (now >> 64) as u32, (now >> 48) as u16, now & 0xffff_ffff_ffff);
        self.say(prompt, Some(&name));
        self.added = Some((id.to_owned(), name));
        true
    }

    fn change(&mut self, settings: &Settings) -> bool {
        let old = std::mem::replace(&mut self.launch.settings, settings.clone());
        // Effort, and leaving every check behind, can only be chosen when the program starts.
        // Without a model, Claude Code would take its own default and not the one in the user's settings.
        let to_usual = old.model.is_some() && settings.model.is_none();
        if to_usual
            || old.effort != settings.effort
            || (old.mode != settings.mode && settings.mode == "bypassPermissions")
        {
            return false;
        }
        if old.model != settings.model {
            self.control(json!({ "subtype": "set_model", "model": settings.model }));
        }
        if old.mode != settings.mode {
            let mode = mode_or_default(&settings.mode);
            self.control(json!({ "subtype": "set_permission_mode", "mode": mode }));
        }
        true
    }

    fn answer(&mut self, id: &str, answer: &Answer) {
        let Some((_, mut input, suggestions)) = self.asks.remove(id) else { return };
        let response = match answer {
            Answer::Allow => json!({ "behavior": "allow", "updatedInput": input }),
            Answer::AllowForChat => json!({
                "behavior": "allow", "updatedInput": input, "updatedPermissions": suggestions,
            }),
            Answer::Deny => json!({ "behavior": "deny", "message": "The user said no." }),
            Answer::Answers(answers) => {
                let answers: serde_json::Map<_, _> =
                    answers.iter().map(|(key, value)| (key.clone(), value.join(", ").into())).collect();
                input["answers"] = Value::Object(answers);
                json!({ "behavior": "allow", "updatedInput": input })
            }
        };
        self.keeps |= *answer == Answer::AllowForChat;
        self.respond(id, response);
    }

    fn must_stay(&self) -> bool {
        self.keeps || !self.background.is_empty()
    }

    fn stop(&mut self) {
        self.stopping = true;
        self.control(json!({ "subtype": "interrupt" }));
    }

    fn only_talks(&self) -> bool {
        self.launch.only_talks
    }

    fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }
}

fn mode_or_default(id: &str) -> &'static str {
    MODES.iter().find(|mode| mode.id == id).map_or("default", |mode| mode.id)
}

/// The rules Claude Code suggests, kept to this chat: nothing is written to its settings files.
fn session_rules(suggestions: &Value) -> Value {
    let rules = array(suggestions)
        .iter()
        .filter(|rule| rule["type"] == "addRules" || rule["type"] == "addDirectories")
        .cloned()
        .map(|mut rule| {
            rule["destination"] = "session".into();
            rule
        });
    Value::Array(rules.collect())
}

fn question(value: &Value) -> Question {
    Question {
        id: text(value, "question"),
        header: text(value, "header"),
        text: text(value, "question"),
        options: array(&value["options"])
            .iter()
            .map(|option| (text(option, "label"), text(option, "description")))
            .collect(),
        several: value["multiSelect"] == true,
    }
}

fn describe(tool: &str, input: &Value) -> (String, String) {
    let path = || text(input, "file_path");
    match tool {
        "Bash" | "PowerShell" => ("Run a command".into(), text(input, "command")),
        "Read" => ("Read a file".into(), path()),
        "Edit" => (
            "Change a file".into(),
            format!("{}\n- {}\n+ {}", path(), text(input, "old_string"), text(input, "new_string")),
        ),
        "Write" => ("Write a file".into(), format!("{}\n{}", path(), text(input, "content"))),
        "WebFetch" => ("Open a web page".into(), text(input, "url")),
        "WebSearch" => ("Search the web".into(), text(input, "query")),
        "Task" | "Agent" => (HELPER.into(), text(input, "description")),
        "Skill" => ("Use a skill".into(), text(input, "skill")),
        _ if input.as_object().is_none_or(|fields| fields.is_empty()) => (tool.to_owned(), String::new()),
        _ => (tool.to_owned(), input.to_string()),
    }
}

/// What a helper answered, without what Claude Code writes around it for the agent alone.
fn answer_of(said: &str) -> String {
    let mut said = said;
    if let Some((_, rest)) = said.split_once("[Subagent hand-back]") {
        said = rest.split_once("The report follows:").map_or(rest, |(_, rest)| rest);
    }
    if let Some(at) = said.rfind("\nagentId: ") {
        said = &said[..at];
    }
    if let Some(at) = said.rfind("<usage>").filter(|_| said.trim_end().ends_with("</usage>")) {
        said = &said[..at];
    }
    // Each line of the report stands two further to the right.
    let lines: Vec<&str> = said.trim_matches('\n').lines().collect();
    let framed = lines.iter().all(|line| line.trim().is_empty() || line.starts_with("  "));
    lines.iter().map(|line| if framed { line.get(2..).unwrap_or_default() } else { line }).collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// The limits that every plan knows by these names. Others are in there for tests of Anthropic.
fn limits(told: &Value) -> Vec<Usage> {
    let known = ["five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet"];
    let known = known.iter().filter_map(|kind| {
        let limit = &told[kind];
        Some(Usage {
            label: limit_name(kind),
            used_percent: limit["utilization"].as_f64()?.clamp(0.0, 100.0),
            resets_at: limit["resets_at"].as_str().and_then(when),
        })
    });
    known.collect()
}

fn when(at: &str) -> Option<i64> {
    let at = time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339);
    at.ok().map(time::OffsetDateTime::unix_timestamp)
}

/// The names are those of what was read, put into the cache, taken from it, and written.
fn add_tokens(to: &mut Tokens, from: &Value, names: [&str; 4]) {
    let [read, kept, again, written] = names.map(|name| from[name].as_u64().unwrap_or(0));
    to.add(Tokens { fresh: read + kept, again, written, partly: false });
}

fn limit_name(kind: &str) -> String {
    match kind {
        "five_hour" => "5-hour limit".into(),
        "seven_day" => "Weekly · all models".into(),
        "seven_day_opus" => "Weekly · Opus".into(),
        "seven_day_sonnet" => "Weekly · Sonnet".into(),
        other => other.replace('_', " "),
    }
}

fn blocks_text(content: &Value) -> String {
    match content {
        Value::String(said) => said.clone(),
        _ => {
            let parts: Vec<_> = array(content).iter().filter_map(|block| block["text"].as_str()).collect();
            parts.join("\n")
        }
    }
}

pub(crate) fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

pub(crate) fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(crate) fn strings(value: &Value) -> Vec<String> {
    array(value).iter().filter_map(|item| item.as_str().map(str::to_owned)).collect()
}
