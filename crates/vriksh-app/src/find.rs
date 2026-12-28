//! Keeps a project's document search and code map up to date, and lets agents use them.
//!
//! Both are off until the user turns them on for a project. Everything stays on this PC.

use crate::programs::Programs;
use vriksh_core::link::{Access, Extra, Kind};
use vriksh_core::{everywhere, memory};
use vriksh_core::search::{self, Model, Progress, Summary};
use vriksh_proc::AgentProcess;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Starts this app as a reader of documents, without a window.
pub const READ: &str = "--read-documents";
/// The model and its version. It is kept with each search file, which is made again when it changes.
pub const MODEL: &str = "minishlab/potion-base-8M bf8b0566";
const DOCUMENTS: &str = "search_documents";
const CODE: &str = "code_map";
/// A file that takes longer than this is given up.
const LONGEST_FILE: Duration = Duration::from_secs(180);
const LONGEST_MAP: Duration = Duration::from_secs(600);
const LONGEST_QUESTION: Duration = Duration::from_secs(30);

pub enum News {
    Reading { file: String, done: usize, total: usize },
    Read(Summary),
    Mapping,
    Problem(String),
    Ended,
}

/// How things stand in one project, for the window.
#[derive(Default, Clone)]
pub struct State {
    pub on: bool,
    /// Whether this project was looked at since the app started.
    pub begun: bool,
    pub running: bool,
    /// Something changed while it was running.
    pub again: bool,
    /// What is being done, and how far it is.
    pub doing: Option<(String, f32)>,
    pub summary: Option<Summary>,
    pub problem: Option<String>,
    pub stop: Arc<AtomicBool>,
}

impl State {
    pub fn apply(&mut self, news: News) {
        match news {
            News::Reading { file, done, total } => {
                self.doing = Some((format!("Reading {file} ({} of {total})", done + 1), done as f32 / total.max(1) as f32));
            }
            News::Read(summary) => self.summary = Some(summary),
            News::Mapping => self.doing = Some(("Mapping the code".into(), 1.0)),
            News::Problem(problem) => self.problem = Some(problem),
            News::Ended => {
                self.running = false;
                self.doing = None;
            }
        }
    }
}

/// What the reader process does. Returns its exit code.
pub fn read_documents(project: &Path, model: &Path) -> i32 {
    // Below everything else, so the PC stays quick.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS};
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut out = std::io::stdout();
    let mut tell = |progress: Progress| {
        let _ = writeln!(out, "{}", progress.line()).and_then(|()| out.flush());
    };
    match Model::load(model, MODEL).and_then(|model| search::update(project, &model, &mut tell)) {
        Ok(_) => 0,
        Err(error) => {
            eprintln!("{error}");
            2
        }
    }
}

/// Runs a program to its end. It is ended when it says nothing for too long, or when `stop` is set.
pub(crate) fn run(command: &mut Command, patience: Duration, stop: &AtomicBool, mut line: impl FnMut(&str)) -> Result<String, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut process = AgentProcess::spawn(command).map_err(|error| error.to_string())?;
    let (Some(stdout), Some(mut stderr)) = (process.child.stdout.take(), process.child.stderr.take()) else {
        return Err("It has no output.".into());
    };
    let complaints = std::thread::spawn(move || {
        let mut said = Vec::new();
        let _ = stderr.read_to_end(&mut said);
        String::from_utf8_lossy(&said).into_owned()
    });
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for said in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            if sender.send(String::from_utf8_lossy(&said).trim_end().to_owned()).is_err() {
                break;
            }
        }
    });
    let (mut all, mut heard) = (String::new(), Instant::now());
    loop {
        let next = lines.recv_timeout(Duration::from_millis(200));
        // Also in the middle of its lines: a program that talks all the time never lets the wait run out.
        if !matches!(next, Err(RecvTimeoutError::Disconnected)) && (stop.load(Ordering::Relaxed) || next.is_err() && heard.elapsed() > patience) {
            let _ = process.stop();
            return Err("It took too long.".into());
        }
        match next {
            Ok(said) => {
                heard = Instant::now();
                line(&said);
                all.push_str(&said);
                all.push('\n');
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    let status = process.child.wait().map_err(|error| error.to_string())?;
    let complaints = complaints.join().unwrap_or_default();
    match status.code() {
        Some(0) => Ok(all),
        // Graphify's codes for "more than one fits" and "nothing fits" come with a useful answer.
        Some(3 | 4) => Ok(format!("{all}{complaints}")),
        _ => Err(complaints.lines().last().unwrap_or("It ended early.").to_owned()),
    }
}

/// Graphify for this project: code only, without AI, and without the user's keys or settings.
fn graphify(program: &Path, project: &Path) -> Command {
    // The starter that Python makes holds the full path of its folder, so it stops working when that is moved.
    let python = program.with_file_name("python.exe");
    let mut command = if python.is_file() {
        let mut command = Command::new(python);
        command.args(["-I", "-X", "utf8", "-m", "graphify"]);
        command
    } else {
        Command::new(program)
    };
    command.current_dir(project).env_clear();
    for name in ["SystemRoot", "SystemDrive", "TEMP", "TMP", "PATH", "PATHEXT", "USERPROFILE", "NUMBER_OF_PROCESSORS"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("GRAPHIFY_OUT", map(project))
        .env("GRAPHIFY_BACKEND", "none")
        .env("GRAPHIFY_QUERY_LOG_DISABLE", "1")
        .env("GRAPHIFY_NO_TIPS", "1")
        .env("GRAPHIFY_NO_CTA", "1")
        .env("GRAPHIFY_MAX_WORKERS", "4")
        // No Python code of the project may be picked up by accident.
        .env("PYTHONSAFEPATH", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONUTF8", "1");
    command
}

/// Where the code map is, inside the project.
fn map(project: &Path) -> String {
    format!("{}/graph", memory::folder_name(project))
}

fn has_map(project: &Path) -> bool {
    project.join(map(project)).join("graph.json").is_file()
}

/// Whether Git would take the app's own folder along, and what to do about it.
fn git_risk(project: &Path) -> Option<String> {
    let folder = memory::folder_name(project);
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        command.arg("-C").arg(project).args(args);
        run(&mut command, LONGEST_QUESTION, &AtomicBool::new(false), |_| {})
    };
    let tracked = git(&["ls-files", "--", folder]).ok()?;
    if !tracked.trim().is_empty() {
        return Some(format!("Git already keeps files from {folder}, so they may be pushed. To stop that, run: git rm -r --cached {folder}"));
    }
    let seen = git(&["status", "--porcelain", "--untracked-files=all", "--", folder]).ok()?;
    (!seen.trim().is_empty()).then(|| format!("Git may push the {folder} folder. Add the line {folder}/ to this project's .gitignore file."))
}

/// Reads new and changed files, on a thread of its own.
pub fn update(programs: &Programs, project: PathBuf, stop: Arc<AtomicBool>, tell: impl Fn(News) + Send + 'static) {
    let programs = programs.clone();
    std::thread::spawn(move || {
        if let Err(problem) = update_now(&programs, &project, &stop, &tell) {
            tell(News::Problem(problem));
        }
        tell(News::Ended);
    });
}

fn update_now(programs: &Programs, project: &Path, stop: &AtomicBool, tell: &impl Fn(News)) -> Result<(), String> {
    memory::private_folder(project).map_err(|error| format!("The app's own folder in the project could not be made: {error}"))?;
    let mut problems = Vec::new();
    match (&programs.own, &programs.model) {
        (Some(own), Some(model)) => {
            // A file that ends the reader is skipped after its second try.
            for left in (0..20).rev() {
                let mut command = Command::new(own);
                command.arg(READ).arg(project).arg(model);
                let ended = run(&mut command, LONGEST_FILE, stop, |line| match Progress::from_line(line) {
                    Some(Progress::Reading { file, done, total }) => tell(News::Reading { file, done, total }),
                    Some(Progress::Done(summary)) => tell(News::Read(summary)),
                    None => {}
                });
                match ended {
                    Ok(_) => break,
                    _ if stop.load(Ordering::Relaxed) => return Ok(()),
                    Err(error) if left == 0 => problems.push(format!("The documents could not all be read: {error}")),
                    Err(_) => {}
                }
            }
        }
        _ => problems.push("Documents cannot be searched: the search model is not on this PC. Vriksh gets it for you in Settings, under Extras.".to_owned()),
    }
    match &programs.graphify {
        Some(program) => {
            tell(News::Mapping);
            let mut command = graphify(program, project);
            if has_map(project) {
                command.args(["update", ".", "--force"]);
            } else {
                command.args(["extract", ".", "--code-only"]);
            }
            match run(&mut command, LONGEST_MAP, stop, |_| {}) {
                _ if stop.load(Ordering::Relaxed) => return Ok(()),
                // A project without code has nothing to map.
                Err(error) if error.contains("graph is empty") => {}
                Err(error) => problems.push(format!("The code could not be mapped: {error}")),
                Ok(_) => {}
            }
        }
        None => problems.push("Code cannot be mapped: Graphify is not on this PC. Vriksh gets it for you in Settings, under Extras.".to_owned()),
    }
    problems.extend(git_risk(project));
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// Typing into a page, in plain words.
pub const TYPES: &str = "Type into the page";

/// What an agent does in the browser, and with what.
fn in_browser(first: &str) -> Option<(&'static str, String)> {
    let given = serde_json::from_str::<serde_json::Value>(first).ok()?;
    let word = |name: &str| given[name].as_str().map(str::to_owned).unwrap_or_default();
    Some(match given["do"].as_str()? {
        "open" => ("Open a website", word("url")),
        "read" => ("Read the page", String::new()),
        "click" => ("Click on the page", word("ref")),
        "type" => (TYPES, word("text")),
        "key" => ("Press a key", word("key")),
        "tabs" => ("Look at the open tabs", String::new()),
        "picture" => ("Look at the page", String::new()),
        "wait" => ("Wait for the page", word("text")),
        "download" => ("Download a file", word("url")),
        _ => return None,
    })
}

/// Plain words for a use of these tools. Agents show their own names for them.
pub fn readable(title: String, detail: String) -> (String, String) {
    let said = format!("{title}\n{detail}");
    // Rows saved before the app was renamed have its old name.
    let ours = said.contains("vriksh") || said.contains("combiagent");
    if ours && title.trim_end().ends_with(vriksh_core::browse::TOOL) {
        let (first, rest) = detail.split_once('\n').unwrap_or((&detail, ""));
        if let Some((plain, with)) = in_browser(first) {
            return (plain.into(), format!("{with}\n{rest}").trim().to_owned());
        }
    }
    let plain = match () {
        () if ours && said.contains(DOCUMENTS) && !title.contains("ToolSearch") => "Search the documents",
        () if ours && said.contains(vriksh_core::earlier::EARLIER) && !title.contains("ToolSearch") => "Read earlier messages of this chat",
        () if ours && said.contains(vriksh_core::old_chats::OLD) && !title.contains("ToolSearch") => "Look into the other chats of this project",
        () if ours && said.contains(CODE) && !title.contains("ToolSearch") => "Look at the code map",
        () if ours && said.contains(everywhere::RECALL) && !title.contains("ToolSearch") => "Look into the memory of all projects",
        () => {
            // An added tool, as Claude Code and Codex name it.
            let name = title.strip_prefix("mcp__vriksh__").or(title.strip_prefix("vriksh: ")).filter(|n| !n.starts_with("browser") && *n != vriksh_core::link::TOOL);
            return (name.map_or(title.clone(), |name| format!("Use {name}")), detail);
        }
    };
    // Only the words that were looked for. An error may follow on the next lines.
    let (first, rest) = detail.split_once('\n').unwrap_or((&detail, ""));
    let words = serde_json::from_str::<serde_json::Value>(first).ok();
    let words = words.as_ref().and_then(|v| v.as_object()).and_then(|v| v.values().find_map(|w| w.as_str()));
    (plain.into(), format!("{}\n{rest}", words.unwrap_or(first)).trim_end().to_owned())
}

/// The tools that agents get in a project where search is on.
pub fn tools(programs: &Programs) -> Vec<Extra> {
    let (folder, data) = (programs.model.clone(), programs.data.clone());
    let model: Mutex<Option<Arc<Model>>> = Mutex::new(None);
    let documents = move |access: &Access, said: &serde_json::Value| {
        let project = access.project.as_path();
        // Some agents write "query" without looking at what the tool takes.
        let question = said["question"].as_str().or(said["query"].as_str()).map(str::trim).filter(|q| !q.is_empty()).ok_or("Say what to look for, as \"question\".")?;
        // The user may have got it since the start.
        let folder = folder.clone().or_else(|| crate::extras::model(data.as_ref()?)).ok_or("Document search is not installed. Open the files instead.")?;
        let model = {
            let mut kept = model.lock().unwrap_or_else(PoisonError::into_inner);
            match &*kept {
                Some(model) => model.clone(),
                None => kept.insert(Arc::new(Model::load(&folder, MODEL)?)).clone(),
            }
        };
        search::find(project, &model, question, 6)
    };
    let (program, data) = (programs.graphify.clone(), programs.data.clone());
    let code = move |access: &Access, said: &serde_json::Value| {
        let project = access.project.as_path();
        // A leading dash would be taken for an option.
        let word = |key: &str| said[key].as_str().map(|w| w.trim().trim_start_matches('-').trim_start().to_owned()).filter(|w| !w.is_empty());
        let program = program.clone().or_else(|| crate::extras::graphify(data.as_ref()?)).ok_or("The code map is not installed. Search the files instead.")?;
        if !has_map(project) {
            return Err("There is no code map of this project yet. Search the files instead.".to_owned());
        }
        let mut command = graphify(&program, project);
        match (word("name"), word("question").or(word("query"))) {
            (Some(name), _) => command.args(["explain", &name]),
            (None, Some(question)) => command.args(["query", &question, "--budget", "1500"]),
            (None, None) => return Err("Give a \"name\" from the code or a \"question\".".into()),
        };
        run(&mut command, LONGEST_QUESTION, &AtomicBool::new(false), |_| {}).map(|said| said.trim().chars().take(20_000).collect())
    };
    vec![
        Extra {
            name: DOCUMENTS,
            description: "Finds passages in this project's PDFs and long text files, by meaning and by word, each with its file \
                and page or line. Use it before opening long documents. It runs on this PC and uses no limits.",
            takes: &[("question", "What to look for, in plain words. Use the words the documents would use.")],
            kind: Kind::Project,
            only_if: None,
            run: Box::new(documents),
        },
        Extra {
            name: CODE,
            description: "Shows how this project's code hangs together: where something is defined, what it calls and what calls \
                it, with file and line. Use it to find your way before reading many files. It is updated after each \
                task, so code you changed just now may be missing. It runs on this PC and uses no limits.",
            takes: &[
                ("name", "A function, type or file, to see what it is connected to"),
                ("question", "Or a question, such as: what saves the chats?"),
            ],
            kind: Kind::Project,
            only_if: None,
            run: Box::new(code),
        },
    ]
}
