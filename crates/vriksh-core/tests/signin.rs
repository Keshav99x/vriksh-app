//! Signing in at a server, with a stand-in on this PC for the server, the page and the browser.

use serde_json::{json, Value};
use sha2::Digest;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use vriksh_core::signin::{find, renew, sign_in};

/// What the stand-in was asked, and what makes it a bad one.
#[derive(Default)]
struct Web {
    asked: Mutex<Vec<(String, String)>>,
    bad: &'static str,
    start: Mutex<String>,
}

fn read(stream: &TcpStream) -> (String, String) {
    let mut from = BufReader::new(stream);
    let (mut first, mut length) = (String::new(), 0);
    from.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap() <= 2 {
            break;
        }
        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    (first.rsplit_once(' ').unwrap().0.to_owned(), String::from_utf8(body).unwrap())
}

fn web(bad: &'static str) -> (Arc<Web>, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let start = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let web = Arc::new(Web { bad, start: Mutex::new(start.clone()), ..Web::default() });
    let own = web.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (what, body) = read(&stream);
            let (status, more, said) = own.answer(&what);
            own.asked.lock().unwrap().push((what, body));
            let said = said.to_string();
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{more}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
        }
    });
    (web, start)
}

impl Web {
    fn answer(&self, what: &str) -> (&str, String, Value) {
        let start = self.start.lock().unwrap().clone();
        let bad = |name: &str| self.bad == name;
        let elsewhere = "https://bad.example";
        match what {
            "POST /shop/mcp" if bad("old rules") => ("401 Unauthorized", String::new(), json!({})),
            "POST /shop/mcp" => ("401 Unauthorized", format!("WWW-Authenticate: Bearer error=\"x\", resource_metadata=\"{start}/about\", scope=\"notes:read\"\r\n"), json!({})),
            "GET /about" => ("200 OK", String::new(), json!({ "resource": if bad("other server") { elsewhere.into() } else { format!("{start}/shop/mcp") }, "authorization_servers": [format!("{start}/tenant")] })),
            "GET /.well-known/openid-configuration/tenant" | "GET /.well-known/oauth-authorization-server" if bad("old rules") || what.ends_with("tenant") => {
                let issuer = if bad("old rules") { start.clone() } else { format!("{start}/tenant") };
                ("200 OK", String::new(), json!({
                    "issuer": if bad("other issuer") { elsewhere.into() } else { issuer }, "authorization_endpoint": if bad("open page") { "http://bad.example/page".into() } else { format!("{start}/page") },
                    "token_endpoint": format!("{start}/tokens"), "registration_endpoint": if bad("no apps") { Value::Null } else { json!(format!("{start}/register")) },
                    "code_challenge_methods_supported": if bad("no proof") { json!(["plain"]) } else { json!(["plain", "S256"]) },
                    "authorization_response_iss_parameter_supported": bad("silent"),
                }))
            }
            "POST /register" => ("201 Created", String::new(), json!({ "client_id": "app 1" })),
            "POST /tokens" if bad("no pass") => ("400 Bad Request", String::new(), json!({ "error": "invalid_grant", "error_description": "made-up-secret" })),
            "POST /tokens" => {
                let first = self.asked.lock().unwrap().iter().all(|(w, _)| w != "POST /tokens");
                ("200 OK", String::new(), if first { json!({ "access_token": "pass-1", "token_type": "Bearer", "expires_in": 10, "refresh_token": "renew-1" }) } else { json!({ "access_token": "pass-2", "token_type": "bearer", "expires_in": 3600 }) })
            }
            _ => ("404 Not Found", String::new(), json!({})),
        }
    }
}

fn part(all: &str, name: &str) -> String {
    all.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap_or_default().to_owned()
}

fn call(back: &str, query: &str) -> String {
    let back = back.replace("%3A", ":").replace("%2F", "/");
    let host = back.trim_start_matches("http://").split('/').next().unwrap();
    let mut stream = TcpStream::connect(host).unwrap();
    write!(stream, "GET /callback{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut said = String::new();
    let _ = stream.read_to_string(&mut said);
    said
}

/// A browser in which the user says yes, after somebody else has tried first.
fn browser(url: &str) -> Result<(), String> {
    let (state, back) = (part(url, "state"), part(url, "redirect_uri"));
    std::thread::spawn(move || {
        assert!(call(&back, "").contains("404"));
        assert!(call(&back, "?code=stolen&state=guess").contains("400"));
        assert!(call(&back, &format!("?code=code%2B1&state={state}")).contains("You are signed in"));
    });
    Ok(())
}

#[test]
fn the_user_signs_in_and_the_pass_is_renewed() {
    let (web, start) = web("");
    let server = format!("{start}/shop/mcp");
    let place = find(&server).unwrap();
    let seen = Mutex::new(String::new());
    let pass = sign_in(&server, place, &|url| { *seen.lock().unwrap() = url.to_owned(); browser(url) }, &|| false).unwrap();
    assert_eq!(pass.header(), "Bearer pass-1");
    assert!(pass.ends_soon() && pass.url == server && !format!("{pass:?}").contains("pass-1"));
    let url = seen.into_inner().unwrap();
    assert!(url.starts_with(&format!("{start}/page?response_type=code&client_id=app%201&")) && part(&url, "scope") == "notes%3Aread" && part(&url, "code_challenge_method") == "S256");
    assert_eq!(part(&url, "resource"), server.replace(':', "%3A").replace('/', "%2F"));
    let given = web.asked.lock().unwrap().last().unwrap().1.clone();
    assert!(given.contains("code=code%2B1") && given.contains("resource="), "{given}");
    let sum = sha2::Sha256::digest(part(&given, "code_verifier").as_bytes());
    use base64::Engine;
    assert_eq!(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sum), part(&url, "code_challenge"));
    let new = renew(&pass).unwrap();
    assert!(new.header() == "Bearer pass-2" && !new.ends_soon());
    assert!(web.asked.lock().unwrap().last().unwrap().1.contains("refresh_token=renew-1"));
    // The old word for renewing stays good if no new one comes.
    renew(&new).unwrap();
}

#[test]
fn a_server_of_the_first_rules_is_its_own_place() {
    let (_web, start) = web("old rules");
    let server = format!("{start}/shop/mcp");
    assert_eq!(sign_in(&server, find(&server).unwrap(), &browser, &|| false).unwrap().header(), "Bearer pass-1");
}

#[test]
fn what_is_not_safe_is_not_used() {
    for bad in ["other server", "other issuer", "open page", "no proof"] {
        let (_web, start) = web(bad);
        let error = find(&format!("{start}/shop/mcp")).unwrap_err();
        assert!(error.contains("does not accept"), "{bad}: {error}");
    }
    for (bad, words) in [("no apps", "how to get a key"), ("no pass", "gave no pass (invalid grant)")] {
        let (_web, start) = web(bad);
        let server = format!("{start}/shop/mcp");
        let error = sign_in(&server, find(&server).unwrap(), &browser, &|| false).unwrap_err();
        assert!(error.contains(words) && !error.contains("made-up-secret"), "{bad}: {error}");
    }
}

#[test]
fn another_place_or_a_no_ends_it() {
    let run = |bad: &'static str, query: &'static str| {
        let (_web, start) = web(bad);
        let server = format!("{start}/shop/mcp");
        let open = |url: &str| {
            let (state, back) = (part(url, "state"), part(url, "redirect_uri"));
            std::thread::spawn(move || call(&back, &format!("?state={state}&{query}")));
            Ok(())
        };
        sign_in(&server, find(&server).unwrap(), &open, &|| false).unwrap_err()
    };
    assert!(run("", "code=1&iss=https%3A%2F%2Fbad.example").contains("another place"));
    assert!(run("silent", "code=1").contains("another place"));
    assert!(run("", "error=access_denied").contains("You said no"));
    let (_web, start) = web("");
    let server = format!("{start}/shop/mcp");
    assert_eq!(sign_in(&server, find(&server).unwrap(), &|_| Ok(()), &|| true).unwrap_err(), "");
}

/// Looks at well-known servers, without signing in.
#[test]
#[ignore = "asks real servers"]
fn real_servers_tell_where_to_sign_in() {
    for server in ["https://mcp.notion.com/mcp", "https://mcp.linear.app/mcp", "https://mcp.sentry.dev/mcp", "https://mcp.stripe.com", "https://mcp.atlassian.com/v1/mcp", "https://api.githubcopilot.com/mcp/"] {
        println!("{server}: {:?}", find(server).map(|p| p.host().to_owned()));
    }
}
