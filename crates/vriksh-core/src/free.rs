//! Models that cost nothing: where they are on the internet, which ones OpenCode offers now, and those that run on this
//! PC with Ollama.
//!
//! A model is only called free when OpenCode says that it costs nothing *and* its service is known for free models. A
//! cost of 0 alone may also mean that a subscription pays for it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The day on which the words below were checked against the pages of the services.
pub const CHECKED: &str = "28 December 2026";

/// What happens to that which is sent to a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Learns {
    /// Its rules say that it learns nothing from it.
    No,
    /// It differs from model to model.
    Some,
    Yes,
}

/// A service with free models that OpenCode can use.
#[derive(Debug, Clone, Copy)]
pub struct Source {
    /// Its name in OpenCode, which also stands before the names of its models.
    pub id: &'static str,
    pub name: &'static str,
    /// Where one gets a key. `None` if it works without one.
    pub key: Option<&'static str>,
    pub limits: &'static str,
    pub learns: Learns,
    pub sent: &'static str,
    /// Where one can read more: its rules, if they have a page of their own.
    pub rules: &'static str,
    /// Whether its free models can be told from the others. If not, the key itself decides whether they cost something.
    pub told: bool,
}

pub const SOURCES: [Source; 5] = [
    Source {
        id: "opencode",
        name: "OpenCode Zen",
        key: None,
        limits: "Works at once, without a key or an account. The free models change from time to time, and OpenCode names no fixed limits.",
        learns: Learns::Some,
        sent: "Some of its free models may use what you send to become better. Do not use them for private work.",
        rules: "https://opencode.ai/docs/zen/",
        told: true,
    },
    Source {
        id: "openrouter",
        name: "OpenRouter",
        key: Some("https://openrouter.ai/settings/keys"),
        limits: "Many free models. 20 requests a minute and 50 a day, or 1,000 a day once you have bought 10 credits. An agent uses several requests for each message.",
        learns: Learns::Some,
        sent: "It passes your messages on to other companies, and each has its own rules. Some of them learn from what you send.",
        rules: "https://openrouter.ai/docs/api_reference/limits.md",
        told: true,
    },
    Source {
        id: "google",
        name: "Google AI Studio",
        key: Some("https://aistudio.google.com/apikey"),
        limits: "Gemini models. AI Studio shows you the limits of your key. The key costs money as soon as you turn on billing there, so Vriksh does not mark these models as free.",
        learns: Learns::Yes,
        sent: "Google may use what you send to improve its products, and people may read it. This does not apply in the EEA, Switzerland and the UK.",
        rules: "https://ai.google.dev/gemini-api/terms",
        told: false,
    },
    Source {
        id: "nvidia",
        name: "NVIDIA",
        key: Some("https://build.nvidia.com/settings/api-keys"),
        limits: "Many open models, meant for trying them out. The limits differ from model to model.",
        learns: Learns::Yes,
        sent: "NVIDIA may use what you send to improve its products. Do not send anything private.",
        rules: "https://build.nvidia.com/",
        told: true,
    },
    Source {
        id: "zai",
        name: "Z.ai",
        key: Some("https://z.ai/manage-apikey/apikey-list"),
        limits: "The Flash models of GLM are free. The others cost money.",
        learns: Learns::No,
        sent: "Its rules say that it does not learn from what you send with a key, unless you agree to it.",
        rules: "https://docs.z.ai/legal-agreement/terms-of-use.md",
        told: true,
    },
];

/// A model that OpenCode offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Like `opencode/big-pickle`, as OpenCode names it in a chat too.
    pub id: String,
    pub free: bool,
}

impl Listed {
    pub fn source(&self) -> &str {
        self.id.split('/').next().unwrap_or_default()
    }
}

/// Reads what `opencode models --verbose` says: the name of a model on a line, and then what is known about it.
pub fn listed(said: &str) -> Vec<Listed> {
    let mut all = Vec::new();
    let mut lines = said.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with([' ', '{', '}']) || !line.contains('/') || lines.peek() != Some(&"{") {
            continue;
        }
        let mut about = String::new();
        for part in lines.by_ref() {
            about.push_str(part);
            if part == "}" {
                break;
            }
        }
        if let Ok(about) = serde_json::from_str::<Value>(&about) {
            all.push(Listed { id: line.trim().to_owned(), free: is_free(line.trim(), &about) });
        }
    }
    all
}

fn is_free(id: &str, about: &Value) -> bool {
    let nothing = |what: &str| about["cost"][what].as_f64() == Some(0.);
    let source = id.split('/').next().unwrap_or_default();
    let known = SOURCES.iter().any(|s| s.told && s.id == source) || id.ends_with(":free") || id.ends_with("-free");
    // Without tools it cannot work as an agent.
    nothing("input") && nothing("output") && known && about["capabilities"]["toolcall"] == true
}

/// Where Ollama answers on this PC.
pub const OLLAMA: &str = "http://127.0.0.1:11434";
/// The name under which OpenCode gets the models of this PC. It is not `ollama`, so that settings of the user's own with
/// that name stay as they are.
const HERE: &str = "this-pc";
/// With less, an agent forgets its task: OpenCode alone sends about 8,000 tokens before the first word of the user.
pub const LEAST: u64 = 16_384;
/// How much a model may keep in mind, in tokens.
pub const ROOMS: [(u64, &str); 3] = [(LEAST, "16,000"), (32_768, "32,000"), (65_536, "64,000")];
/// Before the name of a copy that Vriksh made.
const COPY: &str = "vriksh-";

/// A model on this PC that OpenCode gets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Local {
    /// The model that the user has, like `qwen3.5:9b`.
    pub name: String,
    /// How many tokens it keeps in mind.
    pub room: u64,
}

impl Local {
    /// Ollama gives a model little room, and a chat cannot ask for more. So the chat uses a copy with a larger one. It
    /// shares the large files with the model, so it takes no space.
    pub fn copy(&self) -> String {
        format!("{COPY}{}", self.name.replace('/', "-"))
    }

    /// Its name in the list of models of a chat.
    pub fn id(&self) -> String {
        format!("{HERE}/{}", self.copy())
    }
}

/// Whether a model with this id runs on this PC.
pub fn is_here(id: &str) -> bool {
    id.split('/').next() == Some(HERE)
}

/// What OpenCode is told about these models.
pub(crate) fn provider(models: &[Local]) -> Value {
    let models: serde_json::Map<_, _> = models
        .iter()
        .map(|m| {
            let about = json!({ "name": m.name, "tool_call": true, "limit": { "context": m.room, "output": m.room / 4 }, "cost": { "input": 0, "output": 0 } });
            (m.copy(), about)
        })
        .collect();
    json!({ HERE: { "npm": "@ai-sdk/openai-compatible", "name": "This PC", "options": { "baseURL": format!("{OLLAMA}/v1") }, "models": models } })
}

/// A model that Ollama has on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Had {
    pub name: String,
    pub size: u64,
    /// Whether it can use tools. Without them it can only talk.
    pub tools: bool,
    /// The most that it was made to keep in mind.
    pub most: Option<u64>,
}

/// The models in Ollama's list, with their sizes. Those that run on its servers are not on this PC, and copies of Vriksh
/// are the same models again.
pub fn had(tags: &Value) -> Vec<(String, u64)> {
    let all = tags["models"].as_array().into_iter().flatten();
    let on_servers = |m: &Value, name: &str| m["remote_host"].as_str().is_some_and(|host| !host.is_empty()) || name.ends_with("-cloud") || name.ends_with(":cloud");
    all.filter_map(|m| {
        let name = m["name"].as_str().or(m["model"].as_str())?;
        (!name.starts_with(COPY) && !on_servers(m, name)).then(|| (name.to_owned(), m["size"].as_u64().unwrap_or_default()))
    })
    .collect()
}

/// What Ollama tells about one model.
pub fn about(name: String, size: u64, said: &Value) -> Had {
    let can = |what: &str| said["capabilities"].as_array().is_some_and(|all| all.iter().any(|one| one == what));
    let info = said["model_info"].as_object();
    let most = info.and_then(|info| info.iter().find(|(key, _)| key.ends_with(".context_length"))?.1.as_u64());
    Had { name, size, tools: can("tools"), most }
}

/// A model to begin with, by what fits into the memory of a graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub name: &'static str,
    /// The download, in tenths of a GB.
    pub size: u32,
    /// The memory of the graphics card that it needs, in GB.
    pub card: u64,
    pub about: &'static str,
}

/// From the smallest to the largest.
pub const PICKS: [Pick; 3] = [
    Pick { name: "qwen3.5:4b", size: 34, card: 8, about: "Good for trying it out. It makes many mistakes in real work." },
    Pick { name: "qwen3.5:9b", size: 66, card: 12, about: "Good for small tasks and questions about your files." },
    Pick { name: "qwen3.8:27b", size: 180, card: 24, about: "The best of these for work on code." },
];

/// The memory of a card in the GB that are written on its box. Windows says a little less.
pub fn on_the_box(memory: u64) -> u64 {
    (memory + (1 << 29)) >> 30
}

/// The largest that fits into this much memory.
pub fn fitting(memory: Option<u64>) -> Option<Pick> {
    let gb = on_the_box(memory?);
    PICKS.into_iter().rev().find(|pick| pick.card <= gb)
}

/// Whether this can be the name of a model at Ollama, such as `qwen3.5:9b` or `someone/model:tag`.
pub fn is_name(text: &str) -> bool {
    text.len() <= 100 && text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/".contains(c)) && !text.contains("//") && !text.contains("..")
}

/// The name as Ollama writes it in its list: one without a tag means the latest.
pub fn whole_name(name: &str) -> String {
    let tagged = name.rsplit('/').next().is_some_and(|last| last.contains(':'));
    if tagged { name.to_owned() } else { format!("{name}:latest") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: &str, cost: f64, tools: bool) -> String {
        let about = json!({ "id": id, "cost": { "input": cost, "output": cost, "cache": { "read": 0 } }, "capabilities": { "toolcall": tools } });
        format!("{id}\n{}\n", serde_json::to_string_pretty(&about).unwrap())
    }

    #[test]
    fn only_what_costs_nothing_and_can_work_is_free() {
        let text = [
            said("opencode/big-pickle", 0., true),
            said("opencode/claude-opus-5-6", 5., true),
            said("nvidia/talks-only", 0., false),
            said("github-copilot/gpt-5.6", 0., true),
            said("kilo/some/model:free", 0., true),
            said("google/gemini-3-flash", 0., true),
        ];
        let text = format!("a warning about a/b\n{}", text.concat());
        let all: Vec<_> = listed(&text).into_iter().map(|m| (m.id, m.free)).collect();
        let is = |id: &str, free: bool| (id.to_owned(), free);
        assert_eq!(all, [
            is("opencode/big-pickle", true),
            is("opencode/claude-opus-5-6", false),
            is("nvidia/talks-only", false),
            // A subscription pays for it.
            is("github-copilot/gpt-5.6", false),
            is("kilo/some/model:free", true),
            // The key decides that.
            is("google/gemini-3-flash", false),
        ]);
        assert!(listed("").is_empty() && listed("a/b\n{\nnot json\n}\n").is_empty());
    }

    #[test]
    fn models_of_ollama_are_only_those_on_this_pc() {
        let tags = json!({ "models": [
            { "name": "qwen3.5:9b", "size": 6_600_000_000_u64 },
            { "name": "vriksh-qwen3.5:9b", "size": 6_600_000_000_u64 },
            { "name": "large:480b-cloud", "size": 300 },
            { "name": "other:latest", "size": 300, "remote_host": "https://ollama.com" },
        ] });
        assert_eq!(had(&tags), [("qwen3.5:9b".to_owned(), 6_600_000_000)]);
        assert!(had(&json!({ "error": "x" })).is_empty());
        let model = about("a".into(), 1, &json!({ "capabilities": ["completion", "tools"], "model_info": { "general.name": "A", "qwen35.context_length": 262_144 } }));
        assert!(model.tools && model.most == Some(262_144));
        let model = about("a".into(), 1, &json!({}));
        assert!(!model.tools && model.most.is_none());
    }

    #[test]
    fn the_largest_that_fits_is_suggested() {
        let name = |gb: f64| fitting(Some((gb * f64::from(1 << 30)) as u64)).map(|pick| pick.name);
        assert_eq!([name(4.), name(7.8), name(11.9), name(16.), name(23.6)], [None, Some("qwen3.5:4b"), Some("qwen3.5:9b"), Some("qwen3.5:9b"), Some("qwen3.8:27b")]);
        assert_eq!(fitting(None), None);
        assert_eq!(["a", "b/a", "a:9b", "host:80/a"].map(whole_name), ["a:latest", "b/a:latest", "a:9b", "host:80/a:latest"]);
        assert!(["qwen3.5:9b", "someone/model:tag"].into_iter().all(is_name));
        assert!(["", "-x", "a b", "a\"b", "../x", "http://x"].into_iter().all(|bad| !is_name(bad)));
    }
}
