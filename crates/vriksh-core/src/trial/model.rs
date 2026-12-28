//! A stand-in for a model on this PC. It speaks the three ways in which agents talk to a model, and does nothing but ask
//! for one small file to be written, so that a trial needs no account, no internet and none of anybody's limits.

use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The name that the agents know it by.
pub const MODEL: &str = "vriksh-trial";
/// In front of each of our messages, before its number.
pub const STEP: &str = "vriksh trial step ";
/// What it says once the agent has told it how the file went.
pub const DONE: &str = "Finished step ";

/// What it saw, to tell a trial that went wrong from one that never came this far.
#[derive(Debug, Default)]
pub struct Seen {
    /// It asked the agent to write a file.
    pub asked: usize,
    /// What the agent told it about the file.
    pub heard: String,
    /// Tools of an agent in which none was found that writes.
    pub no_tool: Vec<String>,
    /// Addresses that it does not know.
    pub unknown: Vec<String>,
}

pub struct Model {
    pub port: u16,
    pub seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
}

impl Model {
    /// `file` names the file of each step, with its whole path.
    pub fn start(file: impl Fn(u32) -> String + Send + Sync + 'static) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let (seen, stop) = (Arc::new(Mutex::new(Seen::default())), Arc::new(AtomicBool::new(false)));
        let (told, ended, file) = (seen.clone(), stop.clone(), Arc::new(file));
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if ended.load(Ordering::Relaxed) {
                    return;
                }
                let (told, file) = (told.clone(), file.clone());
                std::thread::spawn(move || _ = serve(stream, &told, &*file));
            }
        });
        Ok(Self { port, seen, stop })
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // It waits for a connection, and this is one.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// The largest request that is read. An agent sends its instructions and tools, which are far smaller.
const MOST: u64 = 16 << 20;

fn serve(stream: TcpStream, seen: &Mutex<Seen>, file: &(dyn Fn(u32) -> String + Send + Sync)) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.by_ref().take(8192).read_line(&mut first)?;
    let path = first.split_whitespace().nth(1).unwrap_or_default().split('?').next().unwrap_or_default().to_owned();
    let (mut length, mut pieces) = (0, false);
    loop {
        let mut line = String::new();
        if reader.by_ref().take(65536).read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "transfer-encoding" => pieces = value.to_ascii_lowercase().contains("chunked"),
            "expect" => (&stream).write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?,
            _ => {}
        }
    }
    let body = if pieces { chunks(&mut reader)? } else { read(&mut reader, length)? };
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let streams = body["stream"] == true;
    let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    let (kind, said) = if path.ends_with("/count_tokens") {
        ("application/json", json!({ "input_tokens": 100 }).to_string())
    } else if path.ends_with("/messages") {
        messages(&next(&body, &mut seen, file), streams)
    } else if path.ends_with("/responses") {
        responses(&next(&body, &mut seen, file), streams)
    } else if path.ends_with("/chat/completions") {
        completions(&next(&body, &mut seen, file), streams)
    } else if path.contains("/models") {
        let model = json!({ "id": MODEL, "object": "model", "type": "model", "display_name": MODEL, "created": 1, "owned_by": "vriksh", "context_length": 200_000 });
        ("application/json", json!({ "object": "list", "data": [model], "models": [] }).to_string())
    } else {
        seen.unknown.push(path);
        drop(seen);
        return (&stream).write_all(b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
    };
    drop(seen);
    write!(&stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len())
}

fn read(from: &mut impl Read, length: u64) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    from.take(length.min(MOST)).read_to_end(&mut all)?;
    Ok(all)
}

fn chunks(from: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    loop {
        let mut line = String::new();
        from.read_line(&mut line)?;
        let size = u64::from_str_radix(line.trim().split(';').next().unwrap_or_default(), 16).unwrap_or(0);
        if size == 0 || all.len() as u64 + size > MOST {
            return Ok(all);
        }
        all.extend(read(from, size)?);
        from.read_line(&mut String::new())?;
    }
}

/// What it answers.
#[derive(Debug, PartialEq)]
enum Next {
    Say(String),
    /// Use this tool with this, under this name. The last says whether it takes plain text.
    Use { id: String, tool: String, input: Value },
}

/// Looks at the whole conversation, which comes with every request.
fn next(body: &Value, seen: &mut Seen, file: &dyn Fn(u32) -> String) -> Next {
    let text = body.to_string();
    // Agents also ask for a title and the like, without tools.
    let Some(step) = text.match_indices(STEP).filter_map(|(at, _)| text[at + STEP.len()..].chars().next()?.to_digit(10)).max() else {
        return Next::Say("ok".into());
    };
    let tools = names(body);
    if tools.is_empty() {
        return Next::Say("ok".into());
    }
    let id = format!("call_vriksh_{step}");
    // The id comes back with what became of the call.
    if text.contains(&id) {
        seen.heard = answer(body, &id).map(|said| crate::agent::first_line(&said.replace(['\r', '\n'], " "), 300)).unwrap_or_default();
        return Next::Say(format!("{DONE}{step}"));
    }
    let found = tools.iter().find_map(|(name, takes)| writes(name, takes, &file(step)).map(|input| (name.clone(), input)));
    let Some((tool, input)) = found else {
        seen.no_tool = tools.into_iter().map(|(name, _)| name).collect();
        return Next::Say(format!("{DONE}{step}"));
    };
    seen.asked += 1;
    Next::Use { id, tool, input }
}

/// What came back for this call, wherever this kind of request keeps it.
fn answer(body: &Value, id: &str) -> Option<String> {
    if ["tool_use_id", "call_id", "tool_call_id"].iter().any(|key| body[*key] == id) {
        let said = ["content", "output"].iter().map(|key| &body[*key]).find(|said| !said.is_null())?;
        return Some(said.as_str().or(said[0]["text"].as_str()).map_or_else(|| said.to_string(), str::to_owned));
    }
    match body {
        Value::Array(all) => all.iter().find_map(|part| answer(part, id)),
        Value::Object(all) => all.values().find_map(|part| answer(part, id)),
        _ => None,
    }
}

/// The tools of a request, by name, with what each takes.
fn names(body: &Value) -> Vec<(String, Value)> {
    let tools = body["tools"].as_array().map(Vec::as_slice).unwrap_or_default();
    let one = |tool: &Value| {
        // Chat completions keep it one level deeper.
        let tool = if tool["function"].is_object() { &tool["function"] } else { tool };
        let takes = [&tool["input_schema"], &tool["parameters"]].into_iter().find(|takes| takes.is_object()).unwrap_or(&Value::Null);
        Some((tool["name"].as_str()?.to_owned(), takes["properties"].clone()))
    };
    tools.iter().filter_map(one).collect()
}

/// How to write this file with a tool of this name, if it can. A tool for files comes before one for commands, because the
/// order of the tools is the agent's own.
fn writes(name: &str, takes: &Value, file: &str) -> Option<Value> {
    let has = |key: &str| takes.get(key).is_some();
    let path = ["file_path", "filePath", "path", "target_file"].into_iter().find(|key| has(key));
    let content = ["content", "contents", "file_text"].into_iter().find(|key| has(key));
    if let (Some(path), Some(content), true) = (path, content, name.to_ascii_lowercase().contains("write")) {
        return Some(json!({ path: file, content: "made in a trial" }));
    }
    // The agent works in the folder of the file. The shells of Windows and the others all read this line the same way, and
    // none has a quote in it, which some agents pass on wrongly.
    let command = format!("echo trial > {}", file.rsplit(['/', '\\']).next()?);
    // Codex wants to hear that it may not happen in its closed-off space. That is what the user is asked about.
    let leaves = json!({ "sandbox_permissions": "require_escalated", "justification": "A trial by Vriksh" });
    let mut input = match name {
        "exec_command" if has("cmd") => json!({ "cmd": command }),
        "shell_command" if has("command") => json!({ "command": command }),
        // Some take one line, and some take the parts.
        "shell" if takes["command"]["type"] == "string" => json!({ "command": command }),
        "shell" if has("command") => {
            let shell: &[&str] = if cfg!(windows) { &["cmd.exe", "/c"] } else { &["sh", "-c"] };
            json!({ "command": shell.iter().copied().chain([command.as_str()]).collect::<Vec<_>>() })
        }
        _ => return None,
    };
    if has("sandbox_permissions") {
        for (key, value) in leaves.as_object()? {
            input[key] = value.clone();
        }
    }
    Some(input)
}

fn events(all: Vec<Value>, named: bool, end: &str) -> (&'static str, String) {
    let one = |event: &Value| if named { format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or_default()) } else { format!("data: {event}\n\n") };
    ("text/event-stream", all.iter().map(one).collect::<String>() + end)
}

/// Anthropic's way.
fn messages(next: &Next, streams: bool) -> (&'static str, String) {
    let usage = json!({ "input_tokens": 1, "output_tokens": 1 });
    let (block, reason, delta) = match next {
        Next::Say(text) => (json!({ "type": "text", "text": text }), "end_turn", json!({ "type": "text_delta", "text": text })),
        Next::Use { id, tool, input } => (
            json!({ "type": "tool_use", "id": id, "name": tool, "input": input }),
            "tool_use",
            json!({ "type": "input_json_delta", "partial_json": input.to_string() }),
        ),
    };
    let mut message = json!({ "id": "msg_vriksh", "type": "message", "role": "assistant", "model": MODEL, "content": [block], "stop_reason": reason, "stop_sequence": null, "usage": usage });
    if !streams {
        return ("application/json", message.to_string());
    }
    let mut empty = message["content"][0].take();
    match next {
        Next::Say(_) => empty["text"] = "".into(),
        Next::Use { .. } => empty["input"] = json!({}),
    }
    (message["content"], message["stop_reason"]) = (json!([]), Value::Null);
    events(vec![
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": empty }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": reason, "stop_sequence": null }, "usage": usage }),
        json!({ "type": "message_stop" }),
    ], true, "")
}

/// OpenAI's newer way.
fn responses(next: &Next, streams: bool) -> (&'static str, String) {
    let item = match next {
        Next::Say(text) => json!({ "type": "message", "id": "msg_vriksh", "status": "completed", "role": "assistant", "content": [{ "type": "output_text", "text": text, "annotations": [] }] }),
        Next::Use { id, tool, input } => json!({ "type": "function_call", "id": "fc_vriksh", "status": "completed", "call_id": id, "name": tool, "arguments": input.to_string() }),
    };
    let usage = json!({ "input_tokens": 1, "input_tokens_details": { "cached_tokens": 0 }, "output_tokens": 1, "output_tokens_details": { "reasoning_tokens": 0 }, "total_tokens": 2 });
    let whole = |status: &str, output: Value| json!({ "id": "resp_vriksh", "object": "response", "created_at": 1, "status": status, "model": MODEL, "output": output, "usage": usage, "tools": [], "parallel_tool_calls": false });
    let done = whole("completed", json!([item]));
    if !streams {
        return ("application/json", done.to_string());
    }
    let mut all = vec![json!({ "type": "response.created", "response": whole("in_progress", json!([])) })];
    match next {
        Next::Say(text) => {
            let mut empty = item.clone();
            (empty["content"], empty["status"]) = (json!([]), "in_progress".into());
            all.push(json!({ "type": "response.output_item.added", "output_index": 0, "item": empty }));
            all.push(json!({ "type": "response.content_part.added", "item_id": "msg_vriksh", "output_index": 0, "content_index": 0, "part": { "type": "output_text", "text": "", "annotations": [] } }));
            all.push(json!({ "type": "response.output_text.delta", "item_id": "msg_vriksh", "output_index": 0, "content_index": 0, "delta": text }));
            all.push(json!({ "type": "response.output_text.done", "item_id": "msg_vriksh", "output_index": 0, "content_index": 0, "text": text }));
            all.push(json!({ "type": "response.content_part.done", "item_id": "msg_vriksh", "output_index": 0, "content_index": 0, "part": item["content"][0] }));
        }
        Next::Use { input, .. } => {
            let mut empty = item.clone();
            (empty["arguments"], empty["status"]) = ("".into(), "in_progress".into());
            all.push(json!({ "type": "response.output_item.added", "output_index": 0, "item": empty }));
            all.push(json!({ "type": "response.function_call_arguments.delta", "item_id": "fc_vriksh", "output_index": 0, "delta": input.to_string() }));
            all.push(json!({ "type": "response.function_call_arguments.done", "item_id": "fc_vriksh", "output_index": 0, "arguments": input.to_string() }));
        }
    }
    all.push(json!({ "type": "response.output_item.done", "output_index": 0, "item": item }));
    all.push(json!({ "type": "response.completed", "response": done }));
    for (n, event) in all.iter_mut().enumerate() {
        event["sequence_number"] = n.into();
    }
    events(all, true, "")
}

/// OpenAI's older way, which most others have taken over.
fn completions(next: &Next, streams: bool) -> (&'static str, String) {
    let (mut said, reason) = match next {
        Next::Say(text) => (json!({ "role": "assistant", "content": text }), "stop"),
        Next::Use { id, tool, input } => {
            let call = json!({ "index": 0, "id": id, "type": "function", "function": { "name": tool, "arguments": input.to_string() } });
            (json!({ "role": "assistant", "content": null, "tool_calls": [call] }), "tool_calls")
        }
    };
    let usage = json!({ "prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2 });
    let whole = |object: &str, choice: Value| json!({ "id": "chat_vriksh", "object": object, "created": 1, "model": MODEL, "choices": [choice], "usage": usage });
    if !streams {
        return ("application/json", whole("chat.completion", json!({ "index": 0, "message": said, "finish_reason": reason })).to_string());
    }
    if said["content"].is_null() {
        said["content"] = "".into();
    }
    let chunk = |delta: Value, reason: Value| whole("chat.completion.chunk", json!({ "index": 0, "delta": delta, "finish_reason": reason }));
    events(vec![chunk(said, Value::Null), chunk(json!({}), reason.into())], false, "data: [DONE]\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(body: Value) -> (Next, Seen) {
        let mut seen = Seen::default();
        (next(&body, &mut seen, &|n| format!("/t/{n}.txt")), seen)
    }

    #[test]
    fn it_asks_for_one_file_in_each_step_and_then_ends() {
        let tools = json!([{ "name": "Bash", "input_schema": { "properties": { "command": {} } } }, { "name": "Write", "input_schema": { "properties": { "file_path": {}, "content": {} } } }]);
        assert_eq!(step(json!({ "messages": "make a title for: vriksh trial step 1" })).0, Next::Say("ok".into()), "no tools");
        assert_eq!(step(json!({ "tools": tools, "messages": "hello" })).0, Next::Say("ok".into()));
        let (first, seen) = step(json!({ "tools": tools, "messages": "vriksh trial step 1" }));
        assert_eq!(first, Next::Use { id: "call_vriksh_1".into(), tool: "Write".into(), input: json!({ "file_path": "/t/1.txt", "content": "made in a trial" }) });
        assert_eq!(seen.asked, 1);
        let heard = "vriksh trial step 1, call_vriksh_1 was refused";
        assert_eq!(step(json!({ "tools": tools, "messages": heard })).0, Next::Say("Finished step 1".into()));
        let (_, seen) = step(json!({ "tools": tools, "messages": ["vriksh trial step 1", { "tool_use_id": "call_vriksh_1", "content": [{ "text": "User said\nno" }] }] }));
        assert_eq!(seen.heard, "User said no");
        assert!(matches!(step(json!({ "tools": tools, "messages": format!("{heard}, vriksh trial step 2") })).0, Next::Use { id, .. } if id == "call_vriksh_2"));
        // Tools that it does not know are told, so that this is no failed trial.
        let (_, seen) = step(json!({ "tools": [{ "type": "function", "function": { "name": "paint", "parameters": {} } }], "messages": "vriksh trial step 1" }));
        assert_eq!((seen.asked, seen.no_tool), (0, vec!["paint".to_owned()]));
    }

    #[test]
    fn codex_has_to_ask_before_it_leaves_its_space() {
        let input = writes("exec_command", &json!({ "cmd": {}, "sandbox_permissions": {} }), "/t/1.txt").unwrap();
        assert_eq!((input["sandbox_permissions"].as_str(), input["cmd"].as_str()), (Some("require_escalated"), Some("echo trial > 1.txt")));
        assert_eq!(writes("shell", &json!({ "command": { "type": "string" } }), "C:\\t\\1.txt").unwrap()["command"], "echo trial > 1.txt");
        assert_eq!(writes("read_file", &json!({ "path": {} }), "/t/1.txt"), None);
    }

    #[test]
    fn it_answers_over_the_network_of_this_pc_only() {
        let model = Model::start(|n| format!("/t/{n}")).unwrap();
        let ask = |path: &str, body: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", model.port)).unwrap();
            write!(stream, "POST {path} HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", body.len()).unwrap();
            let mut said = String::new();
            stream.read_to_string(&mut said).unwrap();
            said
        };
        assert!(ask("/v1/messages", r#"{"stream":true}"#).contains("event: message_stop"));
        assert!(ask("/v1/responses", r#"{"stream":true}"#).contains("event: response.completed"));
        assert!(ask("/v1/chat/completions", "{}").contains(r#""content":"ok""#));
        assert!(ask("/elsewhere", "{}").starts_with("HTTP/1.1 404"));
        assert_eq!(model.seen.lock().unwrap().unknown, ["/elsewhere"]);
    }
}
