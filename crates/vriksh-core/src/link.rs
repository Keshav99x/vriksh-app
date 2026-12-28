//! Lets an agent ask another agent for help, and search the project, through the app.
//!
//! The app offers these tools over MCP on this PC only. Each chat has a random token of its own, so a
//! call is always tied to the chat it came from. What happens with a call is up to the app: this
//! only carries the question and the answer.

use crate::browse::{self, Said};
use crate::servers::Offer;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

/// What an agent may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub chat: i64,
    pub project: PathBuf,
    /// Whether it may ask another agent. One that was asked itself may not, so calls never nest.
    pub may_ask: bool,
    /// Whether it gets the extra tools.
    pub extras: bool,
    /// Whether it may use the browser.
    pub browser: bool,
    /// Whether it may look into the memory of all projects.
    pub memory: bool,
    /// Whether it carries on with a chat that another agent began.
    pub earlier: bool,
    /// Whether it may look into the other chats of the project.
    pub old: bool,
    /// The chat that this one is beside. It may read that one.
    pub main: Option<i64>,
    /// Whether it needs a tool for its to-do list.
    pub list: bool,
    /// The tools of servers that the user added, which are on for this chat.
    pub tools: Vec<Offer>,
}

type Run = Box<dyn Fn(&Access, &Value) -> Result<String, String> + Send + Sync>;

type Check = Box<dyn Fn(&Access) -> bool + Send + Sync>;

/// A tool that only looks things up in the project, so the user need not be asked.
pub struct Extra {
    pub name: &'static str,
    pub description: &'static str,
    /// Each word the tool takes, and what it means. The word is required if it is the only one.
    pub takes: &'static [(&'static str, &'static str)],
    /// Gets what the agent may use, with its chat and project, and what it wrote.
    pub run: Run,
    pub kind: Kind,
    /// Asked each time the tools are listed. A tool that has nothing to look into is left out, since each one costs tokens.
    pub only_if: Option<Check>,
}

/// What a tool looks into. Each is switched on by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Project,
    /// All projects.
    Memory,
    /// The older messages of the chat.
    Earlier,
    /// The other chats of the project.
    Old,
    /// The chat that this one is beside.
    Main,
    /// Nothing: it shows a to-do list.
    List,
}

impl Access {
    fn has(&self, extra: &Extra) -> bool {
        match extra.kind {
            Kind::Project => self.extras,
            Kind::Memory => self.memory,
            Kind::Earlier => self.earlier,
            Kind::Old => self.old,
            Kind::Main => self.main.is_some(),
            Kind::List => self.list,
        }
    }
}

/// What the agents call the server and its tool.
pub const SERVER: &str = "vriksh";
pub const TOOL: &str = "ask_another_agent";
/// The environment variable that hands an agent its token.
pub const TOKEN_VARIABLE: &str = "VRIKSH_LINK";
/// How long an agent waits for an answer. The user may need time to approve steps.
pub const PATIENCE: Duration = Duration::from_secs(3600);

const MOST_HEADERS: u64 = 16 * 1024;
const MOST_BODY: usize = 512 * 1024;
const MOST_CONNECTIONS: usize = 32;
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub token: String,
}

/// The token stays out of anything that is printed.
impl fmt::Debug for Link {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.debug_struct("Link").field("url", &self.url).finish_non_exhaustive()
    }
}

/// One agent asks for another.
pub struct Call {
    pub chat: i64,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub task: String,
    pub reply: Reply,
}

/// An agent wants something from the browser.
pub struct Browse {
    pub chat: i64,
    pub given: Value,
    pub reply: Reply<Said>,
}

/// An agent wants to use a tool of a server that the user added.
pub struct Use {
    pub chat: i64,
    pub server: i64,
    pub tool: String,
    pub given: Value,
    pub reply: Reply<Said>,
}

/// What an agent asks the app for.
pub enum Wish {
    Call(Call),
    Browse(Browse),
    Use(Use),
}

/// Where the answer goes. Dropping it tells the agent that its call was ended.
pub struct Reply<T = String> {
    answer: Sender<Result<T, String>>,
    gone: Arc<AtomicBool>,
}

impl<T> Reply<T> {
    pub fn new() -> (Self, Receiver<Result<T, String>>) {
        let (answer, wait) = channel();
        (Self { answer, gone: Arc::default() }, wait)
    }

    pub fn send(self, answer: Result<T, String>) {
        // Fails only when the agent no longer waits.
        let _ = self.answer.send(answer);
    }

    /// Whether the agent has stopped waiting.
    pub fn gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

type Chats = Arc<Mutex<HashMap<String, Access>>>;
/// The id and name of each agent that can be asked.
type Agents = Arc<Mutex<Vec<(String, String)>>>;

pub struct Links {
    port: u16,
    chats: Chats,
    agents: Agents,
}

struct Shared {
    port: u16,
    chats: Chats,
    agents: Agents,
    extras: Vec<Extra>,
    connections: AtomicUsize,
    called: Box<dyn Fn(Wish) + Send + Sync>,
}

impl Links {
    pub fn start(
        extras: Vec<Extra>,
        called: impl Fn(Wish) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let chats = Chats::default();
        let agents = Agents::default();
        let shared = Arc::new(Shared {
            port,
            chats: chats.clone(),
            agents: agents.clone(),
            extras,
            connections: AtomicUsize::new(0),
            called: Box::new(called),
        });
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                if shared.connections.fetch_add(1, Ordering::Relaxed) >= MOST_CONNECTIONS {
                    shared.connections.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                thread::spawn(move || {
                    // An agent that hangs up needs no answer.
                    let _ = serve(&shared, stream);
                    shared.connections.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Self { port, chats, agents })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// A new way in for this chat. An earlier one of the same kind stops working.
    pub fn open(&self, access: Access) -> io::Result<Link> {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut chats = lock(&self.chats);
        chats.retain(|_, known| (known.chat, known.may_ask) != (access.chat, access.may_ask));
        chats.insert(token.clone(), access);
        Ok(Link { url: format!("http://127.0.0.1:{}/mcp", self.port), token })
    }

    /// Who can be asked from now on: the id of each agent, and its name.
    pub fn set_agents(&self, agents: Vec<(String, String)>) {
        *lock(&self.agents) = agents;
    }

    pub fn close(&self, chat: i64) {
        lock(&self.chats).retain(|_, known| known.chat != chat);
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ask_tool(agents: &[(String, String)]) -> Value {
    let names: Vec<&str> = agents.iter().map(|a| a.0.as_str()).collect();
    let about: Vec<String> = agents.iter().map(|(id, label)| format!("{id} ({label})")).collect();
    json!({
        "name": TOOL,
        "title": "Ask another agent",
        "description": "Asks another AI agent in Vriksh to do a task in this project, and returns its answer. \
            It sees the project's files but not this conversation, so put everything it needs in the task. Use it \
            when the user asks for another agent, or when a second opinion is clearly worth it: each call uses the \
            user's limits, and the user may be asked first. One call at a time. If a call is refused, or an account \
            is at its limit, tell the user. Do not try another account instead.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "agent": { "type": "string", "enum": names, "description": about.join(", ") },
                "task": { "type": "string", "description": "What to do, with all it needs to know" },
                "model": { "type": "string", "description": "Leave out to use the one that is set in the agent" },
                "effort": { "type": "string", "description": "For example low or high. Leave out to use the one that is set in the agent" },
            },
            "required": ["agent", "task"],
        },
        "annotations": { "readOnlyHint": false, "openWorldHint": true },
    })
}

impl Extra {
    fn about(&self) -> Value {
        let takes: serde_json::Map<_, _> =
            self.takes.iter().map(|(name, about)| ((*name).to_owned(), json!({ "type": "string", "description": about }))).collect();
        let required: Vec<&str> = self.takes.iter().map(|(name, _)| *name).filter(|_| self.takes.len() == 1).collect();
        let mut about = json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": { "type": "object", "properties": takes, "required": required },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        });
        if matches!(self.kind, Kind::Main | Kind::List) {
            // Claude Code first tells only the names of tools, and reads about one in a request of its own. These are always needed.
            about["_meta"] = json!({ "anthropic/alwaysLoad": true });
        }
        about
    }
}

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

/// Reads one request, or says which status to refuse it with.
fn read(stream: &TcpStream) -> io::Result<Result<Request, &'static str>> {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut limited = (&mut reader).take(MOST_HEADERS);
    loop {
        let before = head.len();
        limited.read_until(b'\n', &mut head)?;
        let line = &head[before..];
        if !line.ends_with(b"\n") {
            return Ok(Err("431 Request Header Fields Too Large"));
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, path) = (first.next().unwrap_or_default().to_owned(), first.next().unwrap_or_default().to_owned());
    let mut headers = HashMap::new();
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let name = name.trim().to_ascii_lowercase();
        // Given twice, it is not clear which one counts.
        let once = matches!(name.as_str(), "host" | "content-length" | "authorization");
        if headers.insert(name, value.trim().to_owned()).is_some() && once {
            return Ok(Err("400 Bad Request"));
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Ok(Err("411 Length Required"));
    }
    let length = headers.get("content-length").map_or(Ok(0), |length| length.parse::<usize>());
    let Ok(length) = length else { return Ok(Err("400 Bad Request")) };
    if length > MOST_BODY {
        return Ok(Err("413 Content Too Large"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Ok(Request { method, path, headers, body }))
}

fn respond(mut stream: &TcpStream, status: &str, body: &str) -> io::Result<()> {
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    )
}

/// Windows takes back an answer that is still on its way when a connection is closed with something unread.
/// So the rest is read and thrown away, but only for a moment.
fn drain(mut stream: &TcpStream) -> io::Result<()> {
    stream.shutdown(std::net::Shutdown::Write)?;
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    let end = std::time::Instant::now() + Duration::from_secs(1);
    let mut rest = [0; 8192];
    while std::time::Instant::now() < end && matches!(stream.read(&mut rest), Ok(1..)) {}
    Ok(())
}

fn serve(shared: &Shared, stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let request = match read(&stream)? {
        Ok(request) => request,
        Err(status) => {
            respond(&stream, status, "")?;
            return drain(&stream);
        }
    };
    let header = |name: &str| request.headers.get(name).map(String::as_str).unwrap_or_default();
    // A web page has an origin, and a trick with names has another host. Agents have neither.
    if request.headers.contains_key("origin") || header("host") != format!("127.0.0.1:{}", shared.port) {
        return respond(&stream, "403 Forbidden", "");
    }
    let token = header("authorization").strip_prefix("Bearer ").unwrap_or_default();
    let Some(access) = lock(&shared.chats).get(token).cloned() else {
        return respond(&stream, "403 Forbidden", "");
    };
    if request.path != "/mcp" {
        return respond(&stream, "404 Not Found", "");
    }
    if request.method != "POST" {
        return respond(&stream, "405 Method Not Allowed", "");
    }
    let Ok(message) = serde_json::from_slice::<Value>(&request.body) else {
        return respond(&stream, "400 Bad Request", "");
    };
    // Notifications need no answer.
    let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
        return respond(&stream, "202 Accepted", "");
    };
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let wanted = params["protocolVersion"].as_str().unwrap_or_default();
            let version = VERSIONS.iter().find(|v| **v == wanted).unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER, "title": "Vriksh", "version": env!("CARGO_PKG_VERSION") },
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            let ask = access.may_ask.then(|| ask_tool(&lock(&shared.agents)));
            let extras = shared
                .extras
                .iter()
                .filter(|e| access.has(e) && e.only_if.as_ref().is_none_or(|check| check(&access)))
                .map(Extra::about);
            let browser = if access.browser {
                browse::tools()
            } else {
                Vec::new()
            };
            json!({ "tools": ask.into_iter().chain(extras).chain(browser).chain(access.tools.iter().map(|t| t.about.clone())).collect::<Vec<_>>() })
        }
        "tools/call" if access.may_ask && params["name"] == TOOL => {
            return call(shared, &stream, access.chat, id, params)
        }
        "tools/call" if access.browser && params["name"].as_str().is_some_and(browse::is_tool) => {
            let (reply, wait) = Reply::new();
            let gone = reply.gone.clone();
            return answer(&stream, id, params, &gone, &wait, || {
                (shared.called)(Wish::Browse(Browse {
                    chat: access.chat,
                    given: params["arguments"].clone(),
                    reply,
                }));
            });
        }
        "tools/call" if access.tools.iter().any(|t| t.about["name"] == params["name"]) => {
            let Some(offer) = access.tools.iter().find(|t| t.about["name"] == params["name"]) else { return Ok(()) };
            let (reply, wait) = Reply::new();
            let gone = reply.gone.clone();
            let given = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
            let wish = Use { chat: access.chat, server: offer.server, tool: offer.tool.clone(), given, reply };
            return answer(&stream, id, params, &gone, &wait, || (shared.called)(Wish::Use(wish)));
        }
        method => {
            let extra = shared.extras.iter().find(|e| access.has(e) && method == "tools/call" && params["name"] == e.name);
            if let Some(extra) = extra {
                // A lookup that goes wrong must not leave the agent waiting.
                let run = catch_unwind(AssertUnwindSafe(|| (extra.run)(&access, &params["arguments"])));
                let answer = run.unwrap_or_else(|_| Err("The search failed.".into()));
                let result = json!({ "content": [{ "type": "text", "text": answer.as_ref().unwrap_or_else(|e| e) }], "isError": answer.is_err() });
                return respond(&stream, "200 OK", &json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string());
            }
            let error = json!({ "code": -32601, "message": "Not supported by Vriksh" });
            return respond(&stream, "200 OK", &json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string());
        }
    };
    respond(&stream, "200 OK", &json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}

fn call(
    shared: &Shared,
    stream: &TcpStream,
    chat: i64,
    id: &Value,
    params: &Value,
) -> io::Result<()> {
    let word = |key: &str| {
        params["arguments"][key]
            .as_str()
            .map(str::trim)
            .filter(|word| !word.is_empty())
    };
    let (reply, wait) = Reply::new();
    let gone = reply.gone.clone();
    let call = Call {
        chat,
        agent: word("agent").unwrap_or_default().to_owned(),
        model: word("model").map(str::to_owned),
        effort: word("effort").map(str::to_owned),
        task: word("task").unwrap_or_default().to_owned(),
        reply,
    };
    answer(stream, id, params, &gone, &wait, || {
        (shared.called)(Wish::Call(call))
    })
}

impl From<String> for Said {
    fn from(text: String) -> Self {
        Self {
            text,
            pictures: Vec::new(),
        }
    }
}

/// Answers as a stream, with a sign of life now and then, because the answer can take long.
fn answer<T: Into<Said>>(
    mut stream: &TcpStream,
    id: &Value,
    params: &Value,
    gone: &AtomicBool,
    wait: &Receiver<Result<T, String>>,
    begin: impl FnOnce(),
) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    )?;
    begin();
    let progress = &params["_meta"]["progressToken"];
    let mut beats = 0;
    let answer = loop {
        match wait.recv_timeout(Duration::from_secs(2)) {
            Ok(answer) => break answer,
            Err(RecvTimeoutError::Disconnected) => break Err("The call was ended.".to_owned()),
            Err(RecvTimeoutError::Timeout) => {
                beats += 1;
                let sign = if progress.is_null() || beats % 5 != 0 {
                    ": still working\n\n".to_owned()
                } else {
                    let params = json!({ "progressToken": progress, "progress": beats, "message": "Still working" });
                    event(&json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": params }))
                };
                if let Err(error) = stream.write_all(sign.as_bytes()) {
                    gone.store(true, Ordering::Relaxed);
                    return Err(error);
                }
            }
        }
    };
    let failed = answer.is_err();
    let said = answer.map_or_else(Said::from, Into::into);
    let pictures = said.pictures.iter().map(|p| json!({ "type": "image", "data": p.data, "mimeType": p.mime }));
    let content: Vec<_> = [json!({ "type": "text", "text": said.text })]
        .into_iter()
        .chain(pictures)
        .collect();
    let result = json!({ "content": content, "isError": failed });
    stream.write_all(event(&json!({ "jsonrpc": "2.0", "id": id, "result": result })).as_bytes())
}

fn event(message: &Value) -> String {
    format!("event: message\ndata: {message}\n\n")
}
