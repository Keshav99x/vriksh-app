//! Signs the user in at a server at an address, the way the MCP rules say (OAuth 2.1 with PKCE).
//!
//! The user types their password only in their own browser, on the page of the maker. Vriksh gets a pass from there,
//! which it hands to nobody but that one server. No pass is ever in a command line, a message or an error.

use crate::claude::array;
use crate::servers::visible;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the user may take in the browser.
const LONGEST: Duration = Duration::from_secs(600);
const MOST: u64 = 1 << 20;
/// A pass that ends this soon is renewed before it is used.
const SOON: u64 = 60;

/// What is kept in Windows after a sign-in.
#[derive(Clone, Serialize, Deserialize)]
pub struct Pass {
    /// The address it is for. It is sent to no other one.
    pub url: String,
    token: String,
    renew: Option<String>,
    /// In seconds since 1970, if it was told.
    until: Option<u64>,
    at: Place,
    client: Client,
}

/// Only what may be seen.
impl fmt::Debug for Pass {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Pass for {}", self.url)
    }
}

impl Pass {
    pub fn header(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn ends_soon(&self) -> bool {
        self.until.is_some_and(|until| until <= now() + SOON)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Client {
    id: String,
    secret: Option<String>,
}

/// Where the sign-in happens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    issuer: String,
    page: String,
    tokens: String,
    register: Option<String>,
    /// The server, in its own words.
    resource: String,
    scope: Option<String>,
    /// It tells its name in the answer, which is then compared.
    names_itself: bool,
}

impl Place {
    /// The host on whose page the user signs in.
    pub fn host(&self) -> &str {
        host(&self.page)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// "https://a.example:1" of "https://a.example:1/b?c".
fn origin(url: &str) -> &str {
    let from = url.find("://").map_or(0, |at| at + 3);
    &url[..url[from..].find(['/', '?', '#']).map_or(url.len(), |end| from + end)]
}

fn host(url: &str) -> &str {
    origin(url).split("://").last().unwrap_or_default()
}

fn on_this_pc(url: &str) -> bool {
    url.starts_with("http://") && matches!(host(url).split(':').next(), Some("127.0.0.1" | "localhost"))
}

/// Only encrypted addresses count, unless the server itself is on this PC.
fn good(url: &str, server: &str) -> bool {
    let plain = url.len() < 2000 && !host(url).is_empty() && !host(url).contains('@') && !url.contains(|c: char| c.is_whitespace() || c.is_control() || "\"\\<>^`{|}".contains(c));
    plain && (url.starts_with("https://") || (on_this_pc(server) && on_this_pc(url)))
}

fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let [first, more @ ..] = rest {
        let code = more.get(..2).and_then(|two| std::str::from_utf8(two).ok()).and_then(|two| u8::from_str_radix(two, 16).ok());
        (out, rest) = match (first, code) {
            (b'%', Some(code)) => ([out, vec![code]].concat(), &more[2..]),
            (b'+', _) => ([out, vec![b' ']].concat(), more),
            (other, _) => ([out, vec![*other]].concat(), more),
        };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form(parts: &[(&str, &str)]) -> String {
    parts.iter().map(|(name, value)| format!("{name}={}", encoded(value))).collect::<Vec<_>>().join("&")
}

fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("Windows gave no random number: {error}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

struct Reply {
    status: u16,
    head: Vec<(String, String)>,
    body: String,
}

/// The curl of Windows. Everything goes in through its input, so nothing is on a command line.
fn curl() -> PathBuf {
    match std::env::var_os("SYSTEMROOT") {
        Some(root) => PathBuf::from(root).join("System32").join("curl.exe"),
        None => "curl".into(),
    }
}

/// Asks an address, and follows it to no other one.
fn ask(url: &str, post: Option<(&str, &str)>) -> Result<Reply, String> {
    let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', ""));
    let mut settings = format!("silent\nshow-error\ninclude\nsuppress-connect-headers\nconnect-timeout = 20\nmax-time = 40\nproto = \"=http,https\"\nurl = {}\n", quoted(url));
    settings.push_str("header = \"Accept: application/json, text/event-stream\"\nheader = \"Expect:\"\nuser-agent = \"Vriksh\"\n");
    if let Some((kind, body)) = post {
        settings.push_str(&format!("header = {}\ndata-raw = {}\n", quoted(&format!("Content-Type: {kind}")), quoted(body)));
    }
    let mut command = Command::new(curl());
    command.args(["--disable", "--config", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let failed = |error: std::io::Error| format!("{} could not be reached: {error}", host(url));
    let mut child = command.spawn().map_err(failed)?;
    child.stdin.take().unwrap().write_all(settings.as_bytes()).map_err(failed)?;
    let mut said = Vec::new();
    child.stdout.take().unwrap().take(MOST).read_to_end(&mut said).map_err(failed)?;
    let _ = child.kill();
    let _ = child.wait();
    let mut from = said.as_slice();
    let mut reply = Reply { status: 0, head: Vec::new(), body: String::new() };
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).map_or(true, |n| n == 0) {
            break;
        }
        let line = line.trim_end();
        if line.starts_with("HTTP/") {
            reply.status = line.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or_default();
        } else if let Some((name, value)) = line.split_once(':') {
            reply.head.push((name.to_lowercase(), value.trim().to_owned()));
        } else if line.is_empty() && !(100..200).contains(&reply.status) {
            break;
        }
    }
    reply.body = String::from_utf8_lossy(from).into_owned();
    if reply.status == 0 { Err(format!("{} could not be reached.", host(url))) } else { Ok(reply) }
}

/// `None` if there is nothing at this address.
fn page(url: &str) -> Result<Option<Value>, String> {
    let reply = ask(url, None)?;
    Ok((reply.status == 200).then(|| serde_json::from_str::<Value>(&reply.body).ok()).flatten().filter(Value::is_object))
}

/// One value out of `Bearer a="b", c="d"`.
fn told(header: &str, name: &str) -> Option<String> {
    let mut rest = header;
    while let Some(at) = rest.find(&format!("{name}=")) {
        let own = at == 0 || rest[..at].ends_with([' ', ',']);
        rest = &rest[at + name.len() + 1..];
        if own {
            let value = match rest.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next(),
                None => rest.split([',', ' ']).next(),
            };
            return value.filter(|v| !v.is_empty()).map(str::to_owned);
        }
    }
    None
}

/// Looks where one signs in for this server. Nothing is opened yet, and nobody learns about the user.
pub fn find(server: &str) -> Result<Place, String> {
    let odd = |what: &str| format!("{} describes its sign-in in a way that Vriksh does not accept: {what}.", host(server));
    if !good(server, server) {
        return Err("One can only sign in at an address that begins with https://.".into());
    }
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "vriksh", "version": env!("CARGO_PKG_VERSION") } } });
    let reply = ask(server, Some(("application/json", &hello.to_string())))?;
    if (200..300).contains(&reply.status) {
        return Err(format!("{} works without a sign-in.", host(server)));
    }
    let header = reply.head.iter().filter(|(name, _)| name == "www-authenticate").map(|(_, v)| v.as_str()).collect::<Vec<_>>().join(", ");
    let (start, path) = (origin(server), server[origin(server).len()..].split(['?', '#']).next().unwrap_or_default().trim_end_matches('/'));
    let mut about = None;
    let mut tries = vec![format!("{start}/.well-known/oauth-protected-resource{path}"), format!("{start}/.well-known/oauth-protected-resource")];
    if let Some(told) = told(&header, "resource_metadata") {
        tries = vec![told];
    }
    tries.dedup();
    for one in tries {
        if !good(&one, server) {
            return Err(odd("an address that is not safe"));
        }
        about = page(&one)?;
        if about.is_some() {
            break;
        }
    }
    let about = about.unwrap_or_default();
    let resource = about["resource"].as_str().unwrap_or(server).to_owned();
    // A pass for somebody else must not end up at this server.
    if origin(&resource) != start || !server.starts_with(resource.trim_end_matches('/')) {
        return Err(odd("it names another server"));
    }
    // Servers of the first rules are their own place to sign in.
    let issuer = array(&about["authorization_servers"]).first().and_then(Value::as_str).unwrap_or(start).to_owned();
    if !good(&issuer, server) {
        return Err(odd("an address that is not safe"));
    }
    let (at, path) = (origin(&issuer), issuer[origin(&issuer).len()..].trim_end_matches('/'));
    let mut tries = vec![format!("{at}/.well-known/oauth-authorization-server{path}"), format!("{at}/.well-known/openid-configuration{path}")];
    if !path.is_empty() {
        tries.push(format!("{at}{path}/.well-known/openid-configuration"));
    }
    let mut said = None;
    for one in tries {
        said = page(&one)?;
        if said.is_some() {
            break;
        }
    }
    let said = said.ok_or_else(|| format!("{} wants a key and offers no sign-in. Its own guide says how to get a key. Add it with “Change”.", host(server)))?;
    if said["issuer"].as_str().is_some_and(|i| i.trim_end_matches('/') != issuer.trim_end_matches('/')) {
        return Err(odd("two places that do not belong together"));
    }
    if !array(&said["code_challenge_methods_supported"]).iter().any(|m| m == "S256") {
        return Err(odd("it does not protect the way back to Vriksh"));
    }
    let address = |name: &str| said[name].as_str().filter(|url| good(url, server)).map(str::to_owned);
    let scopes = || {
        let all: Vec<&str> = array(&about["scopes_supported"]).iter().filter_map(Value::as_str).collect();
        (!all.is_empty()).then(|| all.join(" "))
    };
    Ok(Place {
        page: address("authorization_endpoint").ok_or_else(|| odd("the page to sign in is missing"))?,
        tokens: address("token_endpoint").ok_or_else(|| odd("the place for passes is missing"))?,
        register: address("registration_endpoint"),
        scope: told(&header, "scope").or_else(scopes),
        names_itself: said["authorization_response_iss_parameter_supported"] == true,
        issuer,
        resource,
    })
}

/// Signs in. `open` shows a page in the user's own browser, and `gone` tells when nobody waits any more.
pub fn sign_in(server: &str, place: Place, open: &dyn Fn(&str) -> Result<(), String>, gone: &dyn Fn() -> bool) -> Result<Pass, String> {
    let Some(register) = &place.register else {
        return Err(format!("{} does not let a new app sign in by itself. Its own guide says how to get a key. Add it with “Change”.", place.host()));
    };
    let cannot = |error: std::io::Error| format!("Vriksh could not wait for the browser: {error}");
    let listener = TcpListener::bind("127.0.0.1:0").map_err(cannot)?;
    listener.set_nonblocking(true).map_err(cannot)?;
    let back = format!("http://127.0.0.1:{}/callback", listener.local_addr().map_err(cannot)?.port());
    let about = json!({
        "client_name": "Vriksh", "redirect_uris": [back], "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"], "token_endpoint_auth_method": "none",
    });
    let said = ask(register, Some(("application/json", &about.to_string())))?;
    let known: Value = serde_json::from_str(&said.body).unwrap_or_default();
    let id = known["client_id"].as_str().filter(|_| (200..300).contains(&said.status)).ok_or_else(|| format!("{} did not accept Vriksh as an app{}.", host(register), why(&known)))?;
    let client = Client { id: id.to_owned(), secret: known["client_secret"].as_str().filter(|s| !s.is_empty()).map(str::to_owned) };
    let (proof, state) = (secret()?, secret()?);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(proof.as_bytes()));
    let mut parts = vec![
        ("response_type", "code"), ("client_id", client.id.as_str()), ("redirect_uri", &back), ("state", &state), ("code_challenge", &challenge),
        ("code_challenge_method", "S256"), ("resource", &place.resource),
    ];
    parts.extend(place.scope.as_deref().map(|scope| ("scope", scope)));
    open(&format!("{}{}{}", place.page, if place.page.contains('?') { '&' } else { '?' }, form(&parts)))?;
    let code = wait(&listener, &place, &state, gone)?;
    let given = [("grant_type", "authorization_code"), ("code", code.as_str()), ("redirect_uri", &back), ("code_verifier", &proof)];
    pass(server, place, client, &given, None)
}

/// Gets a new pass with the old one, without the user.
pub fn renew(old: &Pass) -> Result<Pass, String> {
    let renew = old.renew.as_deref().ok_or_else(|| format!("The sign-in at {} has ended. Sign in again in Tools.", host(&old.url)))?;
    pass(&old.url, old.at.clone(), old.client.clone(), &[("grant_type", "refresh_token"), ("refresh_token", renew)], old.renew.clone())
}

fn pass(server: &str, at: Place, client: Client, given: &[(&str, &str)], renew: Option<String>) -> Result<Pass, String> {
    let mut parts = given.to_vec();
    parts.extend([("client_id", client.id.as_str()), ("resource", &at.resource)]);
    parts.extend(client.secret.as_deref().map(|secret| ("client_secret", secret)));
    let reply = ask(&at.tokens, Some(("application/x-www-form-urlencoded", &form(&parts))))?;
    let said: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    let refused = || format!("{} gave no pass{}. Sign in again in Tools.", host(&at.tokens), why(&said));
    let token = said["access_token"].as_str().filter(|_| reply.status == 200 && said["token_type"].as_str().is_none_or(|t| t.eq_ignore_ascii_case("bearer")));
    let token = token.filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_graphic())).ok_or_else(refused)?.to_owned();
    let until = said["expires_in"].as_u64().or(said["expires_in"].as_str().and_then(|s| s.parse().ok())).map(|s| now() + s);
    Ok(Pass { url: server.to_owned(), token, renew: said["refresh_token"].as_str().map(str::to_owned).or(renew), until, at, client })
}

/// The reason in the other side's words. It may hold no more than letters, so that no pass gets out.
fn why(said: &Value) -> String {
    let code = said["error"].as_str().filter(|e| e.len() < 60 && e.chars().all(|c| c.is_ascii_lowercase() || c == '_')).unwrap_or_default();
    if code.is_empty() { String::new() } else { format!(" ({})", code.replace('_', " ")) }
}

/// Waits until the browser comes back with the answer.
fn wait(listener: &TcpListener, place: &Place, state: &str, gone: &dyn Fn() -> bool) -> Result<String, String> {
    let end = Instant::now() + LONGEST;
    loop {
        if gone() {
            return Err(String::new());
        }
        if Instant::now() > end {
            return Err("Nobody signed in within ten minutes.".into());
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(query) = asked(&stream) else {
            let _ = answer(&mut stream, "404 Not Found", "Nothing is here.");
            continue;
        };
        let part = |name: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| decoded(v));
        // Anything on this PC could call here. Only who knows the secret word comes from the right page.
        if part("state").as_deref() != Some(state) {
            let _ = answer(&mut stream, "400 Bad Request", "This does not belong to a sign-in of Vriksh.");
            continue;
        }
        let own = part("iss").map_or(!place.names_itself, |iss| iss.trim_end_matches('/') == place.issuer.trim_end_matches('/'));
        if !own {
            let _ = answer(&mut stream, "400 Bad Request", "Vriksh did not accept this sign-in. You can close this page.");
            return Err("The answer came from another place than the one you signed in at, so it was not used.".into());
        }
        if let Some(code) = part("code").filter(|c| !c.is_empty()) {
            let _ = answer(&mut stream, "200 OK", "You are signed in. You can close this page and go back to Vriksh.");
            return Ok(code);
        }
        let _ = answer(&mut stream, "200 OK", "You are not signed in. You can close this page and go back to Vriksh.");
        return Err(match part("error").as_deref() {
            Some("access_denied") => "You said no in the browser, so you are not signed in.".into(),
            error => format!("{} did not sign you in{}.", place.host(), why(&json!({ "error": error }))),
        });
    }
}

/// What comes after the "?" of a call to the right place.
fn asked(stream: &TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut from = BufReader::new(stream.take(64 << 10));
    let (mut first, mut line) = (String::new(), String::new());
    from.read_line(&mut first).ok()?;
    while from.read_line(&mut line).ok()? > 2 {
        line.clear();
    }
    Some(visible(first.strip_prefix("GET /callback?")?.split(' ').next()?))
}

fn answer(stream: &mut TcpStream, status: &str, text: &str) -> std::io::Result<()> {
    let body = format!("<!doctype html><meta charset=utf-8><title>Vriksh</title><body style=\"font:18px system-ui;margin:20vh auto;max-width:30em;text-align:center\">{text}");
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}
