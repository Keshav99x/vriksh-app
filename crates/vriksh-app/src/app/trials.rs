//! Trials of agent versions that Vriksh was not tested with. One that does not ask before it changes something may only
//! read and talk. Newer versions are loaded beside the one in use, and only take its place after a good trial.

use super::settings::quiet;
use super::*;
use crate::install::{self, Progress, Source};
use crate::newest;
use std::sync::atomic::AtomicBool;
use vriksh_core::session::Jobs;
use vriksh_core::trial::{self, Tried};

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Running,
    Good,
    Bad(String),
    Unclear(String),
    /// It failed, and the user lets it work all the same.
    Allowed,
}

enum Newer {
    Looking,
    /// There is none.
    Newest,
    Found(Source),
    Getting(Source, Arc<Progress>),
    Problem(String),
}

/// What the user wants with an agent's program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Again,
    /// Use it although it failed.
    Allow,
    /// Back to the version that Vriksh was tested with.
    Tested,
    Look,
    Get,
    Stop,
}

/// What came of a newer version: where it is and how its trial went.
pub type GotNewer = Result<(PathBuf, Tried), String>;

#[derive(Default)]
pub struct Trials {
    of: HashMap<AgentKind, (String, State)>,
    newer: HashMap<AgentKind, Newer>,
    /// The programs as they were found at the start, without what the user has chosen later.
    usual: HashMap<AgentKind, PathBuf>,
}

/// The names of the saved settings.
fn result_name(kind: AgentKind) -> String {
    format!("trial {}", kind.id())
}
fn version_name(kind: AgentKind) -> String {
    format!("version {}", kind.id())
}

/// Tries this program in a folder of its own, which is gone afterwards.
fn attempt(kind: AgentKind, program: &Path, data: &Path) -> Tried {
    let folder = data.join("trials").join(format!("{}-{}", kind.id(), std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let tried = trial::run(kind, program, &folder, &[programs::CODEX_SANDBOX], &Jobs, &AtomicBool::new(false));
    // Windows lets go of the files a moment after a program has ended.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir(data.join("trials"));
    tried
}

impl Trials {
    /// Why the agent of this chat may only talk, for the card above the message box.
    pub(super) fn why_only_talks(&self, kind: AgentKind) -> Option<(String, String)> {
        match self.of.get(&kind)? {
            (version, State::Bad(why)) => Some((format!("{} {version} may only read and talk", kind.name()), why.clone())),
            _ => None,
        }
    }
}

impl VrikshApp {
    /// Before the first agent starts: the version that the user has chosen, and what is known of it.
    pub(super) fn load_trials(&mut self) {
        let Some(data) = self.programs.data.clone().filter(|_| self.programs.tries) else { return };
        for kind in AgentKind::ALL {
            if let Some(program) = self.programs.get(kind) {
                self.trials.usual.insert(kind, program.to_owned());
            }
            let chosen = self.store.setting(&version_name(kind)).ok().flatten();
            // A later Vriksh may have been tested with a newer one.
            let chosen = chosen.filter(|version| newest::is_newer(version, programs::tested(kind)));
            let source = chosen.zip(self.programs.source(kind)).map(|(version, tested)| Source { version, ..tested.clone() });
            if let Some(program) = source.and_then(|source| install::installed(&source, &data)) {
                self.programs.set(kind, program);
            }
            // Its version is only known in a moment. Until then a bad one counts as it did before.
            if let Some((version, state @ State::Bad(_))) = self.saved_trial(kind) {
                self.trials.of.insert(kind, (version, state));
                self.programs.only_talks.push(kind);
            }
        }
    }

    fn saved_trial(&self, kind: AgentKind) -> Option<(String, State)> {
        let saved = self.store.setting(&result_name(kind)).ok().flatten()?;
        let mut lines = saved.splitn(3, '\n');
        let (version, state, why) = (lines.next()?, lines.next()?, lines.next().unwrap_or_default());
        let state = match state {
            "good" => State::Good,
            "allowed" => State::Allowed,
            "bad" => State::Bad(why.to_owned()),
            _ => return None,
        };
        Some((version.to_owned(), state))
    }

    /// The agent has told its version.
    pub(super) fn try_version(&mut self, kind: AgentKind, version: &str) {
        if !self.programs.tries {
            return;
        }
        if version == programs::tested(kind) {
            self.trials.of.remove(&kind);
            return self.only_talk(kind, false);
        }
        match self.saved_trial(kind).filter(|(known, _)| known == version) {
            Some((_, state)) => self.settle_trial(kind, version, state),
            None => self.start_trial(kind, version),
        }
    }

    fn start_trial(&mut self, kind: AgentKind, version: &str) {
        let (Some(program), Some(data)) = (self.programs.get(kind).map(Path::to_owned), self.programs.data.clone()) else { return };
        self.trials.of.insert(kind, (version.to_owned(), State::Running));
        let (sender, ctx, version) = (self.sender.clone(), self.ctx.clone(), version.to_owned());
        std::thread::spawn(move || {
            let _ = sender.send(News::Trial(kind, version, attempt(kind, &program, &data)));
            ctx.request_repaint();
        });
    }

    pub(super) fn tried_version(&mut self, kind: AgentKind, version: &str, tried: Tried) {
        // Another program may have taken its place meanwhile.
        if !matches!(self.trials.of.get(&kind), Some((known, State::Running)) if known == version) {
            return;
        }
        let state = match tried {
            Tried::Good => State::Good,
            Tried::Bad(why) => State::Bad(why),
            Tried::Unclear(why) => State::Unclear(why),
        };
        self.keep_trial(kind, version, &state);
        self.settle_trial(kind, version, state);
    }

    fn keep_trial(&mut self, kind: AgentKind, version: &str, state: &State) {
        let saved = match state {
            State::Good => format!("{version}\ngood"),
            State::Allowed => format!("{version}\nallowed"),
            State::Bad(why) => format!("{version}\nbad\n{why}"),
            // The next start tries once more.
            State::Unclear(_) | State::Running => {
                let _ = self.store.drop_setting(&result_name(kind));
                return;
            }
        };
        if let Err(error) = self.store.set_setting(&result_name(kind), &saved) {
            self.tell_problem(format!("What came of the trial could not be saved: {error}"));
        }
    }

    fn settle_trial(&mut self, kind: AgentKind, version: &str, state: State) {
        let bad = matches!(state, State::Bad(_));
        self.trials.of.insert(kind, (version.to_owned(), state));
        self.only_talk(kind, bad);
    }

    /// Chats of this agent may only read and talk from now on, or may do again what their mode says.
    fn only_talk(&mut self, kind: AgentKind, on: bool) {
        if self.programs.only_talks.contains(&kind) == on {
            return;
        }
        self.programs.only_talks.retain(|k| *k != kind);
        if on {
            self.programs.only_talks.push(kind);
        }
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()).filter(|tab| tab.chat.agent == kind) {
            // One that works already must not go on with what it may do no longer.
            if on {
                tab.stop(&self.store);
            }
        }
        self.connect();
    }

    pub(super) fn trial_wish(&mut self, kind: AgentKind, wish: Wish) {
        let version = self.versions.iter().find(|v| v.0 == kind).map(|v| v.1.clone());
        match (wish, version) {
            (Wish::Again, Some(version)) => self.start_trial(kind, &version),
            (Wish::Allow, Some(version)) => {
                self.keep_trial(kind, &version, &State::Allowed);
                self.settle_trial(kind, &version, State::Allowed);
            }
            (Wish::Tested, _) => self.use_tested(kind),
            (Wish::Look, Some(version)) => {
                let Some(tested) = self.programs.source(kind).cloned() else { return };
                self.trials.newer.insert(kind, Newer::Looking);
                let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let _ = sender.send(News::Newest(kind, newest::look(&tested, &version)));
                    ctx.request_repaint();
                });
            }
            (Wish::Get, _) => {
                let (Some(Newer::Found(source)), Some(data)) = (self.trials.newer.remove(&kind), self.programs.data.clone()) else { return };
                let progress = Arc::new(Progress::default());
                self.trials.newer.insert(kind, Newer::Getting(source.clone(), progress.clone()));
                let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
                std::thread::spawn(move || {
                    let got = install::get(&source, &data, &progress).map(|program| {
                        let tried = attempt(kind, &program, &data);
                        (program, tried)
                    });
                    let _ = sender.send(News::GotNewer(kind, got));
                    ctx.request_repaint();
                });
            }
            (Wish::Stop, _) => {
                if let Some(Newer::Getting(_, progress)) = self.trials.newer.get(&kind) {
                    progress.stop.store(true, Ordering::Relaxed);
                }
            }
            (_, None) => {}
        }
    }

    pub(super) fn newest_said(&mut self, kind: AgentKind, said: Result<Option<Source>, String>) {
        let newer = match said {
            Ok(Some(source)) => Newer::Found(source),
            Ok(None) => Newer::Newest,
            Err(why) => Newer::Problem(why),
        };
        self.trials.newer.insert(kind, newer);
    }

    /// Only one that asked and listened takes the place of the version in use.
    pub(super) fn got_newer(&mut self, kind: AgentKind, got: GotNewer) {
        let Some(Newer::Getting(source, _)) = self.trials.newer.remove(&kind) else { return };
        let why = match got {
            Ok((program, Tried::Good)) => {
                if let Err(error) = self.store.set_setting(&version_name(kind), &source.version) {
                    self.trials.newer.insert(kind, Newer::Problem(format!("This choice could not be saved: {error}")));
                    return;
                }
                self.keep_trial(kind, &source.version, &State::Good);
                let before = self.programs.get(kind).map(Path::to_owned);
                self.change_program(kind, program);
                return self.tidy_programs(kind, before.as_deref());
            }
            Ok((program, Tried::Bad(why) | Tried::Unclear(why))) => {
                if let Some(folder) = program.ancestors().find(|f| f.parent().is_some_and(|up| up.ends_with("programs"))) {
                    let _ = std::fs::remove_dir_all(folder);
                }
                format!("Version {} was not taken, and nothing has changed. {why}", source.version)
            }
            // Without words it was the user who stopped it.
            Err(why) if why.is_empty() => return,
            Err(why) => why,
        };
        self.trials.newer.insert(kind, Newer::Problem(why));
    }

    fn change_program(&mut self, kind: AgentKind, program: PathBuf) {
        self.programs.set(kind, program.clone());
        self.versions.retain(|v| v.0 != kind);
        ask_version(kind, program, &self.sender, &self.ctx);
        // Chats that do not work now go on with it. The others take it when they start their agent again.
        for tab in self.tabs.iter_mut().chain(self.sides.values_mut()).filter(|tab| tab.chat.agent == kind && !tab.busy && !tab.signing_in) {
            tab.disconnect();
        }
        self.connect();
    }

    /// Keeps the tested version, the one in use and the one before it.
    fn tidy_programs(&self, kind: AgentKind, before: Option<&Path>) {
        let (Some(data), Some(tested)) = (&self.programs.data, self.programs.source(kind)) else { return };
        let used = [before, self.programs.get(kind)];
        let keep = |folder: &Path| used.iter().flatten().any(|p| p.starts_with(folder)) || folder.ends_with(format!("{}-{}", kind.id(), tested.version));
        for folder in std::fs::read_dir(install::folder(data)).into_iter().flatten().flatten().map(|entry| entry.path()) {
            let its = folder.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix(kind.id())?.strip_prefix('-'));
            if its.is_some() && !keep(&folder) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }

    fn use_tested(&mut self, kind: AgentKind) {
        let _ = self.store.drop_setting(&version_name(kind));
        let Some(source) = self.programs.source(kind).cloned() else { return };
        let there = self.programs.data.as_deref().and_then(|data| install::installed(&source, data));
        let chosen = self.versions.iter().any(|v| v.0 == kind && newest::is_newer(&v.1, &source.version)) && self.programs.is_own(kind);
        match there.or_else(|| self.trials.usual.get(&kind).filter(|_| chosen).cloned()) {
            Some(program) => self.change_program(kind, program),
            None => _ = self.trials.newer.insert(kind, Newer::Found(source)),
        }
    }

    /// What is said about a version, and whether that is a warning.
    fn trial_words(&self, kind: AgentKind, version: &str) -> (String, bool) {
        let tested = programs::tested(kind);
        if version == tested {
            return ("tested with Vriksh".into(), false);
        }
        match self.trials.of.get(&kind).filter(|(known, _)| known == version).map(|(_, state)| state) {
            Some(State::Running) => ("is being tried\u{2026}".into(), false),
            Some(State::Good) => ("tried on this PC: it asks before it changes something".into(), false),
            Some(State::Bad(why)) => (format!("may only read and talk. {why}"), true),
            Some(State::Allowed) => ("failed its trial and is used all the same, because you said so".into(), true),
            Some(State::Unclear(why)) => (format!("not tested, and the trial could not tell. Vriksh was tested with {tested}. {why}"), true),
            None => (format!("not tested, Vriksh was tested with {tested}"), true),
        }
    }

    /// Versions with something to say, for the list at the left.
    pub(super) fn odd_versions(&self) -> Vec<(String, String)> {
        let odd = |(kind, version): &(AgentKind, String)| {
            let (words, warns) = self.trial_words(*kind, version);
            let short = if self.programs.only_talks.contains(kind) { "may only talk" } else { "is untested" };
            warns.then(|| (format!("{} {version} {short}", kind.name()), format!("{} {version}: {words}", kind.name())))
        };
        self.versions.iter().filter_map(odd).collect()
    }

    pub(super) fn programs_part(&mut self, ui: &mut Ui) {
        for (kind, version) in self.versions.clone() {
            ui.push_id(kind.id(), |ui| {
                let (words, warns) = self.trial_words(kind, &version);
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} {version}", kind.name()));
                    ui.label(RichText::new(words).color(if warns { amber() } else { dim() }));
                });
                if !self.programs.tries {
                    return;
                }
                ui.horizontal_wrapped(|ui| self.program_buttons(ui, kind, &version));
                ui.add_space(6.);
            });
        }
        if self.programs.tries {
            quiet(ui, "Vriksh tries a version that it does not know before you rely on it: does the agent ask before it changes a file, and does it listen to a no? The trial runs on this PC, without your accounts, and uses none of your limits.");
        }
    }

    fn program_buttons(&mut self, ui: &mut Ui, kind: AgentKind, version: &str) {
        let mut wish = |wish| self.acts.push(Act::Program(kind, wish));
        let state = self.trials.of.get(&kind).map(|(_, state)| state);
        if matches!(state, Some(State::Bad(_) | State::Unclear(_))) && ui.button("Try again").clicked() {
            wish(Wish::Again);
        }
        if version != programs::tested(kind) && self.programs.source(kind).is_some() && ui.button(format!("Use {}", programs::tested(kind))).clicked() {
            wish(Wish::Tested);
        }
        if matches!(state, Some(State::Bad(_))) && hint(ui.button("Use it anyway"), "It may change files and run commands although you were not asked").clicked() {
            wish(Wish::Allow);
        }
        match self.trials.newer.get(&kind) {
            None if self.programs.source(kind).is_some() => {
                if ui.button("Look for a newer one").clicked() {
                    wish(Wish::Look);
                }
            }
            None => {}
            Some(Newer::Looking) => quiet(ui, "Looking for a newer one\u{2026}"),
            Some(Newer::Newest) => quiet(ui, "There is no newer one."),
            Some(Newer::Found(source)) => {
                if ui.add(look::primary(&format!("Get and try {} ({} MB)", source.version, extras::megabytes(source.size)))).clicked() {
                    wish(Wish::Get);
                }
                quiet(ui, format!("From {}. {version} stays if the trial goes wrong.", source.maker));
            }
            Some(Newer::Getting(source, progress)) => {
                let checking = progress.checking.load(Ordering::Relaxed);
                let how = if checking { "checking and trying it".to_owned() } else { format!("{} of {} MB", extras::megabytes(progress.loaded.load(Ordering::Relaxed)), extras::megabytes(source.size)) };
                quiet(ui, format!("Getting {}: {how}", source.version));
                if !checking && ui.button("Stop").clicked() {
                    wish(Wish::Stop);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            Some(Newer::Problem(why)) => {
                if ui.button("Look again").clicked() {
                    wish(Wish::Look);
                }
                ui.add(Label::new(RichText::new(why).color(amber())).wrap());
            }
        }
    }

    /// For tests and pictures: this came of the trial.
    #[doc(hidden)]
    pub fn pretend_trial(&mut self, kind: AgentKind, version: &str, tried: Tried) {
        self.versions.retain(|v| v.0 != kind);
        self.versions.push((kind, version.to_owned()));
        self.trials.of.insert(kind, (version.to_owned(), State::Running));
        self.tried_version(kind, version, tried);
    }
}
