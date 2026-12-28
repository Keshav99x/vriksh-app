//! New public versions. Vriksh asks GitHub when it starts and once a day, and loads one only after a click.
use super::*;
use crate::install::Progress;
use crate::release::{self, Release};

const OFTEN: Duration = Duration::from_secs(24 * 60 * 60);
/// The names of the saved settings.
const AUTO: &str = "look for updates";
const HIDDEN: &str = "hidden update";

#[derive(Default)]
enum State {
    /// Nothing is known yet.
    #[default]
    Unknown,
    Looking,
    Newest,
    Found(Release),
    Getting(Release, Arc<Progress>),
}

pub struct Updates {
    auto: bool,
    /// The version whose line the user closed. The settings still offer it.
    hidden: String,
    state: State,
    problem: Option<String>,
    asked: Option<std::time::Instant>,
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

impl Updates {
    pub(super) fn load(store: &Store) -> Self {
        let saved = |name| store.setting(name).ok().flatten().unwrap_or_default();
        Self { auto: saved(AUTO) != "off", hidden: saved(HIDDEN), state: State::Unknown, problem: None, asked: None }
    }

    pub(super) fn stop(&mut self) {
        if let State::Getting(_, progress) = &self.state {
            progress.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The line above the message box.
    pub(super) fn line(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if let State::Found(release) | State::Getting(release, _) = &self.state {
            if release.version != self.hidden {
                notices::small_line(ui, acts, |ui, acts| self.offer(ui, acts));
            }
        }
    }

    fn offer(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let quiet = |ui: &mut Ui, text: String| _ = ui.label(RichText::new(text).color(dim()));
        match &self.state {
            State::Found(release) => {
                quiet(ui, format!("Vriksh {} is out.", release.version));
                if ui.add(look::primary(&format!("Get it ({} MB)", megabytes(release.size)))).clicked() {
                    acts.push(Act::GetUpdate);
                }
                if ui.button("What is new").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{}/releases/tag/v{}", release::HOME, release.version)));
                }
            }
            State::Getting(release, progress) => {
                let loaded = progress.loaded.load(Ordering::Relaxed);
                let how = if progress.checking.load(Ordering::Relaxed) { "checking it".to_owned() } else { format!("{} of {} MB", megabytes(loaded), megabytes(release.size)) };
                quiet(ui, format!("Getting Vriksh {}: {how}", release.version));
                if ui.button("Stop").clicked() {
                    acts.push(Act::StopUpdate);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            State::Unknown | State::Looking | State::Newest => {}
        }
        if let Some(problem) = &self.problem {
            ui.add(Label::new(RichText::new(problem).color(amber())).wrap());
        }
    }

    /// The same in the settings, with the switch.
    pub(super) fn part(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let quiet = |ui: &mut Ui, text: &str| _ = ui.add(Label::new(RichText::new(text).color(dim())).wrap());
        match &self.state {
            State::Unknown if self.problem.is_none() => quiet(ui, "Vriksh has not looked for a newer version yet."),
            State::Looking => quiet(ui, "Looking for a newer version\u{2026}"),
            State::Newest => quiet(ui, "This is the newest version."),
            State::Unknown | State::Found(_) | State::Getting(..) => {}
        }
        if self.problem.is_some() || matches!(self.state, State::Found(_) | State::Getting(..)) {
            ui.horizontal_wrapped(|ui| self.offer(ui, acts));
        }
        if matches!(self.state, State::Unknown | State::Newest) && ui.button("Look now").clicked() {
            acts.push(Act::LookForUpdate);
        }
        ui.add_space(6.);
        let mut on = self.auto;
        if look::switch(ui, &mut on, "Look for new versions by itself").clicked() {
            acts.push(Act::AutoUpdate(on));
        }
        quiet(ui, "It asks GitHub when Vriksh starts and once a day. Nothing about you or your chats is sent, but GitHub sees your internet address, as every website does. A new version is loaded only when you click.");
    }
}

impl VrikshApp {
    /// Whether this Vriksh gets public versions. One that somebody built does not.
    pub(super) fn may_update(&self) -> bool {
        self.programs.releases.is_some() && self.own.is_some()
    }

    pub(super) fn look_at_releases(&mut self) {
        let due = self.updates.auto && self.updates.asked.is_none_or(|at| at.elapsed() > OFTEN);
        if due && self.new_version != Some(true) {
            self.ask_releases(false);
        }
    }

    /// Asks GitHub. Only when the user wanted it does a failure matter.
    pub(super) fn ask_releases(&mut self, asked: bool) {
        let Some(page) = self.programs.releases.clone().filter(|_| self.may_update()) else { return };
        if matches!(self.updates.state, State::Looking | State::Getting(..)) {
            return;
        }
        self.updates.asked = Some(std::time::Instant::now());
        self.updates.problem = None;
        self.updates.state = State::Looking;
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::Release(release::newer(&page), asked));
            ctx.request_repaint();
        });
    }

    /// For pictures only: a version that is out, and how much of it is loaded.
    #[doc(hidden)]
    pub fn pretend_release(&mut self, version: &str, loaded: Option<u64>) {
        let release = Release { version: version.into(), url: String::new(), size: 26_340_352, checksum: String::new() };
        self.updates.asked = Some(std::time::Instant::now());
        self.updates.state = match loaded {
            Some(loaded) => State::Getting(release, Arc::new(Progress { loaded: loaded.into(), ..Progress::default() })),
            None => State::Found(release),
        };
    }

    pub(super) fn release_said(&mut self, said: Result<Option<Release>, String>, asked: bool) {
        self.updates.state = match said {
            Ok(Some(release)) => State::Found(release),
            Ok(None) => State::Newest,
            Err(error) => {
                self.updates.problem = Some(error).filter(|_| asked);
                State::Unknown
            }
        };
    }

    pub(super) fn get_update(&mut self) {
        let (State::Found(release), Some(own)) = (&self.updates.state, self.own.clone()) else { return };
        let (release, progress) = (release.clone(), Arc::new(Progress::default()));
        self.updates.problem = None;
        self.updates.state = State::Getting(release.clone(), progress.clone());
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(News::GotUpdate(release::get(&release, &own, &progress)));
            ctx.request_repaint();
        });
    }

    pub(super) fn got_update(&mut self, got: Result<(), String>) {
        let State::Getting(release, _) = std::mem::take(&mut self.updates.state) else { return };
        match got {
            // The line that offers a restart takes over.
            Ok(()) => self.new_version = Some(true),
            Err(error) => {
                self.updates.state = State::Found(release);
                self.updates.problem = Some(error).filter(|error| !error.is_empty());
            }
        }
    }

    /// The user closed the line. It comes back with the version after this one.
    pub(super) fn hide_release(&mut self) {
        if let State::Found(release) | State::Getting(release, _) = &self.updates.state {
            self.updates.hidden.clone_from(&release.version);
            // If it cannot be saved, it is only asked again.
            let _ = self.store.set_setting(HIDDEN, &self.updates.hidden);
        }
    }

    pub(super) fn set_auto_update(&mut self, on: bool) {
        match self.store.set_setting(AUTO, if on { "on" } else { "off" }) {
            Ok(()) => self.updates.auto = on,
            Err(error) => self.tell_problem(format!("This choice could not be saved: {error}")),
        }
    }
}
