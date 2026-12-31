//! Local, opt-in dictation. Only buffered speech reaches Whisper on this PC, via stdin.
use super::*;
use crate::glass::{ASLEEP, AWAY, MINIMISED};
use crate::whisper::{self, Choice, Engine, How};
use egui::Rect;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    sync::{atomic::{AtomicBool, AtomicU8}, mpsc::RecvTimeoutError, Mutex},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Voice {
    recording: Option<Recording>,
    pending: Option<(i64, Receiver<Read>)>,
    /// When the last recording ended.
    ended: Option<Instant>,
    pub choice: Choice,
    /// The app's folder, where the parts for a PC without an NVIDIA card are.
    pub data: Option<PathBuf>,
    /// The seconds of the last recording, and how long its text took after it. Only for a PC without a card.
    pub took: Option<(f32, f32)>,
    /// The key for dictation is held down since then.
    pub held: Option<Instant>,
    pub setup: Option<(Arc<crate::install::Setup>, Receiver<Result<(), String>>)>,
    pub setup_size: u64,
    pub setup_problem: Option<String>,
}
struct Read {
    text: Result<String, String>,
    took: Option<(f32, f32)>,
}
/// The longest recording, in seconds.
const MOST: u64 = 300;
type Samples = Arc<Mutex<Vec<f32>>>;
struct Recording {
    chat: i64,
    reader: Reader,
    card: bool,
    live: Option<Live>,
    microphone: Microphone,
    /// Why it stopped by itself, and after how many seconds. The sound so far is kept.
    over: Option<(String, u64)>,
}
/// A thread of its own holds the microphone, so letting go of it never waits for the window to be drawn.
struct Microphone {
    started: Instant,
    rate: u32,
    samples: Samples,
    /// Dropping this lets go of the microphone.
    stop: Sender<()>,
    /// Comes after the microphone was let go. It holds the reason, unless it was asked to stop.
    ended: Receiver<Option<String>>,
}
impl Microphone {
    fn open<S>(
        most: Duration,
        away: &'static AtomicU8,
        open: impl FnOnce(Samples, Sender<String>) -> Result<(S, u32), String> + Send + 'static,
    ) -> Result<Self, String> {
        let samples = Samples::default();
        let (stop, stopped) = channel::<()>();
        let (tell_ready, ready) = channel();
        let (tell_ended, ended) = channel();
        let buffer = samples.clone();
        std::thread::spawn(move || {
            let (tell_error, error) = channel();
            away.store(0, Ordering::Relaxed);
            let stream = match open(buffer, tell_error) {
                Ok((stream, rate)) => {
                    let _ = tell_ready.send(Ok(rate));
                    stream
                }
                Err(why) => {
                    let _ = tell_ready.send(Err(why));
                    return;
                }
            };
            let (started, mut last) = (Instant::now(), Instant::now());
            let why = loop {
                if !matches!(stopped.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout)) {
                    break None;
                }
                if let Ok(why) = error.try_recv() {
                    break Some(format!("the microphone failed: {why}"));
                }
                let told = away.swap(0, Ordering::Relaxed);
                // Some PCs fall asleep without telling. Then this thread stood still.
                if told & ASLEEP != 0 || last.elapsed() > Duration::from_secs(5) {
                    break Some("the PC went to sleep".into());
                }
                if told & MINIMISED != 0 {
                    break Some("the window was minimised".into());
                }
                if started.elapsed() >= most {
                    break Some(format!("{} minutes is the most", most.as_secs() / 60));
                }
                last = Instant::now();
            };
            drop(stream);
            let _ = tell_ended.send(why);
        });
        let rate = ready.recv().map_err(|_| "The microphone could not be opened.")??;
        Ok(Self { started: Instant::now(), rate, samples, stop, ended })
    }
}
/// The microphone that Windows uses by default.
fn default_microphone(samples: Samples, errors: Sender<String>) -> Result<(cpal::Stream, u32), String> {
    let device = cpal::default_host().default_input_device().ok_or("No default microphone found.")?;
    let input = device.default_input_config().map_err(|e| e.to_string())?;
    let config = input.config();
    let stream = match input.sample_format() {
        cpal::SampleFormat::F32 => capture::<f32>(&device, &config, samples, errors),
        cpal::SampleFormat::I16 => capture::<i16>(&device, &config, samples, errors),
        cpal::SampleFormat::U16 => capture::<u16>(&device, &config, samples, errors),
        _ => return Err("Unsupported microphone format.".into()),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, config.sample_rate.0))
}
fn capture<T: cpal::SizedSample + cpal::Sample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    samples: Samples,
    errors: Sender<String>,
) -> Result<cpal::Stream, String>
where
    f32: cpal::FromSample<T>,
{
    let channels = config.channels as usize;
    let cap = config.sample_rate.0 as usize * MOST as usize;
    device
        .build_input_stream(
            config,
            move |input: &[T], _| {
                if let Ok(mut audio) = samples.lock() {
                    let left = cap.saturating_sub(audio.len());
                    audio.extend(
                        input
                            .chunks_exact(channels)
                            .take(left)
                            .map(|frame| frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32),
                    );
                }
            },
            move |e| {
                let _ = errors.send(e.to_string());
            },
            None,
        )
        .map_err(|e| e.to_string())
}
impl Voice {
    /// Nobody is recorded in a chat that is not seen. What was recorded to its end still goes to its own chat.
    pub fn leave_other_chats(&mut self, active: Option<i64>) {
        if self.recording.as_ref().is_some_and(|r| Some(r.chat) != active) {
            self.recording = None;
        }
    }
    pub fn idle(&self) -> bool {
        self.recording.is_none() && self.pending.is_none()
    }
    pub fn start(&mut self, chat: i64, ctx: &egui::Context) -> Result<(), String> {
        let engine = whisper::engine(&self.choice, self.data.as_deref())?;
        let microphone = Microphone::open(Duration::from_secs(MOST), &AWAY, default_microphone)?;
        let card = engine.card;
        let reader = reader(engine, microphone.rate, self.choice.language.clone(), self.choice.words.clone());
        let live = (!self.choice.no_live).then(|| {
            let ctx = ctx.clone();
            Live::start(reader.clone(), card, microphone.samples.clone(), microphone.rate, move || ctx.request_repaint())
        });
        self.recording = Some(Recording { chat, reader, card, live, microphone, over: None });
        Ok(())
    }
    pub fn poll(&mut self, tabs: &mut [Tab], ctx: &egui::Context) {
        self.recording.take_if(|r| !tabs.iter().any(|t| t.chat.id == r.chat));
        if let Some(r) = &mut self.recording {
            if let Ok(Some(why)) = r.microphone.ended.try_recv() {
                r.over = Some((why, (r.microphone.samples.lock().map_or(0, |s| s.len()) / r.microphone.rate as usize) as u64));
            }
        }
        if let Some((id, rx)) = &self.pending {
            let result = match rx.try_recv() {
                Ok(s) => s,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(125));
                    return;
                }
                Err(_) => Read { text: Err("Transcription stopped.".into()), took: None },
            };
            self.took = result.took.or(self.took);
            if let Some(t) = tabs.iter_mut().find(|t| t.chat.id == *id) {
                match result.text {
                    Ok(s) => {
                        if !t.draft.is_empty() {
                            t.draft.push(' ')
                        }
                        t.draft.push_str(&s)
                    }
                    Err(e) => t.problem = Some(e),
                }
            }
            self.pending = None;
        }
    }
    pub fn records(&self, chat: i64) -> bool {
        self.recording.as_ref().is_some_and(|r| r.chat == chat)
    }

    /// Whether the last recording ended just now. The second click of a double click is not meant for what is there then.
    pub fn just_ended(&self) -> bool {
        self.ended.is_some_and(|at| at.elapsed() < Duration::from_millis(350))
    }

    /// Lets go of the microphone and forgets the sound. Returns false if nothing was recorded.
    pub fn cancel(&mut self) -> bool {
        self.ended = self.recording.is_some().then(Instant::now).or(self.ended);
        self.recording.take().is_some()
    }

    /// Ends the recording and turns it into text, in the background.
    pub fn finish(&mut self) {
        let Some(Recording { chat, reader, card, mut live, microphone, over }) = self.recording.take() else { return };
        self.ended = Some(Instant::now());
        let Microphone { rate, samples, stop, ended, .. } = microphone;
        drop(stop);
        let (tx, rx) = channel();
        self.pending = Some((chat, rx));
        // The card, or the processor, is now for the whole text only.
        if let Some(live) = live.as_mut() {
            live.stop.store(true, Ordering::Relaxed);
        }
        std::thread::spawn(move || {
            let begun = Instant::now();
            // The last sound is in once the microphone was let go.
            if over.is_none() {
                let _ = ended.recv_timeout(Duration::from_secs(5));
            }
            let samples = samples.lock().map(|all| all.clone());
            let text = samples.as_ref().map_err(|_| "Could not read microphone.".to_string()).and_then(|a| read_all(&reader, card, a, rate, live));
            let seconds = samples.map_or(0., |all| all.len() as f32 / rate as f32);
            let took = (!card && text.is_ok()).then(|| (seconds, begun.elapsed().as_secs_f32()));
            let _ = tx.send(Read { text, took });
        });
    }

    /// Stands in place of the text while a recording is being read. Returns false if there is none.
    pub fn reading(&mut self, ui: &mut Ui, chat: i64, rect: Rect) -> bool {
        if self.pending.as_ref().is_none_or(|(id, _)| *id != chat) {
            return false;
        }
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("reading").max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        row.spinner();
        row.add_space(4.);
        row.label("Transcribing locally…");
        if row.add(controls::quiet("Discard")).clicked() {
            self.pending = None;
        }
        true
    }

    /// The words so far, in a card above the message box. They go into the message when the recording is done.
    pub fn words(&self, ui: &mut Ui, chat: i64) {
        let live = self.recording.as_ref().filter(|r| r.chat == chat).and_then(|r| r.live.as_ref());
        let Some(Ok(words)) = live.map(|live| live.words.lock()) else { return };
        if words.sure.is_empty() && words.now.is_empty() {
            return;
        }
        look::pane(ui, look::card(), Margin::symmetric(16, 10), false, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().id_salt("heard").max_height(84.).stick_to_bottom(true).auto_shrink([false, true]).overlay(ui, |ui| {
                let mut job = egui::text::LayoutJob::default();
                let font = egui::TextStyle::Body.resolve(ui.style());
                job.append(&words.sure, 0., egui::TextFormat::simple(font.clone(), ink()));
                let gap = if words.sure.is_empty() || words.now.is_empty() { "" } else { " " };
                job.append(&format!("{gap}{}", words.now), 0., egui::TextFormat::simple(font, dim()));
                ui.add(Label::new(job).wrap());
            });
        });
    }

    /// Gets what this PC needs. It was asked for with a click that names the size.
    pub fn set_up(&mut self, way: whisper::Way, ctx: &egui::Context) {
        let Some(data) = self.data.clone() else { return };
        let (setup, (sender, done), ctx) = (Arc::new(crate::install::Setup::default()), channel(), ctx.clone());
        self.setup_problem = None;
        self.setup = Some((setup.clone(), done));
        std::thread::spawn(move || {
            let _ = sender.send(whisper::get(way, &data, &setup));
            ctx.request_repaint();
        });
    }

    /// Takes the end of the setting up, if it has come.
    pub fn check_setup(&mut self) {
        let Some((_, done)) = &self.setup else { return };
        let done = match done.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Ok(done) => done,
            Err(_) => Err("The download ended early.".into()),
        };
        self.setup = None;
        // Nothing is said if it was stopped by the user.
        self.setup_problem = done.err().filter(|why| !why.is_empty());
    }

    /// How long it has been, and the sound of the last seconds.
    pub fn sound(&self, ui: &mut Ui, rect: Rect) {
        let Some(r) = &self.recording else { return };
        let seconds = r.over.as_ref().map_or_else(|| r.microphone.started.elapsed().as_secs(), |over| over.1);
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("sound").max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut row;
        ui.shrink_clip_rect(rect);
        ui.label(format!("{}:{:02}", seconds / 60, seconds % 60));
        if let Some((why, _)) = &r.over {
            controls::cut(ui, RichText::new(format!("Recording stopped: {why}")).color(amber()));
            return;
        }
        let rect = ui.available_rect_before_wrap();
        let bars = (rect.width() / 5.).max(0.) as usize;
        if let Ok(audio) = r.microphone.samples.lock() {
            for (i, chunk) in audio.rchunks((r.microphone.rate / 40) as usize).take(bars).enumerate() {
                let peak = chunk.iter().fold(0.0_f32, |v, s| v.max(s.abs()));
                let c = rect.right_center() - vec2(5. * i as f32 + 2., 0.);
                let d = vec2(0., (peak * 36.).clamp(1., 14.));
                ui.painter().line_segment([c - d, c + d], egui::Stroke::new(2., ink()));
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(35));
    }
}
impl VrikshApp {
    /// The key for dictation was pressed: it begins, or what was said becomes text.
    pub(super) fn dictate(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let chat = tab.chat.id;
        if self.voice.records(chat) {
            self.voice.finish();
        } else if self.voice.idle() && !tab.busy {
            match self.voice.start(chat, ctx) {
                Ok(()) => self.voice.held = Some(Instant::now()),
                Err(error) => tab.problem = Some(error),
            }
        }
    }

    /// Who holds the key while they speak is done when they let go of it. A short press only begins.
    pub(super) fn hold_to_talk(&mut self, ctx: &egui::Context) {
        const HELD: Duration = Duration::from_millis(500);
        let Some(since) = self.voice.held else { return };
        let let_go = ctx.input(|i| !i.focused || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: false, key, .. } if shortcuts::keys_of(self.layout.keys(), shortcuts::Doing::Dictate).is_some_and(|keys| keys.has(*key)))));
        if let_go {
            self.voice.held = None;
            if since.elapsed() > HELD && !self.voice.idle() {
                self.voice.finish();
            }
        }
    }
}
/// Reads a piece of a recording.
type Reader = Arc<dyn Fn(&[f32], How, &AtomicBool) -> Result<String, String> + Send + Sync>;

fn reader(engine: Engine, rate: u32, language: Option<String>, known: String) -> Reader {
    Arc::new(move |samples, how, stop| engine.read(samples, rate, language.as_deref(), &known, how, stop))
}

fn transcribe(read: &Reader, samples: &[f32], rate: u32) -> Result<String, String> {
    if !whisper::has_speech(samples, rate) {
        return Err("No speech detected. Try again.".into());
    }
    let text = read(samples, How::Full, &AtomicBool::new(false))?;
    if text.is_empty() {
        return Err("No speech detected.".into());
    }
    Ok(text)
}

/// What is heard while someone still speaks.
#[derive(Default)]
struct Words {
    /// Read up to a pause, as exactly as it can be. These sounds are not read again.
    sure: String,
    /// How many samples that was.
    upto: usize,
    /// Read quickly, and read again with the next words.
    now: String,
}

/// Reads the recording while it goes on.
struct Live {
    words: Arc<Mutex<Words>>,
    stop: Arc<AtomicBool>,
    /// It answers when it has ended.
    ended: Receiver<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// If the quick reading takes longer than this, the PC is too slow for it, and words come only at pauses.
const TOO_SLOW: Duration = Duration::from_secs(5);

impl Live {
    fn start(reader: Reader, card: bool, samples: Samples, rate: u32, tell: impl Fn() + Send + 'static) -> Self {
        let words = Arc::new(Mutex::new(Words::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tell_ended, ended) = channel();
        let (heard, stopped) = (words.clone(), stop.clone());
        std::thread::spawn(move || {
            let (mut from, mut read, mut quick) = (0, 0, true);
            let mut rest = Duration::from_millis(300);
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100).min(rest));
                rest = rest.saturating_sub(Duration::from_millis(100));
                if !rest.is_zero() {
                    continue;
                }
                let part = samples.lock().map(|all| all[from..].to_vec()).unwrap_or_default();
                let begun = Instant::now();
                // With a card everything is read once more at the end, so nothing has to be sure here.
                let how = if card { How::Live } else { How::Full };
                if let Some(at) = whisper::cut(&part, rate) {
                    let said = if whisper::has_speech(&part[..at], rate) { reader(&part[..at], how, &stopped) } else { Ok(String::new()) };
                    let Ok(said) = said else { break };
                    from += at;
                    read = 0;
                    if let Ok(mut words) = heard.lock() {
                        let said = whisper::without_notes(&said);
                        if !words.sure.is_empty() && !said.is_empty() {
                            words.sure.push(' ');
                        }
                        words.sure.push_str(&said);
                        words.upto = from;
                        words.now.clear();
                    }
                    tell();
                } else if quick && part.len() >= read + rate as usize * 7 / 10 && whisper::has_speech(&part[read..], rate) {
                    let Ok(said) = reader(&part, How::Live, &stopped) else { break };
                    read = part.len();
                    if let Ok(mut words) = heard.lock() {
                        words.now = whisper::without_notes(&said);
                    }
                    tell();
                    quick = begun.elapsed() < TOO_SLOW;
                }
                // Half of the time is left to the agents and everything else on this PC.
                rest = begun.elapsed().clamp(Duration::from_millis(300), Duration::from_secs(3));
            }
            let _ = tell_ended.send(());
        });
        Self { words, stop, ended }
    }

    /// What is sure, and how many samples need not be read again.
    fn end(self) -> (String, usize) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.ended.recv_timeout(Duration::from_secs(5));
        self.words.lock().map(|words| (words.sure.clone(), words.upto)).unwrap_or_default()
    }
}

/// The end of the recording: with a card all of it is read, and otherwise what was not sure yet.
fn read_all(read: &Reader, card: bool, samples: &[f32], rate: u32, live: Option<Live>) -> Result<String, String> {
    // With a card nothing of it is used, so nothing waits for it.
    let (sure, upto) = live.filter(|_| !card).map(Live::end).unwrap_or_default();
    if card || sure.is_empty() {
        return transcribe(read, samples, rate);
    }
    let rest = &samples[upto.min(samples.len())..];
    if !whisper::has_speech(rest, rate) {
        return Ok(sure);
    }
    let last = read(rest, How::Full, &AtomicBool::new(false))?;
    Ok(format!("{sure} {}", whisper::without_notes(&last)).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Reader {
        Arc::new(|_, _, _| Ok(String::new()))
    }

    /// Stands in for a microphone. It tells when it was let go.
    struct Fake(Arc<AtomicBool>);
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn fake(most: Duration, away: &'static AtomicU8) -> (Recording, Arc<AtomicBool>) {
        let released = Arc::new(AtomicBool::new(false));
        let held = Fake(released.clone());
        let microphone = Microphone::open(most, away, move |samples, _| {
            samples.lock().unwrap().extend([0.5; 3200]);
            Ok((held, 1600))
        });
        (Recording { chat: 1, reader: none(), card: false, live: None, microphone: microphone.unwrap(), over: None }, released)
    }

    /// Nothing is drawn in between. The reason comes, and the sound is still there.
    fn stops_with(r: &Recording, released: &AtomicBool, reason: &str) {
        let why = r.microphone.ended.recv_timeout(Duration::from_secs(3)).expect("it goes on recording").unwrap();
        assert!(why.contains(reason), "{why}");
        assert!(released.load(Ordering::SeqCst));
        assert_eq!(r.microphone.samples.lock().unwrap().len(), 3200);
    }

    #[test]
    fn the_microphone_is_let_go_without_the_window() {
        static AT_LIMIT: AtomicU8 = AtomicU8::new(MINIMISED);
        let (r, released) = fake(Duration::from_millis(300), &AT_LIMIT);
        stops_with(&r, &released, "is the most");
        for (what, reason) in [(MINIMISED, "minimised"), (ASLEEP, "sleep")] {
            static TOLD: AtomicU8 = AtomicU8::new(0);
            let (r, released) = fake(Duration::from_secs(60), &TOLD);
            TOLD.store(what, Ordering::Relaxed);
            stops_with(&r, &released, reason);
        }
    }

    #[test]
    fn closing_the_chat_or_the_app_lets_go_of_the_microphone() {
        static NEVER: AtomicU8 = AtomicU8::new(0);
        for closed in [true, false] {
            let (r, released) = fake(Duration::from_secs(60), &NEVER);
            let mut voice = Voice { recording: Some(r), ..Voice::default() };
            if closed {
                voice.poll(&mut [], &egui::Context::default());
                assert!(voice.idle());
            } else {
                drop(voice);
            }
            let end = Instant::now() + Duration::from_secs(3);
            while !released.load(Ordering::SeqCst) {
                assert!(Instant::now() < end, "it goes on recording");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Says how it was asked and for how many seconds.
    fn echo() -> Reader {
        Arc::new(|samples, how, _| Ok(format!("{}{}", if how == How::Full { "full" } else { "live" }, samples.len() / 1600)))
    }

    fn talk(seconds: f32, high: f32) -> Vec<f32> {
        (0..(seconds * 1600.) as usize).map(|n| (n as f32 * 0.7).sin() * high).collect()
    }

    fn until(live: &Live, what: impl Fn(&Words) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what(&live.words.lock().unwrap()) {
            assert!(Instant::now() < end, "it never came");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn words_come_while_someone_speaks_and_are_read_only_once_without_a_card() {
        for card in [false, true] {
            let samples = Samples::default();
            samples.lock().unwrap().extend(talk(3., 0.3));
            let live = Live::start(echo(), card, samples.clone(), 1600, || ());
            until(&live, |words| words.now == "live3" && words.sure.is_empty());
            // A pause: what came before it is sure.
            samples.lock().unwrap().extend([talk(3., 0.3), talk(1., 0.), talk(2., 0.3)].concat());
            until(&live, |words| !words.sure.is_empty() && !words.now.is_empty());
            assert_eq!(live.words.lock().unwrap().sure, if card { "live6" } else { "full6" });
            let all = samples.lock().unwrap().clone();
            assert_eq!(read_all(&echo(), card, &all, 1600, Some(live)).unwrap(), if card { "full9" } else { "full6 full2" });
            assert_eq!(read_all(&echo(), card, &all, 1600, None).unwrap(), "full9");
        }
        assert!(read_all(&echo(), false, &talk(3., 0.), 1600, None).is_err());
    }

    /// The end does not wait for a slow reading of the words so far.
    #[test]
    fn the_end_stops_the_reading_that_goes_on() {
        let slow: Reader = Arc::new(|_, how, stop| {
            while how == How::Live && !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if how == How::Live { Err(String::new()) } else { Ok("all".into()) }
        });
        let samples = Samples::default();
        samples.lock().unwrap().extend(talk(3., 0.3));
        let live = Live::start(slow.clone(), true, samples.clone(), 1600, || ());
        std::thread::sleep(Duration::from_millis(600));
        let begun = Instant::now();
        assert_eq!(read_all(&slow, true, &samples.lock().unwrap(), 1600, Some(live)).unwrap(), "all");
        assert!(begun.elapsed() < Duration::from_millis(500));
    }

    fn tab() -> (Store, Tab) {
        let store = Store::in_memory().unwrap();
        let chat = Chat {
            id: 1, title: String::new(), project: String::new(), agent: AgentKind::Claude, account: "claude".into(),
            model: None, effort: None, mode: "default".into(), conversation: None, open: true,
        };
        let tab = Tab::open(&store, chat);
        (store, tab)
    }

    /// The message bar alone, with a voice that has a stand-in for a microphone.
    fn bar(scale: f32) -> egui_kittest::Harness<'static, (Tab, Voice)> {
        let (_, mut t) = tab();
        t.draft = "Make the second scene slower".into();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(720., 90.)).with_pixels_per_point(scale).with_step_dt(1. / 60.).build_ui_state(
            |ui, (t, voice): &mut (Tab, Voice)| {
                look::apply_once(ui.ctx());
                ui.painter().rect_filled(ui.max_rect(), 0., look::behind());
                composer::compose(ui, t, &mut Vec::new(), &HashMap::new(), &HashMap::new(), voice, Default::default());
            },
            (t, Voice::default()),
        );
        h.run_steps(3);
        h
    }

    /// The words so far stand above the message box, and are gone with the recording. The draft gets nothing of them yet.
    #[test]
    fn the_words_so_far_are_shown_while_it_records() {
        use egui_kittest::kittest::Queryable;
        let mut voice = Voice::default();
        begin(&mut voice);
        let live = Live { words: Arc::new(Mutex::new(Words { sure: "Make the first".into(), upto: 0, now: "scene".into() })), stop: Arc::default(), ended: channel().1 };
        voice.recording.as_mut().unwrap().live = Some(live);
        let mut h = egui_kittest::Harness::builder().with_size(vec2(500., 200.)).allow_missing_glyphs().build_ui_state(
            |ui, voice: &mut Voice| {
                look::apply_once(ui.ctx());
                voice.words(ui, 1);
                voice.words(ui, 2);
            },
            voice,
        );
        h.run_steps(3);
        h.get_by_label("Make the first scene");
        h.state_mut().cancel();
        h.run_steps(3);
        assert!(h.query_by_label("Make the first scene").is_none());
    }

    fn begin(voice: &mut Voice) {
        static NEVER: AtomicU8 = AtomicU8::new(0);
        let (r, _) = fake(Duration::from_secs(60), &NEVER);
        r.microphone.samples.lock().unwrap().extend((0..8000).map(|n| (n as f32 * 0.02).sin() * (n as f32 * 0.0013).sin() * 0.3));
        voice.recording = Some(r);
    }

    #[test]
    fn the_microphone_slides_to_the_end_and_can_be_pressed_there_at_once() {
        use egui_kittest::kittest::Queryable;
        let mut h = bar(1.);
        let (from, end, plus) = (h.get_by_label("Dictate").rect(), h.get_by_label("Send").rect(), h.get_by_label("Add").rect());
        let high = h.get_by_label("Agent").rect().top();
        begin(&mut h.state_mut().1);
        h.step();
        assert!(h.query_by_label("Dictate").is_none());
        assert!((h.get_by_label("Transcribe").rect().center() - end.center()).length() < 1.);
        assert_eq!(h.get_by_label("Discard recording").rect(), plus);
        h.run_steps(30);
        assert!((h.get_by_label("Agent").rect().top() - high).abs() < 0.1, "nothing below it jumps");
        assert!(h.query_by_label("Send").is_none());
        // Discarded with a double click: the second one does not open the menu.
        for _ in 0..2 {
            let at = plus.center();
            for pressed in [true, false] {
                h.event(egui::Event::PointerMoved(at));
                h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
                h.step();
            }
            h.step();
        }
        assert!(h.state().1.idle());
        assert!((h.get_by_label("Dictate").rect().center() - from.center()).length() < 0.1);
        assert!(h.query_by_label("Add photos and files").is_none());
        assert_eq!(h.state().0.draft, "Make the second scene slower");
    }

    /// Escape is for the recording first. What else it would close stays open.
    #[test]
    fn escape_discards_the_recording_before_anything_else() {
        use egui_kittest::kittest::Queryable;
        let folder = tempfile::tempdir().unwrap();
        let (chats, mut ready) = (folder.path().join("chats.db"), false);
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1180., 780.)).build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    Store::open(&chats).unwrap().add_first_five().unwrap();
                    VrikshApp::new(ui.ctx(), &chats, Default::default(), Default::default()).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h.get_by_label("Usage").click();
        h.run_steps(10);
        let words = "This chat has not used any tokens yet.";
        h.get_by_label(words);
        let app = h.state_mut().as_mut().unwrap();
        begin(&mut app.voice);
        app.voice.recording.as_mut().unwrap().chat = app.tabs[0].chat.id;
        h.key_press(Key::Escape);
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().voice.idle());
        h.get_by_label(words);
        h.key_press(Key::Escape);
        h.run_steps(20);
        assert!(h.query_by_label(words).is_none());
    }

    /// Pictures of both movements, for a person to look at: set VRIKSH_PICTURES to a folder.
    #[test]
    #[ignore = "makes pictures"]
    fn pictures_of_the_movement() {
        let folder = PathBuf::from(std::env::var_os("VRIKSH_PICTURES").expect("a folder"));
        let mut h = bar(2.);
        let keep = |h: &mut egui_kittest::Harness<'static, (Tab, Voice)>, name: &str| {
            for frame in 0..=20 {
                h.render().unwrap().save(folder.join(format!("{name}-{frame:02}.png"))).unwrap();
                h.step();
            }
        };
        begin(&mut h.state_mut().1);
        keep(&mut h, "record");
        h.state_mut().1.cancel();
        keep(&mut h, "cancel");
        h.state_mut().1.pending = Some((1, channel().1));
        h.run_steps(3);
        h.render().unwrap().save(folder.join("reading.png")).unwrap();
    }

    #[test]
    fn a_finished_recording_goes_to_its_chat_although_the_user_left_it() {
        let (_store, tab) = tab();
        let (sender, read) = channel();
        let mut voice = Voice { pending: Some((1, read)), ..Voice::default() };
        voice.leave_other_chats(Some(2));
        sender.send(Read { text: Ok("Make it slower".into()), took: None }).unwrap();
        let mut tabs = [tab];
        voice.poll(&mut tabs, &egui::Context::default());
        assert_eq!(tabs[0].draft, "Make it slower");
    }

    #[test]
    fn what_was_said_before_it_stopped_can_still_be_used() {
        static AWAY: AtomicU8 = AtomicU8::new(0);
        let (r, _) = fake(Duration::from_secs(60), &AWAY);
        AWAY.store(MINIMISED, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(400));
        let (_store, tab) = tab();
        let mut tabs = [tab];
        let mut voice = Voice { recording: Some(r), ..Voice::default() };
        voice.poll(&mut tabs, &egui::Context::default());
        let (why, seconds) = voice.recording.as_ref().unwrap().over.clone().unwrap();
        assert!(why.contains("minimised") && seconds == 2, "{why} {seconds}");
    }
}
