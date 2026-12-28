//! Sends one tiny prompt to Claude Code the way the app does and prints what comes back.
//!
//! ask_once <claude.exe> <empty folder> [model]
//!
//! Shows that redirects are left out, for example with `ANTHROPIC_BASE_URL=http://127.0.0.1:9`.

#[cfg(windows)]
fn main() {
    use vriksh_core::agent::*;
    use vriksh_core::{claude::Claude, session::{Jobs, Session}};
    use std::time::{Duration, Instant};

    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("left out: {:?}", left_out(AgentKind::Claude));
    let launch = Launch {
        program: args[0].clone().into(),
        project: args[1].clone().into(),
        resume: None,
        brief: String::new(),
        settings: Settings { model: Some(args.get(2).cloned().unwrap_or("haiku".into())), effort: None, mode: "default".into() },
        account_home: None,
        keeps_variables: false,
        skills: Vec::new(),
        link: None,
        side: false,
        only_talks: false,
        local: Vec::new(),
    };
    let (tell, events) = std::sync::mpsc::channel();
    let start = Instant::now();
    let session = Session::start(Claude::new(launch), &Jobs, move |event| drop(tell.send(event))).unwrap();
    session.with(|a| a.send(&Prompt { before: String::new(), text: "Reply with only the word ok.".into(), images: Vec::new() }));
    while let Ok(event) = events.recv_timeout(Duration::from_secs(60)) {
        let ended = matches!(event, Event::TurnEnded { .. } | Event::Exited { .. });
        if ended || matches!(event, Event::Text { .. } | Event::Waiting(_) | Event::Using { .. } | Event::SignInNeeded { .. } | Event::Warning(_)) {
            println!("[{:.1}s] {event:?}", start.elapsed().as_secs_f32());
        }
        if ended {
            return;
        }
    }
    println!("no end after 60 s of silence");
}
#[cfg(not(windows))]
fn main() {}
