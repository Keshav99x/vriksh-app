//! The local tool server, spoken to over a real connection. No agent is started.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vriksh_core::link::{Access, Call, Extra, Link, Links, Wish, TOOL};

fn look() -> Extra {
    Extra {
        name: "look",
        description: "Looks",
        takes: &[("question", "What to find")],
        kind: vriksh_core::link::Kind::Project,
        only_if: None,
        run: Box::new(|access, said| match said["question"].as_str() {
            Some("panic") => panic!("on purpose"),
            Some(question) => Ok(format!("{question} in {}", access.project.display())),
            None => Err("What?".into()),
        }),
    }
}

fn access(may_ask: bool, extras: bool) -> Access {
    Access {
        chat: 7,
        project: "here".into(),
        may_ask,
        extras,
        browser: false,
        memory: false,
        earlier: false,
        old: false,
        main: None,
        list: false,
        tools: Vec::new(),
    }
}

fn start() -> (Links, Link, Receiver<Call>) {
    let (sender, calls) = channel();
    let sender = Mutex::new(sender);
    let links = Links::start(vec![look()], move |wish| {
        let Wish::Call(call) = wish else {
            panic!("not a call")
        };
        sender.lock().unwrap().send(call).unwrap();
    })
    .unwrap();
    links.set_agents([("claude", "Claude Code"), ("codex-1", "Codex 1")].map(|(id, name)| (id.into(), name.into())).into());
    let link = links.open(access(true, false)).unwrap();
    (links, link, calls)
}

fn host(link: &Link) -> &str {
    link.url.strip_prefix("http://").unwrap().strip_suffix("/mcp").unwrap()
}

fn open(link: &Link, token: &str, extra: &str, body: &str) -> TcpStream {
    let mut stream = TcpStream::connect(host(link)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let length = body.len();
    write!(stream, "POST /mcp HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\n{extra}Content-Length: {length}\r\n\r\n{body}", host(link)).unwrap();
    stream
}

fn send(link: &Link, token: &str, extra: &str, body: &Value) -> String {
    let mut said = String::new();
    open(link, token, extra, &body.to_string()).read_to_string(&mut said).unwrap();
    said
}

fn ask(task: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": TOOL, "arguments": { "agent": "codex-1", "task": task, "effort": "low", "model": " " } } })
}

#[test]
fn says_what_it_offers() {
    let (_links, link, _calls) = start();
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } });
    assert!(send(&link, &link.token, "", &hello).contains("\"protocolVersion\":\"2025-03-26\""));
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert!(send(&link, &link.token, "", &note).starts_with("HTTP/1.1 202"));
    let list = send(&link, &link.token, "", &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
    assert!(list.contains(TOOL) && list.contains("codex-1"));
}

#[test]
fn carries_a_call_and_its_answer() {
    let (_links, link, calls) = start();
    let asked = std::thread::scope(|scope| {
        let said = scope.spawn(|| send(&link, &link.token, "", &ask("Look at it")));
        let call = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((call.chat, call.agent.as_str(), call.task.as_str()), (7, "codex-1", "Look at it"));
        assert_eq!((call.model, call.effort.as_deref()), (None, Some("low")));
        call.reply.send(Ok("Looks fine\nto me".into()));
        said.join().unwrap()
    });
    assert!(asked.contains("text/event-stream") && asked.contains("Looks fine\\nto me") && asked.contains("\"isError\":false"));
}

#[test]
fn only_the_chat_itself_gets_in() {
    let (links, link, calls) = start();
    for (token, extra) in [("", ""), ("wrong", ""), (link.token.as_str(), "Origin: https://example.com\r\n"), (link.token.as_str(), "Host: example.com\r\n")] {
        assert!(send(&link, token, extra, &ask("x")).starts_with("HTTP/1.1 40"), "{extra}");
    }
    let mut stream = TcpStream::connect(host(&link)).unwrap();
    write!(stream, "POST /mcp HTTP/1.1\r\nHost: example.com\r\nAuthorization: Bearer {}\r\nContent-Length: 0\r\n\r\n", link.token).unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    assert!(said.starts_with("HTTP/1.1 403"), "a web page that points its name at this PC");
    let again = links.open(access(true, false)).unwrap();
    assert!(again.token != link.token && again.token.len() == 64);
    assert!(send(&link, &link.token, "", &ask("x")).starts_with("HTTP/1.1 403"), "the old token stops working");
    links.close(7);
    assert!(send(&again, &again.token, "", &ask("x")).starts_with("HTTP/1.1 403"));
    assert!(calls.try_recv().is_err());
    assert!(!format!("{again:?}").contains(&again.token), "the token is never printed");
}

#[test]
fn notices_an_agent_that_hangs_up_and_a_call_that_is_dropped() {
    let (_links, link, calls) = start();
    let stream = open(&link, &link.token, "", &ask("x").to_string());
    let call = calls.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!call.reply.gone());
    drop(stream);
    let end = Instant::now() + Duration::from_secs(10);
    while !call.reply.gone() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(call.reply.gone());

    let mut stream = open(&link, &link.token, "", &ask("y").to_string());
    drop(calls.recv_timeout(Duration::from_secs(5)).unwrap());
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    assert!(said.contains("The call was ended.") && said.contains("\"isError\":true"));
}

#[test]
fn refuses_what_it_cannot_read() {
    let (_links, link, _calls) = start();
    let mut said = String::new();
    open(&link, &link.token, "", "not json").read_to_string(&mut said).unwrap();
    assert!(said.starts_with("HTTP/1.1 400"));
    let twice = send(&link, &link.token, "Content-Length: 5\r\n", &json!({}));
    assert!(twice.starts_with("HTTP/1.1 400"), "{twice}");
    let mut stream = TcpStream::connect(host(&link)).unwrap();
    write!(stream, "POST /mcp HTTP/1.1\r\nHost: {}\r\nContent-Length: 99999999\r\n\r\n", host(&link)).unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    assert!(said.starts_with("HTTP/1.1 413"), "{said}");
}

#[test]
fn each_chat_gets_only_its_own_tools() {
    let (links, first, _calls) = start();
    let look = |question: Value| json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "look", "arguments": { "question": question } } });
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    assert!(!send(&first, &first.token, "", &list).contains("\"look\""));
    assert!(send(&first, &first.token, "", &look("x".into())).contains("Not supported"));
    // A helper of the same chat has its own way in, and may not ask anyone.
    let helper = links.open(access(false, true)).unwrap();
    let said = send(&helper, &helper.token, "", &list);
    assert!(said.contains("\"look\"") && !said.contains(TOOL));
    assert!(send(&helper, &helper.token, "", &ask("x")).contains("Not supported"));
    assert!(send(&helper, &helper.token, "", &look("cat".into())).contains("cat in here"));
    assert!(send(&helper, &helper.token, "", &look("panic".into())).contains("The search failed."));
    assert!(send(&helper, &helper.token, "", &look(Value::Null)).contains("\"isError\":true"));
    assert!(send(&first, &first.token, "", &list).contains(TOOL), "the chat's own way in still works");
}

/// A chat that went to another agent can be read back, but no other chat, and only if the app allows it.
#[test]
fn an_agent_reads_back_only_its_own_chat() {
    use vriksh_core::earlier::{tool, EARLIER};
    use vriksh_core::store::{Chat, Role, Store};
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    let store = Store::open(&file).unwrap();
    store.add_first_five().unwrap();
    let mut ids = Vec::new();
    for word in ["roses", "tulips"] {
        let chat = Chat {
            id: 0, title: word.into(), project: "here".into(), agent: vriksh_core::agent::AgentKind::Codex,
            account: "codex-1".into(), model: None, effort: None, mode: "ask".into(), conversation: None, open: true,
        };
        let id = store.add_chat(&chat).unwrap();
        store.add_message(id, Role::User, &format!("Plant the {word}, password: hunter22"), &[]).unwrap();
        ids.push(id);
    }
    let links = Links::start(vec![tool(file)], |_| panic!("nothing is asked for")).unwrap();
    let call = |link: &Link, given: Value| {
        send(link, &link.token, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": EARLIER, "arguments": given } }))
    };
    let link = links.open(Access { chat: ids[0], earlier: true, ..access(true, false) }).unwrap();
    let said = call(&link, json!({ "words": "plant" }));
    assert!(said.contains("Plant the roses") && !said.contains("tulips") && !said.contains("hunter22"), "{said}");
    assert!(call(&link, json!({ "from": 1, "chat": ids[1] })).contains("roses"), "a number works too, and another chat cannot be named");
    let shut = links.open(access(true, false)).unwrap();
    assert!(call(&shut, json!({ "words": "plant" })).contains("Not supported"));
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    assert!(send(&link, &link.token, "", &list).contains(EARLIER) && !send(&shut, &shut.token, "", &list).contains(EARLIER));
}

/// A side chat reads the chat that it is beside, with times and failures, and no other one.
#[test]
fn a_side_chat_reads_its_main_chat_only() {
    use vriksh_core::earlier::{main_tool, MAIN};
    use vriksh_core::store::{Chat, Role, Store};
    let folder = std::env::temp_dir().join(format!("vriksh-main-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("chats.db");
    let store = Store::open(&file).unwrap();
    let chat = Chat {
        id: 0, title: "Main".into(), project: "here".into(), agent: vriksh_core::agent::AgentKind::Codex,
        account: "codex-1".into(), model: None, effort: None, mode: "ask".into(), conversation: None, open: true,
    };
    let main = store.add_chat(&chat).unwrap();
    store.add_message(main, Role::User, "Build the timer, password: hunter22", &[]).unwrap();
    let step = store.add_message(main, Role::Tool, "Run a command\ncargo test", &[]).unwrap();
    store.step_failed(step).unwrap();
    let write = store.add_message(main, Role::Tool, &format!("Write a file\ntimer.rs\n{}THE END", "line\n".repeat(50)), &[]).unwrap();
    assert!(write > step);
    let side = store.add_side_chat(main, &Chat { title: "Side".into(), ..chat }).unwrap();
    store.add_message(side, Role::User, "How far is it?", &[]).unwrap();

    let links = Links::start(vec![main_tool(file)], |_| panic!("nothing is asked for")).unwrap();
    let link = links.open(Access { chat: side, main: Some(main), ..access(false, false) }).unwrap();
    let call = |given: Value| send(&link, &link.token, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": MAIN, "arguments": given } }));
    let said = call(json!({ "from": "1" }));
    assert!(said.contains("Build the timer") && !said.contains("hunter22") && !said.contains("How far"), "{said}");
    assert!(said.contains(", failed): Run a command: cargo test") && !said.contains("THE END"), "{said}");
    assert!(call(json!({ "from": 3 })).contains("THE END"), "the one that is asked for comes whole");

    // It is in no list, and goes with its main chat.
    assert_eq!(store.chats().unwrap().len(), 1);
    assert_eq!(store.history("").unwrap(), [main]);
    assert!(store.history("How far").unwrap().is_empty());
    assert_eq!(store.side_chat(main).unwrap().unwrap().id, side);
    store.delete_chat(main).unwrap();
    assert!(store.side_chat(main).unwrap().is_none() && store.chat(side).unwrap().is_none());
}

/// Something from an older chat of the same project can be found again. Other projects, side chats and deleted chats never come up.
#[test]
fn an_agent_looks_into_the_other_chats_of_its_project_only() {
    use vriksh_core::old_chats::{tool, OLD};
    use vriksh_core::store::{Chat, Role, Store};
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    let store = Store::open(&file).unwrap();
    store.add_first_five().unwrap();
    let chat = |title: &str, project: &str| Chat {
        id: 0, title: title.into(), project: project.into(), agent: vriksh_core::agent::AgentKind::Codex,
        account: "codex-1".into(), model: None, effort: None, mode: "ask".into(), conversation: None, open: false,
    };
    let now = store.add_chat(&chat("Now", "C:\\garden")).unwrap();
    store.add_message(now, Role::User, "Plant something new", &[]).unwrap();
    let elsewhere = store.add_chat(&chat("Secret plans", "C:\\gardens")).unwrap();
    store.add_message(elsewhere, Role::User, "Plant the cactus", &[]).unwrap();
    let nowhere = store.add_chat(&chat("Standalone", "")).unwrap();
    store.add_message(nowhere, Role::User, "Plant the fern", &[]).unwrap();
    let links = Links::start(vec![tool(file)], |_| panic!("nothing is asked for")).unwrap();
    let open = |chat: i64, project: &str| links.open(Access { chat, project: project.into(), old: true, ..access(true, false) }).unwrap();
    let link = open(now, "C:\\garden");
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    let call = |link: &Link, given: Value| {
        let said = send(link, &link.token, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": OLD, "arguments": given } }));
        let said = said.split_once("\r\n\r\n").map_or(said.clone(), |(_, body)| body.to_owned());
        serde_json::from_str::<Value>(&said).unwrap()["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    };
    assert!(!send(&link, &link.token, "", &list).contains(OLD), "with nothing to look into it costs nothing");

    let old = store.add_chat(&chat("Roses", "c:/Garden/")).unwrap();
    store.add_message(old, Role::Note, "A note", &[]).unwrap();
    store.add_message(old, Role::User, "Plant the roses, password: hunter22", &[]).unwrap();
    let long = format!("{}The roses stand by the gate.", "Digging. ".repeat(300));
    store.add_message(old, Role::Agent, &long, &[]).unwrap();
    let side = store.add_side_chat(old, &chat("Side", "C:\\garden")).unwrap();
    store.add_message(side, Role::User, "Which roses?", &[]).unwrap();

    let listed = send(&link, &link.token, "", &list);
    assert!(listed.contains(OLD));
    let all = call(&link, json!({}));
    assert!(all.contains(&format!("Chat {old} \"Roses\"")) && !all.contains("Secret") && !all.contains("Standalone") && !all.contains("Side") && !all.contains("Now"), "{all}");
    let found = call(&link, json!({ "words": "plant roses" }));
    assert!(found.contains("#2 User: Plant the roses") && found.contains("#3 Agent: ") && found.contains("by the gate"), "{found}");
    assert!(!found.contains("hunter22") && !found.contains("cactus") && !found.contains("Which roses") && !found.contains("something new"), "{found}");
    let whole = call(&link, json!({ "chat": old.to_string(), "from": 3, "part": 2 }));
    assert!(whole.contains("by the gate"), "{whole}");
    for other in [elsewhere, nowhere, side, now] {
        assert!(call(&link, json!({ "chat": other })).starts_with("This project has no other chat"));
    }
    let nothing = open(nowhere, "");
    assert!(call(&nothing, json!({ "words": "plant" })).contains("no other chats"));
    let shut = links.open(access(true, false)).unwrap();
    assert!(send(&shut, &shut.token, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": OLD, "arguments": {} } })).contains("Not supported"));

    store.delete_chat(old).unwrap();
    assert!(call(&link, json!({ "words": "roses" })).contains("no other chats"));
    assert!(call(&link, json!({ "chat": old })).starts_with("This project has no other chat"));
}
