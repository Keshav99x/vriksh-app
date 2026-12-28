//! Finds the newest version of an agent's program at its maker. The version, the address and the checksum come from the
//! same place as the tested one, and the file is checked with them as always.

use crate::install::{self, Source};
use base64::Engine;
use serde_json::Value;
use std::process::Stdio;
use vriksh_core::agent::AgentKind;

/// No program of an agent is nearly as large.
const MOST: u64 = 1_500_000_000;

fn ask(page: &str, size: bool) -> Result<String, String> {
    let mut command = install::curl(page);
    if size {
        // Only the first byte. Not every server tells the size when it is asked for nothing but that.
        command.args(["--range", "0-0", "--max-filesize", "1000", "--dump-header", "-", "--output", "NUL"]);
    }
    let out = command.args(["--max-time", "30", "--user-agent", "Vriksh"]).stdout(Stdio::piped()).output().map_err(|error| error.to_string())?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(format!("The maker could not be asked. Check your internet connection and try again. {}", said.trim().trim_start_matches("curl: ")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn json(page: &str) -> Result<Value, String> {
    serde_json::from_str(&ask(page, false)?).map_err(|_| "The maker gave an answer that Vriksh does not understand.".into())
}

/// The numbers of a version. One that is only for testing has letters and is not taken.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let numbers: Option<Vec<u32>> = version.split('.').map(|n| n.parse().ok()).collect();
    numbers.filter(|n| n.len() == 3)
}

pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(new), Some(old)) if new > old)
}

/// The newest version of this program, if it is newer than the one that is used.
pub fn look(tested: &Source, now: &str) -> Result<Option<Source>, String> {
    let odd = || "The maker gave an answer that Vriksh does not understand.".to_owned();
    let text = |value: &Value| value.as_str().map(str::to_owned).ok_or_else(odd);
    let newer = |version: &str| is_newer(version, now);
    let (version, url, size, checksum) = match tested.kind.ok_or_else(odd)? {
        AgentKind::Claude => {
            const FROM: &str = "https://downloads.claude.ai/claude-code-releases";
            let version = ask(&format!("{FROM}/latest"), false)?.trim().to_owned();
            if !newer(&version) {
                return Ok(None);
            }
            let about = json(&format!("{FROM}/{version}/manifest.json"))?;
            let file = &about["platforms"]["win32-x64"];
            (version.clone(), format!("{FROM}/{version}/win32-x64/claude.exe"), file["size"].as_u64(), text(&file["checksum"])?)
        }
        AgentKind::OpenCode => {
            let about = json("https://api.github.com/repos/anomalyco/opencode/releases/latest")?;
            let version = text(&about["tag_name"])?.trim_start_matches('v').to_owned();
            if !newer(&version) {
                return Ok(None);
            }
            let file = about["assets"].as_array().into_iter().flatten().find(|file| file["name"] == "opencode-windows-x64.zip").ok_or_else(odd)?;
            let checksum = text(&file["digest"])?.strip_prefix("sha256:").ok_or_else(odd)?.to_owned();
            (version, text(&file["browser_download_url"])?, file["size"].as_u64(), checksum)
        }
        kind => {
            const FROM: &str = "https://registry.npmjs.org";
            let about = if kind == AgentKind::Codex {
                json(&format!("{FROM}/@openai/codex/win32-x64"))?
            } else {
                // The newest one for Windows alone can carry an old mark, so the package for all systems says which it is.
                let version = text(&json(&format!("{FROM}/@xai-official/grok/latest"))?["version"])?;
                if !newer(&version) {
                    return Ok(None);
                }
                json(&format!("{FROM}/@xai-official/grok-win32-x64/{version}"))?
            };
            let version = text(&about["version"])?.trim_end_matches("-win32-x64").to_owned();
            if !newer(&version) {
                return Ok(None);
            }
            let sum = text(&about["dist"]["integrity"])?;
            let sum = base64::engine::general_purpose::STANDARD.decode(sum.strip_prefix("sha512-").ok_or_else(odd)?).map_err(|_| odd())?;
            let url = text(&about["dist"]["tarball"])?;
            let size = length(&ask(&url, true)?);
            (version, url, size, sum.iter().map(|byte| format!("{byte:02x}")).collect())
        }
    };
    let found = Source { version, url, size: size.ok_or_else(odd)?, checksum, ..tested.clone() };
    if comes_from_there(&found, tested) { Ok(Some(found)) } else { Err(odd()) }
}

/// The size of the whole file, from what a server tells with its first byte.
fn length(head: &str) -> Option<u64> {
    let of = |line: &str| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("content-range"))?.1.rsplit_once('/')?.1.trim().parse().ok();
    head.lines().filter_map(of).last()
}

/// The same host and folder as the tested one, and a checksum of the same kind.
fn comes_from_there(found: &Source, tested: &Source) -> bool {
    let place = |source: &Source| source.url.replace(&source.version, "").split('/').take(5).map(str::to_owned).collect::<Vec<_>>();
    let hexadecimal = found.checksum.bytes().all(|b| b.is_ascii_hexdigit()) && found.checksum.len() == tested.checksum.len();
    place(found) == place(tested) && hexadecimal && found.size > 0 && found.size < MOST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_and_newer_version_counts() {
        for (version, than, newer) in [
            ("0.181.0", "0.180.0", true), ("0.180.0", "0.180.0", false), ("0.99.0", "0.180.0", false), ("1.0.0", "0.180.0", true),
            ("0.181.0-alpha.32", "0.180.0", false), ("0.181", "0.180.0", false), ("", "0.180.0", false),
        ] {
            assert_eq!(is_newer(version, than), newer, "{version}");
        }
    }

    #[test]
    fn it_must_come_from_the_same_place() {
        for tested in install::sources() {
            let new = Source { version: "99.0.0".into(), url: tested.url.replace(&tested.version, "99.0.0"), ..tested.clone() };
            assert!(comes_from_there(&new, &tested), "{}", tested.url);
            assert!(!comes_from_there(&Source { url: "https://elsewhere.example/a/b/c".into(), ..new.clone() }, &tested));
            assert!(!comes_from_there(&Source { checksum: "abc".into(), ..new.clone() }, &tested));
            assert!(!comes_from_there(&Source { size: MOST, ..new }, &tested));
        }
        assert_eq!(length("HTTP/2 302\r\ncontent-length: 0\r\n\r\nHTTP/2 206\r\ncontent-length: 1\r\nContent-Range: bytes 0-0/123\r\n"), Some(123));
    }

    /// Asks the real makers. It loads nothing.
    #[test]
    #[ignore = "asks the makers"]
    fn the_makers_answer() {
        for tested in install::sources() {
            let found = look(&tested, "0.0.1").unwrap().expect("something newer than nothing");
            println!("{:?} {} {} {}", tested.kind, found.version, found.size, found.url);
            assert_eq!(look(&tested, "999.0.0").unwrap().map(|s| s.version), None);
        }
    }
}
