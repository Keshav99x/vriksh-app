//! OpenCode, run as `opencode acp`. The protocol itself is in `acp.rs`.
//!
//! OpenCode allows everything unless its settings say otherwise, so the chosen mode is passed as
//! settings for this run only. The user's own settings files are not touched.

use crate::acp::{Acp, Maker};
use crate::agent::*;
use crate::link::PATIENCE;
use crate::skills::Kept;
use serde_json::json;
use std::process::Command;

pub type OpenCode = Acp<Own>;

pub const MODES: &[Mode] = &[
    mode("ask", LEVELS[0], "Asks before changing files, running commands or going online"),
    mode("edits", LEVELS[1], "Changes files freely, asks before the rest"),
    no_checks("allow"),
    mode("plan", "Plan", "Looks and plans, changes nothing"),
];

const NO_REPLY: &str = "OpenCode ended without a reply. The model's provider may have refused, or \
its limit may be used up.";

#[derive(Default)]
pub struct Own;

impl Maker for Own {
    fn hides(&self) -> bool {
        true
    }

    fn command(&self, launch: &Launch) -> Command {
        let mut command = Command::new(&launch.program);
        use_account(&mut command, AgentKind::OpenCode, launch.account_home.as_deref(), launch.keeps_variables);
        let permission = match launch.settings.mode.as_str() {
            // It does not even read about tools that it may not use.
            _ if launch.side || launch.only_talks => json!({ "edit": "deny", "bash": "deny", "webfetch": "deny", "websearch": "deny", "task": "deny", "skill": "deny", "external_directory": "ask" }),
            "allow" => json!("allow"),
            "edits" => json!({
                "edit": "allow", "bash": "ask", "webfetch": "ask", "websearch": "ask",
                "external_directory": "ask",
            }),
            _ => json!({
                "edit": "ask", "bash": "ask", "webfetch": "ask", "websearch": "ask",
                "external_directory": "ask",
            }),
        };
        let mut config = json!({
            "permission": permission,
            "experimental": { "mcp_timeout": u64::try_from(PATIENCE.as_millis()).unwrap_or(u64::MAX) },
        });
        if !launch.skills.is_empty() {
            config["skills"] = json!({ "paths": launch.skills.iter().map(Kept::root).collect::<Vec<_>>() });
        }
        if !launch.local.is_empty() {
            config["provider"] = crate::free::provider(&launch.local);
        }
        command
            .arg("acp")
            .current_dir(&launch.project)
            .env("OPENCODE_CONFIG_CONTENT", config.to_string());
        command
    }

    /// The model comes first: it decides which efforts there are.
    fn choices(&self) -> &'static [&'static str] {
        &["model", "effort", "mode"]
    }

    fn choice(&self, id: &str, settings: &Settings) -> Option<String> {
        match id {
            "model" => settings.model.clone(),
            "effort" => settings.effort.clone(),
            _ => Some(if settings.mode == "plan" { "plan" } else { "build" }.to_owned()),
        }
    }

    /// What it may do without asking is read when it starts. Planning asks as "Ask" does.
    fn starts_again(&self, old: &str, new: &str) -> bool {
        let rules = |mode: &str| if mode == "plan" { "ask".to_owned() } else { mode.to_owned() };
        rules(old) != rules(new)
    }

    fn no_reply(&self) -> &'static str {
        NO_REPLY
    }
}
