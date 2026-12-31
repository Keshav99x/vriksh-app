//! Reading a reply aloud, and what can be chosen about it.

use super::*;
use crate::speak::{words, Speaks, Windows};

/// Where the window keeps which message is read now: the chat, and the place in it.
pub(super) fn now() -> egui::Id {
    egui::Id::unique("read aloud")
}

#[derive(Default)]
pub struct Aloud {
    /// Tests put one here that only listens.
    pub speaker: Option<Box<dyn Speaks>>,
    /// The voices of this PC, once somebody wanted to see them.
    voices: Option<Vec<String>>,
}

impl VrikshApp {
    fn speaker(&mut self) -> &dyn Speaks {
        let ctx = self.ctx.clone();
        &**self.aloud.speaker.get_or_insert_with(|| Box::new(Windows::new(move || ctx.request_repaint())))
    }

    /// Reads this message, or stops if it is the one that is read now.
    pub(super) fn read_aloud(&mut self, at: usize) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let here = (tab.chat.id, at);
        let Some(text) = tab.messages.get(at).map(|m| words(&m.visible())).filter(|text| !text.is_empty()) else { return };
        if self.ctx.data(|d| d.get_temp(now())) == Some(here) {
            return self.stop_reading();
        }
        let voice = self.layout.voice();
        self.speaker().say(text, voice);
        self.ctx.data_mut(|d| d.insert_temp(now(), here));
    }

    fn stop_reading(&mut self) {
        if let Some(speaker) = &self.aloud.speaker {
            speaker.stop();
        }
        self.ctx.data_mut(|d| d.remove_temp::<(i64, usize)>(now()));
    }

    /// Reads the last reply of this chat, or stops reading.
    pub(super) fn read_last(&mut self) {
        if self.aloud.speaker.as_ref().is_some_and(|speaker| speaker.speaks()) {
            return self.stop_reading();
        }
        let last = self.tabs.get(self.active).filter(|t| !t.busy).and_then(|t| t.messages.iter().rposition(|m| m.role == Role::Agent && !m.visible().trim().is_empty()));
        if let Some(at) = last {
            self.read_aloud(at);
        }
    }

    /// Takes away the sign when the voice is done. While someone dictates, it is quiet.
    pub(super) fn follow_voice(&mut self) {
        let Some(speaker) = &self.aloud.speaker else { return };
        let problem = speaker.problem();
        if !self.voice.idle() && speaker.speaks() {
            speaker.stop();
        }
        if !speaker.speaks() {
            self.ctx.data_mut(|d| d.remove_temp::<(i64, usize)>(now()));
        }
        if let Some(problem) = problem {
            self.tell_problem(problem);
        }
    }

    pub(super) fn aloud_part(&mut self, ui: &mut Ui) {
        let before = self.layout.voice();
        let mut voice = before.clone();
        settings::group(ui, "Reading aloud", "The speaker below a reply reads it to you, with a voice of Windows. Nothing leaves this PC.", |ui| {
            if self.aloud.voices.is_none() {
                self.aloud.voices = Some(self.speaker().voices());
            }
            let all = self.aloud.voices.clone().unwrap_or_default();
            egui::ComboBox::from_id_salt("voice").width(260.).height(320.).selected_text(voice.name.as_deref().unwrap_or(USUAL)).show_ui(ui, |ui| {
                ui.selectable_value(&mut voice.name, None, USUAL);
                for name in all {
                    ui.selectable_value(&mut voice.name, Some(name.clone()), name);
                }
            });
            let speeds = [(80, "Slow"), (100, "Normal"), (130, "Quick"), (170, "Very quick")];
            if let Some(speed) = settings::pick(ui, (voice.speed * 100.).round() as u32, &speeds) {
                voice.speed = f64::from(speed) / 100.;
            }
            if ui.button("Try it").clicked() {
                let voice = voice.clone();
                self.speaker().say("This is how I read a reply to you.".into(), voice);
            }
            settings::quiet(ui, "Windows has more voices, also for other languages: in its settings, under Time and language, Speech.");
        });
        if voice != before {
            self.layout.set_voice(&voice);
            self.persist();
        }
    }
}

const USUAL: &str = "The usual voice of Windows";
