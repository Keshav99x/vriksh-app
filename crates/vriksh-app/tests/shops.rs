#![cfg(windows)]
//! Finding servers and skills of others, and signing in at a server, in the real window code. Nothing goes online: the
//! list, GitHub and the server are stand-ins.

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vriksh_app::app::VrikshApp;
use vriksh_app::keys::Keys;
use vriksh_app::shops::Shops;
use vriksh_app::{look, programs::Programs};
use vriksh_core::servers::{How, Server};
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;

fn open(folder: &Path, keys: &Keys) -> Window {
    let keys = keys.clone();
    let (data, address) = (folder.join("data"), |name: &str| format!("file:///{}", folder.join(name).display().to_string().replace('\\', "/")));
    fs::create_dir_all(&data).unwrap();
    let shops = Shops { servers: address("list.json"), skills: address("github") };
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 1400.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs { data: Some(data.clone()), shops: shops.clone(), keys: keys.clone(), ..Programs::default() }, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    click(&mut h, "Settings");
    click(&mut h, "Tools");
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    let found = h.query_all_by_label(label).last();
    found.unwrap_or_else(|| panic!("no {label}")).click_accesskit();
    h.run_steps(20);
}

fn write(h: &mut Window, label: &str, text: &str) {
    h.query_all_by_label(label).last().unwrap().focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

fn sees(h: &Window, words: &str) -> bool {
    h.query_all_by_label_contains(words).next().is_some()
}

fn wait(h: &mut Window, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

/// Makes a picture if the folder for them is named.
fn shot(h: &mut Window, name: &str) {
    if let Ok(place) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{place}{name}.png")).unwrap();
    }
}

#[test]
fn a_server_is_found_looked_at_and_put_in_the_form() {
    let all = tempfile::tempdir().unwrap();
    let list = json!({ "servers": [
        { "server": { "name": "io.github.ann/notes-files", "title": "Files of ann", "description": "Reads files", "version": "1.0.0", "packages": [{
            "registryType": "npm", "identifier": "@ann/files", "version": "1.2.3", "transport": { "type": "stdio" },
            "packageArguments": [{ "type": "named", "name": "--root", "isRequired": true, "description": "The folder it may read" }],
            "environmentVariables": [{ "name": "ANN_TOKEN", "isRequired": true, "isSecret": true, "description": "From ann's page" }, { "name": "MODE", "value": "safe" }],
        }] } },
        { "server": { "name": "org.example/notes-box", "title": "Boxed", "version": "1.0.0", "packages": [{ "registryType": "oci", "identifier": "x" }] } },
        { "server": { "name": "com.notes/mcp", "title": "Notes", "version": "2.0.0", "remotes": [{ "type": "streamable-http", "url": "https://mcp.notes.example/mcp" }] } },
    ] });
    fs::write(all.path().join("list.json"), list.to_string()).unwrap();
    let mut h = open(all.path(), &Keys::default());
    click(&mut h, "Find a server");
    write(&mut h, "Search for a server", "notes");
    click(&mut h, "Search");
    wait(&mut h, "the list", |h| sees(h, "Files of ann"));
    let above = |h: &Window, name: &str| h.query_all_by_label_contains(name).next().unwrap().rect().top();
    assert!(above(&h, "Notes, Server") < above(&h, "Files of ann") && above(&h, "Files of ann") < above(&h, "Boxed"), "the maker's own is first");
    shot(&mut h, "servers-found");
    click(&mut h, "Files of ann, Server");
    assert!(sees(&h, "npx -y @ann/files@1.2.3 --root <root>") && sees(&h, "loaded from registry.npmjs.org") && sees(&h, "ann on GitHub") && sees(&h, "ANN_TOKEN"));
    shot(&mut h, "server-looked-at");
    click(&mut h, "Put it in the form");
    assert!(sees(&h, "The folder it may read") && sees(&h, "MODE=safe"));
    shot(&mut h, "server-form");
    write(&mut h, "Value of key 1", "made-up");
    click(&mut h, "Save");
    assert!(sees(&h, "Put your own value in the place of <root>") && app(&mut h).added.servers.is_empty());
    write(&mut h, "Command", "npx -y @ann/files@1.2.3 --root C:\\x");
    click(&mut h, "Save");
    let server = app(&mut h).added.servers[0].clone();
    assert_eq!((server.name.as_str(), server.command().as_str()), ("notes-files", "npx -y @ann/files@1.2.3 --root C:\\x"));
    assert_eq!((server.plain, server.keys, server.agreed), (vec![("MODE".into(), "safe".into())], vec!["ANN_TOKEN".into()], None), "nothing has run");
    assert!(sees(&h, "Run for the first time"));
}

#[test]
fn a_skill_is_looked_at_before_it_is_added() {
    let all = tempfile::tempdir().unwrap();
    let place = all.path().join("github/ann/pack/zip");
    fs::create_dir_all(&place).unwrap();
    let mut package = zip::ZipWriter::new(fs::File::create(place.join("HEAD")).unwrap());
    for (name, text) in [
        ("pack-HEAD/LICENSE", "MIT License"),
        ("pack-HEAD/skills/tidy/SKILL.md", "---\nname: tidy\ndescription: Tidies tables\nallowed-tools: Bash\n---\nRead the table first."),
        ("pack-HEAD/skills/tidy/run.py", "print()"),
        ("pack-HEAD/.mcp.json", "{\"mcpServers\":{\"tables\":{\"type\":\"http\",\"url\":\"https://tables.example/mcp\"}}}"),
    ] {
        package.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        package.write_all(text.as_bytes()).unwrap();
    }
    package.finish().unwrap();
    let mut h = open(all.path(), &Keys::default());
    click(&mut h, "Skills");
    click(&mut h, "Find skills");
    write(&mut h, "Place at GitHub", "https://gitlab.com/ann/pack");
    click(&mut h, "Look");
    assert!(sees(&h, "Type a place at GitHub"));
    write(&mut h, "Place at GitHub", "ann/pack");
    click(&mut h, "Look");
    wait(&mut h, "the skills", |h| sees(h, "1 skill at ann/pack"));
    shot(&mut h, "skills-found");
    click(&mut h, "tidy, Skill");
    assert!(sees(&h, "Read the table first.") && sees(&h, "does not ask before these tools: Bash") && sees(&h, "run.py") && sees(&h, "MIT License"));
    assert!(app(&mut h).added.skills.is_empty(), "looking adds nothing");
    shot(&mut h, "skill-looked-at");
    click(&mut h, "Add this skill");
    assert_eq!(app(&mut h).added.skills[0].name, "tidy");
    assert!(all.path().join("data/tools/skills/tidy/skills/tidy/run.py").is_file());
    click(&mut h, "tables, Server");
    assert!(sees(&h, "Add a server"));
    click(&mut h, "Cancel");
    assert!(sees(&h, "1 skill at ann/pack"), "back to where it was found");
    click(&mut h, "Back");
    assert!(!all.path().join("data/tools/look").exists(), "nothing stays of what was looked at");
}

fn read(stream: &TcpStream) -> (String, String) {
    let mut from = BufReader::new(stream);
    let (mut head, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap_or(0) <= 2 {
            break;
        }
        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    let _ = from.read_exact(&mut body);
    (head, String::from_utf8_lossy(&body).into_owned())
}

/// A server that wants a sign-in, together with the place where one signs in. Each pass is good until the next one.
fn web() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let start = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (seen, own, at) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)), start.clone());
    let told = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (head, body) = read(&stream);
            let first = head.lines().next().unwrap_or_default().rsplit_once(' ').map_or("", |(w, _)| w).to_owned();
            told.lock().unwrap().push(format!("{head}\n{body}"));
            let mut passes = own.lock().unwrap();
            let (status, said) = match first.as_str() {
                "POST /mcp" if !head.contains(&format!("Authorization: Bearer pass-{passes}")) || *passes == 0 => ("401 Unauthorized", json!({})),
                "POST /mcp" => {
                    let message: Value = serde_json::from_str(&body).unwrap();
                    let result = match message["method"].as_str().unwrap() {
                        "initialize" => json!({ "capabilities": { "tools": {} } }),
                        "tools/list" => json!({ "tools": [{ "name": "say", "inputSchema": { "type": "object" } }] }),
                        _ => json!({}),
                    };
                    ("200 OK", json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }))
                }
                "GET /.well-known/oauth-authorization-server" => ("200 OK", json!({
                    "issuer": at, "authorization_endpoint": format!("{at}/page"), "token_endpoint": format!("{at}/tokens"), "registration_endpoint": format!("{at}/register"), "code_challenge_methods_supported": ["S256"],
                })),
                "POST /register" => ("201 Created", json!({ "client_id": "app" })),
                "POST /tokens" => {
                    *passes += 1;
                    ("200 OK", json!({ "access_token": format!("pass-{passes}"), "token_type": "Bearer", "expires_in": 1, "refresh_token": "x".repeat(3000) }))
                }
                _ => ("404 Not Found", json!({})),
            };
            let said = said.to_string();
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
        }
    });
    (format!("{start}/mcp"), seen)
}

#[test]
fn the_user_signs_in_at_a_server_and_out_again() {
    let all = tempfile::tempdir().unwrap();
    let keys = Keys::default();
    let mut h = open(all.path(), &keys);
    let (url, seen) = web();
    let mut server = Server::new("shop", How::Address(url));
    server.agree();
    let a = app(&mut h);
    a.store.save_server(&mut server).unwrap();
    a.added.servers.push(server.clone());
    h.run_steps(3);
    click(&mut h, "Open shop");
    click(&mut h, "Test");
    wait(&mut h, "the refusal", |h| app(h).added.trouble.contains_key(&server.id));
    assert!(sees(&h, "choose “Sign in”"));
    shot(&mut h, "sign-in");
    click(&mut h, "Sign in");
    wait(&mut h, "the page", |h| app(h).added.signing.as_ref().is_some_and(|s| s.page.is_some()));
    shot(&mut h, "sign-in-waits");
    let page = app(&mut h).added.signing.as_ref().unwrap().page.clone().unwrap();
    let part = |name: &str| page.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap().to_owned();
    let back = part("redirect_uri").replace("%3A", ":").replace("%2F", "/");
    let mut browser = TcpStream::connect(back.trim_start_matches("http://").split('/').next().unwrap()).unwrap();
    write!(browser, "GET /callback?code=1&state={} HTTP/1.1\r\n\r\n", part("state")).unwrap();
    wait(&mut h, "its tools", |h| app(h).added.server(server.id).unwrap().is_ready());
    assert!(sees(&h, "You are signed in") && app(&mut h).added.trouble.is_empty());
    assert!(keys.pass(server.id).unwrap().unwrap().contains("pass-2"), "a pass that ends soon was renewed before it was used");
    assert!(seen.lock().unwrap().iter().any(|s| s.contains("grant_type=refresh_token")));
    for file in fs::read_dir(all.path().join("data")).unwrap().flatten().filter(|f| f.path().is_file()) {
        assert!(!String::from_utf8_lossy(&fs::read(file.path()).unwrap()).contains("pass-2"), "{:?}", file.path());
    }
    shot(&mut h, "signed-in");
    click(&mut h, "Sign out");
    assert!(keys.pass(server.id).unwrap().is_none() && sees(&h, "Only if it asks for one"));
}
