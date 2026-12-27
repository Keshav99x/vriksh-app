//! Asks GitHub for the newest public version of Vriksh, and makes it ready beside the app. `update` takes it at the
//! next start.

use crate::install::{self, Progress};
use crate::update;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::Ordering;

pub const HOME: &str = "https://github.com/Keshav99x/vriksh-app";
pub const NEWEST: &str = "https://api.github.com/repos/Keshav99x/vriksh-app/releases/latest";
/// Vriksh has about 26 MB. Nothing that is much larger can be it.
const LARGEST: u64 = 200_000_000;

/// A published version that is newer than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 in hexadecimal digits, as GitHub found it.
    pub checksum: String,
}

/// `0.25.0` as numbers. Anything else is not a version of Vriksh.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let parts: Option<Vec<u64>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

/// What the answer of GitHub offers to someone with this version. The program is added to a release some minutes after
/// it was published, so until then there is nothing.
fn offered(answer: &str, mine: &str, from: &str) -> Result<Option<Release>, String> {
    let answer: serde_json::Value = serde_json::from_str(answer).map_err(|_| "GitHub gave an answer that Vriksh cannot read.")?;
    let version = answer["tag_name"].as_str().map(|tag| tag.trim_start_matches('v')).unwrap_or_default();
    let (Some(new), Some(old)) = (numbers(version), numbers(mine)) else { return Err("GitHub named no version of Vriksh.".into()) };
    if new <= old {
        return Ok(None);
    }
    let Some(file) = answer["assets"].as_array().into_iter().flatten().find(|file| file["name"] == "Vriksh.exe") else { return Ok(None) };
    let url = file["browser_download_url"].as_str().filter(|url| url.starts_with(from));
    let checksum = file["digest"].as_str().and_then(|sum| sum.strip_prefix("sha256:")).filter(|sum| sum.len() == 64);
    let size = file["size"].as_u64().filter(|size| (1..=LARGEST).contains(size));
    let (Some(url), Some(checksum), Some(size)) = (url, checksum, size) else { return Err(format!("Vriksh {version} is out, but its file cannot be checked. Get it from its page.")) };
    Ok(Some(Release { version: version.into(), url: url.into(), size, checksum: checksum.to_lowercase() }))
}

/// Asks this address. It gets nothing but the question.
pub fn newer(page: &str) -> Result<Option<Release>, String> {
    newer_than(page, env!("CARGO_PKG_VERSION"))
}

pub fn newer_than(page: &str, mine: &str) -> Result<Option<Release>, String> {
    let out = install::curl(page).args(["--max-time", "30", "--user-agent", "Vriksh"]).stdout(Stdio::piped()).output();
    let out = out.map_err(|error| format!("GitHub could not be asked: {error}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(format!("GitHub could not be asked. Check your internet connection and try again. {}", said.trim().trim_start_matches("curl: ")));
    }
    // A test has its files on this PC.
    let from = if page.starts_with("file:") { "file:".to_owned() } else { format!("{HOME}/releases/download/") };
    offered(&String::from_utf8_lossy(&out.stdout), mine, &from)
}

/// Loads and checks it, and puts it where the next start takes it. An error without words means that the user stopped it.
pub fn get(release: &Release, app: &Path, progress: &Progress) -> Result<(), String> {
    let folder = app.with_file_name(update::FOLDER);
    let cannot = |error: std::io::Error| format!("Vriksh cannot write in its own folder, {}. Move it to a folder of yours, or allow it in Windows Security. {error}", folder.display());
    std::fs::create_dir_all(&folder).map_err(cannot)?;
    let file = folder.join("loading.exe");
    let done = install::load(&release.url, release.size, &file, progress).and_then(|()| {
        progress.checking.store(true, Ordering::Relaxed);
        if install::checksum(&file, release.checksum.len()).map_err(cannot)? != release.checksum {
            return Err("This is not the file that was published, so it was not used. Nothing was changed.".into());
        }
        if progress.stop.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        update::make_ready(app, &file, &release.checksum).map_err(cannot)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&file);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: &str = "https://github.com/Keshav99x/vriksh-app/releases/download/";

    fn answer(tag: &str, url: &str, digest: &str) -> String {
        serde_json::json!({ "tag_name": tag, "assets": [{ "name": "Vriksh.zip" }, { "name": "Vriksh.exe", "browser_download_url": url, "digest": digest, "size": 5 }] }).to_string()
    }

    #[test]
    fn only_a_newer_version_with_a_file_that_can_be_checked_is_offered() {
        let (url, sum) = (format!("{FROM}v0.30.0/Vriksh.exe"), "AB".repeat(32));
        let good = answer("v0.30.0", &url, &format!("sha256:{sum}"));
        let offer = offered(&good, "0.9.12", FROM).unwrap().unwrap();
        assert_eq!(offer, Release { version: "0.30.0".into(), url: url.clone(), size: 5, checksum: "ab".repeat(32) });
        for mine in ["0.30.0", "0.31.0", "1.0.0"] {
            assert_eq!(offered(&good, mine, FROM), Ok(None), "{mine}");
        }
        // GitHub still builds it.
        assert_eq!(offered(r#"{"tag_name":"v0.30.0","assets":[]}"#, "0.9.12", FROM), Ok(None));
        let bad = [answer("v0.30.0", "https://elsewhere.example/Vriksh.exe", &format!("sha256:{sum}")), answer("v0.30.0", &url, ""), answer("newest", &url, &sum), "no".into()];
        for bad in bad {
            assert!(offered(&bad, "0.9.12", FROM).is_err(), "{bad}");
        }
    }
}
