//! Speaks like `codex app-server`, without a model or a real account. The tests start it instead.
//!
//! It keeps `account.txt` in its account folder, and writes what it was asked to `seen.txt`. The test ends
//! a sign-in by writing an address, or "fail", to `finish.txt`.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const REFUSED: &str = "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header, \
                       url: wss://api.openai.com/v1/responses, cf-ray: 0-BBI";

fn say(message: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        let beside = std::env::current_exe().unwrap().with_extension("version");
        return println!("{}", fs::read_to_string(beside).unwrap_or("0.0.0".into()));
    }
    let usual = || {
        let cwd = std::env::current_dir().unwrap();
        let standalone = cwd.parent().filter(|parent| parent.ends_with("standalone"));
        standalone.and_then(|parent| parent.parent()).map_or_else(|| PathBuf::from("usual"), |data| data.join("sign-in/usual"))
    };
    // One that is not from a test is the real Codex folder of whoever runs the tests. It is never touched.
    let given = std::env::var_os("CODEX_HOME").map(PathBuf::from).filter(|home| home.starts_with(std::env::temp_dir()));
    let home = given.unwrap_or_else(usual);
    fs::create_dir_all(&home).unwrap();
    let account = home.join("account.txt");
    // The sign-in that counts, and the last one that was cancelled.
    let current = Arc::new(AtomicU64::new(0));
    let cancelled = Arc::new(AtomicU64::new(0));
    // What the app put into the conversation before the message.
    let mut told = String::new();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let (Some(method), id) = (message["method"].as_str(), &message["id"]) else { continue };
        let mut seen = fs::OpenOptions::new().create(true).append(true).open(home.join("seen.txt")).unwrap();
        writeln!(seen, "{method}").unwrap();
        let email = fs::read_to_string(&account).ok();
        let result = match method {
            "account/read" => {
                json!({ "account": email.map(|email| json!({ "type": "chatgpt", "email": email, "planType": "plus" })), "requiresOpenaiAuth": true })
            }
            "account/login/start" => {
                let number = current.fetch_add(1, Ordering::SeqCst) + 1;
                let (current, cancelled, home, account) = (current.clone(), cancelled.clone(), home.clone(), account.clone());
                std::thread::spawn(move || {
                    let finish = home.join("finish.txt");
                    while current.load(Ordering::SeqCst) == number && cancelled.load(Ordering::SeqCst) < number {
                        if let Some(said) = fs::read_to_string(&finish).ok().filter(|said| !said.is_empty()) {
                            let _ = fs::remove_file(&finish);
                            let fine = said != "fail";
                            if fine {
                                fs::write(&account, &said).unwrap();
                            }
                            let error = (!fine).then_some("The page was closed.");
                            let params = json!({ "loginId": number.to_string(), "success": fine, "error": error });
                            return say(json!({ "method": "account/login/completed", "params": params }));
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
                json!({ "type": "chatgpt", "loginId": number.to_string(), "authUrl": format!("https://example.invalid/sign-in/{number}") })
            }
            "account/login/cancel" => {
                let number = message["params"]["loginId"].as_str().and_then(|id| id.parse().ok()).unwrap_or(0);
                cancelled.fetch_max(number, Ordering::SeqCst);
                // The real one also reports the cancelled sign-in as one that failed.
                say(json!({ "method": "account/login/completed", "params": { "loginId": number.to_string(), "success": false, "error": "Login was cancelled" } }));
                json!({ "status": "canceled" })
            }
            "account/logout" => {
                let _ = fs::remove_file(&account);
                json!({})
            }
            "skills/list" => json!({ "data": [{ "skills": [{ "name": "tidy", "description": "Tidies tables", "enabled": true }] }] }),
            "model/list" => json!({ "data": [] }),
            // Like the real one, it keeps a conversation only once something was said in it.
            "thread/resume" if !home.join("kept.txt").exists() => {
                let text = format!("no rollout found for thread id {}", message["params"]["threadId"].as_str().unwrap());
                say(json!({ "id": id, "error": { "code": -32600, "message": text } }));
                continue;
            }
            "thread/start" | "thread/resume" => json!({ "thread": { "id": "t" } }),
            "thread/inject_items" => {
                told = message["params"]["items"][0]["content"][0]["text"].as_str().unwrap().to_owned();
                json!({})
            }
            "turn/start" => {
                let said = message["params"]["input"][0]["text"].as_str().unwrap();
                fs::write(home.join("kept.txt"), format!("{}\n[user] {said}", std::mem::take(&mut told))).unwrap();
                say(json!({ "id": id, "result": { "turn": { "id": "u" } } }));
                let mut turn = json!({ "id": "u", "status": "completed" });
                if email.is_none() || home.join("expired.txt").exists() {
                    let text = format!("Falling back from WebSockets to HTTPS transport. {REFUSED}");
                    say(json!({ "method": "warning", "params": { "threadId": "t", "message": text } }));
                    turn = json!({ "id": "u", "status": "failed", "error": { "message": REFUSED } });
                } else {
                    say(json!({ "method": "item/completed", "params": { "threadId": "t", "item": { "id": "a", "type": "agentMessage", "text": "hi" } } }));
                }
                say(json!({ "method": "turn/completed", "params": { "threadId": "t", "turn": turn } }));
                continue;
            }
            _ => json!({}),
        };
        if !id.is_null() {
            say(json!({ "id": id, "result": result }));
        }
    }
}
