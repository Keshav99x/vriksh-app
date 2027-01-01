//! A terminal: the shell of Windows in a grid of letters. What the letters mean is worked out by `alacritty_terminal`.
//!
//! The shell runs with the rights of the user, as in every other terminal. No agent can write into it.

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Shell};
use egui::{Key, Modifiers};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use vriksh_proc::Job;

/// So many lines that ran out at the top are kept.
const KEPT: usize = 5000;
/// Fewer columns than this make most programs unreadable.
pub const NARROWEST: usize = 20;

/// Hears what the terminal says on its own thread.
#[derive(Clone)]
pub struct Ear {
    sender: Arc<OnceLock<EventLoopSender>>,
    title: Arc<Mutex<String>>,
    ended: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl EventListener for Ear {
    fn send_event(&self, event: Event) {
        match event {
            // An answer to a question of a program, such as where the cursor is.
            Event::PtyWrite(text) => {
                if let Some(sender) = self.sender.get() {
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
                }
                return;
            }
            Event::Title(title) => *self.title.lock().unwrap_or_else(PoisonError::into_inner) = title,
            Event::ResetTitle => self.title.lock().unwrap_or_else(PoisonError::into_inner).clear(),
            Event::Exit | Event::ChildExit(_) => self.ended.store(true, Ordering::Relaxed),
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => {}
            // A program may not read or write the clipboard by itself.
            _ => return,
        }
        (self.wake)();
    }
}

/// How many letters fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

impl Size {
    fn window(self) -> WindowSize {
        let small = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        WindowSize { num_lines: small(self.lines), num_cols: small(self.columns), cell_width: 8, cell_height: 16 }
    }
}

pub struct Terminal {
    pub term: Arc<FairMutex<Term<Ear>>>,
    sender: EventLoopSender,
    ear: Ear,
    size: Size,
    /// Ends the shell with all that it started.
    job: Option<Job>,
    /// Its number among those of the project.
    pub number: usize,
}

/// PowerShell 7 if the user has it, or the one of Windows.
pub(crate) fn shell() -> PathBuf {
    let at = |name: &str, rest: &str| std::env::var_os(name).map(|folder| PathBuf::from(folder).join(rest));
    at("ProgramFiles", "PowerShell\\7\\pwsh.exe").filter(|path| path.is_file()).or(at("SystemRoot", "System32\\WindowsPowerShell\\v1.0\\powershell.exe")).unwrap_or_else(|| "powershell.exe".into())
}

impl Terminal {
    pub fn project_action(folder: &Path, command: &str, size: Size, number: usize, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        Self::run(&shell(), &["-NoLogo", "-NoProfile", "-NoExit", "-Command", command], folder, size, number, wake)
    }

    pub fn start(folder: &Path, size: Size, number: usize, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        Self::run(&shell(), &["-NoLogo"], folder, size, number, wake)
    }

    pub fn run(program: &Path, args: &[&str], folder: &Path, size: Size, number: usize, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        if !folder.is_dir() {
            return Err(std::io::Error::other("the folder is not there"));
        }
        let ear = Ear { sender: Arc::default(), title: Arc::default(), ended: Arc::default(), wake: Arc::new(wake) };
        let options = Options {
            // The program has to stand in marks, because its path can have spaces.
            shell: Some(Shell::new(format!("\"{}\"", program.display()), args.iter().map(ToString::to_string).collect())),
            working_directory: Some(folder.to_owned()),
            drain_on_exit: true,
            env: std::collections::HashMap::default(),
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, size.window(), 0)?;
        let job = pty.child_watcher().pid().and_then(|pid| Job::around(pid.get()).ok());
        let config = Config { scrolling_history: KEPT, osc52: Osc52::Disabled, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, ear.clone())));
        let events = EventLoop::new(term.clone(), ear.clone(), pty, true, false)?;
        let sender = events.channel();
        let _ = ear.sender.set(sender.clone());
        events.spawn();
        Ok(Self { term, sender, ear, size, job, number })
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.term.lock().scroll_display(Scroll::Bottom);
            let _ = self.sender.send(Msg::Input(bytes.into()));
        }
    }

    /// What was pasted. Without a sign from the program each line would run at once, so that is the caller's to ask.
    pub fn paste(&self, text: &str) {
        let text = clean(text);
        self.write(if self.takes_a_block() { format!("\x1b[200~{text}\x1b[201~") } else { text });
    }

    /// Whether the program takes several pasted lines as one text.
    pub fn takes_a_block(&self) -> bool {
        self.mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn resize(&mut self, size: Size) {
        if self.size != size {
            self.size = size;
            self.term.lock().resize(size);
            let _ = self.sender.send(Msg::Resize(size.window()));
        }
    }

    pub fn ended(&self) -> bool {
        self.ear.ended.load(Ordering::Relaxed)
    }

    /// Whether the shell is running something.
    pub fn works(&self) -> bool {
        !self.ended() && self.job.as_ref().and_then(|job| job.active().ok()).is_some_and(|active| active > 1)
    }

    pub fn title(&self) -> String {
        self.ear.title.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Turns the wheel. A program that fills the whole window gets it as keys.
    pub fn wheel(&self, lines: i32) {
        let mode = self.mode();
        if lines == 0 {
        } else if mode.contains(TermMode::ALT_SCREEN) {
            let key = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => "\x1bOA",
                (true, false) => "\x1b[A",
                (false, true) => "\x1bOB",
                (false, false) => "\x1b[B",
            };
            self.write(key.repeat(lines.unsigned_abs() as usize));
        } else {
            self.term.lock().scroll_display(Scroll::Delta(lines));
        }
    }

    /// `line` counts from the top of what is shown. `clicks` chooses letters, words or whole lines.
    pub fn select(&self, line: usize, column: usize, right: bool, clicks: Option<u8>) {
        let mut term = self.term.lock();
        let offset = term.grid().display_offset();
        let line = i32::try_from(line.min(self.size.lines.saturating_sub(1))).unwrap_or(0) - i32::try_from(offset).unwrap_or(0);
        let point = Point::new(Line(line), Column(column.min(self.size.columns.saturating_sub(1))));
        let side = if right { Side::Right } else { Side::Left };
        match (clicks, &mut term.selection) {
            (Some(clicks), selection) => {
                let kind = match clicks { 2 => SelectionType::Semantic, 3 => SelectionType::Lines, _ => SelectionType::Simple };
                *selection = Some(Selection::new(kind, point, side));
            }
            (None, Some(selection)) => selection.update(point, side),
            _ => {}
        }
    }

    pub fn unselect(&self) {
        self.term.lock().selection = None;
    }

    pub fn selected(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|text| !text.trim().is_empty())
    }

    /// The last lines that have something in them.
    pub fn last(&self, most: usize) -> String {
        let term = self.term.lock();
        let grid = term.grid();
        let from = Point::new(grid.topmost_line(), Column(0));
        let to = Point::new(grid.bottommost_line(), grid.last_column());
        let all = term.bounds_to_string(from, to);
        let lines: Vec<&str> = all.trim_end().lines().map(str::trim_end).collect();
        lines[lines.len().saturating_sub(most)..].join("\n").trim_start_matches('\n').to_owned()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // First what runs in it, so that nothing holds the other end.
        self.job = None;
        let _ = self.sender.send(Msg::Shutdown);
    }
}

/// Text for the shell: Enter is one sign there, and nothing in it may act as a key.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\r").replace('\n', "\r").chars().filter(|c| !c.is_control() || matches!(c, '\r' | '\t')).collect()
}

/// What a key is for a program in a terminal. Letters come as text and are not here.
pub fn bytes(key: Key, modifiers: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let Modifiers { alt, ctrl, shift, .. } = modifiers;
    let number = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let arrow = |letter: char| {
        Some(match () {
            () if number > 1 => format!("\x1b[1;{number}{letter}"),
            () if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{letter}"),
            () => format!("\x1b[{letter}"),
        })
    };
    let tilde = |code: u8| Some(if number > 1 { format!("\x1b[{code};{number}~") } else { format!("\x1b[{code}~") });
    let function = |letter: char| Some(if number > 1 { format!("\x1b[1;{number}{letter}") } else { format!("\x1bO{letter}") });
    let said = match key {
        Key::Enter if alt => Some("\x1b\r".into()),
        Key::Enter => Some("\r".into()),
        Key::Backspace if ctrl => Some("\x08".into()),
        Key::Backspace if alt => Some("\x1b\x7f".into()),
        Key::Backspace => Some("\x7f".into()),
        Key::Tab if shift => Some("\x1b[Z".into()),
        Key::Tab if !ctrl => Some("\t".into()),
        Key::Escape => Some("\x1b".into()),
        Key::ArrowUp => arrow('A'),
        Key::ArrowDown => arrow('B'),
        Key::ArrowRight => arrow('C'),
        Key::ArrowLeft => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => function('P'),
        Key::F2 => function('Q'),
        Key::F3 => function('R'),
        Key::F4 => function('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        _ => None,
    };
    if said.is_some() {
        return said.map(String::into_bytes);
    }
    // With both keys down it is AltGr, which writes a sign.
    if !ctrl || alt {
        return None;
    }
    match key {
        Key::Space => Some(vec![0]),
        Key::OpenBracket => Some(vec![0x1b]),
        Key::Backslash => Some(vec![0x1c]),
        Key::CloseBracket => Some(vec![0x1d]),
        key => match key.name().as_bytes() {
            [letter @ b'A'..=b'Z'] => Some(vec![letter & 0x1f]),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_what_programs_expect() {
        let none = TermMode::NONE;
        let said = |key, modifiers, mode| bytes(key, modifiers, mode).map(|b| String::from_utf8(b).unwrap());
        assert_eq!(said(Key::C, Modifiers::CTRL, none).as_deref(), Some("\x03"));
        assert_eq!(said(Key::ArrowUp, Modifiers::NONE, none).as_deref(), Some("\x1b[A"));
        assert_eq!(said(Key::ArrowUp, Modifiers::NONE, TermMode::APP_CURSOR).as_deref(), Some("\x1bOA"));
        assert_eq!(said(Key::ArrowLeft, Modifiers::CTRL, none).as_deref(), Some("\x1b[1;5D"));
        assert_eq!(said(Key::Tab, Modifiers::SHIFT, none).as_deref(), Some("\x1b[Z"));
        assert_eq!(said(Key::Q, Modifiers::CTRL | Modifiers::ALT, none), None, "AltGr writes a sign");
        assert_eq!(said(Key::A, Modifiers::NONE, none), None, "a letter comes as text");
        assert_eq!(said(Key::Tab, Modifiers::CTRL, none), None, "the next chat");
    }

    #[test]
    fn nothing_pasted_acts_as_a_key() {
        assert_eq!(clean("a\r\nb\n\x1b[201~c\x03"), "a\rb\r[201~c");
    }
}
