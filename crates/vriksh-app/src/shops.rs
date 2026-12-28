//! Asks the official list of MCP servers, and gets skills from GitHub to look at. Nothing of it is run.

use crate::install::{self, Progress};
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use vriksh_core::registry::{self, Found};
use vriksh_core::skills::shared::{self, Address, Shelf};

/// Where things are found. Tests have files of their own.
#[derive(Debug, Clone, Default)]
pub struct Shops {
    pub servers: String,
    pub skills: String,
}

impl Shops {
    pub fn real() -> Self {
        Self { servers: "https://registry.modelcontextprotocol.io/v0.1/servers".into(), skills: "https://codeload.github.com".into() }
    }
}

/// The list answers a hundred at a time, in the order of the names.
const PAGES: usize = 4;
/// More than that is no place for skills.
const LARGEST: u64 = 200_000_000;

fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The servers whose names have these words in them.
pub fn servers(shops: &Shops, words: &str) -> Result<Vec<Found>, String> {
    let (mut all, mut next) = (Vec::new(), None::<String>);
    for _ in 0..PAGES {
        let mut page = shops.servers.clone();
        if !page.starts_with("file:") {
            page.push_str(&format!("?version=latest&limit=100&search={}", encoded(words)));
            page.extend(next.iter().map(|next| format!("&cursor={}", encoded(next))));
        }
        let mut command = install::curl(&page);
        let out = command.args(["--max-time", "30", "--max-filesize", "20000000", "--user-agent", "Vriksh"]).stdout(Stdio::piped()).output().map_err(|error| error.to_string())?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            return Err(format!("The list could not be asked. Check your internet connection and try again. {}", said.trim().trim_start_matches("curl: ")));
        }
        let said: Value = serde_json::from_slice(&out.stdout).map_err(|_| "The list gave an answer that Vriksh does not understand.")?;
        let (found, more) = registry::read(&said);
        all.extend(found);
        next = more.filter(|_| !page.starts_with("file:"));
        if next.is_none() {
            break;
        }
    }
    registry::sort(&mut all, words);
    Ok(all)
}

/// Loads what is at this place into a folder of its own, which is emptied first.
pub fn skills(shops: &Shops, address: &Address, look: &Path, progress: &Progress) -> Result<Shelf, String> {
    let cannot = |error: std::io::Error| format!("The folder for it could not be used: {error}");
    clear(look);
    // Named like the place, because that is the name of a skill that has none.
    let into = look.join(&address.name);
    std::fs::create_dir_all(&into).map_err(cannot)?;
    let file = look.join("loaded.zip");
    let from = format!("{}/{}/{}/zip/{}", shops.skills, address.owner, address.name, address.at);
    install::load(&from, LARGEST, &file, progress).map_err(|error| {
        if error.contains("404") { format!("There is no {}/{} at GitHub, or it is private.", address.owner, address.name) } else { error }
    })?;
    progress.checking.store(true, std::sync::atomic::Ordering::Relaxed);
    let shelf = std::fs::File::open(&file).map_err(cannot).and_then(|package| shared::unpack(std::io::BufReader::new(package), address, &into));
    let _ = std::fs::remove_file(&file);
    shelf
}

/// Nothing stays of what was only looked at.
pub fn clear(look: &Path) {
    let _ = std::fs::remove_dir_all(look);
}

/// Asks the real list, and loads from the real GitHub. Run it by hand.
#[test]
#[ignore = "goes online"]
fn the_real_ones_answer() {
    let found = servers(&Shops::real(), "notion").unwrap();
    println!("{} servers, first {} by {}: {:?}", found.len(), found[0].name, found[0].from, found[0].ways);
    assert_eq!(found[0].name, "com.notion/mcp");
    let folder = tempfile::tempdir().unwrap();
    for (place, _) in shared::KNOWN {
        let shelf = skills(&Shops::real(), &shared::address(place).unwrap(), &folder.path().join("look"), &Progress::default()).unwrap();
        println!("{place}: {} skills at {}", shelf.skills.len(), shelf.commit);
        assert!(shelf.skills.len() > 5 && shelf.commit.len() == 40);
    }
    let none = shared::address("anthropics/there-is-no-such-place").unwrap();
    assert!(skills(&Shops::real(), &none, &folder.path().join("look"), &Progress::default()).unwrap_err().contains("There is no"));
}
