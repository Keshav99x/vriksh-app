use vriksh_core::agent::*;
use vriksh_core::session::{Session, Spawner, Tree};
use vriksh_core::{claude::Claude, codex::Codex, grok::Grok, opencode::OpenCode};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TURN: Duration = Duration::from_secs(25);

/// Starts programs like the app does, and keeps their job so the test can count what is left.
#[derive(Default)]
struct Watched(Mutex<Option<Arc<vriksh_proc::Job>>>);
struct Shared(Arc<vriksh_proc::Job>);
impl Tree for Shared {
    fn end(&self) {
        let _ = self.0.end();
    }
}
impl Spawner for Watched {
    fn spawn(&self, command: &mut Command) -> io::Result<(Child, Box<dyn Tree>)> {
        let (child, job) = vriksh_proc::AgentProcess::spawn(command)?.into_parts();
        let job = Arc::new(job);
        *self.0.lock().unwrap() = Some(job.clone());
        Ok((child, Box::new(Shared(job))))
    }
}

struct Turn {
    text: String,
    pieces: usize,
    asked: usize,
    outcome: Option<Outcome>,
    trouble: String,
    /// How many `ping` commands ran just before the stop.
    pings: usize,
}

struct Live<A: Adapter + 'static> {
    session: Session<A>,
    events: Receiver<Event>,
    job: Arc<vriksh_proc::Job>,
    conversation: Option<String>,
    models: usize,
    skills: usize,
}

impl<A: Adapter + 'static> Live<A> {
    fn open(adapter: A) -> io::Result<Self> {
        let watched = Watched::default();
        let (tell, events) = channel();
        let session = Session::start(adapter, &watched, move |event| {
            let _ = tell.send(event);
        })?;
        let job = watched.0.lock().unwrap().take().unwrap();
        Ok(Self { session, events, job, conversation: None, models: 0, skills: 0 })
    }

    /// One prompt. Every permission question is answered yes. With `stop`, the turn is stopped as
    /// soon as an approved command is running.
    fn turn(&mut self, text: &str, images: Vec<PathBuf>, stop: bool) -> Turn {
        self.session.with(|a| a.send(&Prompt { before: String::new(), text: text.into(), images }));
        let mut turn = Turn { text: String::new(), pieces: 0, asked: 0, outcome: None, trouble: String::new(), pings: 0 };
        let end = Instant::now() + TURN;
        let mut stop_at = None;
        while turn.outcome.is_none() {
            let now = Instant::now();
            if now >= end {
                turn.trouble.push_str(" no end within the time limit");
                break;
            }
            if stop_at.is_some_and(|at| now >= at) {
                turn.pings = pings();
                println!("  while it ran: {} processes, {} ping", self.job.active().unwrap_or(0), turn.pings);
                self.session.with(|a| a.stop());
                stop_at = None;
            }
            let event = match self.events.recv_timeout(Duration::from_millis(100)) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match event {
                Event::Text { delta, .. } => {
                    turn.pieces += 1;
                    turn.text.push_str(&delta);
                }
                Event::Message { text, .. } if turn.text.is_empty() => turn.text = text,
                Event::Ask { id, ask } => {
                    turn.asked += 1;
                    if let Ask::Permission { title, detail, .. } = &ask {
                        println!("  asked: {title}: {}", first_line(detail, 110));
                    }
                    self.session.with(|a| a.answer(&id, &Answer::Allow));
                    if stop {
                        stop_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                }
                Event::Tool { title, detail, status, .. } => {
                    println!("  tool {status:?}: {title}: {}", first_line(&detail.replace('\n', " "), 200));
                    // Some modes run it without asking.
                    if stop && status == ToolStatus::Running && turn.asked == 0 && stop_at.is_none() {
                        stop_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                }
                Event::Conversation { id } => self.conversation = Some(id),
                Event::Models(models) => self.models = models.len(),
                Event::Skills(skills) => self.skills = skills.len(),
                Event::TurnEnded { outcome, message } => {
                    turn.outcome = Some(outcome);
                    turn.trouble.push_str(&message);
                }
                Event::Warning(m) | Event::SignInNeeded { message: m } | Event::LimitReached { message: m, .. } => {
                    println!("  said: {}", first_line(&m, 160));
                }
                Event::Exited { code, stderr } => {
                    turn.trouble.push_str(&format!("the program ended ({code:?}) {}", first_line(&stderr, 160)));
                    break;
                }
                _ => {}
            }
        }
        turn
    }
}

/// `ping` commands on the whole PC, so one that escaped its job is seen too.
fn pings() -> usize {
    let listed = Command::new("tasklist").args(["/NH", "/FI", "IMAGENAME eq PING.EXE"]).output();
    listed.map_or(0, |o| String::from_utf8_lossy(&o.stdout).to_uppercase().matches("PING.EXE").count())
}

fn check(failed: &mut u32, name: &str, ok: bool, detail: &str) {
    println!("{} {name}{}{}", if ok { "PASS" } else { "FAIL" }, if detail.is_empty() { "" } else { ": " }, first_line(detail, 180));
    *failed += u32::from(!ok);
}

fn all<A: Adapter + 'static>(launch: Launch, make: impl Fn(Launch) -> A) -> io::Result<u32> {
    let mut failed = 0;
    let project = launch.project.clone();
    let picture = project.join("pic.png");
    std::fs::write(&picture, RED_PNG)?;
    let made = project.join("made.txt");
    let started = Instant::now();

    let mut live = Live::open(make(launch.clone()))?;
    let t = live.turn("Reply with only the colour of this picture, one word.", vec![picture], false);
    check(&mut failed, "streamed reply", t.outcome == Some(Outcome::Finished) && t.pieces > 0, &format!("{} pieces {}", t.pieces, t.trouble));
    check(&mut failed, "picture by path", t.text.to_lowercase().contains("red"), &t.text);
    println!("  models listed: {}, skills visible: {}", live.models, live.skills);
    if t.outcome != Some(Outcome::Finished) {
        println!("Stopping here, the rest needs a working reply.");
        return Ok(failed);
    }

    let t = live.turn("Run one shell command that creates the file made.txt containing hi in the current folder. Then reply: done", vec![], false);
    check(&mut failed, "approval asked", t.asked > 0, &format!("{} times; reply: {}", t.asked, t.text.replace('\n', " ")));
    check(&mut failed, "approved step ran", made.exists() && t.outcome == Some(Outcome::Finished), &t.trouble);

    let pings_before = pings();
    let t = live.turn("Run this shell command and wait for it to end: ping -n 40 127.0.0.1", vec![], true);
    check(&mut failed, "stop ends the turn", t.outcome == Some(Outcome::Stopped), &format!("{:?} {}", t.outcome, t.trouble));
    check(&mut failed, "the command was running", t.pings > pings_before, "");
    let settle = Instant::now() + Duration::from_secs(5);
    while pings() > pings_before && Instant::now() < settle {
        std::thread::sleep(Duration::from_millis(200));
    }
    check(&mut failed, "stop ends the command", pings() <= pings_before, "");

    let conversation = live.conversation.clone();
    let job = live.job.clone();
    drop(live);
    std::thread::sleep(Duration::from_millis(500));
    check(&mut failed, "closing leaves no process", job.active()? == 0, "");

    check(&mut failed, "conversation id kept", conversation.is_some(), "");
    let mut again = Live::open(make(Launch { resume: conversation, ..launch }))?;
    let t = again.turn("What colour was the picture? One word.", vec![], false);
    check(&mut failed, "resume remembers", t.text.to_lowercase().contains("red"), &format!("{} {}", t.text, t.trouble));
    println!("{failed} failed, {:.0} s", started.elapsed().as_secs_f32());
    Ok(failed)
}

pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(kind), Some(program), Some(project)) = (args.first(), args.get(1), args.get(2)) else {
        eprintln!("vriksh-probe <claude|codex|opencode|grok> <program> <empty folder> [model] [effort] [codex setting] [mode]");
        return 2;
    };
    // When a Claude Code session runs this test, its own connection must not be used by the agent.
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_uppercase();
        if name.starts_with("CLAUDE") || name.starts_with("ANTHROPIC") {
            std::env::remove_var(&key);
        }
    }
    let given = |n: usize| args.get(n).filter(|v| !v.is_empty() && *v != "-").cloned();
    let mode = match kind.as_str() {
        "claude" => "default",
        // Codex makes files in the project without asking in its Ask mode.
        "codex" => "read-only",
        _ => "ask",
    };
    let launch = Launch {
        program: program.into(),
        project: Path::new(project).to_owned(),
        resume: None,
        brief: String::new(),
        settings: Settings { model: given(3), effort: given(4), mode: given(6).unwrap_or_else(|| mode.into()) },
        account_home: None,
        keeps_variables: false,
        skills: Vec::new(),
        link: None,
        side: false,
        only_talks: false,
        local: Vec::new(),
    };
    let result = match kind.as_str() {
        "claude" => all(launch, Claude::new),
        "codex" => all(launch, |l| match given(5) {
            Some(setting) => Codex::new(l).config(&setting),
            None => Codex::new(l),
        }),
        "opencode" => all(launch, OpenCode::new),
        "grok" => all(launch, Grok::new),
        _ => Err(io::Error::other("unknown agent")),
    };
    match result {
        Ok(failed) => i32::from(failed > 0),
        Err(error) => {
            println!("FAIL {error}");
            1
        }
    }
}

const RED_PNG: &[u8] = include_bytes!("red.png");
