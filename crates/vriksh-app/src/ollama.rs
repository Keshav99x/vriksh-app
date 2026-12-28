//! Asks the Ollama of this PC. It never leaves the PC, except that Ollama itself loads a model after a click.

use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vriksh_core::free::{self, Had, Local};

/// How far a download is, and whether the user has stopped it.
#[derive(Debug, Default)]
pub struct Pull {
    pub stop: AtomicBool,
    /// Loaded and whole size of the largest file, in bytes.
    pub far: Mutex<(u64, u64)>,
}

const SILENT: &str = "Ollama does not answer. Start it and try again.";
/// For everything but a download. To make a copy, it only writes a small file.
const PATIENCE: Duration = Duration::from_secs(60);

/// Sends a question and reads up to where the answer begins. It is on this PC, so nothing has to be encrypted, and with
/// the old way of asking the answer comes in one piece and ends with the connection.
fn send(address: &str, how: &str, way: &str, body: Option<&Value>, wait: Duration) -> io::Result<BufReader<TcpStream>> {
    let host = address.trim_start_matches("http://");
    let to = host.parse().map_err(|_| ErrorKind::InvalidInput)?;
    let mut stream = TcpStream::connect_timeout(&to, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let body = body.map(Value::to_string).unwrap_or_default();
    let asks = format!("{how} {way} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    stream.write_all(asks.as_bytes())?;
    let mut from = BufReader::new(stream);
    let mut line = String::new();
    while from.read_line(&mut line)? > 0 && !line.trim().is_empty() {
        line.clear();
    }
    from.get_ref().set_read_timeout(Some(wait))?;
    Ok(from)
}

fn ask(address: &str, how: &str, way: &str, body: Option<&Value>) -> Result<Value, String> {
    let mut said = Vec::new();
    // Windows may end the connection with an error after all of the answer has come, so only the answer counts.
    let _ = send(address, how, way, body, PATIENCE).and_then(|from| from.take(20_000_000).read_to_end(&mut said));
    let said: Value = serde_json::from_slice(&said).unwrap_or_default();
    match said["error"].as_str() {
        Some(error) => Err(format!("Ollama says: {error}")),
        // Deleting has no answer.
        None if said.is_null() && how != "DELETE" => Err(SILENT.into()),
        None => Ok(said),
    }
}

/// The models that are on this PC. `None` if Ollama does not run.
pub fn had(address: &str) -> Option<Vec<Had>> {
    let tags = ask(address, "GET", "/api/tags", None).ok()?;
    let about = |(name, size): (String, u64)| {
        let said = ask(address, "POST", "/api/show", Some(&json!({ "model": name }))).unwrap_or_default();
        free::about(name, size, &said)
    };
    Some(free::had(&tags).into_iter().map(about).collect())
}

/// Makes the copy with more room, or gives the one that is there another room.
pub fn copy(address: &str, model: &Local) -> Result<(), String> {
    // Without the model, Ollama would load it from the internet, and nobody has asked for that.
    ask(address, "POST", "/api/show", Some(&json!({ "model": model.name })))?;
    ask(address, "POST", "/api/create", Some(&json!({ "model": model.copy(), "from": model.name, "parameters": { "num_ctx": model.room }, "stream": false }))).map(drop)
}

/// Deletes the copy. The model itself stays.
pub fn leave(address: &str, model: &Local) -> Result<(), String> {
    ask(address, "DELETE", "/api/delete", Some(&json!({ "model": model.copy() }))).map(drop)
}

/// Lets Ollama load a model. An empty error means that the user has stopped it: what is loaded then stays for the next time.
pub fn pull(address: &str, name: &str, pull: &Pull) -> Result<(), String> {
    // It says something several times a second, except while it checks a large file.
    let mut from = send(address, "POST", "/api/pull", Some(&json!({ "model": name })), Duration::from_millis(100)).map_err(|_| SILENT)?;
    let (mut line, mut heard) = (Vec::new(), Instant::now());
    loop {
        if pull.stop.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        match from.read_until(b'\n', &mut line) {
            // What it has of the line so far stays.
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) && heard.elapsed() < Duration::from_secs(1800) => continue,
            Ok(_) if !line.is_empty() => {}
            _ => return Err("Ollama ended before the model was loaded. Try again, and it goes on from there.".into()),
        }
        heard = Instant::now();
        let said: Value = serde_json::from_slice(&line).unwrap_or_default();
        line.clear();
        if let Some(error) = said["error"].as_str() {
            return Err(if error.contains("file does not exist") { format!("Ollama has no model with the name {name}.") } else { format!("Ollama says: {error}") });
        }
        if said["status"] == "success" {
            return Ok(());
        }
        if let Some(all) = said["total"].as_u64() {
            let mut far = pull.far.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // The small files beside the model would make the bar jump.
            if all >= far.1 {
                *far = (said["completed"].as_u64().unwrap_or_default(), all);
            }
        }
    }
}

/// The memory of the largest graphics card, in bytes.
pub fn card() -> Option<u64> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    // SAFETY: these only read what Windows knows about the cards.
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..).map_while(|n| all.EnumAdapters1(n).ok()).filter_map(|card| card.GetDesc1().ok()).map(|about| about.DedicatedVideoMemory as u64).max()
    }
}
