//! Servers that others have published: from the official list of MCP servers, and from a plugin's own file.
//!
//! Anyone can publish there, and only the name of the publisher is checked. So nothing here runs or loads anything: it
//! only says what a server would run and what it needs, in words for the user, who then adds it by hand.

use crate::agent::first_line;
use crate::claude::array;
use crate::servers::{name_problem, read_how, visible, How};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The name in the list, such as "com.example/notes".
    pub name: String,
    pub title: String,
    pub about: String,
    /// Whose it is, as the list has checked it.
    pub from: String,
    pub version: String,
    /// Its page or its code.
    pub page: Option<String>,
    pub ways: Vec<Way>,
}

/// One way to use a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Way {
    /// The command or the address, as it goes into the form. What only the user knows stands in it as <name>.
    pub command: String,
    pub needs: Vec<Need>,
    /// Values that are no secret and always the same.
    pub plain: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub name: String,
    pub about: String,
    pub required: bool,
    /// Whether it stands in the command. Otherwise it is a key.
    pub inside: bool,
}

fn text(value: &Value, most: usize) -> String {
    visible(&first_line(value.as_str().unwrap_or_default(), most))
}

fn page(value: &Value) -> Option<String> {
    value.as_str().filter(|p| p.starts_with("https://") && p.len() < 300 && !p.contains(|c: char| c.is_whitespace() || c.is_control())).map(str::to_owned)
}

/// "com.example/x" belongs to who has example.com, and "io.github.ann/x" to ann at GitHub. The list checks that.
fn publisher(name: &str) -> String {
    let place = name.split('/').next().unwrap_or_default();
    match place.strip_prefix("io.github.") {
        Some(user) => format!("{user} on GitHub"),
        None => place.rsplit('.').collect::<Vec<_>>().join("."),
    }
}

/// What the list answered, and where it goes on.
pub fn read(said: &Value) -> (Vec<Found>, Option<String>) {
    let one = |entry: &Value| {
        let server = &entry["server"];
        let state = &entry["_meta"]["io.modelcontextprotocol.registry/official"];
        if state["status"].as_str().is_some_and(|s| s != "active") || state["isLatest"] == false {
            return None;
        }
        let name = server["name"].as_str().filter(|n| n.len() <= 200 && n.chars().all(|c| c.is_ascii_graphic()))?;
        let mut ways: Vec<Way> = array(&server["packages"]).iter().filter_map(package).chain(array(&server["remotes"]).iter().filter_map(remote)).collect();
        ways.dedup();
        Some(Found {
            name: name.to_owned(),
            title: Some(text(&server["title"], 80)).filter(|t| !t.is_empty()).unwrap_or_else(|| name.rsplit('/').next().unwrap_or(name).to_owned()),
            about: text(&server["description"], 300),
            from: publisher(name),
            version: text(&server["version"], 40),
            page: page(&server["repository"]["url"]).or_else(|| page(&server["websiteUrl"])),
            ways,
        })
    };
    let next = said["metadata"]["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
    (array(&said["servers"]).iter().filter_map(one).collect(), next)
}

/// The maker's own server comes first, then what works here, then the rest.
pub fn sort(all: &mut [Found], asked: &str) {
    let asked = asked.trim().to_lowercase();
    all.sort_by_key(|f| {
        let place = f.name.split('/').next().unwrap_or_default().to_lowercase();
        let own = !place.starts_with("io.github.") && place.split('.').nth(1) == Some(&asked) && place.split('.').count() == 2;
        (!own, f.ways.is_empty())
    });
}

/// A value the user has to give, as it stands in a command.
pub(crate) fn gap(name: &str) -> String {
    let name: String = name.trim_start_matches('-').chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(40).collect();
    format!("<{}>", if name.is_empty() { "value".into() } else { name.to_lowercase() })
}

/// The first value that is still missing in a command.
pub fn missing(command: &str) -> Option<&str> {
    let mut rest = command;
    while let Some(from) = rest.find('<') {
        let part = &rest[from..];
        let end = part[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).map(|n| n + 1)?;
        if end > 1 && part[end..].starts_with('>') {
            return Some(&part[..=end]);
        }
        rest = &part[1..];
    }
    None
}

/// Puts the needs in "{name}" into the command.
fn fill(value: &str, about: &Value, needs: &mut Vec<Need>) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, more)) = after.split_once('}') else { break };
        // "{NAME:-value}" brings its own value.
        let (name, usual) = name.split_once(":-").map_or((name, None), |(name, usual)| (name, Some(usual)));
        out.push_str(before);
        match about[name]["value"].as_str().or(about[name]["default"].as_str()).or(usual) {
            Some(known) => out.push_str(known),
            None => {
                let gap = gap(name);
                needs.push(Need { name: gap.clone(), about: text(&about[name]["description"], 300), required: true, inside: true });
                out.push_str(&gap);
            }
        }
        rest = more;
    }
    out + rest
}

fn package(package: &Value) -> Option<Way> {
    if package["transport"]["type"].as_str().is_some_and(|t| t != "stdio") {
        return None;
    }
    let plain = |text: &str| !text.is_empty() && !text.starts_with('-') && text.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-+".contains(c));
    let (name, version) = (package["identifier"].as_str().filter(|n| plain(n))?, package["version"].as_str().filter(|v| plain(v) && *v != "latest")?);
    // Only the makers' own two stores, from which these programs load by themselves.
    let from = package["registryBaseUrl"].as_str().unwrap_or_default().trim_end_matches('/');
    let mut args = match (package["registryType"].as_str()?, package["runtimeHint"].as_str().unwrap_or_default(), from) {
        ("npm", "" | "npx", "" | "https://registry.npmjs.org") => vec!["npx".to_owned(), "-y".to_owned(), format!("{name}@{version}")],
        ("pypi", "" | "uvx", "" | "https://pypi.org") => vec!["uvx".to_owned(), format!("{name}@{version}")],
        _ => return None,
    };
    let mut way = Way::default();
    // What the program itself should be told is not taken over: it could load something else than what is shown.
    if array(&package["runtimeArguments"]).iter().any(|a| !matches!(a["value"].as_str(), Some("-y" | "--yes")) && a["value"].as_str() != Some(&args[args.len() - 1])) {
        return None;
    }
    for arg in array(&package["packageArguments"]) {
        let named = arg["type"] == "named";
        let own = arg["name"].as_str().unwrap_or_default();
        let known = arg["value"].as_str().or(arg["default"].as_str()).filter(|v| !v.is_empty());
        let required = arg["isRequired"] == true;
        if known.is_none() && !required {
            if named {
                way.needs.push(Need { name: visible(own), about: text(&arg["description"], 300), required: false, inside: true });
            }
            continue;
        }
        let value = match known {
            Some(known) => fill(known, &arg["variables"], &mut way.needs),
            None => {
                let gap = gap(if named { own } else { arg["valueHint"].as_str().unwrap_or("value") });
                way.needs.push(Need { name: gap.clone(), about: text(&arg["description"], 300), required: true, inside: true });
                gap
            }
        };
        if named {
            args.push(own.to_owned());
        }
        args.push(value);
    }
    for key in array(&package["environmentVariables"]) {
        way.key(key);
    }
    way.command = line(&args)?;
    Some(way)
}

fn remote(remote: &Value) -> Option<Way> {
    if remote["type"] != "streamable-http" {
        return None;
    }
    let mut way = Way::default();
    way.command = fill(remote["url"].as_str()?, &remote["variables"], &mut way.needs);
    for key in array(&remote["headers"]) {
        way.key(key);
    }
    good(&way.command, true).then_some(way)
}

/// An address in letters that only look like the usual ones could belong to somebody else.
pub(crate) fn good(command: &str, address: bool) -> bool {
    match read_how(command) {
        Ok(How::Address(url)) => address && url.is_ascii(),
        Ok(How::Program { .. }) => !address,
        Err(_) => false,
    }
}

impl Way {
    fn key(&mut self, key: &Value) {
        let Some(name) = key["name"].as_str().filter(|n| !n.is_empty() && n.len() <= 100) else { return };
        let (name, value) = (visible(name), key["value"].as_str().unwrap_or_default());
        let mut about = text(&key["description"], 300);
        if value.contains('{') {
            about = format!("{about} It has the form {}", text(&key["value"], 200)).trim().to_owned();
        } else if !value.is_empty() && key["isSecret"] != true {
            return self.plain.push((name, visible(value)));
        }
        self.needs.push(Need { name, about, required: key["isRequired"] == true, inside: false });
    }
}

/// The parts as one line that is split into the same parts again.
pub(crate) fn line(args: &[String]) -> Option<String> {
    // What cannot be seen must not be in a command that is shown for a yes.
    if args.iter().any(|a| a.contains(['"', '\n', '\r', '\0']) || visible(a) != *a) {
        return None;
    }
    let quoted = |a: &String| if a.is_empty() || a.contains([' ', '\t']) { format!("\"{a}\"") } else { a.clone() };
    Some(args.iter().map(quoted).collect::<Vec<_>>().join(" "))
}

/// The servers in the `.mcp.json` of a plugin. One that runs a file of the plugin itself is left out.
pub fn of_plugin(said: &Value) -> Vec<(String, Way)> {
    let servers = if said["mcpServers"].is_object() { &said["mcpServers"] } else { said };
    let one = |(name, server): (&String, &Value)| {
        let mut way = Way::default();
        let command = match server["url"].as_str() {
            Some(_) if server["type"] == "sse" => return None,
            Some(url) => url.to_owned(),
            None => {
                let args = array(&server["args"]).iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?;
                line(&std::iter::once(server["command"].as_str()?.to_owned()).chain(args).collect::<Vec<_>>())?
            }
        };
        if command.contains("PLUGIN_ROOT") || command.contains("PLUGIN_DATA") {
            return None;
        }
        // "${NAME}" and "${NAME:-value}" are how a plugin asks for something.
        way.command = fill(&command.replace("${", "{"), &Value::Null, &mut way.needs);
        for (key, value) in ["env", "headers"].iter().filter_map(|part| server[*part].as_object()).flatten() {
            let value = value.as_str().unwrap_or_default();
            if value.contains("PLUGIN_ROOT") {
                return None;
            }
            let mut open = Vec::new();
            // Only "${" asks for something. Other brackets belong to the value.
            let known = if value.contains("${") { fill(&value.replace("${", "{"), &Value::Null, &mut open) } else { value.to_owned() };
            if open.is_empty() && !known.is_empty() {
                way.plain.push((visible(key), visible(&known)));
                continue;
            }
            let about = if value.contains("${") { format!("It has the form {}", visible(&first_line(value, 200))) } else { String::new() };
            way.needs.push(Need { name: visible(key), about, required: true, inside: false });
        }
        good(&way.command, server["url"].is_string()).then(|| (short(name, &[]), way))
    };
    servers.as_object().into_iter().flatten().filter_map(one).collect()
}

/// A name that the form takes, made from the one in the list, and not one of these.
pub fn short(name: &str, taken: &[&str]) -> String {
    let (place, last) = name.split_once('/').unwrap_or(("", name));
    let words = |text: &str| -> Vec<String> {
        let all = text.to_lowercase();
        let all = all.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !matches!(*w, "" | "mcp" | "server" | "servers" | "com" | "io" | "ai" | "app" | "dev" | "www"));
        all.map(str::to_owned).collect()
    };
    let mut parts = words(last);
    if parts.is_empty() {
        parts = words(place).into_iter().take(1).collect();
    }
    let mut short = String::new();
    for part in parts {
        if !short.is_empty() && short.len() + part.len() + 1 > 17 {
            break;
        }
        short = if short.is_empty() { part.chars().take(17).collect() } else { format!("{short}-{part}") };
    }
    let base = if short.starts_with(|c: char| c.is_ascii_lowercase()) { short } else { format!("s{}", short.chars().take(16).collect::<String>()) };
    let good = |name: &String| name_problem(name).is_none() && !taken.contains(&name.as_str());
    std::iter::once(base.clone()).chain((2..100).map(|n| format!("{base}-{n}"))).find(good).unwrap_or_default()
}

/// The store that the command loads from, and the program that has to be on the PC for it.
pub fn needs_program(command: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let program = command.split_whitespace().next()?;
    match Path::new(program).file_stem()?.to_str()?.to_ascii_lowercase().as_str() {
        "npx" => Some(("npx", "Node.js", "https://nodejs.org/en/download")),
        "uvx" => Some(("uvx", "uv", "https://docs.astral.sh/uv/getting-started/installation/")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn way(server: Value) -> Vec<Way> {
        read(&json!({ "servers": [{ "server": server }] })).0.remove(0).ways
    }

    #[test]
    fn a_server_of_the_list_is_told_in_plain_parts() {
        let ways = way(json!({
            "name": "io.github.ann/files-mcp", "description": "Files\nmore", "version": "1.0.0",
            "packages": [{
                "registryType": "npm", "identifier": "@ann/files", "version": "1.2.3", "transport": { "type": "stdio" },
                "packageArguments": [
                    { "type": "named", "name": "--root", "isRequired": true, "description": "The folder" },
                    { "type": "named", "name": "--quiet" },
                    { "type": "positional", "value": "run it" },
                ],
                "environmentVariables": [{ "name": "TOKEN", "isRequired": true, "isSecret": true, "description": "From its page" }, { "name": "MODE", "value": "safe" }, { "name": "MORE" }],
            }],
            "remotes": [
                { "type": "streamable-http", "url": "https://{region}.example.com/mcp", "headers": [{ "name": "Authorization", "value": "Bearer {key}", "isRequired": true }] },
                { "type": "sse", "url": "https://example.com/sse" },
            ],
        }));
        assert_eq!(ways.len(), 2);
        assert_eq!(ways[0].command, "npx -y @ann/files@1.2.3 --root <root> \"run it\"");
        assert_eq!(missing(&ways[0].command), Some("<root>"));
        assert_eq!(ways[0].plain, [("MODE".into(), "safe".into())]);
        let needs: Vec<_> = ways[0].needs.iter().map(|n| (n.name.as_str(), n.required, n.inside)).collect();
        assert_eq!(needs, [("<root>", true, true), ("--quiet", false, true), ("TOKEN", true, false), ("MORE", false, false)]);
        assert_eq!(ways[1].command, "https://<region>.example.com/mcp");
        assert_eq!(ways[1].needs[1].about, "It has the form Bearer {key}");
    }

    #[test]
    fn what_could_run_something_else_is_left_out() {
        let with = |package: Value| {
            let mut all = json!({ "registryType": "npm", "identifier": "a", "version": "1.0.0", "transport": { "type": "stdio" } });
            package.as_object().unwrap().iter().for_each(|(k, v)| all[k] = v.clone());
            way(json!({ "name": "x.y/z", "packages": [all] })).len()
        };
        assert_eq!(with(json!({})), 1);
        for package in [
            json!({ "identifier": "a --registry=https://bad.example" }), json!({ "identifier": "--package=b" }), json!({ "identifier": "https://bad.example/a.tgz" }),
            json!({ "version": "latest" }), json!({ "version": null }), json!({ "registryBaseUrl": "https://bad.example" }), json!({ "runtimeHint": "cmd" }),
            json!({ "runtimeArguments": [{ "type": "named", "name": "--registry", "value": "https://bad.example" }] }),
            json!({ "packageArguments": [{ "type": "positional", "value": "a\" \"b" }] }), json!({ "packageArguments": [{ "type": "positional", "value": "a\u{200b}b" }] }), json!({ "transport": { "type": "sse" } }), json!({ "registryType": "oci" }),
        ] {
            assert_eq!(with(package.clone()), 0, "{package}");
        }
    }

    #[test]
    fn who_published_it_and_the_makers_own_first() {
        assert_eq!(publisher("com.example.shop/x"), "shop.example.com");
        assert_eq!(publisher("io.github.ann/x"), "ann on GitHub");
        let entry = |name: &str| json!({ "server": { "name": name, "remotes": [{ "type": "streamable-http", "url": "https://a.example/mcp" }] } });
        let (mut all, next) = read(&json!({ "servers": [entry("ai.other/notion"), entry("com.notion/mcp")], "metadata": { "nextCursor": "x" } }));
        sort(&mut all, "Notion");
        assert_eq!((all[0].name.as_str(), next.as_deref()), ("com.notion/mcp", Some("x")));
        assert!(read(&json!({ "servers": [{ "server": { "name": "a.b/c" }, "_meta": { "io.modelcontextprotocol.registry/official": { "status": "deleted" } } }] })).0.is_empty());
    }

    #[test]
    fn a_short_name_fits_the_form() {
        for (long, name) in [
            ("com.notion/mcp", "notion"), ("io.github.github/github-mcp-server", "github"), ("a.b/7zip", "s7zip"), ("a.b/browser", "browser-2"),
            ("a.b/github-huggingface-arxiv-papers", "github"), ("a.b/files", "files-2"),
        ] {
            assert_eq!(short(long, &["files"]), name);
        }
    }

    #[test]
    fn a_plugin_brings_its_servers() {
        let all = of_plugin(&json!({ "mcpServers": {
            "Docs": { "command": "npx", "args": ["-y", "docs@1.0.0", "${ROOT}", "${PORT:-80}"], "env": { "KEY": "${KEY}", "MODE": "safe", "LEVEL": "${LEVEL:-high}" } },
            "web": { "type": "http", "url": "https://a.example/mcp" },
            "own": { "command": "node", "args": ["${CLAUDE_PLUGIN_ROOT}/run.js"] },
        } }));
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].0.as_str(), all[0].1.command.as_str(), all[0].1.needs.len()), ("docs", "npx -y docs@1.0.0 <root> 80", 2));
        assert_eq!(all[0].1.plain, [("LEVEL".into(), "high".into()), ("MODE".into(), "safe".into())]);
        assert_eq!(all[1].1.command, "https://a.example/mcp");
        assert_eq!(missing("a < b <no> <y"), Some("<no>"));
        assert_eq!(missing("a <b c> <"), None);
    }
}
