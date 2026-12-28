//! Runs small fake agents, written as shell scripts, so these tests need a Unix system.
#![cfg(unix)]

use vriksh_core::agent::*;
use vriksh_core::codex::Codex;
use vriksh_core::opencode::OpenCode;
use vriksh_core::session::{Session, Spawner, Tree};
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

struct Groups;
struct Group(u32);

impl Spawner for Groups {
    fn spawn(&self, command: &mut Command) -> io::Result<(Child, Box<dyn Tree>)> {
        let child = command.process_group(0).spawn()?;
        let group = Group(child.id());
        Ok((child, Box::new(group)))
    }
}

impl Tree for Group {
    fn end(&self) {
        let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", self.0)]).output();
    }
}

struct Fake {
    script: &'static str,
    out: Vec<String>,
}

impl Adapter for Fake {
    fn command(&self) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", self.script]);
        command
    }
    fn start(&mut self) {
        self.out.push("hello".into());
    }
    fn line(&mut self, line: &str) -> Vec<Event> {
        vec![Event::Warning(line.trim().to_owned())]
    }
    fn send(&mut self, prompt: &Prompt) {
        self.out.push(prompt.text.clone());
    }
    fn change(&mut self, _: &Settings) -> bool {
        true
    }
    fn answer(&mut self, _: &str, _: &Answer) {}
    fn stop(&mut self) {}
    fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }
}

fn run<A: Adapter + 'static>(agent: A) -> (Session<A>, Receiver<Event>) {
    let (tell, events) = channel();
    let session = Session::start(agent, &Groups, move |event| {
        let _ = tell.send(event);
    });
    (session.unwrap(), events)
}

fn next(events: &Receiver<Event>) -> Event {
    events.recv_timeout(Duration::from_secs(10)).expect("the agent went quiet")
}

#[test]
fn carries_lines_both_ways_and_tells_how_it_ended() {
    let script = "read a; echo \"got $a\"; read b; echo \"got $b\"; echo oops >&2; exit 3";
    let (session, events) = run(Fake { script, out: Vec::new() });
    assert_eq!(next(&events), Event::Warning("got hello".into()));
    session.with(|agent| agent.send(&Prompt { before: String::new(), text: "more".into(), images: Vec::new() }));
    assert_eq!(next(&events), Event::Warning("got more".into()));
    assert_eq!(next(&events), Event::Exited { code: Some(3), stderr: "oops".into() });
}

#[test]
fn closing_a_chat_ends_what_its_agent_started() {
    let (session, events) = run(Fake { script: "sleep 60 & echo $!; wait", out: Vec::new() });
    let Event::Warning(helper) = next(&events) else { panic!() };
    drop(session);
    assert!(matches!(next(&events), Event::Exited { code: None, .. }));
    let alive = || {
        // A process that has ended but was not collected yet is a zombie, state Z.
        let state = std::fs::read_to_string(format!("/proc/{helper}/stat")).unwrap_or_default();
        !state.is_empty() && !state.contains(") Z")
    };
    for _ in 0..50 {
        if !alive() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the helper is still running");
}

/// Needs no sign-in and uses no limits: `CODEX=/path/to/codex cargo test -- --ignored`.
#[test]
#[ignore = "needs a real Codex"]
fn the_real_codex_answers() {
    let home = tempfile::Builder::new().tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let codex = Codex::new(Launch {
        program: std::env::var_os("CODEX").expect("set CODEX to the program's path").into(),
        project: home.path().into(),
        settings: Settings { mode: "ask".into(), ..Settings::default() },
        account_home: Some(home.path().into()),
        ..Launch::default()
    });
    let (_session, events) = run(codex);
    let (mut account, mut models, mut conversation, mut skills) = (false, false, false, false);
    while !(account && models && conversation && skills) {
        match events.recv_timeout(Duration::from_secs(30)).expect("Codex went quiet") {
            Event::Account { signed_in, .. } => account = !signed_in,
            Event::Models(list) => models = list.iter().any(|model| !model.efforts.is_empty()),
            Event::Conversation { .. } => conversation = true,
            Event::Skills(_) => skills = true,
            Event::Exited { stderr, .. } => panic!("{stderr}"),
            _ => {}
        }
    }
}

/// Needs `OPENCODE` set to the program, already set up with a model that answers.
#[test]
#[ignore = "needs a real OpenCode and a model"]
fn the_real_opencode_asks_before_a_command() {
    let project = tempfile::tempdir().unwrap();
    let (session, events) = run(OpenCode::new(Launch {
        program: std::env::var_os("OPENCODE").expect("set OPENCODE to the program's path").into(),
        project: project.path().into(),
        settings: Settings { mode: "ask".into(), ..Settings::default() },
        account_home: None,
        ..Launch::default()
    }));
    let text = "RUN the command: echo hi".to_owned();
    session.with(|agent| agent.send(&Prompt { before: String::new(), text, images: Vec::new() }));
    let (mut asked, mut ran, mut reply) = (false, false, String::new());
    loop {
        match events.recv_timeout(Duration::from_secs(40)).expect("OpenCode went quiet") {
            Event::Ask { id, ask: Ask::Permission { detail, .. } } => {
                assert!(detail.contains("echo hi") && !ran);
                asked = true;
                session.with(|agent| agent.answer(&id, &Answer::Allow));
            }
            Event::Tool { status: ToolStatus::Done, .. } => ran = true,
            Event::Text { delta, .. } => reply.push_str(&delta),
            Event::TurnEnded { outcome, message } => {
                assert_eq!(outcome, Outcome::Finished, "{message}");
                break;
            }
            Event::Exited { stderr, .. } => panic!("{stderr}"),
            _ => {}
        }
    }
    assert!(asked && ran && !reply.is_empty());
}

/// Asks for a permission, and says what it was answered.
struct Asks(Fake);

impl Adapter for Asks {
    fn command(&self) -> Command {
        self.0.command()
    }
    fn start(&mut self) {}
    fn line(&mut self, line: &str) -> Vec<Event> {
        match line.trim() {
            "ask" => vec![Event::Ask { id: "1".into(), ask: Ask::Permission { title: "Write a file".into(), detail: String::new(), reason: String::new(), can_remember: false } }],
            other => vec![Event::Warning(other.to_owned())],
        }
    }
    fn send(&mut self, _: &Prompt) {}
    fn change(&mut self, _: &Settings) -> bool {
        true
    }
    fn answer(&mut self, _: &str, answer: &Answer) {
        self.0.out.push(format!("{answer:?}"));
    }
    fn stop(&mut self) {}
    fn only_talks(&self) -> bool {
        true
    }
    fn outgoing(&mut self) -> Vec<String> {
        self.0.outgoing()
    }
}

#[test]
fn an_agent_that_may_only_talk_hears_a_no_before_anybody_is_asked() {
    let (_session, events) = run(Asks(Fake { script: "echo ask; read a; echo \"got $a\"", out: Vec::new() }));
    assert!(matches!(next(&events), Event::Warning(text) if text.contains("said no to this agent: Write a file")));
    assert_eq!(next(&events), Event::Warning("got Deny".into()));
}
