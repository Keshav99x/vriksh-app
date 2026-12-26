//! Local, opt-in dictation. Only buffered speech reaches the bundled CLI, via stdin.
use super::*;
use crate::glass::{ASLEEP, AWAY, MINIMISED};
use egui::Rect;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{atomic::AtomicU8, mpsc::RecvTimeoutError, Mutex},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Voice {
    recording: Option<Recording>,
    pending: Option<(i64, Receiver<Result<String, String>>)>,
    /// When the last recording ended.
    ended: Option<Instant>,
}
/// The longest recording, in seconds.
const MOST: u64 = 300;
type Samples = Arc<Mutex<Vec<f32>>>;
struct Recording {
    chat: i64,
    small: bool,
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
/// Why this model cannot be used on this PC.
pub fn ready(small: bool) -> Result<(), String> {
    paths(small).map(drop)
}
fn paths(small: bool) -> Result<(PathBuf, PathBuf), String> {
    let cli = programs::own_tool("whisper/Release/whisper-cli.exe");
    let model = programs::own_tool(if small { "whisper/small.bin" } else { "whisper/turbo.bin" });
    cli.zip(model).ok_or_else(|| "Dictation is not set up on this PC. It needs Whisper, a free program that runs here and sends nothing out. The script get-whisper.ps1 in the source code of Vriksh gets it (1.5 GB). It needs an NVIDIA graphics card.".to_owned())
}
impl Voice {
    pub fn leave_other_chats(&mut self, active: Option<i64>) {
        if self.recording.as_ref().is_some_and(|r| Some(r.chat) != active) {
            self.recording = None;
        }
        if self.pending.as_ref().is_some_and(|(id, _)| Some(*id) != active) {
            self.pending = None;
        }
    }
    pub fn idle(&self) -> bool {
        self.recording.is_none() && self.pending.is_none()
    }
    pub fn start(&mut self, chat: i64, small: bool) -> Result<(), String> {
        paths(small)?;
        let microphone = Microphone::open(Duration::from_secs(MOST), &AWAY, default_microphone)?;
        self.recording = Some(Recording { chat, small, microphone, over: None });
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
                Err(_) => Err("Transcription stopped.".into()),
            };
            if let Some(t) = tabs.iter_mut().find(|t| t.chat.id == *id) {
                match result {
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
        let Some(Recording { chat, small, microphone, over }) = self.recording.take() else { return };
        self.ended = Some(Instant::now());
        let Microphone { rate, samples, stop, ended, .. } = microphone;
        drop(stop);
        let (tx, rx) = channel();
        self.pending = Some((chat, rx));
        std::thread::spawn(move || {
            // The last sound is in once the microphone was let go.
            if over.is_none() {
                let _ = ended.recv_timeout(Duration::from_secs(5));
            }
            let result = samples.lock().map_err(|_| "Could not read microphone.".to_string()).and_then(|a| transcribe(&a, rate, small));
            let _ = tx.send(result);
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

    /// How long it has been, and the sound of the last seconds.
    pub fn sound(&self, ui: &mut Ui, rect: Rect) {
        let Some(r) = &self.recording else { return };
        let seconds = r.over.as_ref().map_or_else(|| r.microphone.started.elapsed().as_secs(), |over| over.1);
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("sound").max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut row;
        ui.shrink_clip_rect(rect);
        ui.label(format!("{}:{:02}", seconds / 60, seconds % 60));
        if let Some((why, _)) = &r.over {
            controls::cut(ui, RichText::new(format!("Recording stopped: {why}")).color(AMBER));
            return;
        }
        let rect = ui.available_rect_before_wrap();
        let bars = (rect.width() / 5.).max(0.) as usize;
        if let Ok(audio) = r.microphone.samples.lock() {
            for (i, chunk) in audio.rchunks((r.microphone.rate / 40) as usize).take(bars).enumerate() {
                let peak = chunk.iter().fold(0.0_f32, |v, s| v.max(s.abs()));
                let c = rect.right_center() - vec2(5. * i as f32 + 2., 0.);
                let d = vec2(0., (peak * 36.).clamp(1., 14.));
                ui.painter().line_segment([c - d, c + d], egui::Stroke::new(2., TEXT));
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(35));
    }
}
fn wave(samples: &[f32], rate: u32) -> Vec<u8> {
    let n = samples.len() * 16000 / rate as usize;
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
        let start = i * rate as usize / 16000;
        let end = ((i + 1) * rate as usize / 16000).max(start + 1);
        let sample = samples[start..end].iter().sum::<f32>() / (end - start) as f32;
        wav.extend(((sample * 32767.) as i16).to_le_bytes());
    }
    wav
}
fn transcribe(samples: &[f32], rate: u32, small: bool) -> Result<String, String> {
    if samples.len() < rate as usize / 3 || !samples.iter().any(|s| s.abs() > 0.003) {
        return Err("No speech detected. Try again.".into());
    }
    let (cli, model) = paths(small)?;
    let mut process = Command::new(&cli)
        .current_dir(cli.parent().unwrap())
        .creation_flags(0x08000000)
        .arg("-m")
        .arg(model)
        .args(["-l", "auto", "-nt", "-np", "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = process.stdin.take().unwrap().write_all(&wave(samples, rate));
    let result = process.wait_with_output().map_err(|e| e.to_string())?;
    if sent.is_err() || !result.status.success() {
        return Err("Whisper failed. Try the smaller model in Settings.".into());
    }
    let text = String::from_utf8_lossy(&result.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("No speech detected.".into());
    }
    Ok(text)
}
#[test]
fn converts_to_mono_pcm() {
    let bytes = wave(&vec![0.5; 48000], 48000);
    assert_eq!(bytes.len(), 32044);
    assert_eq!(&bytes[40..44], &32000u32.to_le_bytes());
    assert_eq!(&bytes[44..46], &16383i16.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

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
        (Recording { chat: 1, small: true, microphone: microphone.unwrap(), over: None }, released)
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
                ui.painter().rect_filled(ui.max_rect(), 0., look::BEHIND);
                composer::compose(ui, t, &mut Vec::new(), &HashMap::new(), &HashMap::new(), voice, false);
            },
            (t, Voice::default()),
        );
        h.run_steps(3);
        h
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
