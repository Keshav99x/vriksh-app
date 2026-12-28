#![cfg(windows)]
//! Free models in the real window code, with stand-ins for OpenCode and for Ollama.

use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vriksh_app::app::settings::Section;
use vriksh_app::app::VrikshApp;
use vriksh_app::{look, programs::Programs};
use vriksh_core::agent::{AgentKind, Event, Model};
use vriksh_core::free::Local;
use vriksh_core::store::Store;

type Window = Harness<'static, Option<VrikshApp>>;
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// Answers like Ollama, and keeps what it was asked.
fn ollama() -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (address, asked) = (format!("http://{}", listener.local_addr().unwrap()), Asked::default());
    let kept = asked.clone();
    std::thread::spawn(move || {
        let mut has = vec!["garden:9b".to_owned(), "talker:1b".to_owned()];
        for mut stream in listener.incoming().map_while(Result::ok) {
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut long) = (String::new(), 0);
            from.read_line(&mut first).unwrap();
            loop {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    long = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; long];
            from.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or_default();
            let way = first.split(' ').nth(1).unwrap().to_owned();
            let answer = match way.as_str() {
                "/api/tags" => json!({ "models": has.iter().map(|name| json!({ "name": name, "size": 6_600_000_000_u64 })).collect::<Vec<_>>() }).to_string(),
                "/api/show" if body["model"] == "talker:1b" => json!({ "capabilities": ["completion"] }).to_string(),
                "/api/show" => json!({ "capabilities": ["completion", "tools"], "model_info": { "a.context_length": 262_144 } }).to_string(),
                "/api/pull" if body["model"] == "nothing" => json!({ "error": "pull model manifest: file does not exist" }).to_string(),
                "/api/pull" => {
                    has.push(body["model"].as_str().unwrap().to_owned());
                    [json!({ "status": "pulling", "total": 1000, "completed": 400 }), json!({ "status": "success" })].map(|line| format!("{line}\n")).concat()
                }
                _ => json!({ "status": "success" }).to_string(),
            };
            kept.lock().unwrap().push((way, body));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
        }
    });
    (address, asked)
}

fn open(folder: &Path, ollama: &str) -> Window {
    let (data, address) = (folder.to_owned(), ollama.to_owned());
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            app.get_or_insert_with(|| {
                let chats = data.join("chats.db");
                let store = Store::open(&chats).unwrap();
                if store.accounts.is_empty() {
                    store.add_first_five().unwrap();
                }
                let fake = Some(env!("CARGO_BIN_EXE_fake-agent").into());
                let programs = Programs { claude: fake.clone(), opencode: fake, data: Some(data.clone()), ollama: address.clone(), ..Programs::default() };
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            })
            .draw(ui);
        },
        None,
    );
    h.run_steps(4);
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Window, label: &str) {
    h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(20);
}

fn wait(h: &mut Window, label: &str) {
    let start = Instant::now();
    while h.query_by_label_contains(label).is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            let there: Vec<String> = h.query_all_by(|node| node.label().or(node.value()).is_some()).filter_map(|node| { let node = node.accesskit_node(); node.label().or(node.value()) }).collect();
            panic!("no {label} in {there:#?}");
        }
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
}

fn shot(h: &mut Window, name: &str) {
    h.run_steps(24);
    if let Ok(place) = std::env::var("SHOTS") {
        h.render().unwrap().save(format!("{place}{name}.png")).unwrap();
    }
}

fn saved(folder: &Path) -> Vec<Local> {
    let store = Store::open(&folder.join("chats.db")).unwrap();
    store.setting("models of this pc").unwrap().map(|text| serde_json::from_str(&text).unwrap()).unwrap_or_default()
}

#[test]
fn a_model_of_this_pc_is_given_to_opencode_and_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let (address, asked) = ollama();
    let mut h = open(folder.path(), &address);
    // Nothing is asked before the page is open.
    assert!(asked.lock().unwrap().is_empty());
    click(&mut h, "Settings");
    click(&mut h, "Free models");
    assert_eq!(app(&mut h).settings, Some(Section::Free));
    wait(&mut h, "garden:9b");
    wait(&mut h, "Ready: 1 free model.");
    h.get_by_label_contains("It cannot use tools");
    shot(&mut h, "free-page");
    h.set_size([1180.0, 2100.0].into());
    shot(&mut h, "free-page-all");
    h.set_size([1180.0, 780.0].into());
    h.run_steps(4);

    click(&mut h, "garden:9b");
    wait(&mut h, "OpenCode can use it, and it keeps 32,000 tokens in mind");
    let made = asked.lock().unwrap().iter().find(|(way, _)| way == "/api/create").unwrap().1.clone();
    assert_eq!((&made["model"], &made["from"], &made["parameters"]["num_ctx"]), (&json!("vriksh-garden:9b"), &json!("garden:9b"), &json!(32_768)));
    assert_eq!(saved(folder.path()), [Local { name: "garden:9b".into(), room: 32_768 }]);

    click(&mut h, "garden:9b");
    let start = Instant::now();
    while !saved(folder.path()).is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
    let gone: Vec<Value> = asked.lock().unwrap().iter().filter(|(way, _)| way == "/api/delete").map(|(_, body)| body["model"].clone()).collect();
    assert_eq!(gone, ["vriksh-garden:9b"], "the model of the user stays");
}

#[test]
fn a_model_is_only_loaded_after_a_click() {
    let folder = tempfile::tempdir().unwrap();
    let (address, asked) = ollama();
    let mut h = open(folder.path(), &address);
    app(&mut h).settings = Some(Section::Look);
    h.run_steps(4);
    click(&mut h, "Free models");
    wait(&mut h, "Get qwen3.5:4b (3.4 GB)");
    assert!(!asked.lock().unwrap().iter().any(|(way, _)| way == "/api/pull"));
    click(&mut h, "Get qwen3.5:4b (3.4 GB)");
    wait(&mut h, "OpenCode can use it");
    assert_eq!(saved(folder.path())[0].name, "qwen3.5:4b");
    assert!(h.query_by_label("Get qwen3.5:4b (3.4 GB)").is_none());
}

#[test]
fn without_ollama_the_page_says_so() {
    let folder = tempfile::tempdir().unwrap();
    // Nobody listens there.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut h = open(folder.path(), &format!("http://127.0.0.1:{port}"));
    click(&mut h, "Settings");
    click(&mut h, "Free models");
    wait(&mut h, "Ollama does not run on this PC.");
    h.get_by_label("Get Ollama");
    shot(&mut h, "free-none");
}

#[test]
fn free_models_have_a_mark_and_long_lists_a_search() {
    let folder = tempfile::tempdir().unwrap();
    let mut h = open(folder.path(), "");
    let named = |id: &str, name: &str| Model { id: id.into(), real: String::new(), name: name.into(), description: String::new(), efforts: Vec::new(), default_effort: None, is_default: false };
    let mut models = vec![named("opencode/big-pickle", "Big Pickle"), named("opencode/claude-opus-5-6", "Opus 5.6"), named("this-pc/vriksh-garden:9b", "garden:9b")];
    let list = |h: &mut Window, models: &[Model]| {
        let a = app(h);
        a.tabs[0].disconnect();
        a.tabs[0].chat.agent = AgentKind::OpenCode;
        a.tabs[0].chat.account = "opencode".into();
        a.tabs[0].apply(&a.store, Event::Models(models.to_vec()));
        h.run_steps(4);
    };
    list(&mut h, &models);
    let start = Instant::now();
    while app(&mut h).tabs[0].free.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "the marks did not come");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
    let tab = &app(&mut h).tabs[0];
    let free: Vec<&str> = tab.choices().filter(|m| tab.is_free(m)).map(|m| m.name.as_str()).collect();
    assert_eq!(free, ["Big Pickle", "garden:9b"]);

    models.extend((0..20).map(|n| named(&format!("shop/plant-{n}"), &format!("Plant {n}"))));
    list(&mut h, &models);
    click(&mut h, "Model");
    click(&mut h, "Models");
    shot(&mut h, "free-list");
    click(&mut h, "Only free ones");
    assert!(h.query_by_label("Plant 3").is_none() && h.query_by_label("Big Pickle").is_some());
    shot(&mut h, "free-only");
    click(&mut h, "Only free ones");
    let field = h.get_by_role(egui::accesskit::Role::TextInput);
    field.click();
    h.run_steps(4);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("plant 13");
    h.run_steps(6);
    assert!(h.query_by_label("Plant 13").is_some() && h.query_by_label("Plant 3").is_none() && h.query_by_label("Big Pickle").is_none());
    click(&mut h, "Plant 13");
    assert_eq!(app(&mut h).tabs[0].chat.model.as_deref(), Some("shop/plant-13"));
}

/// A chat with an OpenCode that has a folder of its own, and what is written there ends a sign-in or an answer.
fn with_opencode(folder: &Path) -> (Window, std::path::PathBuf) {
    let own = {
        let store = Store::open(&folder.join("chats.db")).unwrap();
        store.add_first_five().unwrap();
        store.add_account(AgentKind::OpenCode, true, None, true).unwrap()
    };
    let mut h = open(folder, "");
    click(&mut h, "Agent");
    click(&mut h, "OpenCode");
    click(&mut h, "OpenCode 2");
    until(&mut h, "the first models", |a| a.tabs[0].models.len() == 1);
    (h, folder.join("accounts").join(own.id))
}

fn until(h: &mut Window, what: &str, there: impl Fn(&VrikshApp) -> bool) {
    let start = Instant::now();
    while !there(app(h)) {
        assert!(start.elapsed() < Duration::from_secs(20), "{what} did not come");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
}

fn has_new(a: &VrikshApp) -> bool {
    a.tabs[0].models.iter().any(|m| m.id == "openrouter/garden")
}

#[test]
fn models_of_a_new_key_come_into_the_open_chat() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, own) = with_opencode(folder.path());
    click(&mut h, "Settings");
    click(&mut h, "Agents");
    click(&mut h, "Sign in to OpenCode 2");
    // The user looks at the chat before the key is typed.
    click(&mut h, "Back to chats");
    h.run_steps(10);
    std::fs::write(own.join("finish.txt"), "a key").unwrap();
    until(&mut h, "the new models", has_new);

    // One more key goes the same way.
    app(&mut h).tabs[0].models.clear();
    click(&mut h, "Settings");
    click(&mut h, "Agents");
    shot(&mut h, "providers");
    click(&mut h, "Add a provider to OpenCode 2");
    std::fs::write(own.join("finish.txt"), "one more").unwrap();
    until(&mut h, "the models of the second key", has_new);
    click(&mut h, "Back to chats");
    click(&mut h, "Accounts");
    shot(&mut h, "providers-menu");
    h.get_by_label("Add a provider to OpenCode 2");
}

#[test]
fn a_chat_that_works_gets_the_models_of_a_new_key_after_its_answer() {
    let folder = tempfile::tempdir().unwrap();
    let (mut h, own) = with_opencode(folder.path());
    app(&mut h).tabs[0].draft = "wait".into();
    h.run_steps(3);
    click(&mut h, "Send");
    until(&mut h, "the turn", |a| a.tabs[0].busy);
    click(&mut h, "Settings");
    click(&mut h, "Agents");
    click(&mut h, "Sign in to OpenCode 2");
    std::fs::write(own.join("finish.txt"), "a key").unwrap();
    until(&mut h, "the end of the sign-in", |a| a.known.values().any(|known| known.1 == "1 provider signed in"));
    assert!(app(&mut h).tabs[0].busy, "its work goes on");
    std::fs::write(own.join("go.txt"), "").unwrap();
    until(&mut h, "the new models", has_new);
    assert!(app(&mut h).tabs[0].messages.iter().any(|m| m.text == "done"));
}
