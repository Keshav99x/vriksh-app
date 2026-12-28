//! The MCP servers in the settings of an agent, in words for the form in which the user adds one for all agents.
//!
//! The values of keys never leave this file: of variables and headers only the names go on, and what looks like a key
//! in a command or an address becomes a gap that the user fills in.

use crate::agent::AgentKind;
use crate::claude::array;
use crate::registry::{gap, good, line, short, Need, Way};
use crate::secrets::hide_typed;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// What the user is told of a key that the agent has.
const TYPE_AGAIN: &str = "The agent has a value for it in its own settings. Vriksh does not take it over, so type it again.";

/// The servers of one agent by a name that the form takes. `user` and `own` as in [`super::theirs`].
pub fn servers(kind: AgentKind, user: &Path, own: Option<&Path>) -> Vec<(String, Way)> {
    let json = |path: PathBuf| super::settings(&path);
    let toml = |path: PathBuf| toml::from_str::<Value>(&fs::read_to_string(path).unwrap_or_default()).unwrap_or_default();
    let all: Vec<Value> = match kind {
        AgentKind::Claude => vec![json(own.map_or(user.join(".claude.json"), |own| own.join(".claude.json")))["mcpServers"].take()],
        AgentKind::Codex => vec![toml(own.map_or(user.join(".codex"), Path::to_owned).join("config.toml"))["mcp_servers"].take()],
        AgentKind::Grok => vec![toml(own.map_or(user.join(".grok"), Path::to_owned).join("config.toml"))["mcp_servers"].take()],
        AgentKind::OpenCode => ["opencode.json", "opencode.jsonc"].map(|file| json(user.join(".config").join("opencode").join(file))["mcp"].take()).into(),
    };
    let one = |(name, server): (&String, &Value)| (name != crate::link::SERVER).then(|| way(server)).flatten().map(|way| (short(name, &[]), way));
    all.iter().filter_map(Value::as_object).flatten().filter_map(one).collect()
}

/// Every agent writes the same things a little differently.
fn way(server: &Value) -> Option<Way> {
    if server["enabled"] == false || server["disabled"] == true || server["type"] == "sse" {
        return None;
    }
    let mut way = Way::default();
    let mut keys: Vec<String> = Vec::new();
    let mut names = |part: &str| keys.extend(server[part].as_object().into_iter().flatten().map(|(name, _)| name.clone()));
    if let Some(url) = server["url"].as_str() {
        ["headers", "http_headers", "env_http_headers"].into_iter().for_each(&mut names);
        way.command = address(url, &mut way.needs);
        if server["bearer_token_env_var"].is_string() {
            way.needs.push(Need { name: "Authorization".into(), about: "It has the form Bearer <key>. Vriksh does not take the key over, so type it again.".into(), required: true, inside: false });
        }
    } else {
        ["env", "environment"].into_iter().for_each(&mut names);
        let mut parts: Vec<String> = match &server["command"] {
            Value::String(program) => vec![program.clone()],
            many => array(many).iter().map(|part| part.as_str().map(str::to_owned)).collect::<Option<_>>()?,
        };
        parts.extend(array(&server["args"]).iter().map(|part| part.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?);
        // Vriksh finds such programs without the command window.
        if parts.len() > 2 && matches!(parts[0].to_lowercase().as_str(), "cmd" | "cmd.exe") && parts[1].eq_ignore_ascii_case("/c") {
            parts.drain(..2);
        }
        way.command = line(&without_keys(&parts, &mut way.needs))?;
    }
    way.needs.extend(keys.into_iter().map(|name| Need { name, about: TYPE_AGAIN.into(), required: true, inside: false }));
    good(&way.command, server["url"].is_string()).then_some(way)
}

fn open(name: &str, needs: &mut Vec<Need>) -> String {
    let gap = gap(name);
    needs.push(Need { name: gap.clone(), about: "A key seems to stand here in the agent's own settings. If the server can take it as a key below, better give it there.".into(), required: true, inside: true });
    gap
}

/// Whether the name of an option says that its value is a key.
fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    ["key", "token", "secret", "passw", "auth", "credential", "bearer", "header"].iter().any(|word| name.contains(word))
}

fn without_keys(parts: &[String], needs: &mut Vec<Need>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| parts[at].as_str()).filter(|before| before.starts_with('-') && !before.contains('='));
        out.push(match part.split_once('=') {
            _ if before.is_some_and(is_secret) && !part.starts_with('-') => open(before.unwrap_or_default(), needs),
            Some((name, value)) if is_secret(name) && !value.is_empty() || hide_typed(value) != value => format!("{name}={}", open(name, needs)),
            None if part.contains("://") => address(part, needs),
            _ if hide_typed(part) != *part => open("value", needs),
            _ => part.clone(),
        });
    }
    out
}

/// A key may stand in the path of an address, and anything behind the question mark.
fn address(url: &str, needs: &mut Vec<Need>) -> String {
    let (place, asked) = url.split('#').next().unwrap_or_default().split_once('?').unwrap_or((url, ""));
    let mut said: Vec<String> = place.split('/').enumerate().map(|(at, part)| if at > 2 && hide_typed(part) != part { open("key", needs) } else { part.to_owned() }).collect();
    // A name and a password in front of the host.
    if let Some((_, host)) = said.get(2).and_then(|host| host.rsplit_once('@')) {
        said[2] = host.to_owned();
    }
    let asked: Vec<String> = asked.split('&').filter(|part| !part.is_empty()).map(|part| {
        let name = part.split('=').next().unwrap_or_default();
        format!("{name}={}", open(name, needs))
    }).collect();
    let place = said.join("/");
    if asked.is_empty() { place } else { format!("{place}?{}", asked.join("&")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-made0up1Value2that3is4long5enough";

    fn all(kind: AgentKind, file: &str, text: &str) -> Vec<(String, Way)> {
        let user = tempfile::tempdir().unwrap();
        let file = user.path().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        let found = servers(kind, user.path(), None);
        assert!(!format!("{found:?}").contains("made0up"), "{found:?}");
        found
    }

    fn told(found: &(String, Way)) -> (&str, &str, Vec<(&str, bool)>) {
        (&found.0, &found.1.command, found.1.needs.iter().map(|n| (n.name.as_str(), n.inside)).collect())
    }

    #[test]
    fn every_agents_servers_are_read_without_their_keys() {
        let claude = all(AgentKind::Claude, ".claude.json", &format!(
            r#"{{"oauthAccount": "x", "mcpServers": {{
                "Notes": {{"type": "stdio", "command": "cmd", "args": ["/c", "npx", "-y", "notes@1.0.0", "--api-key", "{KEY}", "--root", "C:\\My notes"], "env": {{"NOTES_TOKEN": "{KEY}"}}}},
                "web": {{"type": "http", "url": "https://a.example/mcp?token={KEY}", "headers": {{"X-Key": "{KEY}"}}}},
                "old": {{"type": "sse", "url": "https://a.example/sse"}}, "vriksh": {{"command": "x"}}
            }}}}"#
        ));
        assert_eq!(claude.iter().map(told).collect::<Vec<_>>(), [
            ("notes", "npx -y notes@1.0.0 --api-key <api-key> --root \"C:\\My notes\"", vec![("<api-key>", true), ("NOTES_TOKEN", false)]),
            ("web", "https://a.example/mcp?token=<token>", vec![("<token>", true), ("X-Key", false)]),
        ]);
        let codex = all(AgentKind::Codex, ".codex/config.toml", &format!(
            "model = \"x\"\n[mcp_servers.files]\ncommand = \"uvx\"\nargs = [\n  \"files@2.0\",\n  \"--auth={KEY}\",\n]\nenv = {{ TOKEN = \"{KEY}\" }}\n\
             [mcp_servers.off]\ncommand = \"x\"\nenabled = false\n[mcp_servers.remote]\nurl = \"https://b.example/{KEY}/mcp\"\nbearer_token_env_var = \"T\"\n"
        ));
        assert_eq!(codex.iter().map(told).collect::<Vec<_>>(), [
            ("files", "uvx files@2.0 --auth=<auth>", vec![("<auth>", true), ("TOKEN", false)]),
            ("remote", "https://b.example/<key>/mcp", vec![("<key>", true), ("Authorization", false)]),
        ]);
        let open = all(AgentKind::OpenCode, ".config/opencode/opencode.jsonc", &format!(
            "{{\n// mine\n\"mcp\": {{ \"docs\": {{ \"type\": \"local\", \"command\": [\"npx\", \"docs@1.0.0\"], \"environment\": {{ \"A\": \"{KEY}\" }} }}, \"gone\": {{ \"type\": \"local\", \"command\": [\"x\"], \"enabled\": false }} }} }}"
        ));
        assert_eq!(open.iter().map(told).collect::<Vec<_>>(), [("docs", "npx docs@1.0.0", vec![("A", false)])]);
        assert!(all(AgentKind::Codex, ".codex/config.toml", "not = [toml").is_empty());
    }
}
