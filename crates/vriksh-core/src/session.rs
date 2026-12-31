//! Runs an agent's program and carries lines between it and its adapter.

use crate::agent::*;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::SystemTime;

/// A running program that can be ended together with everything it started.
pub trait Tree: Send + Sync {
    fn end(&self);
    /// How many programs in it were started after this time and still run. `None` if that is not known.
    fn since(&self, _time: SystemTime) -> Option<usize> {
        None
    }
}

/// Starts programs. On Windows this is `Jobs`, so that nothing outlives its chat.
pub trait Spawner {
    fn spawn(&self, command: &mut Command) -> io::Result<(Child, Box<dyn Tree>)>;
}

#[cfg(windows)]
pub struct Jobs;

#[cfg(windows)]
impl Spawner for Jobs {
    fn spawn(&self, command: &mut Command) -> io::Result<(Child, Box<dyn Tree>)> {
        let (child, job) = vriksh_proc::AgentProcess::spawn(command)?.into_parts();
        Ok((child, Box::new(job)))
    }
}

#[cfg(windows)]
impl Tree for vriksh_proc::Job {
    fn end(&self) {
        // Fails only when the job is already gone.
        let _ = vriksh_proc::Job::end(self);
    }
    fn since(&self, time: SystemTime) -> Option<usize> {
        self.started_after(time).ok()
    }
}

type Shared<A> = Arc<Mutex<A>>;

pub struct Session<A: Adapter + 'static> {
    adapter: Shared<A>,
    lines: Sender<String>,
    tree: Arc<dyn Tree>,
    complaints: Arc<Mutex<VecDeque<String>>>,
}

impl<A: Adapter + 'static> Session<A> {
    /// `tell` is called from another thread. [`Event::Exited`] is always the last event.
    pub fn start(
        mut adapter: A,
        spawner: &dyn Spawner,
        tell: impl Fn(Event) + Send + 'static,
    ) -> io::Result<Self> {
        let mut command = adapter.command();
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, tree) = spawner.spawn(&mut command)?;
        let tree: Arc<dyn Tree> = Arc::from(tree);
        let missing = || io::Error::other("the program has no input or output");
        let mut stdin = child.stdin.take().ok_or_else(missing)?;
        let stdout = child.stdout.take().ok_or_else(missing)?;
        let stderr = child.stderr.take().ok_or_else(missing)?;

        // Writing has its own thread, so a program that is slow to read never freezes the window.
        let (lines, queue) = channel::<String>();
        thread::spawn(move || {
            for line in queue {
                if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let complaints = Arc::new(Mutex::new(VecDeque::new()));
        let kept = complaints.clone();
        let reading = thread::spawn(move || last_lines(stderr, 20, &kept));

        adapter.start();
        let adapter = Arc::new(Mutex::new(adapter));
        flush(&adapter, &lines);
        let session = Self { adapter: adapter.clone(), lines: lines.clone(), tree: tree.clone(), complaints: complaints.clone() };

        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let mut events = lock(&adapter).line(&String::from_utf8_lossy(&line));
                refuse(&adapter, &mut events);
                flush(&adapter, &lines);
                events.into_iter().for_each(&tell);
            }
            drop(lines);
            // Its output has closed, so nothing it left running can be watched any more.
            tree.end();
            let code = child.wait().ok().and_then(|status| status.code());
            let _ = reading.join();
            let stderr = joined(&complaints);
            tell(Event::Exited { code, stderr });
        });
        Ok(session)
    }

    /// Talk to the adapter, then write what it wants to say.
    pub fn with<R>(&self, act: impl FnOnce(&mut A) -> R) -> R {
        let result = act(&mut lock(&self.adapter));
        flush(&self.adapter, &self.lines);
        result
    }

    /// The last lines the program wrote about itself so far.
    pub fn complaints(&self) -> String {
        joined(&self.complaints)
    }

    /// How many programs of its tree were started after this time and still run.
    pub fn since(&self, time: SystemTime) -> Option<usize> {
        self.tree.since(time)
    }

    /// End the program and everything it started, now. [`Event::Exited`] follows.
    pub fn end(&self) {
        self.tree.end();
    }
}

impl<A: Adapter + 'static> Drop for Session<A> {
    fn drop(&mut self) {
        self.end();
    }
}

fn lock<A>(adapter: &Shared<A>) -> std::sync::MutexGuard<'_, A> {
    adapter.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An agent that may only talk hears a no to everything it asks for.
fn refuse<A: Adapter>(adapter: &Shared<A>, events: &mut [Event]) {
    let mut adapter = lock(adapter);
    if !adapter.only_talks() {
        return;
    }
    for event in events {
        if let Event::Ask { id, ask: Ask::Permission { title, .. } } = event {
            adapter.answer(id, &Answer::Deny);
            *event = Event::Warning(format!("Vriksh said no to this agent: {title}. This version of it may only read and talk."));
        }
    }
}

/// Holds the adapter while queueing, so lines from two threads keep their order.
fn flush<A: Adapter>(adapter: &Shared<A>, lines: &Sender<String>) {
    let mut adapter = lock(adapter);
    for mut line in adapter.outgoing() {
        line.push('\n');
        // Fails only when the program has gone, which is told as `Exited`.
        let _ = lines.send(line);
    }
}

fn joined(lines: &Mutex<VecDeque<String>>) -> String {
    let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
    Vec::from(lines.clone()).join("\n")
}

fn last_lines(from: impl Read, keep: usize, last: &Mutex<VecDeque<String>>) {
    let mut reader = BufReader::new(from);
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line), Ok(count) if count > 0) {
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.len() == keep {
            last.pop_front();
        }
        last.push_back(String::from_utf8_lossy(&line).trim_end().to_owned());
        line.clear();
    }
}
