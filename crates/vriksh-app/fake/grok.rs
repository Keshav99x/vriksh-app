//! Speaks like `grok agent stdio`, without a model or a real account. The tests start it instead.
//!
//! `account.txt` in its folder is the sign-in. "limit", "write", "question" and "tool" do what they say, and
//! everything else is repeated together with how the session was opened.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

fn say(mut message: Value) {
    message["jsonrpc"] = "2.0".into();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn answer(id: &Value, result: Value) {
    say(json!({ "id": id, "result": result }));
}

fn options(model: &str, effort: &str) -> Value {
    let choice = |value: &str| json!({ "value": value, "name": value.to_uppercase() });
    json!([
        { "id": "model", "category": "model", "currentValue": model, "options": [choice("grok-a"), choice("grok-b")] },
        { "id": "reasoning_effort", "category": "thought_level", "currentValue": effort, "options": [choice("low"), choice("high")] },
    ])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let beside = |what: &str| fs::read_to_string(std::env::current_exe().unwrap().with_extension(what)).ok();
    // One that is not from a test is the real folder of whoever runs the tests. It is never touched.
    let home = std::env::var_os("GROK_HOME").map(PathBuf::from).filter(|home| home.starts_with(std::env::temp_dir()));
    let account = || match &home {
        Some(home) => fs::read_to_string(home.join("account.txt")).ok(),
        None => beside("account").or(Some("usual@example.invalid".into())),
    };
    match (args.as_slice(), &home) {
        (["--version"], _) => return println!("grok {} (abcdef)", beside("version").unwrap_or("0.0.0".into())),
        (["login"], Some(home)) => {
            while !home.join("finish.txt").exists() {
                std::thread::sleep(Duration::from_millis(5));
            }
            return fs::rename(home.join("finish.txt"), home.join("account.txt")).unwrap();
        }
        (["logout"], Some(home)) => return fs::remove_file(home.join("account.txt")).unwrap(),
        // Not the folder of a test, so there is nothing to sign out of.
        (["logout"], None) => std::process::exit(2),
        (["agent", "--no-leader", "stdio"], _) => {}
        // The real one takes any other word as a prompt, which opens a browser or uses the limit.
        _ => {
            fs::write(std::env::current_exe().unwrap().with_extension("prompted"), args.join(" ")).unwrap();
            std::process::exit(2)
        }
    }
    // Like the real one, it only learns of a sign-in when it starts.
    let signed_in = account().is_some();
    let (mut model, mut effort, mut mode) = ("grok-a".to_owned(), "low".to_owned(), "default".to_owned());
    let (mut meta, mut prompt) = (Value::Null, Value::Null);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let message: Value = serde_json::from_str(&line).unwrap();
        let (id, params) = (&message["id"], &message["params"]);
        let update = |update: Value| say(json!({ "method": "session/update", "params": { "sessionId": "g-1", "update": update } }));
        let reply = |prompt: &Value, text: &str| {
            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }));
            answer(prompt, json!({ "stopReason": "end_turn" }));
        };
        match message["method"].as_str() {
            Some("initialize") => answer(id, json!({ "protocolVersion": 1, "_meta": { "defaultAuthMethodId": signed_in.then_some("cached_token") } })),
            Some("session/new" | "session/resume") if !signed_in => {
                say(json!({ "id": id, "error": { "code": -32000, "message": "Authentication required", "data": "no auth method id provided" } }));
            }
            Some("session/new" | "session/resume") => {
                meta = params["_meta"].clone();
                say(json!({ "method": "_x.ai/session/info", "params": { "anything": true } }));
                answer(id, json!({ "sessionId": "g-1", "configOptions": options(&model, &effort), "modes": { "currentModeId": mode } }));
            }
            Some("session/set_config_option") => {
                let value = params["value"].as_str().unwrap().to_owned();
                if params["configId"] == "model" { model = value } else { effort = value }
                answer(id, json!({ "configOptions": options(&model, &effort) }));
            }
            Some("session/set_mode") => {
                mode = params["modeId"].as_str().unwrap().to_owned();
                answer(id, json!({}));
            }
            Some("session/prompt") => {
                prompt = id.clone();
                let blocks = params["prompt"].as_array().unwrap();
                let text = blocks.last().unwrap()["text"].as_str().unwrap();
                let task = text.split_once("</project>\n\n").map_or(text, |(_, task)| task);
                // What Vriksh adds after the words of the user is not the task.
                let task = task.split("\n\n[Vriksh: before anything else").next().unwrap_or_default();
                match task {
                    "limit" => say(json!({ "id": id, "error": { "code": -32003, "message": "Rate limited",
                        "data": { "http_status": 429, "message": "API error (status 429 Too Many Requests): subscription:free-usage-exhausted" } } })),
                    "write" => say(json!({ "id": "ask", "method": "session/request_permission", "params": { "sessionId": "g-1",
                        "toolCall": { "toolCallId": "w", "kind": "execute", "title": "Execute `del a.txt`", "rawInput": { "variant": "Bash", "command": "del a.txt" } },
                        "options": [
                            { "optionId": "enable-always-approve", "name": "Always", "kind": "allow_once" },
                            { "optionId": "allow-once", "name": "Yes", "kind": "allow_once" },
                            { "optionId": "reject-once", "name": "No", "kind": "reject_once" },
                        ] } })),
                    "question" => say(json!({ "id": "ask", "method": "_x.ai/ask_user_question", "params": { "sessionId": "g-1", "toolCallId": "q",
                        "questions": [{ "question": "Which colour?", "options": [{ "label": "Red", "description": "Warm" }, { "label": "Blue", "description": "Cold" }] }] } })),
                    _ => reply(id, &format!("did {task} with {model} {effort} in {mode}, all allowed: {}, rules: {}", meta["yoloMode"], meta["rules"].is_string())),
                }
            }
            Some("session/cancel") => answer(&prompt, json!({ "stopReason": "cancelled" })),
            _ if *id == "ask" => reply(&prompt, &format!("I heard {}", message["result"])),
            _ => {}
        }
    }
}
