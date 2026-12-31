//! Reads a reply aloud with a voice of Windows. Nothing leaves this PC.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use windows::core::{Result, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};

/// The voice and how fast it speaks.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    /// Nothing for the usual one of Windows.
    pub name: Option<String>,
    /// 1 is the usual speed.
    pub speed: f64,
}

/// Something that can speak. Tests have one that only listens.
pub trait Speaks {
    fn say(&self, text: String, voice: Voice);
    fn stop(&self);
    fn speaks(&self) -> bool;
    /// Why the last text was not read, once.
    fn problem(&self) -> Option<String>;
    /// The voices that this PC has.
    fn voices(&self) -> Vec<String>;
}

enum Wish {
    Say(Vec<String>, Voice),
    Stop,
    /// The part with this number is over.
    Next(u64),
}

pub struct Windows {
    wishes: Sender<Wish>,
    speaks: Arc<AtomicBool>,
    problems: Receiver<String>,
}

impl Windows {
    /// `tell` is called when the voice begins or ends.
    pub fn new(tell: impl Fn() + Send + 'static) -> Self {
        let (wishes, all) = channel();
        let (say_problem, problems) = channel();
        let speaks = Arc::new(AtomicBool::new(false));
        let (own, flag) = (wishes.clone(), speaks.clone());
        std::thread::spawn(move || {
            let mut mouth: Option<Mouth> = None;
            while let Ok(wish) = all.recv() {
                let done = match (wish, &mut mouth) {
                    (Wish::Say(parts, voice), mouth) => Mouth::new(parts, &voice, own.clone()).and_then(|new| {
                        let from = mouth.as_ref().map_or(0, |old| old.now);
                        if let Some(old) = mouth.take() {
                            old.hush();
                        }
                        let new = mouth.insert(new);
                        new.now = from;
                        new.next()
                    }),
                    (Wish::Next(now), Some(mouth)) if now == mouth.now => mouth.next(),
                    (Wish::Next(_), _) => continue,
                    (Wish::Stop, _) => Ok(false),
                };
                let goes_on = done.unwrap_or_else(|error| {
                    let _ = say_problem.send(format!("Windows could not read this aloud: {error}"));
                    false
                });
                if !goes_on {
                    if let Some(old) = &mouth {
                        old.hush();
                    }
                }
                // Something else may have been asked for in the meantime, and tells it itself.
                flag.store(goes_on, Ordering::Relaxed);
                tell();
            }
        });
        Self { wishes, speaks, problems }
    }
}

impl Speaks for Windows {
    fn say(&self, text: String, voice: Voice) {
        self.speaks.store(true, Ordering::Relaxed);
        let _ = self.wishes.send(Wish::Say(parts(&text), voice));
    }
    fn stop(&self) {
        self.speaks.store(false, Ordering::Relaxed);
        let _ = self.wishes.send(Wish::Stop);
    }
    fn speaks(&self) -> bool {
        self.speaks.load(Ordering::Relaxed)
    }
    fn problem(&self) -> Option<String> {
        self.problems.try_iter().last()
    }
    fn voices(&self) -> Vec<String> {
        let mut all: Vec<String> = installed().iter().filter_map(|voice| voice.DisplayName().ok()).map(|name| name.to_string()).collect();
        all.sort();
        all.dedup();
        all
    }
}

/// One by one, because a Windows without voices has no list to go through.
fn installed() -> Vec<VoiceInformation> {
    let Ok(all) = SpeechSynthesizer::AllVoices() else { return Vec::new() };
    (0..all.Size().unwrap_or(0)).filter_map(|at| all.GetAt(at).ok()).collect()
}

struct Mouth {
    parts: std::vec::IntoIter<String>,
    voice: SpeechSynthesizer,
    player: MediaPlayer,
    wishes: Sender<Wish>,
    /// The number of the part that is read now. It never comes twice.
    now: u64,
}

impl Mouth {
    fn new(parts: Vec<String>, wanted: &Voice, wishes: Sender<Wish>) -> Result<Self> {
        let voice = SpeechSynthesizer::new()?;
        if let Some(name) = &wanted.name {
            // One that is gone since gives way to the usual one.
            if let Some(found) = installed().into_iter().find(|v| v.DisplayName().is_ok_and(|n| n.to_string() == *name)) {
                voice.SetVoice(&found)?;
            }
        }
        voice.Options()?.SetSpeakingRate(wanted.speed.clamp(0.5, 3.))?;
        Ok(Self { parts: parts.into_iter(), voice, player: MediaPlayer::new()?, wishes, now: 0 })
    }

    /// Reads the next part. Returns whether there was one.
    fn next(&mut self) -> Result<bool> {
        self.now += 1;
        let Some(part) = self.parts.next() else { return Ok(false) };
        let sound = self.voice.SynthesizeTextToStreamAsync(&HSTRING::from(part))?.join()?;
        let kind = sound.ContentType()?;
        // A player of its own for each part, so that a late word of the last one cannot be taken for this one.
        self.hush();
        self.player = MediaPlayer::new()?;
        let (now, ended, failed) = (self.now, self.wishes.clone(), self.wishes.clone());
        self.player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            let _ = ended.send(Wish::Next(now));
            Ok(())
        }))?;
        self.player.MediaFailed(&TypedEventHandler::new(move |_, _| {
            let _ = failed.send(Wish::Next(now));
            Ok(())
        }))?;
        self.player.SetSource(&MediaSource::CreateFromStream(&sound, &kind)?)?;
        self.player.Play()?;
        Ok(true)
    }

    fn hush(&self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}

/// A long text in parts, so that the first words come at once.
fn parts(text: &str) -> Vec<String> {
    const ENOUGH: usize = 300;
    let mut parts: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match parts.last_mut() {
            Some(last) if last.len() + line.len() < ENOUGH => {
                last.push('\n');
                last.push_str(line);
            }
            _ => parts.push(line.to_owned()),
        }
    }
    parts
}

/// What of a reply can be said: its words, without the signs of Markdown. Code is only mentioned.
pub fn words(reply: &str) -> String {
    let mut out = String::new();
    let mut code = false;
    let mut cell = false;
    for event in Parser::new_ext(reply, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                out.push_str("Here is a piece of code.\n");
            }
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(_) if code => {}
            Event::Text(text) | Event::Code(text) => {
                if std::mem::take(&mut cell) {
                    out.push_str(", ");
                }
                for (at, word) in text.split(' ').enumerate() {
                    if at > 0 {
                        out.push(' ');
                    }
                    // Nobody wants to hear an address letter by letter.
                    out.push_str(if word.starts_with("https://") || word.starts_with("http://") { "a link" } else { word });
                }
            }
            Event::SoftBreak => out.push(' '),
            Event::HardBreak => out.push('\n'),
            Event::End(TagEnd::TableCell) => cell = true,
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableRow | TagEnd::TableHead) => {
                cell = false;
                let last = out.trim_end().chars().next_back();
                out.truncate(out.trim_end().len());
                // The voice takes a breath at a full stop.
                if last.is_some_and(char::is_alphanumeric) {
                    out.push('.');
                }
                out.push('\n');
            }
            _ => {}
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_read_without_its_signs() {
        let reply = "# Done\n\nI changed **two** files, see `main.rs` and https://example.com/a?b=c now.\n\n- first\n- second\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nAll good?";
        let said = words(reply);
        assert_eq!(said, "Done.\nI changed two files, see main.rs and a link now.\nfirst.\nsecond.\nHere is a piece of code.\na, b.\n1, 2.\nAll good?");
        assert_eq!(words(""), "");
    }

    #[test]
    fn a_long_text_comes_in_parts_and_nothing_is_lost() {
        let text = (0..60).map(|n| format!("This is line number {n}.")).collect::<Vec<_>>().join("\n");
        let all = parts(&text);
        assert!(all.len() > 3 && all.iter().all(|part| part.len() < 330));
        assert_eq!(all.join("\n"), text);
        assert!(parts(" \n ").is_empty());
    }
}
