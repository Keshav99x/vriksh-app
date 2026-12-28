//! The connection to one running server, as a program or at an address.

use super::*;

type Waiting = Arc<Mutex<Option<HashMap<u64, Sender<Value>>>>>;

enum Wire {
    Program { lines: Sender<String>, waiting: Waiting, tree: Box<dyn Tree>, complaints: Arc<Mutex<VecDeque<String>>> },
    Address { url: String, session: Mutex<Option<String>>, curl: PathBuf, plain: Vec<(String, String)> },
}

/// One running server.
pub(super) struct Client {
    pub(super) name: String,
    wire: Wire,
    pub(super) next: AtomicU64,
    /// A sign-in gives new ones from time to time.
    pub(super) secrets: Mutex<Secrets>,
    pub(super) tools: Mutex<Vec<Tool>>,
    /// It said that its tools are others now.
    pub(super) changed: Arc<AtomicBool>,
}

/// The variables of this PC that a server gets. Others may hold keys that are none of its business.
const PASSED: [&str; 28] = [
    "ALLUSERSPROFILE", "APPDATA", "COMMONPROGRAMFILES", "COMMONPROGRAMFILES(X86)", "COMMONPROGRAMW6432", "COMPUTERNAME", "COMSPEC", "HOMEDRIVE", "HOMEPATH",
    "LANG", "LOCALAPPDATA", "NUMBER_OF_PROCESSORS", "OS", "PATH", "PATHEXT", "PROCESSOR_ARCHITECTURE", "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)",
    "PROGRAMW6432", "PUBLIC", "SYSTEMDRIVE", "SYSTEMROOT", "TEMP", "TMP", "USERNAME", "USERPROFILE", "WINDIR",
];

/// Finds a program the way Windows does, with the endings that can be started here.
fn on_path(name: &str) -> Option<PathBuf> {
    let given = Path::new(name);
    let endings = |path: &Path| {
        let own = path.extension().is_some().then(|| path.to_owned());
        let more = ["exe", "cmd", "bat"].map(|end| PathBuf::from(format!("{}.{end}", path.display())));
        own.into_iter().chain(more).find(|p| p.is_file())
    };
    if given.components().count() > 1 {
        // A path that is not whole would depend on where the app was started.
        return given.is_absolute().then(|| endings(given)).flatten();
    }
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|f| f.is_absolute()).find_map(|folder| endings(&folder.join(name)))
}

/// The words when an address does not take the key or the sign-in, or got none.
pub(super) fn wants_sign_in(name: &str) -> String {
    format!("{name} wants a sign-in or another key. Open it in Tools, and choose “Sign in” or add a key.")
}

/// Whether this program is on the PC.
pub fn is_here(program: &str) -> bool {
    on_path(program).is_some()
}

/// Whether the program loads a package from the internet when it is not on the PC yet, and from where.
pub fn loads_from(how: &How) -> Option<&'static str> {
    let How::Program { program, .. } = how else { return None };
    match Path::new(program).file_stem()?.to_str()?.to_ascii_lowercase().as_str() {
        "uvx" | "uv" => Some("pypi.org"),
        "npx" | "npm" => Some("registry.npmjs.org"),
        _ => None,
    }
}

impl Client {
    pub(super) fn start(server: &Server, secrets: Secrets, folder: &Path, spawner: &dyn Spawner, first: bool, gone: &dyn Fn() -> bool) -> Result<Self, String> {
        let name = server.name.clone();
        let changed = Arc::new(AtomicBool::new(false));
        let wire = match &server.how {
            How::Address(url) => {
                let root = std::env::var_os("SYSTEMROOT").map(PathBuf::from).unwrap_or_default();
                Wire::Address { url: url.clone(), session: Mutex::default(), curl: root.join("System32").join("curl.exe"), plain: server.plain.clone() }
            }
            How::Program { program, args } => {
                let found = on_path(program).ok_or(format!("{name} could not be started: “{}” was not found on this PC.", visible(program)))?;
                std::fs::create_dir_all(folder).map_err(|error| format!("The folder for {name} could not be made: {error}"))?;
                let mut command = Command::new(found);
                command.args(args).current_dir(folder).env_clear();
                command.envs(std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(|n| PASSED.iter().any(|p| p.eq_ignore_ascii_case(n)))));
                if loads_from(&server.how).is_some() && !first {
                    // Later starts use what the user agreed to load, and nothing newer.
                    command.env("UV_OFFLINE", "1").env("npm_config_offline", "true");
                }
                command.envs(server.plain.iter().map(|(n, v)| (n, v))).envs(secrets.0.iter().map(|(n, v)| (n, v)));
                program_wire(command, &secrets, &changed, spawner).map_err(|error| format!("{name} could not be started: {error}"))?
            }
        };
        let client = Self { name, wire, next: AtomicU64::new(1), secrets: Mutex::new(secrets), tools: Mutex::default(), changed };
        let limit = if first { FIRST_START } else { START };
        if !client.hello(limit, gone)?["capabilities"]["tools"].is_object() {
            return Err(format!("{} started, but it offers no tools.", client.name));
        }
        client.notify("notifications/initialized", json!({}));
        client.list(gone)?;
        Ok(client)
    }

    fn hello(&self, limit: Duration, gone: &dyn Fn() -> bool) -> Result<Value, String> {
        let about = json!({ "protocolVersion": VERSION, "capabilities": {}, "clientInfo": { "name": "vriksh", "version": env!("CARGO_PKG_VERSION") } });
        self.request("initialize", about, limit, gone)
    }

    /// What is said when an address does not know this connection any more.
    fn forgotten(&self) -> String {
        format!("{} has forgotten this chat. Try again.", self.name)
    }

    pub(super) fn list(&self, gone: &dyn Fn() -> bool) -> Result<(), String> {
        self.changed.store(false, Ordering::Relaxed);
        let (mut tools, mut params) = (Vec::<Tool>::new(), json!({}));
        for _ in 0..20 {
            let said = self.request("tools/list", params, START, gone)?;
            for tool in array(&said["tools"]).iter().filter_map(Tool::read) {
                if tools.len() < MOST_TOOLS && tools.iter().all(|t| t.name != tool.name) {
                    tools.push(tool);
                }
            }
            match said["nextCursor"].as_str() {
                Some(cursor) => params = json!({ "cursor": cursor }),
                None => break,
            }
        }
        if tools.is_empty() {
            return Err(format!("{} started, but it offers no tools.", self.name));
        }
        *lock(&self.tools) = tools;
        Ok(())
    }

    pub(super) fn hide(&self, text: &str) -> String {
        lock(&self.secrets).hide(text)
    }

    pub(super) fn ended(&self) -> bool {
        matches!(&self.wire, Wire::Program { waiting, .. } if lock(waiting).is_none())
    }

    pub(super) fn notify(&self, method: &str, params: Value) {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        match &self.wire {
            Wire::Program { lines, .. } => _ = lines.send(message.to_string()),
            // It has nothing to answer, and a later request shows whether it is still there.
            Wire::Address { .. } => _ = self.post(&message, None, Duration::from_secs(20), &|| false),
        }
    }

    pub(super) fn request(&self, method: &str, params: Value, limit: Duration, gone: &dyn Fn() -> bool) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match &self.wire {
            Wire::Address { .. } => match self.post(&message, Some(id), limit, gone) {
                // It did nothing with the message, so that can be sent again on a new connection.
                Err(why) if why == self.forgotten() => {
                    self.hello(START, gone)?;
                    self.notify("notifications/initialized", json!({}));
                    self.post(&message, Some(id), limit, gone)?
                }
                said => said?,
            },
            Wire::Program { lines, waiting, .. } => {
                let (sender, answer) = channel();
                match &mut *lock(waiting) {
                    Some(waiting) => _ = waiting.insert(id, sender),
                    None => return Err(self.why_ended()),
                }
                let _ = lines.send(message.to_string());
                match wait_for(&answer, limit, gone) {
                    Ok(answer) => answer,
                    Err(Gave::Ended) => return Err(self.why_ended()),
                    Err(why) => {
                        if let Some(waiting) = &mut *lock(waiting) {
                            waiting.remove(&id);
                        }
                        self.notify("notifications/cancelled", json!({ "requestId": id, "reason": "The user stopped this" }));
                        return Err(self.gave(why, limit));
                    }
                }
            }
        };
        match answer["error"]["message"].as_str() {
            Some(error) => Err(self.hide(&visible(&first_letters(error, 1000)))),
            None if answer.get("result").is_some() => Ok(answer["result"].clone()),
            None => Err(format!("{} gave an answer that makes no sense.", self.name)),
        }
    }

    fn gave(&self, why: Gave, limit: Duration) -> String {
        match why {
            Gave::Stopped => "This was stopped.".into(),
            _ => format!("{} did not answer within {} seconds.", self.name, limit.as_secs()),
        }
    }

    fn why_ended(&self) -> String {
        let Wire::Program { complaints, .. } = &self.wire else { return format!("{} ended.", self.name) };
        // Its last words may still be on their way.
        thread::sleep(Duration::from_millis(100));
        let said: Vec<String> = lock(complaints).iter().cloned().collect();
        let said = first_letters(said.join("\n").trim(), 1500);
        if said.is_empty() { format!("{} ended by itself.", self.name) } else { format!("{} ended by itself. It said:\n{said}", self.name) }
    }

    /// Sends one message to an address, with the curl of Windows. What it needs goes in through its input, so no key
    /// is on a command line. It follows no other address.
    pub(super) fn post(&self, message: &Value, id: Option<u64>, limit: Duration, gone: &dyn Fn() -> bool) -> Result<Value, String> {
        let Wire::Address { url, session, curl, plain } = &self.wire else { return Err(String::new()) };
        let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', ""));
        let mut settings = String::from("silent\nshow-error\nno-buffer\ninclude\nsuppress-connect-headers\nconnect-timeout = 20\nproto = \"=http,https\"\n");
        settings.push_str(&format!("url = {}\nmax-time = {}\n", quoted(url), limit.as_secs()));
        let mut header = |name: &str, value: &str| settings.push_str(&format!("header = {}\n", quoted(&format!("{name}: {value}"))));
        header("Content-Type", "application/json");
        header("Accept", "application/json, text/event-stream");
        header("MCP-Protocol-Version", VERSION);
        if let Some(session) = &*lock(session) {
            header("Mcp-Session-Id", session);
        }
        plain.iter().for_each(|(name, value)| header(name, value));
        lock(&self.secrets).0.iter().for_each(|(name, value)| header(name, value));
        settings.push_str(&format!("header = \"Expect:\"\ndata-raw = {}\n", quoted(&message.to_string())));
        let mut command = Command::new(curl);
        command.args(["--disable", "--config", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let failed = |error: io::Error| format!("{} could not be reached: {error}", self.name);
        #[cfg(windows)]
        let (mut child, tree) = crate::session::Jobs.spawn(&mut command).map_err(failed)?;
        #[cfg(not(windows))]
        let (mut child, tree): (std::process::Child, Box<dyn Tree>) = return Err(failed(io::ErrorKind::Unsupported.into()));
        let (mut stdin, stdout, mut stderr) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (sender, answer) = channel();
        thread::spawn(move || {
            let _ = stdin.write_all(settings.as_bytes());
            drop(stdin);
            let _ = sender.send(read_answer(BufReader::new(stdout.take(MOST_LINE)), id));
        });
        let answer = wait_for(&answer, limit + Duration::from_secs(5), gone);
        tree.end();
        let _ = child.wait();
        let reply = answer.map_err(|why| self.gave(why, limit))?;
        if let Some(new) = reply.session {
            *lock(session) = Some(new);
        }
        match reply.status {
            0 => {
                let mut said = String::new();
                let _ = stderr.read_to_string(&mut said);
                Err(self.hide(&format!("{} could not be reached. ({})", self.name, visible(said.trim()))))
            }
            401 => Err(wants_sign_in(&self.name)),
            403 => Err(format!("{} does not allow this with your sign-in or key.", self.name)),
            300..=399 => Err(format!("{} sends to another address. Add that address instead, if you trust it.", self.name)),
            404 if lock(session).take().is_some() => Err(self.forgotten()),
            200..=299 if id.is_none() => Ok(Value::Null),
            200..=299 => reply.message.ok_or(format!("{} gave no answer.", self.name)),
            status => Err(format!("{} answered with the error {status}.", self.name)),
        }
    }

    pub(super) fn end(&self) {
        if let Wire::Program { tree, .. } = &self.wire {
            tree.end();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.end();
    }
}

#[derive(Default)]
struct Reply {
    /// 0 if there was none.
    status: u16,
    session: Option<String>,
    message: Option<Value>,
}

fn read_answer(mut from: impl BufRead, id: Option<u64>) -> Reply {
    let mut reply = Reply::default();
    let mut stream = false;
    let mut line = String::new();
    let mut next = |line: &mut String| {
        line.clear();
        matches!(from.read_line(line), Ok(1..))
    };
    loop {
        if !next(&mut line) {
            return reply;
        }
        let said = line.trim_end();
        if said.starts_with("HTTP/") {
            reply.status = said.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or_default();
        } else if let Some((name, value)) = said.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "mcp-session-id" => reply.session = Some(value.trim().to_owned()).filter(|v| v.len() < 500 && v.chars().all(|c| c.is_ascii_graphic())),
                "content-type" => stream = value.trim().starts_with("text/event-stream"),
                _ => {}
            }
        } else if said.is_empty() && !(100..200).contains(&reply.status) {
            break;
        }
    }
    let Some(id) = id.filter(|_| (200..300).contains(&reply.status)) else { return reply };
    let ours = |text: &str| serde_json::from_str::<Value>(text).ok().filter(|m| m["id"] == id && m.get("method").is_none());
    let mut data = String::new();
    while next(&mut line) {
        if !stream {
            data.push_str(&line);
        } else if let Some(part) = line.strip_prefix("data:") {
            data.push_str(part.trim_end_matches(['\r', '\n']));
        } else if line.trim().is_empty() {
            if let Some(message) = ours(&data) {
                reply.message = Some(message);
                return reply;
            }
            data.clear();
        }
    }
    reply.message = ours(&data);
    reply
}

enum Gave {
    /// Nobody waits any more.
    Stopped,
    Late,
    Ended,
}

fn wait_for<T>(answer: &Receiver<T>, limit: Duration, gone: &dyn Fn() -> bool) -> Result<T, Gave> {
    let end = Instant::now() + limit;
    loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Disconnected) => return Err(Gave::Ended),
            Err(RecvTimeoutError::Timeout) if gone() => return Err(Gave::Stopped),
            Err(RecvTimeoutError::Timeout) if Instant::now() > end => return Err(Gave::Late),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

pub(super) fn first_letters(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn program_wire(mut command: Command, secrets: &Secrets, changed: &Arc<AtomicBool>, spawner: &dyn Spawner) -> io::Result<Wire> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, tree) = spawner.spawn(&mut command)?;
    let (mut stdin, stdout, stderr) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (lines, queue) = channel::<String>();
    thread::spawn(move || {
        for line in queue {
            if stdin.write_all(line.as_bytes()).and_then(|()| stdin.write_all(b"\n")).and_then(|()| stdin.flush()).is_err() {
                break;
            }
        }
    });
    let complaints = Arc::new(Mutex::new(VecDeque::new()));
    let (kept, hidden) = (complaints.clone(), secrets.clone());
    thread::spawn(move || {
        let mut from = BufReader::new(stderr);
        let mut line = Vec::new();
        while matches!((&mut from).take(64 << 10).read_until(b'\n', &mut line), Ok(1..)) {
            // Never kept with a key in it, not even for a moment.
            let said = hidden.hide(&visible(String::from_utf8_lossy(&line).trim_end()));
            let mut kept = lock(&kept);
            kept.push_back(first_letters(&said, 400));
            if kept.len() > 8 {
                kept.pop_front();
            }
            line.clear();
        }
    });
    let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
    let (answers, back, changed) = (waiting.clone(), lines.clone(), changed.clone());
    thread::spawn(move || {
        let mut from = BufReader::new(stdout);
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut from).take(MOST_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue };
            match (message["method"].as_str(), message.get("id")) {
                (Some("ping"), Some(id)) => _ = back.send(json!({ "jsonrpc": "2.0", "id": id, "result": {} }).to_string()),
                // It may ask nothing: no model, no files, no questions to the user.
                (Some(_), Some(id)) => {
                    let error = json!({ "code": -32601, "message": "Not supported by Vriksh" });
                    _ = back.send(json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string());
                }
                (Some("notifications/tools/list_changed"), None) => changed.store(true, Ordering::Relaxed),
                (None, Some(id)) => {
                    let one = id.as_u64().and_then(|id| lock(&answers).as_mut()?.remove(&id));
                    if let Some(one) = one {
                        let _ = one.send(message);
                    }
                }
                _ => {}
            }
        }
        // Those who wait learn it by this.
        *lock(&answers) = None;
        let _ = child.kill();
        let _ = child.wait();
    });
    Ok(Wire::Program { lines, waiting, tree, complaints })
}
