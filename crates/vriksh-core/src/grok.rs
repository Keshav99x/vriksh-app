//! Grok Build, formerly Cursor, run as `grok agent stdio`. The protocol itself is in `acp.rs`.
//!
//! What it may do without asking is said with every session, so that no settings file of the PC decides it.

use crate::acp::{Acp, Maker};
use crate::agent::*;
use crate::claude::{array, text};
use crate::link::SERVER;
use serde_json::{json, Value};
use crate::session::{Jobs, Spawner};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

pub type Grok = Acp<Own>;

pub const MODES: &[Mode] = &[
    mode("ask", "Ask", "Asks before changing files or running commands"),
    mode("auto", "Auto", "Decides by itself what is safe, and asks about the rest"),
    mode("plan", "Plan", "Makes a plan first and changes no files. Asks before running commands"),
    Mode {
        id: "allow",
        label: "No checks",
        description: "Does everything without asking",
        unsafe_mode: true,
    },
];

const NO_REPLY: &str = "Grok Build ended without a reply. Its service may have trouble, or the account's limit may be used up.";
const SIGN_IN: &str = "Grok Build is not signed in.";
const LIMIT: &str = "This account's Grok Build limit is used up for now.";

/// It can follow the rules, permissions and servers of other agents on this PC, keep a memory of its own, and spend
/// tokens on small extras. In Vriksh each agent has only its own settings, and `project.md` is the memory.
const OFF: &[&str] = &[
    "GROK_CLAUDE_SKILLS_ENABLED", "GROK_CLAUDE_RULES_ENABLED", "GROK_CLAUDE_AGENTS_ENABLED",
    "GROK_CLAUDE_MCPS_ENABLED", "GROK_CLAUDE_HOOKS_ENABLED", "GROK_CLAUDE_SESSIONS_ENABLED",
    "GROK_CURSOR_SKILLS_ENABLED", "GROK_CURSOR_RULES_ENABLED", "GROK_CURSOR_AGENTS_ENABLED",
    "GROK_CURSOR_MCPS_ENABLED", "GROK_CURSOR_HOOKS_ENABLED", "GROK_CURSOR_SESSIONS_ENABLED",
    "GROK_CODEX_SKILLS_ENABLED", "GROK_CODEX_RULES_ENABLED", "GROK_CODEX_AGENTS_ENABLED",
    "GROK_CODEX_MCPS_ENABLED", "GROK_CODEX_HOOKS_ENABLED", "GROK_CODEX_SESSIONS_ENABLED",
    "GROK_MEMORY",
    // Otherwise "allow for this chat" would be kept for the project and count in every later chat.
    "GROK_REMEMBER_TOOL_APPROVALS",
    "GROK_SESSION_RECAP", "GROK_TURN_SUMMARY", "GROK_PROMPT_SUGGESTIONS",
    "GROK_TELEMETRY_ENABLED", "GROK_TELEMETRY_TRACE_UPLOAD", "GROK_FEEDBACK_ENABLED",
];

/// What every start of the program gets, a sign-in too.
pub fn quiet(command: &mut Command) {
    command.env("GROK_DISABLE_AUTOUPDATER", "1");
    for name in OFF {
        command.env(name, "0");
    }
    // It also reads Claude Code's allow rules, even "bypassPermissions", unless they count as taken over already.
    // Its settings file can say so (see `prepare`). This says it for the usual sign-in, whose file is not ours.
    command.env("_GROK_CLAUDE_MARKER_OVERRIDE", "1");
}

/// The first settings of a sign-in folder that Vriksh made. One that is there is never changed.
pub fn prepare(home: &Path) -> std::io::Result<()> {
    let file = home.join("config.toml");
    if file.exists() {
        return Ok(());
    }
    std::fs::write(file, "# Written by Vriksh: do not read Claude Code's settings and permissions.\n[claude_compat]\nimported = true\n")
}

/// Whether somebody is signed in. The program has no command that only tells this: any word it does not know is a
/// prompt, which opens the sign-in page or uses the account's limit. So it is started like for a chat and asked only
/// how it would sign in. It does not tell as whom.
pub fn signed_in(mut command: Command) -> Option<(bool, String)> {
    command.args(ASKS).current_dir(std::env::temp_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut child, tree) = Jobs.spawn(&mut command).ok()?;
    let (mut stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
    let (sender, answer) = channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(stdout).lines().map_while(Result::ok).filter_map(|line| serde_json::from_str::<Value>(&line).ok());
        let _ = sender.send(lines.find(|said| said["id"] == 1 && said["result"].is_object()));
    });
    let first = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": 1, "clientCapabilities": {} } });
    let said = writeln!(stdin, "{first}").ok().and_then(|()| answer.recv_timeout(Duration::from_secs(30)).ok().flatten());
    tree.end();
    let _ = child.wait();
    said.and_then(|said| account(&said["result"]["_meta"]))
}

/// Without the leader no process stays behind that other windows share.
const ASKS: [&str; 3] = ["agent", "--no-leader", "stdio"];

fn account(meta: &Value) -> Option<(bool, String)> {
    // If a later version says nothing about it, nobody knows.
    meta.get("defaultAuthMethodId").map(|method| (method.is_string(), String::new()))
}

#[derive(Default)]
pub struct Own;

impl Maker for Own {
    fn command(&self, launch: &Launch) -> Command {
        let mut command = Command::new(&launch.program);
        use_account(&mut command, AgentKind::Grok, launch.account_home.as_deref(), launch.keeps_variables);
        quiet(&mut command);
        command.args(ASKS).current_dir(&launch.project);
        command
    }

    /// Both are always said. Left out, the user's own default for the terminal would count.
    fn session(&self, launch: &Launch) -> Value {
        let mode = launch.settings.mode.as_str();
        let mut meta = json!({ "yoloMode": mode == "allow", "autoMode": mode == "auto", "x.ai/skip_envrc": true });
        if launch.resume.is_none() && !launch.brief.is_empty() {
            meta["rules"] = launch.brief.as_str().into();
        }
        meta
    }

    fn choices(&self) -> &'static [&'static str] {
        &["model", "reasoning_effort"]
    }

    fn effort(&self) -> &'static str {
        "reasoning_effort"
    }

    fn choice(&self, id: &str, settings: &Settings) -> Option<String> {
        if id == "model" { settings.model.clone() } else { settings.effort.clone() }
    }

    fn session_mode(&self, settings: &Settings) -> Option<&'static str> {
        Some(if settings.mode == "plan" { "plan" } else { "default" })
    }

    fn starts_again(&self, old: &str, new: &str) -> bool {
        let rules = |mode: &str| (mode == "allow", mode == "auto");
        rules(old) != rules(new)
    }

    fn no_reply(&self) -> &'static str {
        NO_REPLY
    }

    fn sign_in(&self) -> Option<&'static str> {
        Some(SIGN_IN)
    }

    fn limit(&self, error: &Value, detail: &str) -> Option<String> {
        if error["code"] != -32003 {
            return None;
        }
        if detail.contains("subscription:free-usage-exhausted") {
            return Some("You have used up the free Grok Build limit for now.".into());
        }
        let plain = detail.strip_prefix("API error (status ").and_then(|rest| rest.split_once("): ")).map_or(detail, |(_, rest)| rest);
        Some(if plain.is_empty() || plain == "Rate limited" { LIMIT.into() } else { plain.trim().to_owned() })
    }

    /// Two of its answers reach further than a chat: one switches all checks off, the other counts for good.
    fn offers(&self, option: &Value) -> bool {
        let id = option["optionId"].as_str().unwrap_or_default();
        id != "enable-always-approve" && !id.starts_with("always-allow")
    }

    /// Vriksh's own tools ask by themselves where it is needed.
    fn is_own_tool(&self, call: &Value) -> bool {
        let name = call["rawInput"]["tool_name"].as_str().unwrap_or_default();
        name.strip_prefix(SERVER).is_some_and(|rest| rest.starts_with("__"))
    }

    fn asked(&self, method: &str, params: &Value) -> Option<Ask> {
        match method.trim_start_matches('_') {
            "x.ai/ask_user_question" => {
                let questions = array(&params["questions"]).iter().map(|question| Question {
                    id: text(question, "question"),
                    header: String::new(),
                    text: text(question, "question"),
                    options: array(&question["options"]).iter().map(|o| (text(o, "label"), text(o, "description"))).collect(),
                    several: question["multiSelect"] == true,
                });
                Some(Ask::Questions(questions.collect()))
            }
            "x.ai/exit_plan_mode" => Some(Ask::Permission {
                title: "Start with this plan".into(),
                detail: text(params, "planContent"),
                reason: String::new(),
                can_remember: false,
            }),
            _ => None,
        }
    }

    fn answered(&self, method: &str, params: &Value, answer: Option<&Answer>) -> Value {
        let plan = method.ends_with("exit_plan_mode");
        match answer {
            Some(Answer::Allow | Answer::AllowForChat) if plan => json!({ "outcome": "approved" }),
            Some(Answer::Answers(given)) if !plan => {
                let (mut answers, mut notes) = (json!({}), json!({}));
                for question in array(&params["questions"]) {
                    let name = text(question, "question");
                    let Some(given) = given.get(&name) else { continue };
                    let offered = |label: &String| array(&question["options"]).iter().any(|o| o["label"] == label.as_str());
                    let (mut labels, own): (Vec<String>, Vec<String>) = given.iter().cloned().partition(offered);
                    // Words of the user's own go into a note.
                    if !own.is_empty() {
                        labels.push("Other".into());
                        notes[&name] = json!({ "notes": own.join("\n") });
                    }
                    answers[&name] = json!(labels);
                }
                json!({ "outcome": "accepted", "answers": answers, "annotations": notes })
            }
            _ => json!({ "outcome": "cancelled" }),
        }
    }
}

#[test]
fn who_is_signed_in() {
    assert_eq!(account(&json!({ "defaultAuthMethodId": null })), Some((false, String::new())));
    assert_eq!(account(&json!({ "defaultAuthMethodId": "cached_token" })), Some((true, String::new())));
    assert_eq!(account(&json!({ "agentVersion": "9" })), None);
}
