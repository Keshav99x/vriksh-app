//! Speech to text on this PC with Whisper: a build for NVIDIA cards, or one that needs only the processor. Vriksh gets either
//! after a click that names its size. The first can also come from `scripts/get-whisper.ps1`, as it did before 0.31.

use crate::install::{self, Part, Setup};
use crate::programs;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Whisper hears at this rate.
pub const RATE: usize = 16_000;

const CLI: &str = "Release\\whisper-cli.exe";

const PROGRAM: Part = Part {
    url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
    size: 9_168_428,
    checksum: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
    name: "whisper-b5907",
    starts: CLI,
};
const QUICK: Part = Part {
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
    size: 59_707_625,
    checksum: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    name: "base-q5_1.bin",
    starts: "",
};
const EXACT: Part = Part {
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
    size: 190_085_487,
    checksum: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    name: "small-q5_1.bin",
    starts: "",
};
const CARD_PROGRAM: Part = Part {
    url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip",
    size: 735_571_214,
    checksum: "34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039",
    name: "whisper-cuda-b5907",
    starts: CLI,
};
const TURBO: Part = Part {
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
    size: 574_041_195,
    checksum: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    name: "turbo-q5_0.bin",
    starts: "",
};

/// What was chosen in the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    /// With a card: Whisper Small in place of Turbo.
    pub small: bool,
    /// Without a card: the larger model.
    pub exact: bool,
    /// A language, or nothing if Whisper finds out by itself.
    pub language: Option<String>,
    /// The words are shown only at the end.
    pub no_live: bool,
    /// Names and words that Whisper would write wrong otherwise.
    pub words: String,
}

#[derive(Clone, Debug)]
pub struct Engine {
    cli: PathBuf,
    model: PathBuf,
    /// For the words that are shown while someone speaks.
    live: PathBuf,
    /// It has a graphics card, and reads a long recording at once in no time.
    pub card: bool,
}

/// The copy for NVIDIA cards, whole: its program and both models.
fn on_card(data: Option<&Path>) -> Option<[PathBuf; 3]> {
    let home = home(data?);
    let all = [home.join(CARD_PROGRAM.name).join(CLI), home.join(TURBO.name), home.join(EXACT.name)];
    all.iter().all(|file| file.is_file()).then_some(all)
}

/// Whether this PC has the copy for NVIDIA cards.
pub fn has_card(data: Option<&Path>) -> bool {
    programs::own_tool("whisper/Release/whisper-cli.exe").is_some() || on_card(data).is_some()
}

/// Whether there is an NVIDIA card with its driver.
pub fn card_here() -> bool {
    std::env::var_os("SystemRoot").is_some_and(|windows| Path::new(&windows).join("System32\\nvcuda.dll").is_file())
}

/// Without that program, the way for the processor is used again.
pub fn leave_card(data: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(home(data).join(CARD_PROGRAM.name))
}

/// Whether Vriksh itself got the copy for the card, and not a script.
pub fn got_card(data: &Path) -> bool {
    programs::own_tool("whisper/Release/whisper-cli.exe").is_none() && on_card(Some(data)).is_some()
}

fn home(data: &Path) -> PathBuf {
    data.join("dictation")
}

pub fn engine(choice: &Choice, data: Option<&Path>) -> Result<Engine, String> {
    if let Some(cli) = programs::own_tool("whisper/Release/whisper-cli.exe") {
        let model = programs::own_tool(if choice.small { "whisper/small.bin" } else { "whisper/turbo.bin" });
        let model = model.ok_or("A model of Whisper is missing. Run the script get-whisper.ps1 of Vriksh again, or choose the other model in Settings.")?;
        let live = programs::own_tool("whisper/small.bin").unwrap_or_else(|| model.clone());
        return Ok(Engine { cli, model, live, card: true });
    }
    if let Some([cli, turbo, small]) = on_card(data) {
        return Ok(Engine { cli, model: if choice.small { small.clone() } else { turbo }, live: small, card: true });
    }
    let home = home(data.ok_or("Vriksh has no folder of its own here.")?);
    let (cli, model) = (home.join(PROGRAM.name).join(CLI), home.join(model(choice.exact).name));
    if !cli.is_file() || !model.is_file() {
        return Err("Dictation is not set up on this PC yet. Vriksh gets it for you in Settings, under Dictation. It runs on this PC and sends nothing out.".into());
    }
    let quick = home.join(QUICK.name);
    Ok(Engine { cli, live: if quick.is_file() { quick } else { model.clone() }, model, card: false })
}

fn model(exact: bool) -> &'static Part {
    if exact { &EXACT } else { &QUICK }
}

/// Which way it is set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Quick,
    Exact,
    /// With an NVIDIA card.
    Card,
}

/// What has to be loaded for it, in bytes.
pub fn missing(way: Way, data: &Path) -> u64 {
    parts(way, data).iter().map(|part| part.size).sum()
}

fn parts(way: Way, data: &Path) -> Vec<&'static Part> {
    // The quick model also shows the words while someone speaks.
    let all: &[&Part] = match way {
        Way::Quick => &[&PROGRAM, &QUICK],
        Way::Exact => &[&PROGRAM, &QUICK, &EXACT],
        Way::Card => &[&CARD_PROGRAM, &TURBO, &EXACT],
    };
    all.iter().copied().filter(|part| !home(data).join(part.name).exists()).collect()
}

/// Loads and checks what is missing. Until a part is whole and right, it is not in its place.
pub fn get(way: Way, data: &Path, setup: &Setup) -> Result<(), String> {
    install::get_parts(&parts(way, data), &home(data), setup)
}

/// Half of the threads that Windows shows are the cores that count.
fn threads() -> usize {
    (std::thread::available_parallelism().map_or(4, |all| all.get()) / 2).clamp(2, 8)
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// As exact as the model can.
    Full,
    /// While someone still speaks: quicker, and a word may be wrong.
    Live,
}

impl Engine {
    /// The words of a recording, or nothing in them. `stop` ends it early.
    pub fn read(&self, samples: &[f32], rate: u32, language: Option<&str>, known: &str, how: How, stop: &AtomicBool) -> Result<String, String> {
        let mut command = Command::new(&self.cli);
        command.current_dir(self.cli.parent().unwrap_or(Path::new("."))).creation_flags(CREATE_NO_WINDOW);
        command.arg("-m").arg(if how == How::Live { &self.live } else { &self.model });
        // A recording from "-" is taken to mean that the results go there too, and then only those of a kind that was named are written.
        command.args(["-l", language.unwrap_or("auto"), "-nt", "-np", "-otxt", "-f", "-"]);
        let known = known_words(known);
        if !known.is_empty() {
            command.args(["--prompt", &known]);
        }
        if !self.card {
            command.arg("-t").arg(threads().to_string());
        }
        if how == How::Live {
            // Whisper always reads 30 seconds, which are 1500 steps, unless it is told that fewer are filled.
            let filled = samples.len() * 50 / rate.max(1) as usize;
            command.arg("-ac").arg((filled + 100).clamp(300, 1500).to_string());
        }
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|error| error.to_string())?;
        let (Some(mut stdin), Some(mut stdout)) = (process.stdin.take(), process.stdout.take()) else { return Err("Whisper has no output.".into()) };
        let sound = wave(samples, rate);
        // It may end before it has taken all.
        let giving = std::thread::spawn(move || stdin.write_all(&sound).is_ok());
        let hearing = std::thread::spawn(move || {
            let mut said = Vec::new();
            stdout.read_to_end(&mut said).map(|_| said)
        });
        let status = loop {
            if stop.load(Ordering::Relaxed) {
                let _ = process.kill();
                let _ = process.wait();
                return Err(String::new());
            }
            match process.try_wait().map_err(|error| error.to_string())? {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let said = hearing.join().ok().and_then(Result::ok);
        let given = giving.join().unwrap_or(false);
        let Some(said) = said.filter(|_| given && status.success()) else {
            return Err(if self.card { "Whisper failed. Try the smaller model in Settings.".into() } else { format!("Whisper failed ({status}).") });
        };
        Ok(String::from_utf8_lossy(&said).split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

/// The user's own words as one line. Whisper takes them for what was said before, and has room for only so many.
fn known_words(all: &str) -> String {
    const ROOM: usize = 600;
    let mut line = String::new();
    for word in all.split([',', ';', '\n']).map(|word| word.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|word| !word.is_empty()) {
        if line.len() + word.len() + 2 > ROOM {
            break;
        }
        line.push_str(if line.is_empty() { "" } else { ", " });
        line.push_str(&word);
    }
    if !line.is_empty() {
        line.push('.');
    }
    line
}

/// Whether someone may have spoken. Whisper makes up words for silence.
pub fn has_speech(samples: &[f32], rate: u32) -> bool {
    samples.len() >= rate as usize / 3 && samples.iter().any(|sample| sample.abs() > 0.003)
}

/// Notes of Whisper such as "[BLANK_AUDIO]" or "(music)" are not words that someone said.
pub fn without_notes(text: &str) -> String {
    let whole = |open, close| text.starts_with(open) && text.ends_with(close) && text.matches(open).count() == 1;
    if whole('[', ']') || whole('(', ')') || whole('*', '*') { String::new() } else { text.to_owned() }
}

/// How loud each twentieth of a second is.
fn loud(samples: &[f32], rate: u32) -> Vec<f32> {
    samples.chunks((rate as usize / 20).max(1)).map(|part| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt()).collect()
}

/// Where a recording can be cut without cutting a word: in the middle of its last pause, if enough was said before it.
/// Without a pause for a long time, it is the quietest place near the end.
pub fn cut(samples: &[f32], rate: u32) -> Option<usize> {
    const PER_SECOND: usize = 20;
    const PAUSE: usize = PER_SECOND * 7 / 10;
    const LEAST: usize = PER_SECOND * 4;
    const MOST: usize = PER_SECOND * 24;
    let loud = loud(samples, rate);
    if loud.len() < LEAST + PAUSE {
        return None;
    }
    let mut sorted = loud.clone();
    sorted.sort_by(f32::total_cmp);
    // The usual voice, and not one knock on the table.
    let quiet = (sorted[sorted.len() * 9 / 10] * 0.12).max(0.002);
    let mut long = 0;
    for at in (LEAST..loud.len()).rev() {
        long = if loud[at] < quiet { long + 1 } else { 0 };
        if long >= PAUSE {
            return Some((at + long / 2) * samples.len() / loud.len());
        }
    }
    if loud.len() < MOST {
        return None;
    }
    let from = loud.len() - PER_SECOND * 10;
    let quietest = (from..loud.len() - PER_SECOND).min_by(|a, b| loud[*a].total_cmp(&loud[*b]))?;
    Some((quietest * 2 + 1) * samples.len() / (loud.len() * 2))
}

pub fn wave(samples: &[f32], rate: u32) -> Vec<u8> {
    let n = samples.len() * RATE / rate as usize;
    let len = (n * 2) as u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for v in [16u32, 0x00010001, 16000, 32000, 0x00100002] {
        wav.extend(v.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(len.to_le_bytes());
    for i in 0..n {
        let start = i * rate as usize / RATE;
        let end = ((i + 1) * rate as usize / RATE).max(start + 1);
        let sample = samples[start..end].iter().sum::<f32>() / (end - start) as f32;
        wav.extend(((sample * 32767.) as i16).to_le_bytes());
    }
    wav
}

/// The languages that are offered, with the short names that Whisper knows. All others come with "Detect".
pub const LANGUAGES: [(&str, &str); 36] = [
    ("ar", "Arabic"), ("bn", "Bengali"), ("zh", "Chinese"), ("cs", "Czech"), ("da", "Danish"), ("nl", "Dutch"), ("en", "English"), ("fi", "Finnish"),
    ("fr", "French"), ("de", "German"), ("el", "Greek"), ("gu", "Gujarati"), ("he", "Hebrew"), ("hi", "Hindi"), ("hu", "Hungarian"), ("id", "Indonesian"),
    ("it", "Italian"), ("ja", "Japanese"), ("kn", "Kannada"), ("ko", "Korean"), ("ml", "Malayalam"), ("mr", "Marathi"), ("no", "Norwegian"), ("fa", "Persian"),
    ("pl", "Polish"), ("pt", "Portuguese"), ("pa", "Punjabi"), ("ro", "Romanian"), ("ru", "Russian"), ("es", "Spanish"), ("sv", "Swedish"), ("ta", "Tamil"),
    ("te", "Telugu"), ("tr", "Turkish"), ("uk", "Ukrainian"), ("ur", "Urdu"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_mono_pcm() {
        let bytes = wave(&vec![0.5; 48000], 48000);
        assert_eq!(bytes.len(), 32044);
        assert_eq!(&bytes[40..44], &32000u32.to_le_bytes());
        assert_eq!(&bytes[44..46], &16383i16.to_le_bytes());
    }

    fn sound(parts: &[(f32, f32)]) -> Vec<f32> {
        parts.iter().flat_map(|(seconds, high)| (0..(seconds * 1600.) as usize).map(move |n| (n as f32 * 0.7).sin() * high)).collect()
    }

    #[test]
    fn it_is_cut_in_a_pause_and_never_in_a_word() {
        let second = |at: Option<usize>| at.map(|at| at as f32 / 1600.);
        assert_eq!(cut(&sound(&[(3., 0.3), (1., 0.), (1., 0.3)]), 1600), None, "too little was said");
        let at = second(cut(&sound(&[(6., 0.3), (1., 0.001), (2., 0.3)]), 1600)).unwrap();
        assert!((6.2..6.8).contains(&at), "{at}");
        assert_eq!(cut(&sound(&[(6., 0.3), (0.3, 0.), (6., 0.3)]), 1600), None, "a short breath is no pause");
        let at = second(cut(&sound(&[(20., 0.3), (0.2, 0.05), (5., 0.3)]), 1600)).unwrap();
        assert!((20.0..20.2).contains(&at), "{at}");
        // Someone who speaks softly is heard, too.
        assert!(cut(&sound(&[(6., 0.02), (1., 0.0005), (2., 0.02)]), 1600).is_some());
        assert_eq!(cut(&[], 1600), None);
    }

    #[test]
    fn the_words_of_the_user_become_one_short_line() {
        assert_eq!(known_words(" Vriksh, Codex\nKeshava  K;; ,"), "Vriksh, Codex, Keshava K.");
        assert_eq!(known_words(" \n"), "");
        assert!(known_words(&"a long word, ".repeat(500)).len() < 610);
    }

    #[test]
    fn notes_of_whisper_are_no_words() {
        assert_eq!(without_notes("[BLANK_AUDIO]"), "");
        assert_eq!(without_notes("(music)"), "");
        assert_eq!(without_notes("Look (here)"), "Look (here)");
        assert_eq!(without_notes("(a) or (b)"), "(a) or (b)");
    }

    /// Loads the real files and reads a real recording: VRIKSH_SPEECH is a WAV with 16 bits, one channel and 16 kHz.
    #[test]
    #[ignore = "loads 70 MB"]
    fn a_pc_without_a_card_is_set_up_and_understands() {
        let folder = tempfile::tempdir().unwrap();
        let wav = std::fs::read(std::env::var_os("VRIKSH_SPEECH").expect("a recording")).unwrap();
        let samples: Vec<f32> = wav[44..].chunks_exact(2).map(|two| f32::from(i16::from_le_bytes([two[0], two[1]])) / 32768.).collect();
        let setup = Setup::default();
        let all = missing(Way::Quick, folder.path());
        get(Way::Quick, folder.path(), &setup).unwrap();
        assert_eq!((setup.loaded(), missing(Way::Quick, folder.path())), (all, 0));
        let engine = engine(&Choice::default(), Some(folder.path())).unwrap();
        for how in [How::Live, How::Full] {
            let begun = std::time::Instant::now();
            let words = engine.read(&samples, 16000, None, "", how, &AtomicBool::new(false)).unwrap();
            println!("{:.1} s for {:.1} s: {words}", begun.elapsed().as_secs_f32(), samples.len() as f32 / 16000.);
            assert!(words.to_lowercase().contains("country"), "{words}");
        }
    }
}
