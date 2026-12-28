//! Where the agents' programs are, and what they are asked outside of a chat.

use crate::app::browsing::Missing;
use crate::extras;
use crate::install::{self, Source};
use crate::keys::Keys;
use vriksh_core::accounts::Account;
use vriksh_core::agent::{use_account, AgentKind};
use vriksh_core::registry::Way;
use vriksh_core::{grok, skills::{self, Theirs}};
use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// The version of each agent that the connection test was run with.
pub fn tested(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "2.1.358",
        AgentKind::Codex => "0.180.0",
        AgentKind::OpenCode => "1.18.13",
        AgentKind::Grok => "1.0.116",
    }
}

/// Saved chats and extra accounts. `VRIKSH_DATA` names another folder, for trying things out.
pub fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("VRIKSH_DATA") {
        return folder.into();
    }
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Vriksh")
}

/// Takes over the data folder from when the app was called CombiAgent. A folder for trying things out has nothing
/// to take over. An error means that the app must not start.
pub fn take_over() -> Result<Option<String>, String> {
    if std::env::var_os("VRIKSH_DATA").is_some() {
        return Ok(None);
    }
    let new = data_folder();
    vriksh_core::moving::move_in(&new.with_file_name("CombiAgent"), &new)
}

#[derive(Debug, Clone, Default)]
pub struct Programs {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub opencode: Option<PathBuf>,
    pub grok: Option<PathBuf>,
    /// This app itself, which reads documents in a process of its own.
    pub own: Option<PathBuf>,
    /// The folder of the model for document search.
    pub model: Option<PathBuf>,
    pub graphify: Option<PathBuf>,
    /// The app's own data folder. Tests have none, so they cannot reach the real accounts.
    pub data: Option<PathBuf>,
    /// Where the makers publish the tested versions. Tests have none, so they load nothing.
    pub sources: Vec<Source>,
    pub browsers: Browsers,
    /// The Downloads folder of Windows. Tests have none, so nothing lands there.
    pub downloads: Option<PathBuf>,
    /// Where Playwright comes from, which drives the browser. Tests have none.
    pub browser_tool: Option<Source>,
    /// Where the extra tools come from. Tests have none.
    pub extras: extras::Sources,
    /// Where servers and skills of others are found. Tests have none.
    pub shops: crate::shops::Shops,
    /// Whether a sign-in may open a window of its own. Not in tests.
    pub windows: bool,
    /// The folder of the memory of all projects. Tests name their own, so they never reach the user's.
    pub memory: Option<PathBuf>,
    /// The keys of added servers. Tests keep them to themselves.
    pub keys: Keys,
    /// Where Vriksh asks for its newest version. Tests have none, and neither has a build of one's own, because a public
    /// version would take its place.
    pub releases: Option<String>,
    /// Whether agents get the short working style of Vriksh. The saved choice is read when the window opens.
    pub short_style: bool,
    /// Agents whose version did not pass its trial.
    pub only_talks: Vec<AgentKind>,
    /// Whether an unknown version is tried. Tests say so when they are about that.
    pub tries: bool,
    /// Where Ollama answers. Tests have none, or a stand-in.
    pub ollama: String,
    /// The models of this PC that the user gave to OpenCode.
    pub local: Vec<vriksh_core::free::Local>,
    /// The folder of the Windows user, to see what the agents have by their own settings. Tests name their own.
    pub user: Option<PathBuf>,
}

/// What the browser of the agents is made of.
#[derive(Debug, Clone, Default)]
pub struct Browsers {
    /// Edge or Chrome, as it is on this PC.
    pub program: Option<PathBuf>,
    pub node: Option<PathBuf>,
    /// The folder of Playwright.
    pub playwright: Option<PathBuf>,
}

impl Browsers {
    fn find(tool: Option<PathBuf>) -> Self {
        let folders = || ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].into_iter().filter_map(std::env::var_os).map(PathBuf::from);
        let program = ["Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe"];
        let node = on_path("node").into_iter().chain(folders().map(|f| f.join("nodejs/node.exe"))).find(|node| node.is_file());
        Self {
            program: program.iter().flat_map(|p| folders().map(move |f| f.join(p))).find(|p| p.is_file()),
            node: node.filter(|node| version(node).and_then(|v| v.split('.').next()?.parse::<u32>().ok()).is_some_and(|v| v >= 20)),
            playwright: tool.and_then(|file| file.parent().map(Path::to_owned)),
        }
    }

    pub fn missing(&self) -> Option<Missing> {
        match self {
            Self { program: None, .. } => Some(Missing::Browser),
            Self { node: None, .. } => Some(Missing::Node),
            Self { playwright: None, .. } => Some(Missing::Tool),
            _ => None,
        }
    }

    /// Cookies and sign-ins of this browser. It never uses the profile of the user's own.
    pub fn profile(data: &Path) -> PathBuf {
        data.join("browser").join("profile")
    }

    /// The command that runs the script.
    pub fn command(&self, data: &Path, port: u16) -> Result<Command, String> {
        let (Some(program), Some(node), Some(playwright)) = (&self.program, &self.node, &self.playwright) else {
            return Err(self.missing().map_or("", Missing::words).into());
        };
        let (profile, script) = (Self::profile(data), data.join("browser").join("browser.js"));
        let write = || std::fs::create_dir_all(&profile).and_then(|()| std::fs::write(&script, vriksh_core::browse::SCRIPT));
        write().map_err(|error| format!("The folder of the browser could not be used: {error}"))?;
        let mut command = Command::new(node);
        // Keys and tokens of the user are of no use to it, so it gets only what programs need to run on Windows.
        command.env_clear();
        for name in [
            "SystemRoot", "windir", "SystemDrive", "PATH", "PATHEXT", "COMSPEC", "TEMP", "TMP", "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "USERNAME", "LOCALAPPDATA",
            "APPDATA", "PROGRAMDATA", "ProgramFiles", "ProgramFiles(x86)", "CommonProgramFiles", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.arg(script).arg(playwright).arg(program).arg(profile).arg(port.to_string()).current_dir(data);
        Ok(command)
    }
}

/// The user may have moved it, so Windows is asked.
fn downloads_folder() -> Option<PathBuf> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG}};
    // SAFETY: Windows gives a text that ends with a zero, which is read before it is given back.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let folder = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        folder
    }
}

/// Shows a file in the Explorer without opening it.
pub fn show_file(file: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // The Explorer wants its own way of writing this, and always says that it failed.
    Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn().map(drop)
}

impl Programs {
    pub fn find() -> Self {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let native = home.join(".local").join("bin").join("claude.exe");
        let (data, sources) = (data_folder(), install::sources());
        let got = |kind| sources.iter().find(|s| s.kind == Some(kind)).and_then(|s| install::installed(s, &data));
        let browser_tool = install::browser_tool();
        let extras = extras::Sources::real();
        let mut browsers = Browsers::find(install::installed(&browser_tool, &data));
        browsers.node = browsers.node.or_else(|| extras::node(&data, &extras));
        Self {
            keys: if std::env::var_os("VRIKSH_DATA").is_some() { Keys::default() } else { Keys::Windows },
            user: Some(home.clone()).filter(|home| home.is_absolute()),
            claude: own_claude().or_else(|| got(AgentKind::Claude)).or_else(|| native.is_file().then_some(native).or_else(|| on_path("claude"))),
            codex: own_codex().or_else(|| got(AgentKind::Codex)).or_else(|| on_path("codex")),
            opencode: got(AgentKind::OpenCode).or_else(|| on_path("opencode")),
            grok: got(AgentKind::Grok).or_else(|| on_path("grok")),
            // Another program that uses this code would do something else when started as a reader.
            own: std::env::current_exe().ok().filter(|exe| exe.file_stem().is_some_and(|name| name.eq_ignore_ascii_case("Vriksh"))),
            model: own_tool("search-model/model.safetensors").and_then(|file| file.parent().map(Path::to_owned)).or_else(|| extras::model(&data)),
            graphify: own_tool("graphify/Scripts/graphify.exe").or_else(|| extras::graphify(&data)),
            browsers,
            extras,
            shops: crate::shops::Shops::real(),
            downloads: downloads_folder(),
            browser_tool: Some(browser_tool),
            data: Some(data),
            sources,
            windows: true,
            releases: (!cfg!(feature = "own-logos")).then(|| crate::release::NEWEST.to_owned()),
            short_style: false,
            only_talks: Vec::new(),
            tries: true,
            ollama: vriksh_core::free::OLLAMA.into(),
            local: Vec::new(),
            // Trying things out must not touch the real one either.
            memory: Some(std::env::var_os("VRIKSH_DATA").map_or(home, PathBuf::from).join(vriksh_core::everywhere::FOLDER)).filter(|folder| folder.is_absolute()),
        }
    }

    /// Whether the agent's program is the app's own copy, and not the one other programs use too.
    pub fn is_own(&self, kind: AgentKind) -> bool {
        let got = self.data.as_deref().map(install::folder);
        self.get(kind).is_some_and(|path| own_tool("").into_iter().chain(got).any(|folder| path.starts_with(folder)))
    }

    pub fn source(&self, kind: AgentKind) -> Option<&Source> {
        self.sources.iter().find(|s| s.kind == Some(kind))
    }

    /// The app got its own copy. All agents of this kind use it from now on.
    pub fn set(&mut self, kind: AgentKind, program: PathBuf) {
        let place = match kind {
            AgentKind::Claude => &mut self.claude,
            AgentKind::Codex => &mut self.codex,
            AgentKind::OpenCode => &mut self.opencode,
            AgentKind::Grok => &mut self.grok,
        };
        *place = Some(program);
    }

    pub fn get(&self, kind: AgentKind) -> Option<&Path> {
        match kind {
            AgentKind::Claude => self.claude.as_deref(),
            AgentKind::Codex => self.codex.as_deref(),
            AgentKind::OpenCode => self.opencode.as_deref(),
            AgentKind::Grok => self.grok.as_deref(),
        }
    }

    /// Where the skills are kept that the user added for all agents.
    pub fn skills(&self) -> Option<PathBuf> {
        self.data.as_ref().map(|data| data.join("tools").join("skills"))
    }

    /// The servers in the settings of an agent, for adding them for all agents.
    pub fn servers_of(&self, account: &Account) -> Vec<(String, Way)> {
        let own = account.folder.as_ref().and_then(|folder| Some(self.data.as_ref()?.join(folder)));
        match &self.user {
            Some(user) if account.folder.is_none() || own.is_some() => skills::servers::servers(account.kind, user, own.as_deref()),
            _ => Vec::new(),
        }
    }

    /// What an agent has by its own settings, by name only.
    pub fn theirs(&self, account: &Account) -> Theirs {
        let own = account.folder.as_ref().and_then(|folder| Some(self.data.as_ref()?.join(folder)));
        match &self.user {
            // An account with a folder of its own that cannot be found has nothing.
            Some(user) if account.folder.is_none() || own.is_some() => skills::theirs(account.kind, user, own.as_deref()),
            _ => Theirs::default(),
        }
    }

    /// Servers for Blender in the settings of Codex itself. Only names that can stand in a setting as they are.
    pub fn own_blenders(&self, account: &Account) -> Vec<String> {
        let mut names = self.theirs(account).servers;
        names.retain(|n| n.contains("blender") && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        names
    }

    /// The program of one connected agent, with the sign-in that belongs to it. Says why there is none.
    pub fn of(&self, account: &Account) -> Result<Cli, String> {
        let name = &account.name;
        let program = account.program.as_deref().or(self.get(account.kind)).ok_or_else(|| format!("{name} was not found on this PC."))?;
        let home = match &account.folder {
            Some(folder) => Some(self.data.as_ref().ok_or("Vriksh has no data folder.")?.join(folder)),
            None => None,
        };
        if let Some(home) = &home {
            std::fs::create_dir_all(home).map_err(|error| format!("The folder for {name} could not be made: {error}"))?;
            if account.kind == AgentKind::Grok {
                grok::prepare(home).map_err(|error| format!("The settings for {name} could not be written: {error}"))?;
            }
        }
        Ok(Cli { kind: account.kind, program: program.to_owned(), home, keeps_variables: !account.leaves_out, windows: self.windows })
    }
}

/// An agent's program together with one sign-in.
#[derive(Debug, Clone)]
pub struct Cli {
    pub kind: AgentKind,
    pub program: PathBuf,
    /// `None` is the sign-in that this PC's own program uses.
    pub home: Option<PathBuf>,
    pub keeps_variables: bool,
    windows: bool,
}

impl Cli {
    fn command(&self, asks: &[&str], window: u32) -> Command {
        let mut command = Command::new(&self.program);
        use_account(&mut command, self.kind, self.home.as_deref(), self.keeps_variables);
        if self.kind == AgentKind::Grok {
            grok::quiet(&mut command);
        }
        command.args(asks).env("DISABLE_AUTOUPDATER", "1").creation_flags(window);
        command
    }

    fn own_window(&self) -> u32 {
        if self.windows { CREATE_NEW_CONSOLE } else { CREATE_NO_WINDOW }
    }

    /// Opens the agent's own sign-in in a console window. What happens there stays between the two.
    pub fn sign_in(&self) -> std::io::Result<Child> {
        let asks: &[&str] = if self.kind == AgentKind::Grok { &["login"] } else { &["auth", "login"] };
        self.command(asks, self.own_window()).spawn()
    }

    /// OpenCode asks for the key of this service in a window of its own. Vriksh never sees it.
    pub fn add_key(&self, service: &str) -> std::io::Result<Child> {
        self.command(&["auth", "login", "--provider", service], self.own_window()).spawn()
    }

    /// The models that OpenCode offers, with what they cost. It asks no model.
    pub fn models(&self) -> Option<Vec<vriksh_core::free::Listed>> {
        let out = self.command(&["models", "--verbose"], CREATE_NO_WINDOW).stdin(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| vriksh_core::free::listed(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Whether the agent's own program says that somebody is signed in, and as whom. It uses no limits.
    /// Codex is not asked here, as it tells by itself.
    pub fn signed_in(&self) -> Option<(bool, String)> {
        let asks: &[&str] = match self.kind {
            AgentKind::Grok => return grok::signed_in(self.command(&[], CREATE_NO_WINDOW)),
            AgentKind::Claude => &["auth", "status", "--json"],
            _ => &["auth", "list"],
        };
        let out = self.command(asks, CREATE_NO_WINDOW).output().ok()?;
        let said = String::from_utf8_lossy(&out.stdout);
        match self.kind {
            AgentKind::Claude => claude_account(&said),
            _ => opencode_account(&said),
        }
    }

    /// The agent's own sign-out. OpenCode asks in a window of its own which provider is meant.
    pub fn sign_out(&self) {
        let window = if self.kind == AgentKind::OpenCode { self.own_window() } else { CREATE_NO_WINDOW };
        let asks: &[&str] = if self.kind == AgentKind::Grok { &["logout"] } else { &["auth", "logout"] };
        let _ = self.command(asks, window).status();
    }
}

/// The app's own copy of Claude Code, if there is one.
fn own_claude() -> Option<PathBuf> {
    own_tool("claude/node_modules/@anthropic-ai/claude-code-win32-x64/claude.exe")
}

/// The app's own copy of Codex.
fn own_codex() -> Option<PathBuf> {
    own_tool("codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe")
}

/// A file in the app's own `tools` folder, beside the program or above it.
pub(crate) fn own_tool(inside: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).take(5).map(|folder| folder.join("tools").join(inside)).find(|path| path.exists())
}

fn on_path(name: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| ["exe", "cmd"].map(|end| folder.join(format!("{name}.{end}"))))
        .find(|path| path.is_file())
}

/// Asks a program for its version, like `2.1.212`.
pub fn version(program: &Path) -> Option<String> {
    let out = Command::new(program).arg("--version").env("GROK_DISABLE_AUTOUPDATER", "1").creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    said.split_whitespace().map(|word| word.trim_start_matches('v')).find(|word| word.starts_with(|c: char| c.is_ascii_digit())).map(str::to_owned)
}

/// Codex's sandbox that needs no Windows accounts and no admin prompt.
pub const CODEX_SANDBOX: &str = "windows.sandbox=\"mxc\"";

/// Whether that sandbox can run a command on this PC. Uses none of the account's limits.
pub fn codex_sandbox_works(program: &Path) -> bool {
    let mut command = Command::new(program);
    command.args(["sandbox", "-c", CODEX_SANDBOX, "--", "cmd.exe", "/c", "exit 0"]).creation_flags(CREATE_NO_WINDOW);
    command.output().is_ok_and(|out| out.status.success())
}

/// Opens a file or folder in the program Windows uses for it.
pub fn open(path: impl AsRef<OsStr>) -> std::io::Result<()> {
    Command::new("explorer.exe").arg(path).spawn().map(drop)
}

fn claude_account(said: &str) -> Option<(bool, String)> {
    let said: serde_json::Value = serde_json::from_str(said).ok()?;
    Some((said["loggedIn"].as_bool()?, said["email"].as_str().unwrap_or_default().to_owned()))
}

/// OpenCode has no account of its own. It counts the providers that it can sign in with.
fn opencode_account(said: &str) -> Option<(bool, String)> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let at = words.iter().rposition(|word| word.starts_with("credential"))?;
    // A colour code may stand right before the number, and ends in a letter.
    let count: u32 = words[at.checked_sub(1)?].rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    Some((count > 0, format!("{count} provider{} signed in", if count == 1 { "" } else { "s" })))
}

#[test]
fn what_the_programs_say_about_their_accounts() {
    assert_eq!(claude_account(r#"{"loggedIn":true,"email":"me@example.com"}"#), Some((true, "me@example.com".into())));
    assert_eq!(claude_account(r#"{"loggedIn":false}"#), Some((false, String::new())));
    assert_eq!(claude_account("an error"), None);
    assert_eq!(opencode_account("Credentials auth.json\n\u{2514}  0 credentials"), Some((false, "0 providers signed in".into())));
    assert_eq!(opencode_account("x\n\u{1b}[90m2 credentials\n"), Some((true, "2 providers signed in".into())));
    assert_eq!(opencode_account(""), None);
}
