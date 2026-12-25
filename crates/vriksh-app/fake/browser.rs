//! Stands in for Node.js with `browser.js`, without a browser. Every page is made up, and it draws its own picture.
//!
//! What the user does is written to `hands.txt` in the profile, so that a test can see what arrived.

use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};

fn say(message: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

/// A shop with a white page, a dark head and three goods, in this size.
fn picture(width: u32, height: u32) -> String {
    let inside = |x: u32, y: u32, (l, t, w, h): (u32, u32, u32, u32)| x >= l && x < l + w && y >= t && y < t + h;
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        let (x, y) = (x * 1280 / width, y * 1280 / width);
        image::Rgb(if y < 90 {
            [38, 52, 46]
        } else if (0..3).any(|n| inside(x, y, (110 + n * 370, 200, 320, 240))) {
            [188 - (y / 8) as u8, 214 - (x / 14) as u8, 170]
        } else if (0..3).any(|n| inside(x, y, (110 + n * 370, 470, 210, 20)) || inside(x, y, (110 + n * 370, 510, 120, 14))) {
            [150, 156, 152]
        } else if inside(x, y, (1010, 640, 180, 56)) {
            [46, 125, 80]
        } else {
            [248, 248, 245]
        })
    });
    let mut jpeg = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
    base64::engine::general_purpose::STANDARD.encode(jpeg)
}

fn write(profile: &str, name: &str, line: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(profile).join(name)).unwrap();
    writeln!(file, "{line}").unwrap();
}

#[derive(Default)]
struct Chat {
    tabs: Vec<String>,
    active: usize,
    seen: usize,
}

impl Chat {
    fn go(&mut self, tab: usize, url: &str) {
        if self.tabs.is_empty() {
            self.tabs.push(String::new());
        }
        self.tabs[tab] = url.into();
    }

    fn list(&self) -> Value {
        let title = |url: &str| match url.split('/').nth(2) {
            Some("seeds.invalid") => "The Seed Shop".to_owned(),
            Some(site) => {
                let name = site.split('.').next().unwrap();
                format!("{}{}", name[..1].to_uppercase(), &name[1..])
            }
            None => String::new(),
        };
        self.tabs.iter().map(|url| json!({ "title": title(url), "url": url })).collect()
    }

    fn tell(&self, chat: i64) {
        let file = self.tabs.get(self.seen).is_some_and(|url| url.ends_with("/paper"));
        say(json!({ "page": chat, "tabs": self.list(), "seen": self.seen, "active": self.active, "file": file }));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        return println!("v24.0.0");
    }
    let [script, _, _, profile, _] = args.as_slice() else { std::process::exit(2) };
    assert!(std::path::Path::new(script).is_file() && std::env::var_os("ANTHROPIC_API_KEY").is_none());
    let folder = std::path::Path::new(profile).with_file_name("downloads");
    let mut chats: HashMap<i64, Chat> = HashMap::new();
    let mut number = 0;
    let mut lines = std::io::stdin().lock().lines().map_while(Result::ok);
    while let Some(line) = lines.next() {
        let message: Value = serde_json::from_str(&line).unwrap();
        let (id, name) = (&message["id"], message["chat"].as_i64().unwrap_or_default());
        let chat = chats.entry(name).or_default();
        let at = |key: &str| message[key].as_u64().unwrap_or_default() as usize;
        // A file: all at once, or one that never gets to its end.
        let mut load = |url: &str| {
            number += 1;
            let file = url.rsplit('/').next().unwrap();
            say(json!({ "download": number, "chat": name, "name": file, "from": url, "total": 48_300_000 }));
            say(json!({ "download": number, "chat": name, "got": 19_400_000, "total": 48_300_000 }));
            if !file.starts_with("slow") {
                std::fs::create_dir_all(&folder).unwrap();
                let place = folder.join(number.to_string());
                std::fs::write(&place, "seeds").unwrap();
                say(json!({ "download": number, "chat": name, "done": place }));
            }
        };
        let result = match message["do"].as_str().unwrap_or_default() {
            "end" => return,
            "view" => {
                if message["on"] == true {
                    let scale = message["scale"].as_f64().unwrap_or(1.);
                    let part = |key: &str, small: u32| if message["large"] == true { (message[key].as_f64().unwrap() * scale).round() as u32 } else { small };
                    say(json!({ "frame": name, "picture": picture(part("width", 640), part("height", 400)) }));
                    write(profile, "views.txt", &format!("{} {} {scale}", message["width"], message["height"]));
                }
                continue;
            }
            "taken" => {
                if message["on"] == false {
                    chat.active = chat.seen;
                }
                chat.tell(name);
                continue;
            }
            "close" => {
                chats.remove(&name);
                continue;
            }
            "cancel" => {
                say(json!({ "download": message["download"], "chat": name, "failed": "" }));
                continue;
            }
            "forget" => continue,
            "user" => {
                let kind = message["kind"].as_str().unwrap();
                write(profile, "hands.txt", &format!("{kind} {}{}", message["text"].as_str().unwrap_or_default(), message["key"].as_str().unwrap_or_default()));
                match kind {
                    "goto" => chat.go(chat.seen, &format!("https://{}", message["text"].as_str().unwrap())),
                    "look" => chat.seen = at("tab"),
                    "fresh" => {
                        chat.tabs.push("about:blank".into());
                        chat.seen = chat.tabs.len() - 1;
                    }
                    "shut" => {
                        chat.tabs.remove(at("tab"));
                        chat.seen = chat.seen.min(chat.tabs.len().saturating_sub(1));
                    }
                    "save" => load("https://seeds.invalid/seeds.pdf"),
                    _ => continue,
                }
                chat.tell(name);
                continue;
            }
            "open" | "download" => {
                let mut url = message["url"].as_str().unwrap().to_owned();
                if url.ends_with(".pdf") || url.ends_with(".zip") {
                    load(&url);
                    say(json!({ "id": id, "ok": { "loading": true }, "notes": [] }));
                    continue;
                }
                if url.ends_with("/away") {
                    url = "http://127.0.0.1:5173/".into();
                    say(json!({ "site": 1, "chat": name, "url": url, "near": true }));
                    let answer: Value = serde_json::from_str(&lines.next().unwrap()).unwrap();
                    if answer["yes"] != true {
                        say(json!({ "id": id, "error": "net::ERR_ABORTED", "notes": ["The user did not allow 127.0.0.1:5173."] }));
                        continue;
                    }
                }
                if message["fresh"] == true {
                    chat.tabs.push(String::new());
                    let follows = chat.seen == chat.active;
                    chat.active = chat.tabs.len() - 1;
                    if follows {
                        chat.seen = chat.active;
                    }
                }
                chat.go(chat.active, &url);
                chat.tell(name);
                json!({})
            }
            "look" => match message["ref"].as_str().unwrap() {
                "e1" => json!({ "about": { "name": "Buy now", "kind": "button", "secret": false, "sends": [], "signs": false } }),
                "e2" => json!({ "about": { "name": "Show more", "kind": "button", "secret": false, "sends": [], "signs": false } }),
                _ => json!({ "about": { "name": "", "kind": "input", "secret": true, "sends": ["Go"], "signs": true } }),
            },
            "read" => json!({ "text": "- heading \"The Seed Shop\"\n- button \"Buy now\" [ref=e1]\n- button \"Show more\" [ref=e2]\n- textbox \"Password\" [ref=e3]: (hidden)" }),
            "picture" => json!({ "jpeg": picture(1600, 1000) }),
            _ => json!({}),
        };
        let mut result = result;
        result["tabs"] = chat.list();
        result["at"] = chat.active.into();
        result["url"] = chat.tabs.get(chat.active).cloned().unwrap_or_default().into();
        result["title"] = "The Seed Shop".into();
        say(json!({ "id": id, "ok": result, "notes": [] }));
    }
}
