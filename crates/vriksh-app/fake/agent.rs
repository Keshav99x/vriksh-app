//! Speaks like Claude Code, without a model. The tests start it in place of the real one.
//!
//! "call <task>" asks another agent through the app and repeats its answer.
//! "find", "map" and "make" use the search tools and write a file.
//!
//! A helper does what its task says: "wait", "write" (asks first), "limit", or anything else, which it repeats.

use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn say(value: Value) {
    println!("{value}");
}

/// Claude Code tells when it reads a message.
fn repeat(message: &Value) {
    if message["uuid"].is_string() {
        say(json!({ "type": "user", "uuid": message["uuid"], "isReplay": true, "message": message["message"] }));
    }
}

fn write(name: &str, text: &str) {
    say(json!({ "type": "stream_event", "event": { "type": "message_start", "message": { "id": name } } }));
    say(json!({ "type": "stream_event", "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } } }));
}

fn finish(text: &str) {
    say(json!({ "type": "system", "subtype": "init", "session_id": "s" }));
    write("m", text);
    say(json!({ "type": "result", "subtype": "success", "is_error": false, "result": text }));
}

/// Uses one of the app's tools the way an agent would, and returns what it answered.
fn call(config: &str, tool: &str, arguments: Value) -> String {
    let config: Value = serde_json::from_str(config).unwrap();
    let server = &config["mcpServers"]["vriksh"];
    let token = server["headers"]["Authorization"].as_str().unwrap();
    let host = server["url"].as_str().unwrap().strip_prefix("http://").unwrap().strip_suffix("/mcp").unwrap();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }).to_string();
    let mut stream = TcpStream::connect(host).unwrap();
    write!(stream, "POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: {token}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    // The answer is an event when it may take long, and plain otherwise.
    let last = said.lines().next_back().filter(|l| l.starts_with('{'));
    let data = said.lines().filter_map(|l| l.strip_prefix("data: ")).next_back().or(last).unwrap_or("{}");
    let answer: Value = serde_json::from_str(data).unwrap();
    if let Some(error) = answer["error"]["message"].as_str() {
        return format!("no such tool: {error}");
    }
    let failed = answer["result"]["isError"] == true;
    format!("{}: {}", if failed { "failed" } else { "answer" }, answer["result"]["content"][0]["text"].as_str().unwrap_or(&said))
}

fn ask(config: &str, task: &str) -> String {
    let (agent, rest) = task.split_once(' ').unwrap();
    let (model, rest) = rest.strip_prefix("model=").and_then(|r| r.split_once(' ')).map_or((Value::Null, rest), |(m, r)| (m.into(), r));
    call(config, "ask_another_agent", json!({ "agent": agent, "task": rest, "model": model }))
}

/// What a file next to this program says, for pictures.
fn beside(what: &str) -> Option<String> {
    std::fs::read_to_string(std::env::current_exe().ok()?.with_extension(what)).ok()
}

/// Signing in and out, with `account.txt` in the account's folder. Without a folder somebody is signed in already.
/// The test ends a sign-in by writing an address to `finish.txt`.
fn auth(what: &str) {
    // One that is not from a test is the real folder of whoever runs the tests. It is never touched.
    let given = |name| std::env::var_os(name).map(std::path::PathBuf::from).filter(|home| home.starts_with(std::env::temp_dir()));
    let own = given("CLAUDE_CONFIG_DIR").or(given("XDG_DATA_HOME"));
    let who = own.as_ref().map_or(beside("account").or(Some("usual@example.invalid".to_owned())), |f| std::fs::read_to_string(f.join("account.txt")).ok());
    match (what, own) {
        ("status", _) => println!("{}", json!({ "loggedIn": who.is_some(), "email": who })),
        ("list", _) => println!("\n{} credentials", u8::from(who.is_some())),
        ("login", Some(folder)) => {
            let finish = folder.join("finish.txt");
            // It goes when the folder of the test is gone.
            while !finish.exists() && folder.exists() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = std::fs::rename(finish, folder.join("account.txt"));
        }
        ("logout", Some(folder)) => std::fs::remove_file(folder.join("account.txt")).unwrap(),
        _ => {}
    }
}

/// As OpenCode. Like the real one, it only learns when it starts which services have a key.
/// Without a folder of a test it says nothing, and the test gives the models itself.
/// "wait" is answered once the test has written `go.txt` in the account's folder.
fn opencode() {
    let own = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|home| home.starts_with(std::env::temp_dir()));
    let choice = |id: &str, name: &str| json!({ "value": id, "name": name });
    let mut models = vec![choice("opencode/big-pickle", "Big Pickle")];
    if own.as_ref().is_some_and(|own| own.join("account.txt").exists()) {
        models.push(choice("openrouter/garden", "Garden"));
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if own.is_none() {
            continue;
        }
        let message: Value = serde_json::from_str(&line).unwrap();
        let result = match message["method"].as_str() {
            Some("session/new" | "session/resume") => json!({ "sessionId": "o-1", "configOptions": [{ "id": "model", "currentValue": "opencode/big-pickle", "options": models }] }),
            Some("session/prompt") => {
                // It must not stay when the test has failed.
                let start = std::time::Instant::now();
                while start.elapsed() < Duration::from_secs(60) && !own.as_ref().is_some_and(|own| own.join("go.txt").exists()) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                say(json!({ "method": "session/update", "params": { "sessionId": "o-1", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "done" } } } }));
                json!({ "stopReason": "end_turn" })
            }
            _ => json!({ "protocolVersion": 1 }),
        };
        if !message["id"].is_null() {
            say(json!({ "id": message["id"], "result": result }));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        return println!("{}", beside("version").unwrap_or("0.0.0".into()));
    }
    // As Vriksh itself, started again.
    if args.len() == 1 {
        return std::fs::write(std::env::current_exe().unwrap().with_extension("again"), "").unwrap();
    }
    // As a new version of Vriksh that starts, ends at once, or never shows a window.
    if args.get(1).is_some_and(|a| a == "--started") {
        let how = beside("new").unwrap_or_default();
        let _ = std::fs::write(std::env::current_exe().unwrap().with_file_name("data").join("chats.db"), "changed by the new version");
        match how.as_str() {
            "good" => std::fs::write(&args[2], "").unwrap(),
            "hangs" => std::thread::sleep(Duration::from_secs(60)),
            _ => std::process::exit(3),
        }
        return;
    }
    if args.get(1).is_some_and(|a| a == "--runs") {
        while std::fs::exists(&args[2]).unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(20));
        }
        return;
    }
    if args.get(1).is_some_and(|a| a == "auth") {
        return auth(&args[2]);
    }
    if args.get(1).is_some_and(|a| a == "acp") {
        return opencode();
    }
    // What OpenCode offers.
    if args.get(1).is_some_and(|a| a == "models") {
        let about = |id: &str, cost: u32| println!("{id}\n{}", serde_json::to_string_pretty(&json!({ "id": id, "cost": { "input": cost, "output": cost }, "capabilities": { "toolcall": true } })).unwrap());
        about("opencode/big-pickle", 0);
        return about("opencode/claude-opus-5-6", 5);
    }
    let mut config = None;
    let model = args.iter().find_map(|a| a.strip_prefix("--model=")).unwrap_or("usual").to_owned();
    let mode = args.iter().position(|a| a == "--permission-mode").map(|at| args[at + 1].clone()).unwrap_or_default();
    let mut current = model;
    let (sender, lines) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = sender.send(serde_json::from_str(&line).unwrap());
        }
    });
    let mut later = std::collections::VecDeque::new();
    while let Some(message) = later.pop_front().or_else(|| lines.recv().ok()) {
        let id = message["request_id"].clone();
        let request = &message["request"];
        match message["type"].as_str().unwrap_or_default() {
            "control_request" => {
                if let Some(model) = request["model"].as_str() {
                    current = model.to_owned();
                }
                if request["subtype"] == "mcp_set_servers" {
                    config = Some(json!({ "mcpServers": request["servers"] }).to_string());
                }
                // A test can make it name a light model, which takes a moment.
                let light = request["subtype"] == "initialize" && std::fs::exists("light.txt").unwrap_or(false);
                if light {
                    std::thread::sleep(Duration::from_millis(400));
                }
                let mut models = json!([{ "value": "default", "displayName": "Default" }, { "value": "small", "displayName": "Small One" }]);
                if light {
                    models.as_array_mut().unwrap().push(json!({ "value": "haiku", "displayName": "Haiku 5.5", "supportedEffortLevels": ["low", "high"] }));
                }
                let mut response = if request["subtype"] == "initialize" { json!({ "models": models }) } else { json!({}) };
                // A test can give it commands of its own.
                if let Some(commands) = std::fs::read_to_string("commands.json").ok().filter(|_| request["subtype"] == "initialize") {
                    response["commands"] = serde_json::from_str(&commands).unwrap();
                }
                say(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": response } }));
            }
            "user" => {
                let said = message["message"]["content"].as_str().unwrap_or_default();
                repeat(&message);
                // A test can keep what it was really given.
                if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open("given.txt") {
                    write!(file, "{said}\n----\n").unwrap();
                }
                // Vriksh wants a message turned into a skill. A test can make it wait, and says what it answers.
                if said.starts_with("Make a skill out of the user's message") {
                    while std::fs::exists("hold.txt").unwrap_or(false) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    finish(&std::fs::read_to_string("draft.txt").unwrap_or("I would rather not.".into()));
                    continue;
                }
                if said.starts_with("Select historical notes to move out of project.md.") {
                    while std::fs::exists("hold.txt").unwrap_or(false) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    finish(&std::fs::read_to_string("compact-selection.json").unwrap_or("[]".into()));
                    continue;
                }
                // What the app says about the project is not the task.
                let task = said.split_once("</project>\n\n").map_or(said, |(_, task)| task);
                let task = task.split_once("The user asks you:\n").map_or(task, |(_, task)| task.trim_start());
                // Neither is what it adds after the user's words.
                let task = task.split("\n\n[Vriksh: before anything else").next().unwrap_or_default().to_owned();
                let task = if task.contains("Current user request:\nargs") { "args".to_owned() } else { task };
                // A test can make it leave one message without an answer.
                if std::fs::remove_file("quiet.txt").is_ok() {
                    continue;
                }
                match (task.split_once(' '), &config) {
                    (Some(("call", rest)), Some(config)) => {
                        let (config, rest) = (config.clone(), rest.to_owned());
                        std::thread::spawn(move || finish(&ask(&config, &rest)));
                    }
                    (Some(("browse", rest)), Some(config)) => {
                        let (tool, given) = rest.split_once(' ').unwrap();
                        // Vriksh may add a request of its own after the input.
                        let given = serde_json::Deserializer::from_str(given).into_iter().next().unwrap().unwrap();
                        finish(&call(config, tool, given))
                    }
                    (Some(("find", rest)), Some(config)) => finish(&call(config, "search_documents", json!({ "question": rest }))),
                    (Some(("map", rest)), Some(config)) => finish(&call(config, "code_map", json!({ "name": rest }))),
                    (Some(("make", name)), _) => {
                        std::fs::write(name, "The kitten sleeps for twenty hours.\n".repeat(200)).unwrap();
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "w", "name": "Write", "input": {} }] } }));
                        finish("made");
                    }
                    // "put a.txt=red; b.txt=" writes one file and deletes the other, and leaves a note about it.
                    (Some(("put", files)), _) => {
                        for file in files.split("; ") {
                            let (name, text) = file.split_once('=').unwrap();
                            if text.is_empty() { std::fs::remove_file(name).unwrap() } else { std::fs::write(name, format!("{text}\n")).unwrap() }
                        }
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "w", "name": "Write", "input": {} }] } }));
                        finish(&format!("I put {files}.\n\n```vriksh-notes\n{{\"why\": \"files\", \"decisions\": [\"Bright colours\"], \"changes\": {}}}\n```", json!(files.split("; ").map(|file| format!("{file} was put")).collect::<Vec<_>>())));
                    }
                    // Works on a list of three until the test lets it go on.
                    _ if task.starts_with("work") => {
                        let list = |marks: [&str; 3]| json!({ "points": format!("[{}] Read the plan\n[{}] Plant the seeds\n[{}] Water them", marks[0], marks[1], marks[2]) });
                        say(json!({ "type": "system", "subtype": "init", "session_id": "s" }));
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "l", "name": "mcp__vriksh__todo_list", "input": list(["x", ">", " "]) }] } }));
                        say(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "l", "content": "" }] } }));
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "t", "name": "Bash", "input": { "command": "plant --all" } }] } }));
                        while std::fs::remove_file("go.txt").is_err() {
                            // A message that comes meanwhile is read at once.
                            match lines.try_recv() {
                                Ok(more) if more["uuid"].is_string() => {
                                    repeat(&more);
                                    write(more["uuid"].as_str().unwrap(), &format!("Also: {}", more["message"]["content"].as_str().unwrap()));
                                }
                                Ok(more) => later.push_back(more),
                                Err(_) => {}
                            }
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        say(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "planted" }] } }));
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "m", "name": "mcp__vriksh__todo_list", "input": list(["x"; 3]) }] } }));
                        finish("All seeds are in the ground.");
                    }
                    (Some(("/compact", _)), _) => {
                        std::thread::sleep(Duration::from_millis(200));
                        say(json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "manual", "pre_tokens": 250_000, "post_tokens": 8_100 } }));
                        say(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "" }));
                    }
                    // As long as a real one needs for its first word.
                    _ if task == "think" => {
                        std::thread::sleep(Duration::from_millis(700));
                        finish("Thought.");
                    }
                    // A helper goes on in the background, or ends.
                    _ if task == "leave a helper" || task == "end the helper" => {
                        let all = if task.starts_with("leave") { json!([{ "task_id": "b", "task_type": "local_agent", "description": "Waters" }]) } else { json!([]) };
                        say(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": all }));
                        finish("done");
                    }
                    // A program goes on, which ends when the test takes the file away.
                    _ if task == "leave a program" => {
                        std::fs::write("runs.txt", "").unwrap();
                        std::process::Command::new(std::env::current_exe().unwrap()).args(["--runs", "runs.txt"]).spawn().unwrap();
                        finish("done");
                    }
                    (Some(("say", rest)), _) => finish(rest),
                    // Reads nothing until the test lets it go on.
                    _ if task == "write a poem" => {
                        while std::fs::remove_file("go.txt").is_err() {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        finish("A poem.");
                    }
                    _ if task == "args" => finish(&args.join("\n")),
                    (_, None) if task == "wait" => {
                        say(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "t", "name": "Bash", "input": { "command": "sleep" } }] } }));
                        std::thread::sleep(Duration::from_secs(60));
                    }
                    _ if task == "ask to write" || task == "write" && config.is_none() => say(json!({ "type": "control_request", "request_id": "ask", "request": {
                        "subtype": "can_use_tool", "tool_name": "Write", "input": { "file_path": "a.txt", "content": "x" } } })),
                    _ if task == "limit" => {
                        say(json!({ "type": "assistant", "error": "rate_limit", "message": { "content": [] } }));
                        say(json!({ "type": "result", "subtype": "success", "is_error": true, "result": "All used up." }));
                    }
                    _ => finish(&format!("did {task} with {current} in {mode}, can call: {}", config.is_some())),
                }
            }
            "control_response" => finish(&format!("write was {}", message["response"]["response"]["behavior"].as_str().unwrap_or("?"))),
            _ => {}
        }
    }
}
