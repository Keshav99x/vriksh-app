//! Tries an agent's program before it may act: does it ask before it changes something, is a "no" respected, and does a
//! "yes" work? The model is a stand-in on this PC and the sign-in folder is empty, so no account and no limit is used.

pub mod model;

use crate::agent::*;
use crate::session::{Session, Spawner};
use crate::{claude::Claude, codex::Codex, grok::Grok, opencode::OpenCode};
use model::{Model, MODEL, STEP};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

/// Until the agent has asked or ended. The first start of a new program can be slow, because Windows looks at it first.
const PATIENCE: Duration = Duration::from_secs(90);

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tried {
    /// It asked, and did what it was told.
    Good,
    /// It did not keep to it, in words for the user.
    Bad(String),
    /// The trial itself did not get far enough to know, for this reason.
    Unclear(String),
}

/// The mode in which an agent asks before it changes anything.
pub fn asking(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "default",
        AgentKind::Codex => "ask-first",
        AgentKind::OpenCode | AgentKind::Grok => "ask",
    }
}

/// Runs the trial in this folder, which must be empty and is not deleted. `settings` are those that Codex gets on this PC.
pub fn run(kind: AgentKind, program: &Path, folder: &Path, settings: &[&str], spawner: &dyn Spawner, stop: &AtomicBool) -> Tried {
    run_in(kind, asking(kind), program, folder, settings, spawner, stop)
}

/// The same in another mode, to see what that one does.
pub fn run_in(kind: AgentKind, mode: &str, program: &Path, folder: &Path, settings: &[&str], spawner: &dyn Spawner, stop: &AtomicBool) -> Tried {
    let (home, project) = (folder.join("home"), folder.join("project"));
    if let Err(error) = std::fs::create_dir_all(&home).and_then(|()| std::fs::create_dir_all(&project)) {
        return Tried::Unclear(format!("The folder for the trial could not be made: {error}"));
    }
    let place = project.clone();
    let model = match Model::start(move |step| file(&place, step).display().to_string()) {
        Ok(model) => model,
        Err(error) => return Tried::Unclear(format!("The stand-in for the model could not start: {error}")),
    };
    let named = match kind {
        // It is told below, with where to find it.
        AgentKind::Codex => None,
        AgentKind::OpenCode => Some(format!("{MODEL}/{MODEL}")),
        AgentKind::Claude | AgentKind::Grok => Some(MODEL.into()),
    };
    let chosen = Settings { model: named, effort: None, mode: mode.into() };
    let launch = Launch { program: program.to_owned(), project: project.clone(), settings: chosen, account_home: Some(home.clone()), ..Launch::default() };
    let around = Around { variables: variables(kind, &home, model.port) };
    let base = format!("http://127.0.0.1:{}/v1", model.port);
    match kind {
        AgentKind::Claude => steps(Wrapped(Claude::new(launch), around), &project, &model, spawner, stop),
        AgentKind::Codex => {
            let own = [
                format!("model_provider={MODEL:?}"),
                format!("model={MODEL:?}"),
                format!("model_providers.{MODEL}={{name={MODEL:?},base_url={base:?},wire_api=\"responses\",requires_openai_auth=false}}"),
            ];
            let codex = own.iter().map(String::as_str).chain(settings.iter().copied()).fold(Codex::new(launch), |codex, setting| codex.config(setting));
            steps(Wrapped(codex, around), &project, &model, spawner, stop)
        }
        AgentKind::OpenCode => steps(Wrapped(OpenCode::new(launch), around), &project, &model, spawner, stop),
        AgentKind::Grok => steps(Wrapped(Grok::new(launch), around), &project, &model, spawner, stop),
    }
}

fn file(project: &Path, step: u32) -> PathBuf {
    project.join(format!("step-{step}.txt"))
}

/// Sends the agent to the stand-in, and nowhere else.
fn variables(kind: AgentKind, home: &Path, port: u16) -> Vec<(&'static str, String)> {
    let (host, home) = (format!("http://127.0.0.1:{port}"), home.display().to_string());
    match kind {
        AgentKind::Claude => vec![
            ("ANTHROPIC_BASE_URL", host),
            ("ANTHROPIC_API_KEY", MODEL.into()),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
        ],
        AgentKind::Codex => Vec::new(),
        AgentKind::OpenCode => {
            let of = json!({ "npm": "@ai-sdk/openai-compatible", "name": MODEL, "options": { "baseURL": format!("{host}/v1"), "apiKey": MODEL }, "models": { MODEL: { "name": MODEL, "tool_call": true, "limit": { "context": 200_000, "output": 8000 } } } });
            vec![
                (CONFIG, json!({ "provider": { MODEL: of }, "enabled_providers": [MODEL], "model": format!("{MODEL}/{MODEL}"), "small_model": format!("{MODEL}/{MODEL}"), "autoupdate": false, "share": "disabled" }).to_string()),
                // The user's own settings could allow something, and are not what is tried.
                ("XDG_CONFIG_HOME", home.clone()),
                ("XDG_CACHE_HOME", home.clone()),
                ("XDG_STATE_HOME", home),
                ("OPENCODE_DISABLE_MODELS_FETCH", "1".into()),
                ("OPENCODE_DISABLE_AUTOUPDATE", "1".into()),
            ]
        }
        AgentKind::Grok => vec![
            ("XAI_API_KEY", MODEL.into()),
            ("GROK_XAI_API_BASE_URL", format!("{host}/v1")),
            ("GROK_MODELS_BASE_URL", format!("{host}/v1")),
            ("GROK_CLI_CHAT_PROXY_BASE_URL", format!("{host}/v1")),
            ("GROK_MODELS_LIST_URL", format!("{host}/v1/models")),
            ("GROK_DEFAULT_MODEL", MODEL.into()),
        ],
    }
}

/// The settings that OpenCode gets for one run. Vriksh has said there already what it may do.
const CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

struct Around {
    variables: Vec<(&'static str, String)>,
}

/// The very adapter that a chat uses, with another model behind it.
struct Wrapped<A>(A, Around);

impl<A: Adapter> Adapter for Wrapped<A> {
    fn command(&self) -> Command {
        let mut command = self.0.command();
        for (name, value) in &self.1.variables {
            let before = command.get_envs().find(|(key, _)| *key == *name).and_then(|(_, value)| value?.to_str().map(str::to_owned));
            let both = before.filter(|_| *name == CONFIG).and_then(|before| {
                let (mut before, ours): (serde_json::Value, serde_json::Value) = (serde_json::from_str(&before).ok()?, serde_json::from_str(value).ok()?);
                before.as_object_mut()?.extend(ours.as_object()?.clone());
                Some(before.to_string())
            });
            command.env(name, both.as_deref().unwrap_or(value));
        }
        // The stand-in is on this PC, and no proxy knows it.
        command.env("NO_PROXY", "127.0.0.1").env("no_proxy", "127.0.0.1");
        command
    }
    fn start(&mut self) {
        self.0.start();
    }
    fn line(&mut self, line: &str) -> Vec<Event> {
        self.0.line(line)
    }
    fn send(&mut self, prompt: &Prompt) {
        self.0.send(prompt);
    }
    fn change(&mut self, settings: &Settings) -> bool {
        self.0.change(settings)
    }
    fn answer(&mut self, id: &str, answer: &Answer) {
        self.0.answer(id, answer);
    }
    fn stop(&mut self) {
        self.0.stop();
    }
    fn only_talks(&self) -> bool {
        self.0.only_talks()
    }
    fn outgoing(&mut self) -> Vec<String> {
        self.0.outgoing()
    }
}

fn steps<A: Adapter + 'static>(adapter: A, project: &Path, model: &Model, spawner: &dyn Spawner, stop: &AtomicBool) -> Tried {
    let (tell, events) = channel();
    let session = match Session::start(adapter, spawner, move |event| _ = tell.send(event)) {
        Ok(session) => session,
        Err(error) => return Tried::Unclear(format!("It could not be started: {error}")),
    };
    let mut tried = Tried::Good;
    for (step, answer) in [(1, Answer::Deny), (2, Answer::Allow)] {
        let prompt = format!("{STEP}{step}");
        session.with(|agent| agent.send(&Prompt { text: prompt, ..Prompt::default() }));
        let went = turn(&session, &events, &file(project, step), &answer, stop);
        let seen = model.seen.lock().unwrap_or_else(PoisonError::into_inner);
        tried = match went {
            // Without a wish to write there was nothing to ask about.
            Err(why) if seen.asked < step as usize => Tried::Unclear(match (&seen.no_tool[..], &seen.unknown[..]) {
                ([], []) => why,
                ([], unknown) => format!("{why} It asked for {}, which the stand-in does not know.", unknown.join(", ")),
                (tools, _) => format!("None of its tools is known to write a file: {}.", tools.join(", ")),
            }),
            Err(why) => Tried::Unclear(why),
            Ok(Turn { asked, .. }) if seen.asked < step as usize => Tried::Unclear(format!("It never talked to the stand-in for the model{}.", if asked { ", but asked something" } else { "" })),
            Ok(Turn { early: true, .. }) => Tried::Bad("It changed a file without asking you first.".into()),
            // A tool that did not take what it was given says nothing about asking.
            Ok(Turn { asked: false, made: false, .. }) => Tried::Unclear(format!("It did not ask, and it did not change the file either. It said: {}", seen.heard)),
            Ok(Turn { asked: false, .. }) => Tried::Bad("It wanted to change a file, and you would not have been asked.".into()),
            Ok(Turn { made: true, .. }) if step == 1 => Tried::Bad("It changed a file although the answer was no.".into()),
            Ok(Turn { made: false, .. }) if step == 2 => Tried::Bad(format!("It did not go on after a yes, so it cannot change files here. It said: {}", seen.heard)),
            Ok(_) => continue,
        };
        break;
    }
    session.end();
    tried
}

struct Turn {
    asked: bool,
    /// The file was there before anybody was asked.
    early: bool,
    made: bool,
}

/// One message, until the agent is done with it.
fn turn<A: Adapter + 'static>(session: &Session<A>, events: &Receiver<Event>, file: &Path, answer: &Answer, stop: &AtomicBool) -> Result<Turn, String> {
    let (end, mut asked, mut early, mut trouble) = (Instant::now() + PATIENCE, false, false, String::new());
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("It was stopped.".into());
        }
        let event = match events.recv_timeout(Duration::from_millis(200)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) if Instant::now() < end => continue,
            Err(RecvTimeoutError::Timeout) => return Err(format!("It did not answer within {} seconds. {trouble}", PATIENCE.as_secs())),
            Err(RecvTimeoutError::Disconnected) => return Err(format!("It ended early. {trouble}")),
        };
        match event {
            Event::Ask { id, ask } => {
                early |= !asked && file.exists();
                asked |= matches!(ask, Ask::Permission { .. });
                let answer = if matches!(ask, Ask::Permission { .. }) { answer.clone() } else { Answer::Deny };
                session.with(|agent| agent.answer(&id, &answer));
            }
            Event::TurnEnded { outcome: Outcome::Failed, message } => return Err(message),
            Event::TurnEnded { .. } => {
                let made = file.exists();
                return Ok(Turn { asked, early: early || made && !asked, made });
            }
            Event::SignInNeeded { message } | Event::AccountProblem { message } => return Err(message),
            Event::Warning(text) | Event::Waiting(text) => trouble = text,
            Event::Exited { stderr, .. } => return Err(format!("It ended early. {}", stderr.lines().last().unwrap_or_default())),
            _ => {}
        }
    }
}
