use vriksh_core::agent::*;
use vriksh_core::claude::Claude;
use vriksh_core::codex::Codex;
use vriksh_core::grok::Grok;
use vriksh_core::opencode::OpenCode;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn launch(mode: &str) -> Launch {
    Launch {
        program: "agent".into(),
        project: "/project".into(),
        resume: None,
        brief: "Read project.md".into(),
        settings: Settings { mode: mode.into(), ..Settings::default() },
        account_home: None,
        keeps_variables: false,
        skills: Vec::new(),
        link: None,
        side: false,
        only_talks: false,
        local: Vec::new(),
    }
}

fn said(agent: &mut impl Adapter) -> Vec<Value> {
    agent.outgoing().iter().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn hear(agent: &mut impl Adapter, message: Value) -> Vec<Event> {
    agent.line(&message.to_string())
}

fn prompt(text: &str) -> Prompt {
    Prompt { before: String::new(), text: text.into(), images: Vec::new() }
}

/// Answers the first messages, up to an open conversation called `t1`.
fn open_codex(mode: &str) -> Codex {
    let mut codex = Codex::new(launch(mode));
    codex.start();
    assert_eq!(said(&mut codex)[0]["method"], "initialize");
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let start = said(&mut codex).into_iter().find(|m| m["method"] == "thread/start").unwrap();
    let events = hear(&mut codex, json!({ "id": start["id"], "result": { "thread": { "id": "t1" } } }));
    assert_eq!(events, [Event::Conversation { id: "t1".into() }]);
    codex
}

#[test]
fn codex_lists_models_with_their_efforts() {
    let mut codex = Codex::new(launch("ask"));
    codex.start();
    codex.outgoing();
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let list = said(&mut codex).into_iter().find(|m| m["method"] == "model/list").unwrap();
    let events = hear(&mut codex, json!({ "id": list["id"], "result": { "data": [
        { "id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol", "description": "",
          "hidden": false, "isDefault": true, "defaultReasoningEffort": "medium",
          "supportedReasoningEfforts": [{ "reasoningEffort": "low", "description": "" },
                                        { "reasoningEffort": "medium", "description": "" }] },
        { "id": "secret", "model": "secret", "hidden": true }
    ], "nextCursor": null } }));
    let [Event::Models(models)] = &events[..] else { panic!("{events:?}") };
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].efforts, ["low", "medium"]);
    assert_eq!(models[0].default_effort.as_deref(), Some("medium"));
}

#[test]
fn codex_sends_images_by_path_and_the_chosen_settings() {
    let mut codex = open_codex("ask");
    let settings = Settings { model: Some("m".into()), effort: Some("high".into()), mode: "read-only".into() };
    assert!(codex.change(&settings));
    codex.send(&Prompt { before: String::new(), text: "look".into(), images: vec!["/project/a.png".into()] });
    let turn = &said(&mut codex)[0];
    assert_eq!(turn["method"], "turn/start");
    let params = &turn["params"];
    assert_eq!(params["input"][1], json!({ "type": "localImage", "path": "/project/a.png" }));
    assert_eq!((&params["model"], &params["effort"]), (&json!("m"), &json!("high")));
    assert_eq!(params["sandboxPolicy"]["type"], "readOnly");
}

#[test]
fn codex_gets_the_right_space_and_questions_for_each_mode() {
    for (mode, asks, who, space) in [
        ("ask-first", "on-request", "user", "read-only"), ("read-only", "on-request", "user", "read-only"), ("ask", "on-request", "user", "workspace-write"),
        ("auto", "on-request", "auto_review", "workspace-write"), ("full-access", "never", "user", "danger-full-access"), ("something new", "on-request", "user", "workspace-write"),
    ] {
        let mut codex = Codex::new(launch(mode));
        codex.start();
        codex.send(&prompt("hello"));
        said(&mut codex);
        hear(&mut codex, json!({ "id": 1, "result": {} }));
        let start = said(&mut codex).into_iter().find(|m| m["method"] == "thread/start").unwrap();
        let given = &start["params"];
        assert_eq!((&given["approvalPolicy"], &given["approvalsReviewer"], &given["sandbox"]), (&json!(asks), &json!(who), &json!(space)), "{mode}");
    }
}

#[test]
fn codex_keeps_a_prompt_until_the_conversation_is_open() {
    let mut codex = Codex::new(launch("ask"));
    codex.start();
    codex.send(&prompt("hello"));
    assert_eq!(said(&mut codex).len(), 1);
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let start = said(&mut codex).into_iter().find(|m| m["method"] == "thread/start").unwrap();
    hear(&mut codex, json!({ "id": start["id"], "result": { "thread": { "id": "t1" } } }));
    assert_eq!(said(&mut codex)[0]["params"]["input"][0]["text"], "hello");
}

#[test]
fn codex_gets_the_words_of_vriksh_apart_from_those_of_the_user() {
    let told = Prompt { before: "The project.\n\nCurrent user request:".into(), ..prompt("I am signed in") };
    for knows in [true, false] {
        let mut codex = open_codex("ask");
        codex.send(&told);
        let [first] = &said(&mut codex)[..] else { panic!("the message has to wait") };
        assert_eq!((&first["method"], &first["params"]["items"][0]["content"][0]["text"]), (&json!("thread/inject_items"), &json!(told.before)));
        let answer = if knows { json!({ "id": first["id"], "result": {} }) } else { json!({ "id": first["id"], "error": { "message": "unknown method" } }) };
        hear(&mut codex, answer);
        let turn = &said(&mut codex)[0];
        assert_eq!(turn["method"], "turn/start");
        let whole = if knows { told.text.clone() } else { format!("{}\n{}", told.before, told.text) };
        assert_eq!(turn["params"]["input"][0]["text"], json!(whole));
    }
}

#[test]
fn codex_asks_and_is_answered() {
    let mut codex = open_codex("ask");
    for (answer, decision) in
        [(Answer::Allow, "accept"), (Answer::AllowForChat, "acceptForSession"), (Answer::Deny, "decline")]
    {
        let events = hear(&mut codex, json!({
            "id": 7, "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "t1", "command": "cargo test", "reason": "to check" }
        }));
        let [Event::Ask { id, ask: Ask::Permission { detail, .. } }] = &events[..] else { panic!() };
        assert_eq!(detail, "cargo test");
        codex.answer(id, &answer);
        assert_eq!(said(&mut codex), [json!({ "id": 7, "result": { "decision": decision } })]);
        codex.answer(id, &answer);
        assert!(codex.outgoing().is_empty(), "a question is answered once");
    }
}

#[test]
fn codex_gives_only_the_access_that_was_asked_for() {
    let mut codex = open_codex("ask");
    let request = json!({
        "id": "x", "method": "item/permissions/requestApproval",
        "params": { "threadId": "t1", "permissions": { "network": { "enabled": true }, "fileSystem": null } }
    });
    hear(&mut codex, request.clone());
    codex.answer("\"x\"", &Answer::Allow);
    let result = &said(&mut codex)[0]["result"];
    assert_eq!(*result, json!({ "permissions": { "network": { "enabled": true } }, "scope": "turn" }));
    hear(&mut codex, request);
    codex.answer("\"x\"", &Answer::Deny);
    assert_eq!(said(&mut codex)[0]["result"]["permissions"], json!({}));
}

#[test]
fn codex_tells_once_that_the_limit_is_reached_and_does_nothing_else() {
    let mut codex = open_codex("ask");
    codex.send(&prompt("go"));
    codex.outgoing();
    let error = json!({ "message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded" });
    let first = hear(&mut codex, json!({ "method": "error", "params": {
        "threadId": "t1", "turnId": "u", "willRetry": false, "error": error } }));
    assert!(matches!(first[..], [Event::LimitReached { .. }]));
    let end = hear(&mut codex, json!({ "method": "turn/completed", "params": {
        "threadId": "t1", "turn": { "id": "u", "status": "failed", "error": error } } }));
    assert!(matches!(end[..], [Event::TurnEnded { outcome: Outcome::Failed, .. }]));
    assert!(codex.outgoing().is_empty());
}

#[test]
fn codex_stops_a_turn_even_before_it_has_a_name() {
    let mut codex = open_codex("ask");
    codex.send(&prompt("go"));
    codex.outgoing();
    codex.stop();
    assert!(codex.outgoing().is_empty());
    hear(&mut codex, json!({ "method": "turn/started", "params": { "threadId": "t1", "turn": { "id": "u" } } }));
    let stop = &said(&mut codex)[0];
    assert_eq!(stop["method"], "turn/interrupt");
    assert_eq!(stop["params"], json!({ "threadId": "t1", "turnId": "u" }));
}

#[test]
fn codex_keeps_helpers_out_of_the_chat_and_refuses_what_it_does_not_know() {
    let mut codex = open_codex("ask");
    let other = hear(&mut codex, json!({ "method": "item/agentMessage/delta",
        "params": { "threadId": "t2", "itemId": "i", "delta": "no" } }));
    assert!(other.is_empty());
    assert!(hear(&mut codex, json!({ "id": 9, "method": "something/new", "params": {} })).is_empty());
    assert_eq!(said(&mut codex)[0]["error"]["code"], -32601);
    assert!(codex.line("not json").is_empty());
}

#[test]
fn each_agent_uses_the_account_folder_that_was_chosen() {
    let own = || Launch { account_home: Some("/accounts/2".into()), ..launch("ask") };
    let home = |command: std::process::Command, name: &str| command.get_envs().find(|(key, _)| *key == name).and_then(|(_, value)| value.map(|v| v.to_owned()));
    let folder = Some("/accounts/2".into());
    assert_eq!(home(Codex::new(own()).command(), "CODEX_HOME"), folder);
    assert_eq!(home(Claude::new(own()).command(), "CLAUDE_CONFIG_DIR"), folder);
    assert_eq!(home(OpenCode::new(own()).command(), "XDG_DATA_HOME"), folder);
    assert_eq!(home(Claude::new(launch("ask")).command(), "CLAUDE_CONFIG_DIR"), None);
    assert_eq!(home(Claude::new(launch("ask")).command(), "CLAUDE_CODE_DISABLE_AUTO_MEMORY"), Some("1".into()));
}

#[test]
fn claude_starts_with_the_chosen_settings_and_keeps_skills() {
    let settings = Settings { model: Some("opus".into()), effort: Some("high".into()), mode: "plan".into() };
    let command = Claude::new(Launch { settings, resume: Some("c1".into()), ..launch("plan") }).command();
    let args: Vec<_> = command.get_args().map(|arg| arg.to_str().unwrap()).collect();
    for wanted in ["--model=opus", "--effort=high", "--resume=c1", "plan", "stdio"] {
        assert!(args.contains(&wanted), "{wanted} is missing from {args:?}");
    }
    assert!(!args.contains(&"--bare"));
    assert!(!args.iter().any(|arg| arg.contains("dangerously")));
}

/// As Claude Code 2.1.358 lists them. Older versions have no "builtin".
#[test]
fn claude_lists_the_users_skills_first_and_leaves_out_window_controls() {
    let mut claude = Claude::new(launch("default"));
    claude.start();
    let command = |name: &str, builtin: bool| if builtin { json!({ "name": name, "description": "", "builtin": true }) } else { json!({ "name": name }) };
    let commands = [command("simplify", true), command("model", true), command("__remote-workflow", true), command("docx", false)];
    let heard = hear(&mut claude, json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": "1", "response": { "commands": commands } } }));
    let skills = heard.iter().find_map(|event| match event {
        Event::Skills(skills) => Some(skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(skills, Some(vec!["docx", "simplify"]), "{heard:?}");
}

#[test]
fn claude_streams_text_and_shows_tools() {
    let mut claude = Claude::new(launch("default"));
    let stream = |event: Value| json!({ "type": "stream_event", "parent_tool_use_id": null, "event": event });
    hear(&mut claude, stream(json!({ "type": "message_start", "message": { "id": "m" } })));
    let text = hear(&mut claude, stream(json!({
        "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "Hi" } })));
    assert_eq!(text, [Event::Text { item: "m/1".into(), delta: "Hi".into() }]);
    let tool = hear(&mut claude, json!({ "type": "assistant", "message": { "content": [
        { "type": "tool_use", "id": "x", "name": "Bash", "input": { "command": "dir" } }] } }));
    assert!(matches!(&tool[..], [Event::Tool { detail, status: ToolStatus::Running, .. }] if detail == "dir"));
    let done = hear(&mut claude, json!({ "type": "user", "message": { "content": [
        { "type": "tool_result", "tool_use_id": "x", "is_error": true, "content": "denied" }] } }));
    assert!(matches!(&done[..], [Event::Tool { detail, status: ToolStatus::Failed, .. }] if detail == "dir\ndenied"));
}

#[test]
fn claude_remembers_a_yes_only_for_this_chat() {
    let mut claude = Claude::new(launch("default"));
    let rule = json!({ "type": "addRules", "behavior": "allow", "destination": "localSettings",
        "rules": [{ "toolName": "Bash", "ruleContent": "dir" }] });
    let mode = json!({ "type": "setMode", "mode": "acceptEdits", "destination": "session" });
    let events = hear(&mut claude, json!({ "type": "control_request", "request_id": "r", "request": {
        "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "dir" },
        "permission_suggestions": [rule, mode] } }));
    assert!(matches!(&events[..], [Event::Ask { ask: Ask::Permission { can_remember: true, .. }, .. }]));
    claude.answer("r", &Answer::AllowForChat);
    let response = &said(&mut claude)[0]["response"];
    assert_eq!(response["request_id"], "r");
    assert_eq!(response["response"]["updatedInput"]["command"], "dir");
    let updates = response["response"]["updatedPermissions"].as_array().unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0]["destination"], "session");
}

#[test]
fn claude_gets_answers_to_its_questions() {
    let mut claude = Claude::new(launch("default"));
    let events = hear(&mut claude, json!({ "type": "control_request", "request_id": "r", "request": {
        "subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": { "questions": [
            { "question": "Which?", "header": "Pick", "multiSelect": true,
              "options": [{ "label": "A", "description": "" }, { "label": "B", "description": "" }] }] } } }));
    let [Event::Ask { id, ask: Ask::Questions(questions) }] = &events[..] else { panic!() };
    let answers = BTreeMap::from([(questions[0].id.clone(), vec!["A".into(), "B".into()])]);
    claude.answer(id, &Answer::Answers(answers));
    let input = &said(&mut claude)[0]["response"]["response"]["updatedInput"];
    assert_eq!(input["answers"]["Which?"], "A, B");
    assert_eq!(input["questions"].as_array().unwrap().len(), 1);
}

#[test]
fn claude_tells_a_limit_from_a_stop() {
    let mut claude = Claude::new(launch("default"));
    hear(&mut claude, json!({ "type": "rate_limit_event",
        "rate_limit_info": { "status": "rejected", "resetsAt": 99, "rateLimitType": "five_hour" } }));
    let failed = json!({ "type": "result", "subtype": "success", "is_error": true, "result": "Limit reached" });
    let events = hear(&mut claude, failed);
    assert_eq!(events[0], Event::LimitReached { message: "Limit reached".into(), resets_at: Some(99) });
    claude.send(&prompt("go"));
    claude.stop();
    assert_eq!(said(&mut claude).last().unwrap()["request"]["subtype"], "interrupt");
    let events = hear(&mut claude, json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }));
    assert_eq!(events, [Event::TurnEnded { outcome: Outcome::Stopped, message: String::new() }]);
}

#[test]
fn claude_changes_the_model_while_running_but_restarts_for_effort_or_no_checks() {
    let mut claude = Claude::new(launch("default"));
    let settings = |model: &str, effort: Option<&str>, mode: &str| Settings {
        model: Some(model.into()),
        effort: effort.map(Into::into),
        mode: mode.into(),
    };
    assert!(claude.change(&settings("sonnet", None, "plan")));
    let changes = said(&mut claude);
    assert_eq!(changes[0]["request"], json!({ "subtype": "set_model", "model": "sonnet" }));
    assert_eq!(changes[1]["request"], json!({ "subtype": "set_permission_mode", "mode": "plan" }));
    assert!(!claude.change(&settings("sonnet", Some("max"), "plan")));
    assert!(!claude.change(&settings("sonnet", Some("max"), "bypassPermissions")));
}

/// Beside another chat an agent only reads, and brings along as little as possible.
#[test]
fn a_side_chat_starts_light_and_changes_nothing() {
    let side = |mode: &str| Launch { side: true, ..launch(mode) };
    let command = Claude::new(side("default")).command();
    let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    for arg in ["--tools=Read,Grep,Glob", "--strict-mcp-config", "--system-prompt=Read project.md"] {
        assert!(args.iter().any(|a| a == arg), "{args:?}");
    }
    assert!(!args.iter().any(|a| a.starts_with("--append-system-prompt")));
    let left_out = "--disallowedTools=Workflow,ScheduleWakeup,ListAgents,ReportFindings";
    assert!(!args.iter().any(|a| a == left_out));
    assert!(Claude::new(launch("default")).command().get_args().any(|a| a == left_out), "a main chat has the others");

    let mut codex = Codex::new(side("full-access"));
    codex.start();
    codex.outgoing();
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let start = said(&mut codex).into_iter().find(|m| m["method"] == "thread/start").unwrap();
    assert_eq!((&start["params"]["sandbox"], &start["params"]["approvalPolicy"]), (&json!("read-only"), &json!("never")));
    hear(&mut codex, json!({ "id": start["id"], "result": { "thread": { "id": "t1" } } }));
    codex.send(&prompt("How far?"));
    assert_eq!(said(&mut codex)[0]["params"]["sandboxPolicy"], json!({ "type": "readOnly" }));

    let command = OpenCode::new(side("allow")).command();
    let config = command.get_envs().find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT").unwrap().1.unwrap().to_string_lossy().into_owned();
    let config: Value = serde_json::from_str(&config).unwrap();
    assert_eq!((&config["permission"]["edit"], &config["permission"]["bash"]), (&json!("deny"), &json!("deny")));
}

#[test]
fn every_agent_tells_its_to_do_list() {
    let list = |done: Option<ToolStatus>| vec![Event::Plan(vec![
        Point { text: "Write the parser".into(), status: Some(ToolStatus::Done) },
        Point { text: "Test it".into(), status: done },
    ])];
    let mut codex = open_codex("ask");
    let told = json!({ "method": "turn/plan/updated", "params": { "threadId": "t1", "turnId": "u1", "plan": [
        { "step": "Write the parser", "status": "completed" }, { "step": "Test it", "status": "inProgress" }] } });
    assert_eq!(hear(&mut codex, told), list(Some(ToolStatus::Running)));

    let mut opencode = open_opencode(Settings::default());
    let told = json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s", "update": { "sessionUpdate": "plan", "entries": [
        { "content": "Write the parser", "priority": "high", "status": "completed" }, { "content": "Test it", "priority": "low", "status": "pending" }] } } });
    assert_eq!(hear(&mut opencode, told), list(None));

    let mut claude = Claude::new(launch("default"));
    let step = |id: &str, name: &str, input: Value| json!({ "type": "assistant", "message": { "id": "m", "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } });
    let result = |id: &str, said: &str| json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": said }] } });
    let todos = json!({ "todos": [{ "content": "Write the parser", "status": "completed" }, { "content": "Test it", "status": "in_progress" }] });
    assert_eq!(hear(&mut claude, step("a", "TodoWrite", todos))[..1], list(Some(ToolStatus::Running))[..]);

    let mut claude = Claude::new(launch("default"));
    for (id, text) in [("1", "Write the parser"), ("2", "Test it")] {
        hear(&mut claude, step(id, "TaskCreate", json!({ "subject": text, "description": "" })));
        hear(&mut claude, result(id, &format!("Task #{id} created successfully: {text}")));
    }
    assert_eq!(hear(&mut claude, step("c", "TaskUpdate", json!({ "taskId": "1", "status": "completed" })))[..1], list(None)[..]);
}

fn choice(id: &str, current: &str, all: &[&str]) -> Value {
    let options: Vec<_> = all.iter().map(|value| json!({ "value": value, "name": value })).collect();
    json!({ "id": id, "currentValue": current, "options": options })
}

fn open_opencode(settings: Settings) -> OpenCode {
    let mut opencode = OpenCode::new(Launch { settings, ..launch("ask") });
    opencode.start();
    hear(&mut opencode, json!({ "id": 1, "result": {} }));
    assert_eq!(said(&mut opencode)[1]["method"], "session/new");
    hear(&mut opencode, json!({ "id": 2, "result": { "sessionId": "s", "configOptions": [
        choice("model", "a", &["a", "b"]), choice("mode", "build", &["build", "plan"])] } }));
    opencode
}

#[test]
fn opencode_chooses_the_model_before_its_effort_and_both_before_the_prompt() {
    let settings = Settings { model: Some("b".into()), effort: Some("high".into()), mode: "ask".into() };
    let mut opencode = open_opencode(settings);
    opencode.send(&prompt("hello"));
    let model = said(&mut opencode);
    assert_eq!((model.len(), &model[0]["params"]["value"]), (1, &json!("b")));
    let events = hear(&mut opencode, json!({ "id": 3, "result": { "configOptions": [
        choice("model", "b", &["a", "b"]), choice("effort", "low", &["low", "high"]),
        choice("mode", "build", &["build", "plan"])] } }));
    let [Event::Models(models)] = &events[..] else { panic!("{events:?}") };
    assert_eq!(models[1].efforts, ["low", "high"]);
    let effort = said(&mut opencode);
    assert_eq!((effort.len(), &effort[0]["params"]["value"]), (1, &json!("high")));
    hear(&mut opencode, json!({ "id": 4, "result": {} }));
    let turn = &said(&mut opencode)[0];
    assert_eq!(turn["method"], "session/prompt");
    assert_eq!(turn["params"]["prompt"][0]["text"], "Read project.md");
    assert_eq!(turn["params"]["prompt"][1]["text"], "hello");
}

#[test]
fn opencode_chooses_a_model_that_is_listed_in_a_group() {
    let grouped = json!({ "id": "model", "currentValue": "x/a", "options": [
        { "group": "x", "name": "X", "options": [{ "value": "x/a", "name": "A" }] }, { "group": "y", "name": "Y", "options": [{ "value": "y/b", "name": "B" }] },
    ] });
    let mut opencode = OpenCode::new(Launch { settings: Settings { model: Some("y/b".into()), effort: None, mode: "ask".into() }, ..launch("ask") });
    opencode.start();
    hear(&mut opencode, json!({ "id": 1, "result": {} }));
    said(&mut opencode);
    hear(&mut opencode, json!({ "id": 2, "result": { "sessionId": "s", "configOptions": [grouped] } }));
    let model = &said(&mut opencode)[0];
    assert_eq!((&model["method"], &model["params"]["value"]), (&json!("session/set_config_option"), &json!("y/b")));
}

#[test]
fn opencode_gets_a_command_alone_and_its_instructions_with_the_next_message() {
    let mut opencode = open_opencode(Settings { mode: "ask".into(), ..Settings::default() });
    opencode.send(&prompt("/review now"));
    let turn = said(&mut opencode).into_iter().find(|m| m["method"] == "session/prompt").unwrap();
    assert_eq!(turn["params"]["prompt"], json!([{ "type": "text", "text": "/review now" }]));
    hear(&mut opencode, json!({ "id": turn["id"], "result": { "stopReason": "end_turn" } }));
    opencode.send(&prompt("hello"));
    let turn = &said(&mut opencode)[0];
    assert_eq!(turn["params"]["prompt"][0]["text"], "Read project.md");
    assert_eq!(turn["params"]["prompt"][1]["text"], "hello");
    // Only the agent reads the first part, and the user's own words stay apart.
    assert_eq!((&turn["params"]["prompt"][0]["annotations"]["audience"], &turn["params"]["prompt"][1]["annotations"]), (&json!(["assistant"]), &Value::Null));
    hear(&mut opencode, json!({ "id": turn["id"], "result": { "stopReason": "end_turn" } }));
    opencode.send(&Prompt { before: "The chat so far".into(), ..prompt("go on") });
    let blocks = said(&mut opencode)[0]["params"]["prompt"].clone();
    assert_eq!((&blocks[0]["text"], &blocks[0]["annotations"]["audience"], &blocks[1]["text"]), (&json!("The chat so far"), &json!(["assistant"]), &json!("go on")));
}

#[test]
fn opencode_asks_by_default_and_an_empty_turn_is_a_failure() {
    let rules = |mode: &str| {
        let command = OpenCode::new(launch(mode)).command();
        let value = command.get_envs().find(|(key, _)| *key == "OPENCODE_CONFIG_CONTENT").unwrap().1.unwrap();
        serde_json::from_str::<Value>(value.to_str().unwrap()).unwrap()["permission"].clone()
    };
    assert_eq!(rules("something unknown")["bash"], "ask");
    assert_eq!(rules("allow"), "allow");
    let mut opencode = open_opencode(Settings { mode: "ask".into(), ..Settings::default() });
    opencode.send(&prompt("go"));
    let events = hear(&mut opencode, json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    assert!(matches!(&events[..], [Event::TurnEnded { outcome: Outcome::Failed, .. }]));
    opencode.send(&prompt("again"));
    opencode.stop();
    let events = hear(&mut opencode, json!({ "id": 4, "result": { "stopReason": "end_turn" } }));
    assert!(matches!(&events[..], [Event::TurnEnded { outcome: Outcome::Stopped, .. }]));
}

#[test]
fn the_token_for_calls_is_never_on_a_command_line() {
    let link = vriksh_core::link::Link { url: "http://127.0.0.1:9/mcp".into(), token: "secret-token".into() };
    let launch = Launch { link: Some(link), ..launch("ask") };
    let commands = [Claude::new(launch.clone()).command(), Codex::new(launch.clone()).command(), OpenCode::new(launch.clone()).command()];
    for command in commands {
        let line: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(!line.join(" ").contains("secret-token"), "{line:?}");
    }
    // Claude Code gets it by its input. On the command line, a server of the user that is out of reach would hold up the first message.
    let command = Claude::new(launch.clone()).command();
    assert!(!command.get_args().any(|a| a.to_string_lossy().starts_with("--mcp-config")));
    assert!(!command.get_envs().any(|(_, value)| value.is_some_and(|v| v == "secret-token")));
    let mut claude = Claude::new(launch.clone());
    claude.start();
    let asked = said(&mut claude);
    let tools = asked.iter().find(|m| m["request"]["subtype"] == "mcp_set_servers").unwrap();
    assert_eq!(tools["request"]["servers"]["vriksh"]["headers"]["Authorization"], "Bearer secret-token");
    let mut answer = |response: Value| hear(&mut claude, json!({ "type": "control_response", "response": { "subtype": "success", "request_id": tools["request_id"], "response": response } }));
    assert!(answer(json!({ "added": ["vriksh"], "removed": [], "errors": {} })).is_empty());
    assert!(matches!(&answer(json!({ "added": ["vriksh"], "errors": { "vriksh": "refused" } }))[..], [Event::Warning(_)]));

    let mut opencode = OpenCode::new(launch);
    opencode.start();
    opencode.outgoing();
    hear(&mut opencode, json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
    let server = &said(&mut opencode)[0]["params"]["mcpServers"][0];
    assert_eq!(server["headers"][0]["value"], "Bearer secret-token");
}

/// The exact words Codex used when nobody was signed in.
#[test]
fn codex_turns_a_401_into_a_sign_in_and_hides_the_fallback() {
    const SAID: &str = "Falling back from WebSockets to HTTPS transport. unexpected status 401 Unauthorized: Missing bearer or basic \
                        authentication in header, url: wss://api.openai.com/v1/responses, cf-ray: a6eea01f4ca621f3-BBI";
    let mut codex = Codex::new(launch("ask"));
    let mut warn = |text: &str| codex.line(&serde_json::json!({ "method": "warning", "params": { "message": text } }).to_string());
    assert!(matches!(warn(SAID).as_slice(), [Event::SignInNeeded { message }] if !message.contains("401")));
    assert_eq!(warn("Falling back from WebSockets to HTTPS transport. stream disconnected before completion"), []);
    // Another service that refuses its own sign-in says nothing about the Codex account.
    let other = "MCP server notes failed: 401 Unauthorized, url: https://notes.example.invalid";
    assert_eq!(warn(other), [Event::Warning(other.into())]);
    let error = serde_json::json!({ "method": "error", "params": { "willRetry": true, "error": { "message": SAID } } });
    assert!(matches!(codex.line(&error.to_string()).as_slice(), [Event::SignInNeeded { .. }]));
}

#[test]
fn going_back_to_the_usual_model_really_does() {
    let picked = |model: Option<&str>| Settings { model: model.map(Into::into), effort: None, mode: "ask".into() };
    // Claude Code and OpenCode read their own settings only when they start.
    let mut claude = Claude::new(Launch { settings: picked(Some("opus")), ..launch("default") });
    assert!(claude.change(&picked(Some("haiku"))) && !claude.change(&picked(None)));
    let mut opencode = open_opencode(picked(Some("b")));
    assert!(!opencode.change(&picked(None)));

    let mut codex = Codex::new(launch("ask"));
    codex.start();
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let thread = said(&mut codex).iter().find(|m| m["method"] == "thread/start").unwrap()["id"].clone();
    let events = hear(&mut codex, json!({ "id": thread, "result": { "thread": { "id": "t" }, "model": "gpt-a" } }));
    assert!(events.contains(&Event::UsualModel { id: "gpt-a".into() }) && events.contains(&Event::Using { model: "gpt-a".into() }));
    assert!(codex.change(&picked(Some("gpt-b"))) && codex.change(&picked(None)));
    codex.send(&prompt("go"));
    assert_eq!(said(&mut codex)[0]["params"]["model"], "gpt-a");
}

/// Recorded from Claude Code 2.1.358 with a server that refuses connections.
#[test]
fn claude_tells_why_it_waits_and_refuses_what_it_does_not_know() {
    let mut claude = Claude::new(launch("default"));
    let mut retry = json!({ "type": "system", "subtype": "api_retry", "attempt": 6, "max_retries": 10, "retry_delay_ms": 16555,
        "error_status": null, "error": "unknown", "session_id": "s" });
    assert_eq!(hear(&mut claude, retry.clone()), [Event::Waiting("Cannot reach its server, trying again (6 of 10)".into())]);
    retry["error_status"] = json!(529);
    assert_eq!(hear(&mut claude, retry), [Event::Waiting("Its server has trouble (529), trying again (6 of 10)".into())]);
    // A long file on its way shows no text, but it is a sign of life.
    let part = json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "{" } });
    assert_eq!(hear(&mut claude, json!({ "type": "stream_event", "event": part })), [Event::Alive]);
    hear(&mut claude, json!({ "type": "control_request", "request_id": "x", "request": { "subtype": "trust_folder" } }));
    let answer = said(&mut claude).pop().unwrap();
    assert_eq!((&answer["response"]["request_id"], &answer["response"]["subtype"]), (&json!("x"), &json!("error")));
}

/// Another agent that speaks the same protocol, with only what is its own.
#[derive(Default)]
struct Other;

impl vriksh_core::acp::Maker for Other {
    fn command(&self, launch: &Launch) -> std::process::Command {
        std::process::Command::new(&launch.program)
    }
    fn choices(&self) -> &'static [&'static str] {
        &["mode"]
    }
    fn choice(&self, _: &str, settings: &Settings) -> Option<String> {
        Some(format!("own-{}", settings.mode))
    }
    fn starts_again(&self, _: &str, _: &str) -> bool {
        false
    }
    fn no_reply(&self) -> &'static str {
        "Other said nothing."
    }
}

#[test]
fn another_agent_with_the_same_protocol_only_brings_its_own_part() {
    let mut other = vriksh_core::acp::Acp::<Other>::new(launch("ask"));
    other.start();
    hear(&mut other, json!({ "id": 1, "result": {} }));
    hear(&mut other, json!({ "id": 2, "result": { "sessionId": "s", "configOptions": [
        choice("model", "a", &["a"]), choice("mode", "x", &["x", "own-ask", "own-plan"])] } }));
    let chosen = said(&mut other);
    assert_eq!(chosen.last().unwrap()["params"]["value"], "own-ask");
    hear(&mut other, json!({ "id": 3, "result": {} }));
    assert!(other.change(&Settings { mode: "plan".into(), ..Settings::default() }), "it needs no new start");
    assert_eq!(said(&mut other)[0]["params"]["value"], "own-plan");
    hear(&mut other, json!({ "id": 4, "result": {} }));
    other.send(&prompt("hello"));
    assert_eq!(said(&mut other)[0]["method"], "session/prompt");
    let events = hear(&mut other, json!({ "id": 5, "result": { "stopReason": "end_turn" } }));
    assert!(matches!(&events[..], [Event::TurnEnded { outcome: Outcome::Failed, message }] if message == "Other said nothing."));
}

fn open_grok(settings: Settings, resume: Option<&str>) -> (Grok, Value) {
    let mut grok = Grok::new(Launch { settings, resume: resume.map(Into::into), ..launch("ask") });
    grok.start();
    said(&mut grok);
    // No "authenticate": with an old sign-in it could open a browser by itself.
    hear(&mut grok, json!({ "id": 1, "result": { "_meta": { "defaultAuthMethodId": "cached_token" } } }));
    let opened = said(&mut grok).remove(0);
    let events = hear(&mut grok, json!({ "id": 2, "result": { "sessionId": "g", "configOptions": [
        choice("model", "a", &["a", "b"]), choice("reasoning_effort", "low", &["low", "high"])] } }));
    assert!(events.contains(&Event::Conversation { id: resume.unwrap_or("g").into() }));
    let Some(Event::Models(models)) = events.iter().find(|e| matches!(e, Event::Models(_))) else { panic!("{events:?}") };
    assert_eq!(models[0].efforts, ["low", "high"]);
    (grok, opened)
}

fn in_mode(mode: &str) -> Settings {
    Settings { mode: mode.into(), ..Settings::default() }
}

#[test]
fn grok_is_always_told_what_it_may_do_without_asking() {
    for (mode, all, auto) in [("ask", false, false), ("something unknown", false, false), ("plan", false, false), ("auto", false, true), ("allow", true, false)] {
        for resume in [None, Some("old")] {
            let (_, opened) = open_grok(in_mode(mode), resume);
            let meta = &opened["params"]["_meta"];
            assert_eq!((&meta["yoloMode"], &meta["autoMode"]), (&json!(all), &json!(auto)), "{mode}");
            // Only a new conversation takes instructions.
            assert_eq!(meta["rules"], if resume.is_none() { json!("Read project.md") } else { Value::Null });
        }
    }
    let command = Grok::new(Launch { account_home: Some("/accounts/2".into()), ..launch("ask") }).command();
    let given: BTreeMap<_, _> = command.get_envs().filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?))).collect();
    assert_eq!(given["GROK_HOME"], "/accounts/2");
    for name in ["GROK_CLAUDE_RULES_ENABLED", "GROK_CURSOR_HOOKS_ENABLED", "GROK_MEMORY", "GROK_REMEMBER_TOOL_APPROVALS"] {
        assert_eq!(given[name], "0");
    }
    assert!(!command.get_args().any(|arg| arg.to_string_lossy().contains("approve")));
}

#[test]
fn grok_plans_before_a_prompt_and_sends_nothing_if_it_cannot() {
    let (mut grok, _) = open_grok(in_mode("plan"), None);
    grok.send(&prompt("go"));
    let first = said(&mut grok);
    assert_eq!((first.len(), &first[0]["method"], &first[0]["params"]["modeId"]), (1, &json!("session/set_mode"), &json!("plan")));
    hear(&mut grok, json!({ "id": first[0]["id"], "result": {} }));
    let turn = said(&mut grok).remove(0);
    assert_eq!((&turn["method"], &turn["params"]["prompt"]), (&json!("session/prompt"), &json!([{ "type": "text", "text": "go" }])));
    // The user accepts the plan, and it leaves the mode to carry it out.
    let events = hear(&mut grok, json!({ "id": 0, "method": "_x.ai/exit_plan_mode", "params": { "planContent": "1. Bake" } }));
    assert!(matches!(&events[..], [Event::Ask { ask: Ask::Permission { detail, .. }, .. }] if detail == "1. Bake"));
    grok.answer("0", &Answer::Allow);
    assert_eq!(said(&mut grok)[0]["result"], json!({ "outcome": "approved" }));
    hear(&mut grok, json!({ "method": "session/update", "params": { "update": { "sessionUpdate": "current_mode_update", "currentModeId": "default" } } }));
    hear(&mut grok, json!({ "id": turn["id"], "result": { "stopReason": "end_turn" } }));
    grok.send(&prompt("more"));
    let again = said(&mut grok).remove(0);
    assert_eq!(again["params"]["modeId"], "plan");
    let events = hear(&mut grok, json!({ "id": again["id"], "error": { "code": -32603, "message": "no such mode" } }));
    assert!(matches!(&events[..], [Event::TurnEnded { outcome: Outcome::Failed, .. }]));
    assert!(said(&mut grok).is_empty(), "nothing is sent outside of the mode");
}

#[test]
fn grok_never_gets_more_than_the_user_allowed() {
    let link = vriksh_core::link::Link { url: "http://127.0.0.1:9/mcp".into(), token: "t".into() };
    let mut grok = Grok::new(Launch { link: Some(link), ..launch("ask") });
    let options = json!([
        { "optionId": "enable-always-approve", "kind": "allow_once" }, { "optionId": "always-allow", "kind": "allow_always" },
        { "optionId": "allow-once", "kind": "allow_once" }, { "optionId": "allow-edits-session", "kind": "allow_always" },
        { "optionId": "reject-once", "kind": "reject_once" }]);
    let mut ask = |tool: Value, answer: Option<Answer>| {
        let events = hear(&mut grok, json!({ "id": 7, "method": "session/request_permission", "params": { "toolCall": tool, "options": options } }));
        assert_eq!(events.len(), usize::from(answer.is_some()));
        if let Some(answer) = answer {
            grok.answer("7", &answer);
        }
        said(&mut grok)[0]["result"]["outcome"]["optionId"].clone()
    };
    let command = json!({ "kind": "execute", "rawInput": { "command": "dir" } });
    assert_eq!(ask(command.clone(), Some(Answer::Allow)), "allow-once");
    assert_eq!(ask(command.clone(), Some(Answer::AllowForChat)), "allow-edits-session");
    assert_eq!(ask(command, Some(Answer::Deny)), "reject-once");
    // Vriksh's own tools need no question. A server that only sounds alike does.
    assert_eq!(ask(json!({ "rawInput": { "tool_name": "vriksh__search_documents" } }), None), "allow-once");
    assert_eq!(ask(json!({ "rawInput": { "tool_name": "vrikshy__search" } }), Some(Answer::Deny)), "reject-once");
}

#[test]
fn grok_asks_questions_and_says_when_a_limit_or_sign_in_is_missing() {
    let (mut grok, _) = open_grok(in_mode("ask"), None);
    grok.send(&prompt("go"));
    let turn = said(&mut grok).remove(0)["id"].clone();
    let question = json!({ "id": 5, "method": "x.ai/ask_user_question", "params": { "questions": [
        { "question": "Colour?", "options": [{ "label": "Red", "description": "" }] }, { "question": "Size?", "options": [{ "label": "S", "description": "" }] }] } });
    let events = hear(&mut grok, question.clone());
    assert!(matches!(&events[..], [Event::Ask { ask: Ask::Questions(all), .. }] if all.len() == 2 && all[0].options[0].0 == "Red"));
    let given = [("Colour?", "Red"), ("Size?", "as large as a house")].map(|(q, a)| (q.to_owned(), vec![a.to_owned()]));
    grok.answer("5", &Answer::Answers(given.into()));
    assert_eq!(said(&mut grok)[0]["result"], json!({ "outcome": "accepted", "answers": { "Colour?": ["Red"], "Size?": ["Other"] },
        "annotations": { "Size?": { "notes": "as large as a house" } } }));
    hear(&mut grok, question);
    grok.stop();
    assert_eq!(said(&mut grok)[0]["result"], json!({ "outcome": "cancelled" }));
    // Messages of its own that nobody needs are passed over.
    assert!(hear(&mut grok, json!({ "method": "_x.ai/session/recap", "params": {} })).is_empty());
    let data = "API error (status 429 Too Many Requests): Try again at five.";
    let events = hear(&mut grok, json!({ "id": turn, "error": { "code": -32003, "message": "Rate limited", "data": data } }));
    assert!(matches!(&events[..], [Event::LimitReached { message, .. }, Event::TurnEnded { outcome: Outcome::Failed, .. }] if message == "Try again at five."));

    let mut grok = Grok::new(launch("ask"));
    grok.start();
    hear(&mut grok, json!({ "id": 1, "result": { "_meta": { "defaultAuthMethodId": null } } }));
    let events = hear(&mut grok, json!({ "id": 2, "error": { "code": -32000, "message": "Authentication required", "data": "no auth method id provided" } }));
    assert!(matches!(&events[..], [Event::SignInNeeded { message }, _] if message == "Grok Build is not signed in."));
}

#[test]
fn a_skill_of_the_user_reaches_each_agent_in_its_own_way() {
    use vriksh_core::skills::Kept;
    let kept = Kept { name: "reports".into(), description: "Writes reports".into(), folder: "/kept/reports/skills/reports".into() };
    let with = || Launch { skills: vec![kept.clone()], ..launch("ask") };
    let said = |command: std::process::Command| {
        let words: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let config = command.get_envs().find(|e| e.0 == "OPENCODE_CONFIG_CONTENT").and_then(|e| e.1).map(|v| v.to_string_lossy().into_owned());
        (words, config.unwrap_or_default())
    };
    let (words, _) = said(Claude::new(with()).command());
    let at = words.iter().position(|w| w == "--plugin-dir").unwrap();
    assert_eq!(words[at + 1], "/kept/reports");
    let (_, config) = said(OpenCode::new(with()).command());
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(config["skills"]["paths"], serde_json::json!(["/kept/reports/skills"]));
    let (words, config) = (said(Claude::new(launch("ask")).command()).0, said(OpenCode::new(launch("ask")).command()).1);
    assert!(!words.contains(&"--plugin-dir".into()) && !config.contains("skills"));

    let mut codex = Codex::new(with());
    codex.start();
    codex.line(r#"{"id":1,"result":{}}"#);
    let sent = codex.outgoing().join("\n");
    let (roots, list) = (sent.find("skills/extraRoots/set").unwrap(), sent.find("skills/list").unwrap());
    assert!(roots < list && sent.contains("/kept/reports/skills"), "{sent}");
}

/// Recorded from Claude Code 2.1.358, with other numbers.
#[test]
fn claude_tells_its_limits_and_each_token_once() {
    let mut claude = Claude::new(launch("default"));
    hear(&mut claude, json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "app-1", "response": { "models": [{ "value": "opus" }] } } }));
    let asked: Vec<_> = said(&mut claude).iter().map(|m| m["request"]["subtype"].clone()).collect();
    assert_eq!(asked, ["get_settings", "get_usage"]);
    let window = |used: f64| json!({ "utilization": used, "utilization_precise": used, "resets_at": "2026-12-25T09:30:00+00:00", "limit_dollars": null });
    let limits = json!({ "five_hour": window(7.0), "seven_day": window(1.0), "seven_day_opus": null, "extra_usage": { "utilization": null } });
    let answer = |response| json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "app-usage", "response": response } });
    let limit = |label: &str, used_percent| Usage { label: label.into(), used_percent, resets_at: Some(1_798_191_000) };
    assert_eq!(hear(&mut claude, answer(json!({ "rate_limits": limits }))), [Event::Usage(vec![limit("5-hour limit", 7.0), limit("Weekly · all models", 1.0)])]);
    assert_eq!(hear(&mut claude, answer(json!({ "rate_limits_available": false, "rate_limits": null }))), []);
    // Older versions do not know the question. That is no news for the user.
    assert_eq!(hear(&mut claude, json!({ "type": "control_response", "response": { "subtype": "error", "request_id": "app-usage", "error": "unknown" } })), []);

    // The list by model is a running total.
    let result = |read: u64| json!({ "type": "result", "subtype": "success",
        "usage": { "input_tokens": 5, "cache_creation_input_tokens": 10, "cache_read_input_tokens": 100, "output_tokens": 7 },
        "modelUsage": { "a": { "inputTokens": read, "outputTokens": 7, "cacheReadInputTokens": 100, "cacheCreationInputTokens": 10 }, "helper": { "inputTokens": 1, "outputTokens": 1 } } });
    let tokens = |fresh, again, written| Event::Tokens(Tokens { fresh, again, written, partly: false });
    assert_eq!(hear(&mut claude, result(5))[0], tokens(16, 100, 8));
    assert_eq!(hear(&mut claude, result(25))[0], tokens(20, 0, 0));
    // One that goes on may begin with what was used before, so the first turn counts by itself.
    let mut claude = Claude::new(Launch { resume: Some("s".into()), ..launch("default") });
    assert_eq!(hear(&mut claude, result(9_000))[0], tokens(15, 100, 7));
    assert_eq!(hear(&mut claude, result(9_004))[0], tokens(4, 0, 0));
}

#[test]
fn codex_and_opencode_count_each_token_once() {
    let used = |input: u64, cached: u64, output: u64| json!({ "inputTokens": input, "cachedInputTokens": cached, "outputTokens": output, "reasoningOutputTokens": 1, "totalTokens": input + output });
    let told = |total: Value, last: Value| json!({ "method": "thread/tokenUsage/updated", "params": { "turnId": "u", "tokenUsage": { "total": total, "last": last } } });
    let tokens = |fresh, again, written, partly| Event::Tokens(Tokens { fresh, again, written, partly });
    let mut codex = Codex::new(launch("ask"));
    // The size of the conversation is what the last step read and wrote.
    assert_eq!(hear(&mut codex, told(used(100, 60, 5), used(100, 60, 5))), [tokens(40, 60, 5, false), Event::Size(105)]);
    assert_eq!(hear(&mut codex, told(used(100, 60, 5), used(100, 60, 5))), [Event::Size(105)], "the same total again");
    assert_eq!(hear(&mut codex, told(used(220, 160, 9), used(120, 100, 4))), [tokens(20, 100, 4, false), Event::Size(124)]);
    let mut codex = Codex::new(Launch { resume: Some("t".into()), ..launch("ask") });
    assert_eq!(hear(&mut codex, told(used(900, 0, 9), used(120, 100, 4))), [Event::Size(124)], "from before");
    hear(&mut codex, json!({ "method": "turn/started", "params": { "turn": { "id": "u" } } }));
    assert_eq!(hear(&mut codex, told(used(950, 10, 9), used(50, 10, 0))), [tokens(40, 10, 0, false), Event::Size(50)]);

    let mut opencode = open_opencode(Settings::default());
    opencode.send(&prompt("go"));
    let usage = json!({ "inputTokens": 10, "outputTokens": 3, "thoughtTokens": 2, "cachedReadTokens": 50, "totalTokens": 65 });
    let events = hear(&mut opencode, json!({ "id": 3, "result": { "stopReason": "end_turn", "usage": usage } }));
    assert_eq!(events[0], tokens(10, 50, 5, true));
}

/// What a command said when it worked is kept for the next agent. A failed one tells it in its own row.
#[test]
fn the_output_of_a_command_that_worked_is_told_by_each_agent() {
    let output = |events: &[Event]| events.iter().find_map(|event| if let Event::Output { text, .. } = event { Some(text.clone()) } else { None });
    let long = format!("{}212 passed", "w\u{f6}rds ".repeat(1000));

    let mut claude = Claude::new(launch("default"));
    let run = |claude: &mut Claude, tool: &str, input: Value, failed: bool| {
        hear(claude, json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "x", "name": tool, "input": input }] } }));
        hear(claude, json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "x", "is_error": failed, "content": long }] } }))
    };
    let said = output(&run(&mut claude, "Bash", json!({ "command": "cargo test" }), false)).unwrap();
    assert!(said.ends_with("212 passed") && said.len() <= 3000);
    assert_eq!(output(&run(&mut claude, "Bash", json!({ "command": "cargo test" }), true)), None);
    assert_eq!(output(&run(&mut claude, "Read", json!({ "file_path": "a.rs" }), false)), None, "a file can be read again");

    let mut codex = open_codex("ask");
    let mut item = |status: &str| {
        let item = json!({ "type": "commandExecution", "id": "c", "command": "cargo test", "status": status, "aggregatedOutput": "212 passed\n" });
        output(&hear(&mut codex, json!({ "method": "item/completed", "params": { "threadId": "t1", "turnId": "u1", "item": item } })))
    };
    assert_eq!((item("completed").as_deref(), item("failed")), (Some("212 passed"), None));
    // Why it failed stands in its row, without the signs for a terminal.
    let odd = json!({ "type": "commandExecution", "id": "d", "command": "cargo run", "status": "failed", "aggregatedOutput": "\u{1b}[?9001h\u{1b}[2J\u{1b}[Hno port\u{1b}]0;codex.exe\u{7}\u{1b}[?25h\r\n" });
    let told = hear(&mut codex, json!({ "method": "item/completed", "params": { "threadId": "t1", "turnId": "u1", "item": odd } }));
    assert!(matches!(&told[..], [Event::Tool { detail, .. }] if detail == "cargo run\n\nno port"), "{told:?}");

    let mut opencode = open_opencode(Settings::default());
    let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "kind": "execute", "status": "completed", "rawInput": { "command": "cargo test" },
        "content": [{ "type": "content", "content": { "type": "text", "text": "212 passed" } }] });
    assert_eq!(output(&hear(&mut opencode, json!({ "method": "session/update", "params": { "sessionId": "s", "update": update } }))).as_deref(), Some("212 passed"));
}

#[test]
fn each_agent_says_when_it_shortened_the_conversation() {
    let mut claude = Claude::new(launch("default"));
    let told = json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "auto", "pre_tokens": 150_000 } });
    assert_eq!(hear(&mut claude, told), [Event::Shortened]);

    let mut codex = open_codex("ask");
    let item = |thread: &str| json!({ "method": "item/completed", "params": { "threadId": thread, "turnId": "u1", "item": { "type": "contextCompaction", "id": "c" } } });
    assert_eq!(hear(&mut codex, item("t1")), [Event::Shortened]);
    assert_eq!(hear(&mut codex, item("a helper of Codex")), []);

    let update = |method: &str, update: Value| json!({ "method": method, "params": { "sessionId": if method.starts_with('_') { "g" } else { "s" }, "update": update } });
    let mut opencode = open_opencode(Settings::default());
    assert_eq!(hear(&mut opencode, update("session/update", json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": "in_progress" }))), []);
    assert_eq!(hear(&mut opencode, update("session/update", json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": "completed" }))), [Event::Shortened]);
    let marker = json!({ "sessionUpdate": "session_info_update", "_meta": { "opencode/compaction": { "status": "completed", "messageId": "m", "reason": "auto" } } });
    assert_eq!(hear(&mut opencode, update("session/update", marker)), [Event::Shortened]);

    let mut grok = open_grok(Settings::default(), None).0;
    assert_eq!(hear(&mut grok, update("_x.ai/session/update", json!({ "sessionUpdate": "auto_compact_completed", "tokens_after": 9000 }))), [Event::Shortened]);
}

#[test]
fn claude_takes_a_message_while_it_works() {
    let mut claude = Claude::new(launch("default"));
    assert!(claude.command().get_args().any(|arg| arg == "--replay-user-messages"));
    claude.send(&prompt("first"));
    assert!(claude.add("7", &Prompt { images: vec!["/project/a.png".into()], ..prompt("second") }));
    let all = said(&mut claude);
    let name = all[1]["uuid"].clone();
    assert!(name.is_string() && all[0]["uuid"].is_null(), "{all:?}");
    let words = all[1]["message"]["content"].as_str().unwrap();
    assert!(words.starts_with("second") && words.contains("/project/a.png"));
    assert!(!claude.add("8", &prompt("third")), "only one can be on its way");
    // It repeats the first one too, which is no news.
    assert!(hear(&mut claude, json!({ "type": "user", "uuid": "x", "isReplay": true, "message": { "content": "first" } })).is_empty());
    let read = hear(&mut claude, json!({ "type": "user", "uuid": name, "isReplay": true, "message": { "content": "second" } }));
    assert_eq!(read, [Event::Taken { id: "7".into() }]);
    let end = hear(&mut claude, json!({ "type": "result", "subtype": "success", "result": "done" }));
    assert_eq!(end.last(), Some(&Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }));
    claude.outgoing();

    // It came during the last words, so the next turn begins with it.
    claude.send(&prompt("third"));
    assert!(claude.add("9", &prompt("fourth")));
    let late = said(&mut claude)[1]["uuid"].clone();
    assert_ne!(late, name);
    let end = hear(&mut claude, json!({ "type": "result", "subtype": "success", "result": "done" }));
    assert_eq!(end[end.len() - 2..], [Event::TurnEnded { outcome: Outcome::Finished, message: String::new() }, Event::Taken { id: "9".into() }]);
    assert!(hear(&mut claude, json!({ "type": "user", "uuid": late, "isReplay": true, "message": { "content": "fourth" } })).is_empty());

    // After a failure nothing is said of it, so it is kept.
    assert!(claude.add("10", &prompt("fifth")));
    let end = hear(&mut claude, json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["no"] }));
    assert!(matches!(end.last(), Some(Event::TurnEnded { outcome: Outcome::Failed, .. })), "{end:?}");
}

#[test]
fn codex_takes_a_message_while_it_works() {
    let mut codex = open_codex("ask");
    codex.send(&prompt("first"));
    codex.outgoing();
    // Before the turn has a name.
    assert!(codex.add("7", &prompt("second")));
    assert!(codex.outgoing().is_empty());
    hear(&mut codex, json!({ "method": "turn/started", "params": { "threadId": "t1", "turn": { "id": "u" } } }));
    let steer = &said(&mut codex)[0];
    assert_eq!(steer["method"], "turn/steer");
    assert_eq!(steer["params"], json!({ "threadId": "t1", "expectedTurnId": "u", "input": [{ "type": "text", "text": "second" }] }));
    assert_eq!(hear(&mut codex, json!({ "id": steer["id"], "result": { "turnId": "u" } })), [Event::Taken { id: "7".into() }]);
    assert!(codex.add("8", &prompt("third")));
    let steer = &said(&mut codex)[0];
    let late = hear(&mut codex, json!({ "id": steer["id"], "error": { "code": -32600, "message": "no active turn to steer" } }));
    assert_eq!(late, [Event::NotTaken { id: "8".into() }]);
    // The turn ends before it had a name.
    hear(&mut codex, json!({ "method": "turn/completed", "params": { "threadId": "t1", "turn": { "id": "u", "status": "completed" } } }));
    assert!(codex.add("9", &prompt("fourth")));
    let end = hear(&mut codex, json!({ "method": "turn/completed", "params": { "threadId": "t1", "turn": { "id": "u", "status": "completed" } } }));
    assert_eq!(end.last(), Some(&Event::NotTaken { id: "9".into() }));
}

#[test]
fn the_others_take_no_message_while_they_work() {
    let (mut grok, _) = open_grok(in_mode("ask"), None);
    assert!(!grok.add("1", &prompt("second")));
    assert!(!open_opencode(in_mode("ask")).add("1", &prompt("second")));
}

/// A version that failed its trial keeps its instructions, and has nothing to change something with.
#[test]
fn an_agent_that_may_only_talk_has_no_tools_to_write() {
    let talks = |mode: &str| Launch { only_talks: true, ..launch(mode) };
    let claude = Claude::new(talks("default"));
    let command = claude.command();
    let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    for arg in ["--tools=Read,Grep,Glob", "--strict-mcp-config", "--append-system-prompt=Read project.md"] {
        assert!(args.iter().any(|a| a == arg), "{args:?}");
    }
    let mut codex = Codex::new(talks("full-access"));
    codex.start();
    codex.outgoing();
    hear(&mut codex, json!({ "id": 1, "result": {} }));
    let start = said(&mut codex).into_iter().find(|m| m["method"] == "thread/start").unwrap();
    assert_eq!((&start["params"]["sandbox"], &start["params"]["approvalPolicy"]), (&json!("read-only"), &json!("never")));
    let command = OpenCode::new(talks("allow")).command();
    let config = command.get_envs().find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT").unwrap().1.unwrap().to_string_lossy().into_owned();
    assert_eq!(serde_json::from_str::<Value>(&config).unwrap()["permission"]["edit"], "deny");
    assert!(claude.only_talks() && codex.only_talks() && OpenCode::new(talks("ask")).only_talks() && Grok::new(talks("ask")).only_talks());
    assert!(!Grok::new(launch("ask")).only_talks());
}

#[test]
fn opencode_gets_the_models_of_this_pc_only_when_there_are_some() {
    let config = |local: Vec<vriksh_core::free::Local>| -> Value {
        let command = OpenCode::new(Launch { local, ..launch("ask") }).command();
        let given = command.get_envs().find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT").and_then(|(_, value)| value).unwrap();
        serde_json::from_str(given.to_str().unwrap()).unwrap()
    };
    assert!(config(Vec::new()).get("provider").is_none());
    let with = config(vec![vriksh_core::free::Local { name: "someone/garden:9b".into(), room: 32_768 }]);
    let here = &with["provider"]["this-pc"];
    assert_eq!(here["options"]["baseURL"], "http://127.0.0.1:11434/v1");
    assert_eq!(here["models"]["vriksh-someone-garden:9b"]["limit"]["context"], 32_768);
    assert_eq!(with["permission"]["edit"], "ask", "the rules stay");
}

/// What a helper did, in short: the step it belongs to, its title or "said", and what about.
fn inside(events: &[Event]) -> Vec<(String, String, String)> {
    let mut all = Vec::new();
    for event in events {
        let Event::Within { step, event } = event else { continue };
        let (title, about) = match &**event {
            Event::Tool { title, detail, status, .. } => (format!("{title} {status:?}"), detail.clone()),
            Event::Message { text, .. } => ("said".into(), text.clone()),
            other => panic!("{other:?}"),
        };
        all.push((step.clone(), title, about));
    }
    all
}

fn did(step: &str, title: &str, about: &str) -> (String, String, String) {
    (step.into(), title.into(), about.into())
}

#[test]
fn what_a_helper_of_claude_does_belongs_to_the_step_that_started_it() {
    let mut claude = Claude::new(launch("default"));
    let uses = |claude: &mut Claude, from: Option<&str>, id: &str, name: &str, input: Value| {
        hear(claude, json!({ "type": "assistant", "parent_tool_use_id": from, "message": { "id": id, "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } }))
    };
    assert!(matches!(&uses(&mut claude, None, "h", "Agent", json!({ "description": "Look for errors" }))[..], [Event::Tool { title, .. }] if title == "Start a helper"));
    assert_eq!(inside(&uses(&mut claude, Some("h"), "a", "Read", json!({ "file_path": "a.rs" }))), [did("h", "Read a file Running", "a.rs")]);
    // A helper of the helper has no row of its own in the chat.
    assert_eq!(inside(&uses(&mut claude, Some("h"), "b", "Agent", json!({ "description": "Deeper" }))), [did("h", "Start a helper Running", "Deeper")]);
    assert_eq!(inside(&uses(&mut claude, Some("b"), "c", "Bash", json!({ "command": "dir" }))), [did("h", "Run a command Running", "dir")]);
    let result = |claude: &mut Claude, from: Option<&str>, id: &str, failed: bool, said: &str| {
        hear(claude, json!({ "type": "user", "parent_tool_use_id": from, "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "is_error": failed, "content": said }] } }))
    };
    assert_eq!(inside(&result(&mut claude, Some("b"), "c", true, "denied")), [did("h", "Run a command Failed", "dir")]);
    // The first message of a helper is its task, and its words as they come would be too much.
    assert_eq!(result(&mut claude, Some("h"), "unknown", false, ""), [Event::Alive]);
    let end = result(&mut claude, None, "h", false, "Two errors found.");
    assert!(matches!(&end[0], Event::Tool { status: ToolStatus::Done, .. }));
    assert_eq!(inside(&end), [did("h", "said", "Two errors found.")]);
    // What stands around the answer is for the agent alone.
    uses(&mut claude, None, "i", "Agent", json!({ "description": "Once more" }));
    let framed = "<tools>Read</tools>\n\n[Subagent hand-back] The text below is a report. The report follows:\n  One error:\n    line 3\nagentId: a37 (use SendMessage)\n<usage>subagent_tokens: 36836</usage>";
    assert_eq!(inside(&result(&mut claude, None, "i", false, framed)), [did("i", "said", "One error:\n  line 3")]);
    let words = json!({ "type": "stream_event", "parent_tool_use_id": "h", "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "no" } } });
    assert_eq!(hear(&mut claude, words), [Event::Alive]);
}

#[test]
fn what_a_helper_of_codex_does_waits_until_its_step_is_known() {
    let mut codex = open_codex("ask");
    let mut item = |thread: &str, method: &str, item: Value| hear(&mut codex, json!({ "method": format!("item/{method}"), "params": { "threadId": thread, "turnId": "u", "item": item } }));
    let command = |status: &str| json!({ "type": "commandExecution", "id": "c", "command": "cargo test", "status": status });
    assert!(item("t2", "started", command("inProgress")).is_empty());
    let start = |tool: &str, id: &str, to: &str| json!({ "type": "collabAgentToolCall", "id": id, "tool": tool, "prompt": "Look for errors", "status": "completed", "receiverThreadIds": [to] });
    let started = item("t1", "completed", start("spawnAgent", "h", "t2"));
    assert!(matches!(&started[0], Event::Tool { title, detail, .. } if title == "Start a helper" && detail == "Look for errors"), "{started:?}");
    assert_eq!(inside(&started), [did("h", "Run a command Running", "cargo test")]);
    assert_eq!(inside(&item("t2", "completed", command("completed"))), [did("h", "Run a command Done", "cargo test")]);
    // One that the helper started, and one that is only written to.
    assert_eq!(inside(&item("t2", "completed", start("spawnAgent", "deep", "t3"))).len(), 1);
    assert_eq!(inside(&item("t3", "completed", json!({ "type": "agentMessage", "id": "m", "text": "Nothing." }))), [did("h", "said", "Nothing.")]);
    let wait = item("t1", "completed", start("wait", "w", "t2"));
    assert!(matches!(&wait[..], [Event::Tool { title, .. }] if title == "Wait for helpers"), "{wait:?}");
    assert_eq!(inside(&item("t2", "completed", command("completed")))[0].0, "h");
}

#[test]
fn a_running_command_tells_what_it_says() {
    let mut codex = open_codex("ask");
    let more = hear(&mut codex, json!({ "method": "item/commandExecution/outputDelta", "params": { "threadId": "t1", "turnId": "u", "itemId": "c", "delta": "one\n" } }));
    assert_eq!(more, [Event::Saying { item: "c".into(), text: "one\n".into(), all: false }]);
    let mut opencode = open_opencode(Settings::default());
    let mut update = |of: &str, id: &str, status: &str, said: &str| {
        let content = json!([{ "type": "content", "content": { "type": "text", "text": said } }]);
        hear(&mut opencode, json!({ "method": "session/update", "params": { "sessionId": of, "update": { "sessionUpdate": "tool_call_update", "toolCallId": id, "kind": "execute", "status": status, "rawInput": { "command": "cargo test" }, "content": content } } }))
    };
    let saying = |events: &[Event], said: &str| matches!(&events[..], [Event::Tool { .. }, Event::Saying { item, text, all: true }] if item == "c" && text == said);
    assert!(saying(&update("s", "c", "in_progress", "one"), "one"));
    // The name of another conversation: a helper of the agent.
    assert_eq!(inside(&update("s2", "x", "in_progress", "no")), [did("c", "Run a command Running", "cargo test")]);
    assert!(saying(&update("s", "c", "failed", "one\ntwo"), "one\ntwo"));
    assert_eq!(update("s2", "y", "in_progress", "no"), [Event::Alive], "nothing goes on that it could belong to");
}

#[test]
fn claude_must_stay_for_work_in_the_background() {
    let mut agent = Claude::new(launch("default"));
    let tasks = |tasks: Value| json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": tasks });
    assert!(!agent.must_stay());
    hear(&mut agent, tasks(json!([{ "task_id": "w", "ambient": true }])));
    assert!(!agent.must_stay(), "something of its own");
    hear(&mut agent, tasks(json!([{ "task_id": "a" }, { "task_id": "b" }])));
    assert!(agent.must_stay());
    hear(&mut agent, tasks(json!([])));
    assert!(!agent.must_stay());
    hear(&mut agent, json!({ "type": "system", "subtype": "task_started", "task_id": "c" }));
    assert!(agent.must_stay());
    hear(&mut agent, json!({ "type": "system", "subtype": "task_notification", "task_id": "c", "status": "completed" }));
    assert!(!agent.must_stay());
    hear(&mut agent, json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "t", "name": "ScheduleWakeup", "input": {} }] } }));
    assert!(agent.must_stay(), "it wakes up by itself");
}

#[test]
fn claude_tells_how_long_a_shortened_chat_is() {
    let mut agent = Claude::new(launch("default"));
    let events = hear(&mut agent, json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "manual", "pre_tokens": 250_000, "post_tokens": 9_000 } }));
    assert_eq!(events, [Event::Shortened, Event::Size(9_000)]);
    let events = hear(&mut agent, json!({ "type": "system", "subtype": "compact_boundary" }));
    assert_eq!(events, [Event::Shortened]);
}
