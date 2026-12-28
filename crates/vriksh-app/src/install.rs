//! Gets an agent's program from its maker, for Vriksh only. It goes into the app's own folder, so the copy that
//! other programs use, the PATH and all settings stay as they are.

use crate::programs::version;
use vriksh_core::agent::AgentKind;
use sha2::{Digest, Sha256, Sha512};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// One file of a maker. Version, size and checksum are fixed here, so another file is never used.
#[derive(Debug, Clone)]
pub struct Source {
    /// `None` is the tool that drives the browser.
    pub kind: Option<AgentKind>,
    pub maker: &'static str,
    /// Where it comes from, in the words of the window.
    pub place: &'static str,
    pub version: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 or SHA-512 in hexadecimal digits, as its length tells.
    pub checksum: String,
    /// The program inside the unpacked file. A file that is the program itself gets this name.
    pub program: &'static str,
}

/// The versions Vriksh was tested with.
pub fn sources() -> Vec<Source> {
    vec![
        Source {
            kind: Some(AgentKind::Claude),
            maker: "Anthropic",
            place: "downloads.claude.ai",
            version: "2.1.358".into(),
            url: "https://downloads.claude.ai/claude-code-releases/2.1.358/win32-x64/claude.exe".into(),
            size: 328_540_832,
            checksum: "3aa9da6362ba934b2fd096415918aab8281aa8c9d0fd03341477de9fbfaf5454".into(),
            program: "claude.exe",
        },
        Source {
            kind: Some(AgentKind::Codex),
            maker: "OpenAI",
            place: "OpenAI's package on registry.npmjs.org",
            version: "0.180.0".into(),
            url: "https://registry.npmjs.org/@openai/codex/-/codex-0.180.0-win32-x64.tgz".into(),
            size: 173_135_347,
            checksum: "77696f2fcf4f1b622a50ea05eba11e18e50ff6cc215dc5c3ae370452a7f4a04c1aea35166c61a98baa67656ba0af852caac1cd70f80c940e499c720d447ea0d1".into(),
            program: "package/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
        },
        Source {
            kind: Some(AgentKind::OpenCode),
            maker: "the OpenCode project",
            place: "its releases on github.com",
            version: "1.18.13".into(),
            url: "https://github.com/anomalyco/opencode/releases/download/v1.18.13/opencode-windows-x64.zip".into(),
            size: 59_735_038,
            checksum: "4cc2bd079255db237def148aa0771d5117e0791b96da2b281891a45a2a7d15e2".into(),
            program: "opencode.exe",
        },
        Source {
            kind: Some(AgentKind::Grok),
            maker: "xAI",
            place: "xAI's package on registry.npmjs.org",
            version: "1.0.116".into(),
            url: "https://registry.npmjs.org/@xai-official/grok-win32-x64/-/grok-win32-x64-1.0.116.tgz".into(),
            size: 56_718_457,
            checksum: "a999f7c2780db9bc9469e65ad7ecb5067fdcdf108c106fdddfc6c2be1729ee5f2327038058bc944e3f7d26fecb3c1679939f78a6d0a98e5ba1fb5cbbf9991a0f".into(),
            program: "package/bin/grok.exe",
        },
    ]
}

/// Drives the browser of the agents. It is a script, so it runs with the Node.js of this PC.
pub fn browser_tool() -> Source {
    Source {
        kind: None,
        maker: "Microsoft",
        place: "Microsoft's package on registry.npmjs.org",
        version: "1.66.1".into(),
        url: "https://registry.npmjs.org/playwright-core/-/playwright-core-1.66.1.tgz".into(),
        size: 3_275_857,
        checksum: "94fe5e7c097e8185a29c0c58e7bc3d366af1f38286e714f1c0d90ca7ec328041555c72cb8d222856a46a5b40e02652dc4ddaf8a8e2a3ca2c8c6f7b4b1f124102".into(),
        program: "package/package.json",
    }
}

fn package_version(file: &Path) -> Option<String> {
    let said: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    said["version"].as_str().map(str::to_owned)
}

/// How far it is. The window reads it, and may ask to stop.
#[derive(Debug, Default)]
pub struct Progress {
    pub loaded: AtomicU64,
    /// Everything is there and is being checked and unpacked.
    pub checking: AtomicBool,
    pub stop: AtomicBool,
}

/// Where the app keeps the programs it got, inside its data folder.
pub fn folder(data: &Path) -> PathBuf {
    data.join("programs")
}

fn name(source: &Source) -> &'static str {
    source.kind.map_or("playwright", AgentKind::id)
}

fn home(source: &Source, data: &Path) -> PathBuf {
    folder(data).join(format!("{}-{}", name(source), source.version))
}

/// The program, if the app has got it before.
pub fn installed(source: &Source, data: &Path) -> Option<PathBuf> {
    Some(home(source, data).join(source.program)).filter(|program| program.is_file())
}

/// Windows' own programs, by their full path, so that nothing else of that name is started.
fn windows_tool(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join(name)
}

/// Loads, checks and unpacks the program and returns where it is. Until all is well, nothing is in its place.
pub fn get(source: &Source, data: &Path, progress: &Progress) -> Result<PathBuf, String> {
    if let Some(program) = installed(source, data) {
        return Ok(program);
    }
    let work = folder(data).join(format!("loading-{}-{}", name(source), std::process::id()));
    let cannot = |error: std::io::Error| format!("The folder for it could not be used: {error}");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(cannot)?;
    let done = get_in(source, data, &work, progress);
    // What was not used is of no use later either.
    let _ = std::fs::remove_dir_all(&work);
    done
}

fn get_in(source: &Source, data: &Path, work: &Path, progress: &Progress) -> Result<PathBuf, String> {
    let file = work.join("file");
    load(&source.url, source.size, &file, progress)?;
    progress.checking.store(true, Ordering::Relaxed);
    if checksum(&file, source.checksum.len()).map_err(|error| format!("The file could not be read: {error}"))? != source.checksum {
        return Err(format!("This is not the file that {} published, so it was not used. Nothing was installed.", source.maker));
    }
    let new = work.join("new");
    std::fs::create_dir_all(&new).map_err(|error| error.to_string())?;
    if source.url.ends_with(".exe") {
        std::fs::rename(&file, new.join(source.program)).map_err(|error| error.to_string())?;
    } else {
        unpack(&file, &new)?;
    }
    expand(&new.join(source.program)).map_err(|error| format!("It could not be unpacked: {error}"))?;
    // A program that Windows blocks, or that does not run here, is better found now.
    let found = match source.kind {
        Some(_) => version(&new.join(source.program)),
        None => package_version(&new.join(source.program)),
    };
    match found {
        Some(found) if found == source.version => {}
        Some(found) => return Err(format!("It says that it is version {found} and not {}, so it was not used.", source.version)),
        None => return Err("It was loaded, but Windows does not let it run. Nothing was installed.".into()),
    }
    if progress.stop.load(Ordering::Relaxed) {
        return Err(String::new());
    }
    let home = home(source, data);
    // Only an incomplete one can be there.
    let _ = std::fs::remove_dir_all(&home);
    settle(&new, &home)?;
    Ok(home.join(source.program))
}

/// Unpacks with the tar of Windows, which also reads ZIP.
pub(crate) fn unpack(file: &Path, new: &Path) -> Result<(), String> {
    let out = Command::new(windows_tool("tar.exe")).arg("-xf").arg(file).arg("-C").arg(new).creation_flags(CREATE_NO_WINDOW).output();
    let out = out.map_err(|error| format!("It could not be unpacked: {error}"))?;
    if !out.status.success() {
        return Err(format!("It could not be unpacked: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// Puts a finished file or folder in its place. Windows may still look at a program that has just run, and does not let its
/// folder move meanwhile.
pub(crate) fn settle(new: &Path, place: &Path) -> Result<(), String> {
    for tries in 0.. {
        match std::fs::rename(new, place) {
            Ok(()) => break,
            Err(_) if tries < 50 => std::thread::sleep(Duration::from_millis(200)),
            Err(error) => return Err(format!("It could not be put in its place: {error}")),
        }
    }
    Ok(())
}

/// xAI packs its program once more inside the package, with Brotli.
fn expand(program: &Path) -> std::io::Result<()> {
    let mut packed = program.as_os_str().to_owned();
    packed.push(".br");
    if program.is_file() || !Path::new(&packed).is_file() {
        return Ok(());
    }
    let from = std::io::BufReader::new(std::fs::File::open(&packed)?);
    std::io::copy(&mut brotli_decompressor::Decompressor::new(from, 1 << 16), &mut std::fs::File::create(program)?)?;
    std::fs::remove_file(&packed)
}

/// The curl of Windows, for this address.
pub(crate) fn curl(url: &str) -> Command {
    let mut command = Command::new(windows_tool("curl.exe"));
    // First of all: do not read the user's own settings for curl.
    command.arg("--disable").args(["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "20"]);
    // A test loads a file of its own. Everything else only comes over an encrypted connection.
    if !url.starts_with("file:") {
        command.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    command.arg(url).stdin(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    command
}

/// Loads a file that has at most this size.
pub(crate) fn load(url: &str, size: u64, file: &Path, progress: &Progress) -> Result<(), String> {
    let mut command = curl(url);
    command.arg("--output").arg(file).stdout(Stdio::null());
    let mut running = command.spawn().map_err(|error| format!("The download could not be started: {error}"))?;
    loop {
        progress.loaded.store(std::fs::metadata(file).map_or(0, |m| m.len()), Ordering::Relaxed);
        let ended = running.try_wait().map_err(|error| error.to_string())?;
        let too_long = progress.loaded.load(Ordering::Relaxed) > size;
        if progress.stop.load(Ordering::Relaxed) || too_long {
            let _ = running.kill();
            let _ = running.wait();
            return Err(if too_long { "The file is larger than it should be, so it was not used.".into() } else { String::new() });
        }
        let Some(status) = ended else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if status.success() {
            return Ok(());
        }
        let mut said = String::new();
        if let Some(mut stderr) = running.stderr.take() {
            let _ = stderr.read_to_string(&mut said);
        }
        let said = said.trim().trim_start_matches("curl: ");
        return Err(format!("The download did not finish. Check your internet connection and try again. {said}"));
    }
}

pub(crate) fn checksum(file: &Path, digits: usize) -> std::io::Result<String> {
    fn of<D: Digest>(mut file: std::fs::File) -> std::io::Result<String> {
        let (mut sum, mut part) = (D::new(), vec![0; 1 << 20]);
        loop {
            let n = file.read(&mut part)?;
            if n == 0 {
                return Ok(sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect());
            }
            sum.update(&part[..n]);
        }
    }
    let file = std::fs::File::open(file)?;
    if digits == 128 { of::<Sha512>(file) } else { of::<Sha256>(file) }
}

/// A file that is only used when it has this size and checksum.
#[derive(Debug, Clone)]
pub struct Part {
    pub url: &'static str,
    pub size: u64,
    pub checksum: &'static str,
    /// Where it goes in its folder. A packed one goes into a folder of this name.
    pub name: &'static str,
    /// The program inside a packed one. It is started once, to see that it runs here.
    pub starts: &'static str,
}

/// How far the setting up is.
#[derive(Default)]
pub struct Setup {
    pub progress: Progress,
    before: AtomicU64,
}

impl Setup {
    pub fn loaded(&self) -> u64 {
        self.before.load(Ordering::Relaxed) + self.progress.loaded.load(Ordering::Relaxed)
    }
}

/// Loads and checks these files. Until one is whole and right, it is not in its place.
pub fn get_parts(parts: &[&Part], home: &Path, setup: &Setup) -> Result<(), String> {
    let Some(first) = parts.first() else { return Ok(()) };
    let work = home.join(format!("loading-{}-{}", std::process::id(), first.name));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|error| format!("The folder for it could not be used: {error}"))?;
    let done = parts.iter().try_for_each(|part| {
        let file = work.join("file");
        load(part.url, part.size, &file, &setup.progress)?;
        if checksum(&file, part.checksum.len()).map_err(|error| format!("The file could not be read: {error}"))? != part.checksum {
            return Err(format!("{} is not the file that its makers published, so it was not used.", part.name));
        }
        let place = home.join(part.name);
        if part.url.ends_with(".zip") {
            let new = work.join("new");
            std::fs::create_dir_all(&new).map_err(|error| error.to_string())?;
            unpack(&file, &new)?;
            starts(&new.join(part.starts))?;
            settle(&new, &place)?;
            let _ = std::fs::remove_file(&file);
        } else {
            settle(&file, &place)?;
        }
        setup.before.fetch_add(part.size, Ordering::Relaxed);
        setup.progress.loaded.store(0, Ordering::Relaxed);
        if setup.progress.stop.load(Ordering::Relaxed) { Err(String::new()) } else { Ok(()) }
    });
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// A program that Windows blocks, or that lacks something, is better found now.
fn starts(cli: &Path) -> Result<(), String> {
    const NO_LIBRARY: i32 = 0xC000_0135_u32 as i32;
    let out = Command::new(cli).arg("--help").creation_flags(CREATE_NO_WINDOW).output();
    match out.map(|out| out.status) {
        Ok(status) if status.success() => Ok(()),
        Ok(status) if status.code() == Some(NO_LIBRARY) => {
            Err("This needs the Visual C++ package of Microsoft, which this PC does not have. Get it from https://aka.ms/vs/17/release/vc_redist.x64.exe and try again.".into())
        }
        Ok(status) => Err(format!("It was loaded, but it does not run on this PC ({status}).")),
        Err(error) => Err(format!("It was loaded, but Windows does not let it run: {error}")),
    }
}

#[test]
fn a_program_that_is_packed_once_more_comes_out_whole() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("a.exe");
    let packed = folder.path().join("a.exe.br");
    std::fs::write(&packed, [27, 199, 0, 248, 165, 65, 202, 228, 232, 132, 106, 81, 64, 127, 10]).unwrap();
    expand(&program).unwrap();
    assert_eq!(std::fs::read_to_string(&program).unwrap(), "tree ".repeat(40));
    assert!(!packed.exists());
    std::fs::write(folder.path().join("b.exe.br"), [1, 2, 3]).unwrap();
    assert!(expand(&folder.path().join("b.exe")).is_err());
}
