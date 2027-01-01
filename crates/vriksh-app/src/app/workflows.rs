//! User-approved jobs in dedicated chats. Persist a step before sending it or starting a check.
use super::*;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use vriksh_proc::AgentProcess;

const KEY: &str = "scheduled jobs";
const MAX_JOBS: usize = 40;
const MAX_STEPS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
enum Phase {
    Scheduled,
    Ready,
    Running,
    CheckReady,
    Checking,
    Missed,
    Paused,
    Done,
    Stopped,
}

impl Phase {
    fn active(self) -> bool {
        matches!(self, Self::Ready | Self::Running | Self::CheckReady | Self::Checking)
    }
    fn owns(self) -> bool {
        self == Self::Scheduled || self.active()
    }
    fn label(self) -> &'static str {
        match self {
            Self::Scheduled => "Scheduled",
            Self::Ready => "Waiting to start a step",
            Self::Running => "Running",
            Self::CheckReady => "Waiting to run the check",
            Self::Checking => "Checking the goal",
            Self::Missed => "Missed",
            Self::Paused => "Paused",
            Self::Done => "Done",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Run {
    name: String,
    folder: String,
    account: String,
    model: Option<String>,
    effort: Option<String>,
    mode: String,
    at: i64,
    max_turns: u16,
    max_minutes: u16,
    max_tokens: u64,
    steps: Vec<String>,
    check: String,
    phase: Phase,
    begun: Option<i64>,
    step: usize,
    turns: u16,
    tokens: u64,
    before: u64,
    reported: bool,
    exit: Option<i32>,
    reason: String,
}

impl Run {
    fn pause(&mut self, reason: impl Into<String>) {
        self.phase = Phase::Paused;
        self.reason = reason.into();
    }

    fn valid(&self) -> bool {
        !self.steps.is_empty()
            && self.steps.len() <= MAX_STEPS
            && self.step < self.steps.len()
            && (1..=16).contains(&self.max_turns)
            && (1..=120).contains(&self.max_minutes)
            && self.turns <= self.max_turns
            && !self.check.contains(['\r', '\n', '\0'])
    }

    fn recovered(&mut self, now: i64) -> bool {
        if self.phase.active() {
            self.pause("Vriksh closed before this job finished. Check its chat before starting another job.");
        } else if self.phase == Phase::Scheduled && self.at <= now {
            self.phase = Phase::Missed;
            self.reason = "Vriksh was closed when this job was due.".into();
        } else {
            return false;
        }
        true
    }

    fn budget(&self, now: i64) -> Option<&'static str> {
        if self.begun.is_some_and(|begun| now.saturating_sub(begun) >= i64::from(self.max_minutes) * 60) {
            Some("The time limit was reached.")
        } else if matches!(self.phase, Phase::Ready | Phase::Running) && self.max_tokens != 0 && self.tokens >= self.max_tokens {
            Some("The reported token limit was reached.")
        } else {
            None
        }
    }

    fn following(&mut self) {
        if self.step + 1 < self.steps.len() {
            self.step += 1;
            self.phase = Phase::Ready;
        } else {
            self.phase = if self.check.is_empty() { Phase::Done } else { Phase::CheckReady };
        }
    }

    fn checked(&mut self, code: i32) {
        self.exit = Some(code);
        if code == 0 {
            self.phase = Phase::Done;
            self.reason = "The check passed.".into();
        } else if self.turns >= self.max_turns {
            self.pause(format!("The check exited with code {code}. The turn limit was reached."));
        } else {
            self.phase = Phase::Ready;
        }
    }

    fn prompt(&self) -> String {
        let step = &self.steps[self.step];
        let mut message = format!("Job step {} of {}.\n\n{step}", self.step + 1, self.steps.len());
        if let Some(code) = self.exit {
            message.push_str(&format!("\n\nVriksh ran the user-configured check and it exited with code {code}. Continue this step and address the failure. The check is: {}", self.check));
        }
        message
    }
}

struct Draft {
    source: Chat,
    name: String,
    steps: String,
    check: String,
    approve_check: bool,
    delay: i64,
    turns: u16,
    minutes: u16,
    tokens: u64,
}

#[derive(Default)]
pub(super) struct Workflows {
    items: BTreeMap<i64, Run>,
    checks: HashMap<i64, AgentProcess>,
    draft: Option<Draft>,
    pub show: bool,
    problem: Option<String>,
    locked: bool,
}

impl Workflows {
    pub(super) fn load(store: &Store, now: i64) -> Self {
        let mut list = Self::default();
        let read = store
            .setting(KEY)
            .map_err(|e| e.to_string())
            .and_then(|value| value.map_or(Ok(BTreeMap::new()), |v| serde_json::from_str(&v).map_err(|e| e.to_string())));
        match read {
            Ok(items) if items.values().all(Run::valid) => list.items = items,
            Ok(_) => {
                list.locked = true;
                list.problem = Some("Scheduled jobs contain invalid limits or steps. Automatic work is off.".into());
            }
            Err(error) => {
                list.locked = true;
                list.problem = Some(format!("Scheduled jobs could not be read. {error}"));
            }
        }
        let mut changed = false;
        for run in list.items.values_mut() {
            changed |= run.recovered(now);
        }
        if changed {
            list.save(store);
        }
        list
    }

    fn save(&mut self, store: &Store) -> bool {
        if self.locked {
            return false;
        }
        let result =
            serde_json::to_string(&self.items).map_err(|e| e.to_string()).and_then(|text| store.set_setting(KEY, &text).map_err(|e| e.to_string()));
        if let Err(error) = result {
            self.locked = true;
            self.problem = Some(format!("Scheduled jobs could not be saved. Automatic work has stopped. {error}"));
            return false;
        }
        true
    }

    pub(super) fn owns(&self, chat: i64) -> bool {
        self.items.get(&chat).is_some_and(|run| run.phase.owns())
    }

    pub(super) fn checking(&self) -> usize {
        self.checks.len()
    }

    pub(super) fn active(&self, chat: i64) -> bool {
        self.items.get(&chat).is_some_and(|run| run.phase.active())
    }

    pub(super) fn check_at(&self, path: &str) -> Option<&str> {
        if self.checks.is_empty() {
            return None;
        }
        let folder = Path::new(path).canonicalize().ok()?;
        self.checks
            .keys()
            .map(|id| &self.items[id])
            .find(|run| {
                let checking = Path::new(&run.folder);
                folder.starts_with(checking) || checking.starts_with(&folder)
            })
            .map(|run| run.name.as_str())
    }
}

fn start_check(folder: &str, command: &str) -> std::io::Result<AgentProcess> {
    // The user approves this exact command. Agent output is never taken as a command.
    let script = format!("$ErrorActionPreference = 'Stop'\n$global:LASTEXITCODE = 0\n& {{\n{command}\n}}\n$worked = $?\nif ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}\nif ($worked) {{ exit 0 }} else {{ exit 1 }}");
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let script = base64::engine::general_purpose::STANDARD.encode(bytes);
    AgentProcess::spawn(
        Command::new(crate::terminal::shell())
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &script])
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
}

impl VrikshApp {
    fn create_workflow(&mut self, draft: &Draft, now: i64) -> Result<(), String> {
        if self.workflows.items.len() >= MAX_JOBS {
            return Err("Remove an old job before adding another.".into());
        }
        if self.workflows.locked {
            return Err("Scheduled jobs could not be saved.".into());
        }
        let steps: Vec<_> = draft.steps.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        if steps.is_empty() || steps.len() > MAX_STEPS || steps.len() > usize::from(draft.turns) {
            return Err("Enter one step per line and give the job at least one turn per step.".into());
        }
        let check = draft.check.trim();
        if !check.is_empty() && (!draft.approve_check || check.contains(['\r', '\n', '\0'])) {
            return Err("Approve the exact one-line check command to schedule it.".into());
        }
        if [&draft.name, &draft.steps, &draft.check].iter().any(|text| vriksh_core::secrets::surely_holds_one(text)) {
            return Err("The job appears to contain a credential. Remove it before saving.".into());
        }
        if modes(draft.source.agent).iter().any(|mode| mode.id == draft.source.mode && mode.unsafe_mode) {
            return Err("Choose an approval mode with checks before scheduling this job.".into());
        }
        let folder = if draft.source.project.is_empty() {
            if !check.is_empty() {
                return Err("A goal check needs a project folder.".into());
            }
            String::new()
        } else {
            let folder = Path::new(&draft.source.project).canonicalize().map_err(|_| "The project folder could not be found.")?;
            if !folder.is_dir() {
                return Err("The project folder could not be found.".into());
            }
            folder.display().to_string()
        };
        if self.store.accounts.get(&draft.source.account).is_none() {
            return Err("Choose a chat with an available account.".into());
        }
        let name = if draft.name.trim().is_empty() { first_line(&steps[0], 60) } else { draft.name.trim().to_owned() };
        let mut chat = Chat { id: 0, title: name.clone(), conversation: None, open: false, ..draft.source.clone() };
        chat.id = self.store.add_chat(&chat).map_err(|e| e.to_string())?;
        if let Some(project) = self.chat_projects.get(&draft.source.id).copied() {
            if let Err(error) = self.store.set_chat_project(chat.id, project) {
                let _ = self.store.delete_if_empty(chat.id);
                return Err(error.to_string());
            }
        }
        let at = now + draft.delay * 60;
        let run = Run {
            name,
            folder,
            account: chat.account,
            model: chat.model,
            effort: chat.effort,
            mode: chat.mode,
            at,
            max_turns: draft.turns,
            max_minutes: draft.minutes,
            max_tokens: draft.tokens,
            steps,
            check: check.into(),
            phase: Phase::Scheduled,
            begun: None,
            step: 0,
            turns: 0,
            tokens: 0,
            before: 0,
            reported: true,
            exit: None,
            reason: String::new(),
        };
        self.workflows.items.insert(chat.id, run);
        if !self.workflows.save(&self.store) {
            self.workflows.items.remove(&chat.id);
            let _ = self.store.delete_if_empty(chat.id);
            return Err("The job could not be saved.".into());
        }
        self.load_projects();
        self.reload();
        self.ctx.request_repaint();
        Ok(())
    }

    fn workflow_tab(&mut self, id: i64) -> Result<usize, String> {
        if let Some(at) = self.tabs.iter().position(|t| t.chat.id == id) {
            return Ok(at);
        }
        let mut chat = self.store.chat(id).map_err(|e| e.to_string())?.ok_or("The job chat was removed.")?;
        chat.open = true;
        self.store.save_chat(&chat).map_err(|e| e.to_string())?;
        let active = self.active;
        self.open_tab(chat);
        let at = self.active;
        if at > 0 {
            self.active = active;
        }
        self.reload();
        Ok(at)
    }

    pub(super) fn stop_workflow(&mut self, id: i64, reason: Option<&str>) {
        self.workflows.checks.remove(&id);
        self.added.runner.stop(id);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == id) {
            if tab.busy {
                tab.stop(&self.store);
            } else {
                tab.automated = false;
            }
        }
        let Some(run) = self.workflows.items.get_mut(&id) else { return };
        if let Some(why) = reason {
            run.pause(why);
        } else {
            run.phase = Phase::Stopped;
            run.reason.clear();
        }
        self.workflows.save(&self.store);
    }

    fn try_workflow(&mut self, id: i64, now: i64) -> Result<bool, String> {
        let at = self.workflow_tab(id)?;
        let run = &self.workflows.items[&id];
        let tab = &self.tabs[at];
        let here = if tab.chat.project.is_empty() {
            PathBuf::new()
        } else {
            Path::new(&tab.place()).canonicalize().map_err(|_| "The job folder could not be found.")?
        };
        if tab.in_job || (!here.as_os_str().is_empty() && !here.is_dir())
            || here != Path::new(&run.folder)
            || tab.chat.account != run.account
            || tab.chat.mode != run.mode
            || run.model.as_ref().is_some_and(|model| tab.chat.model.as_ref() != Some(model))
            || run.effort.as_ref().is_some_and(|effort| tab.chat.effort.as_ref() != Some(effort))
        {
            return Err("The job's folder, account or settings changed.".into());
        }
        if tab.sign_in.is_some() || tab.signing_in || tab.account.as_ref().is_some_and(|account| !account.0) {
            return Err("Sign in to the job's account to use it.".into());
        }
        if tab.limit.is_some() || self.limits.get(&tab.chat.account).is_some_and(|limits| limits.current(now).any(|u| u.used_percent >= 100.)) {
            return Err("This account reached its limit. The job has stopped here.".into());
        }
        if tab.busy || !tab.draft.is_empty() || !tab.images.is_empty() || tab.quote.is_some() || !tab.queue.is_empty() || tab.editing.is_some() {
            return Err("The job chat has separate work or a draft. That work was kept.".into());
        }
        if let Some(why) = tab.missing_rules() {
            return Err(why);
        }
        let same = |path: &str| {
            !here.as_os_str().is_empty()
                && !path.is_empty()
                && Path::new(path).canonicalize().is_ok_and(|path| path.starts_with(&here) || here.starts_with(path))
        };
        let busy =
            self.tabs.iter().chain(self.sides.values()).any(|other| other.chat.id != id && other.busy && other.may_write() && same(&other.place()));
        if busy || self.workflows.checks.keys().any(|other| *other != id && same(&self.workflows.items[other].folder)) {
            return Ok(false);
        }
        let run = self.workflows.items.get_mut(&id).expect("job");
        run.begun.get_or_insert(now);
        if run.phase == Phase::CheckReady {
            run.phase = Phase::Checking;
            let (folder, command) = (run.folder.clone(), run.check.clone());
            if !self.workflows.save(&self.store) {
                return Ok(false);
            }
            let check = start_check(&folder, &command).map_err(|e| format!("The check could not start. {e}"))?;
            self.workflows.checks.insert(id, check);
            return Ok(true);
        }
        if run.turns >= run.max_turns {
            return Err("The turn limit was reached.".into());
        }
        if run.max_tokens != 0 && !run.reported {
            return Err("The agent could not report complete token use. The job paused before spending more.".into());
        }
        let prompt = run.prompt();
        run.phase = Phase::Running;
        run.turns += 1;
        run.before = tab.tokens.map_or(0, |count| count.tokens.all());
        if !self.workflows.save(&self.store) {
            return Ok(false);
        }
        let tab = &mut self.tabs[at];
        tab.automated = true;
        tab.last_outcome = None;
        tab.draft = prompt;
        if !tab.send(&self.store, &self.programs, &self.tell) {
            tab.draft.clear();
            return Err("The agent could not start. Open the job chat to check its account.".into());
        }
        tab.show_end();
        Ok(true)
    }

    pub(super) fn tick_workflows(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        if self.workflows.locked {
            self.workflows.checks.clear();
            for tab in &mut self.tabs {
                if tab.automated && tab.busy {
                    tab.stop(&self.store);
                }
            }
            return;
        }
        let now = now_seconds();
        let ids: Vec<_> = self.workflows.items.keys().copied().collect();
        for id in ids {
            let run = self.workflows.items.get_mut(&id).expect("job");
            let tab = self.tabs.iter_mut().find(|t| t.chat.id == id);
            let mut changed = false;
            if !run.phase.owns() {
                if let Some(tab) = tab.filter(|tab| !tab.busy) {
                    tab.automated = false;
                }
                continue;
            }
            if run.phase == Phase::Scheduled {
                if run.at > now {
                    ctx.request_repaint_after(Duration::from_secs((run.at - now).min(60) as u64));
                    continue;
                }
                run.phase = Phase::Ready;
                changed = true;
            }
            ctx.request_repaint_after(Duration::from_secs(1));
            if run.phase == Phase::Running {
                if let Some(tab) = tab {
                    let tokens = tab.tokens.map_or(0, |count| count.tokens.all());
                    changed |= run.tokens != tokens;
                    run.tokens = tokens;
                    if tab.limit.is_some() || tab.sign_in.is_some() {
                        self.stop_workflow(id, Some("The agent needs attention or reached its provider limit."));
                        continue;
                    }
                    if !tab.busy {
                        if tab.last_outcome != Some(Outcome::Finished) {
                            self.stop_workflow(id, Some("The agent did not finish this step. See the job chat."));
                            continue;
                        }
                        run.following();
                        changed = true;
                        run.reported = tokens > run.before && tab.tokens.is_some_and(|count| !count.tokens.partly);
                    }
                } else {
                    self.stop_workflow(id, Some("The job chat was closed."));
                    continue;
                }
            }
            if run.phase.active() {
                if let Some(why) = run.budget(now) {
                    self.stop_workflow(id, Some(why));
                    continue;
                }
            }
            if run.phase == Phase::Checking {
                let Some(check) = self.workflows.checks.get_mut(&id) else {
                    self.stop_workflow(id, Some("The check stopped before giving a result."));
                    continue;
                };
                let status = check.child.try_wait();
                match status {
                    Ok(None) => {}
                    Ok(Some(status)) if status.code().is_some() => {
                        self.workflows.checks.remove(&id);
                        run.checked(status.code().expect("exit code"));
                        changed = true;
                    }
                    _ => {
                        self.stop_workflow(id, Some("The check ended without an exit code."));
                        continue;
                    }
                }
            }
            if changed && !self.workflows.save(&self.store) {
                break;
            }
            if matches!(self.workflows.items[&id].phase, Phase::Ready | Phase::CheckReady) {
                if let Err(error) = self.try_workflow(id, now) {
                    self.stop_workflow(id, Some(&error));
                }
            }
        }
    }

    pub(super) fn workflow_dialog(&mut self, ctx: &egui::Context) {
        if !self.workflows.show {
            return;
        }
        let mut start = false;
        let mut edit = false;
        let mut back = false;
        let (mut open, mut stop, mut forget, mut now) = (None, None, None, None);
        let modal = egui::Modal::new(egui::Id::unique("scheduled jobs")).frame(Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 100.).clamp(250., 630.));
            if let Some(error) = &self.workflows.problem {
                ui.add(Label::new(error).wrap());
            }
            if let Some(draft) = &mut self.workflows.draft {
                ui.heading("New job");
                ScrollArea::vertical().id_salt("job form").max_height((ctx.content_rect().height() - 180.).max(110.)).overlay(ui, |ui| {
                    let mode =
                        modes(draft.source.agent).iter().find(|mode| mode.id == draft.source.mode).map_or(draft.source.mode.as_str(), |m| m.label);
                    ui.add(
                        Label::new(format!(
                            "{} · {} · {mode}",
                            self.store.accounts.name(&draft.source.account),
                            draft.source.model.as_deref().unwrap_or("Default model")
                        ))
                        .wrap(),
                    );
                    ui.add(Label::new(if draft.source.project.is_empty() { "Standalone chat" } else { &draft.source.project }).wrap());
                    ui.add(controls::field(&mut draft.name, "Job name").desired_width(f32::INFINITY).char_limit(100));
                    ui.label("Write one step per line. The next step starts after the previous one finishes.");
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.steps)
                            .hint_text("Steps")
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .char_limit(10_000),
                    );
                    let before = draft.check.clone();
                    if !draft.source.project.is_empty() {
                        let label = ui.label("Goal check command");
                        ui.add(controls::field(&mut draft.check, "Optional, such as cargo test").desired_width(f32::INFINITY).char_limit(600))
                            .labelled_by(label.id);
                    }
                    if draft.check != before {
                        draft.approve_check = false;
                    }
                    if !draft.check.trim().is_empty() {
                        ui.add(egui::Checkbox::new(&mut draft.approve_check, "Run this command in the project with my Windows permissions."));
                        ui.label(RichText::new("Exit code 0 passes. A failure can retry the last step. This command can run code the agent changed.").color(dim()).small());
                    }
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Start in minutes");
                        ui.add(egui::DragValue::new(&mut draft.delay).range(0..=10080)).labelled_by(label.id);
                        let label = ui.label("Maximum job turns");
                        ui.add(egui::DragValue::new(&mut draft.turns).range(1..=16)).labelled_by(label.id);
                        let label = ui.label("Maximum minutes");
                        ui.add(egui::DragValue::new(&mut draft.minutes).range(1..=120)).labelled_by(label.id);
                    });
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Reported token limit (0 turns it off)");
                        ui.add(egui::DragValue::new(&mut draft.tokens).range(0..=1_000_000).speed(100)).labelled_by(label.id);
                    });
                    ui.add(
                        Label::new(
                            RichText::new(
                                "An agent can report tokens late, so it may go over this limit. Vriksh must be running for a job to start.",
                            )
                            .color(dim()),
                        )
                        .wrap(),
                    );
                });
                ui.horizontal(|ui| {
                    start = ui
                        .add_enabled(
                            !draft.steps.trim().is_empty() && !self.workflows.locked,
                            look::primary(if draft.delay == 0 { "Start job" } else { "Schedule job" }),
                        )
                        .clicked();
                    back = ui.button("Back").clicked();
                });
            } else {
                ui.heading("Scheduled jobs");
                let can = self.tabs.get(self.active).is_some_and(|t| !t.in_job);
                edit = ui
                    .add_enabled(can && !self.workflows.locked, look::primary("New job"))
                    .on_disabled_hover_text("Open a regular chat to plan a job.")
                    .clicked();
                if self.workflows.items.is_empty() {
                    ui.label(RichText::new("No jobs yet.").color(dim()));
                }
                ScrollArea::vertical().max_height((ctx.content_rect().height() - 250.).max(100.)).overlay(ui, |ui| {
                    for (&id, run) in self.workflows.items.iter().rev() {
                        ui.push_id(id, |ui| {
                            ui.separator();
                            ui.add(Label::new(RichText::new(&run.name).strong()).wrap());
                            let waiting = if run.phase == Phase::Scheduled {
                                format!(" · in {} min", ((run.at - now_seconds()).max(0) + 59) / 60)
                            } else {
                                String::new()
                            };
                            ui.add(
                                Label::new(format!(
                                    "{}{waiting} · Step {}/{} · {} of {} turns · {} reported tokens",
                                    run.phase.label(),
                                    run.step + 1,
                                    run.steps.len(),
                                    run.turns,
                                    run.max_turns,
                                    run.tokens
                                ))
                                .wrap(),
                            );
                            if !run.reason.is_empty() {
                                ui.add(Label::new(&run.reason).wrap());
                            }
                            egui::CollapsingHeader::new("Job details").show(ui, |ui| {
                                for (at, step) in run.steps.iter().enumerate() {
                                    ui.add(Label::new(format!("{}. {step}", at + 1)).wrap().selectable(true));
                                }
                                if !run.check.is_empty() {
                                    ui.label(RichText::new("Check command").small().color(dim()));
                                    ui.add(Label::new(RichText::new(&run.check).monospace()).wrap().selectable(true));
                                }
                            });
                            if run.phase == Phase::Running {
                                if self.tabs.iter().find(|t| t.chat.id == id).is_some_and(|t| !t.asks.is_empty()) {
                                    ui.label(RichText::new("Waiting for your approval or answer.").color(amber()));
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Open job chat").clicked() {
                                    open = Some(id);
                                }
                                if run.phase.owns() && ui.button("Stop job").clicked() {
                                    stop = Some(id);
                                }
                                if matches!(run.phase, Phase::Scheduled | Phase::Missed) && ui.button("Run now").clicked() {
                                    now = Some(id);
                                }
                                if !run.phase.owns() && ui.button("Remove from list").clicked() {
                                    forget = Some(id);
                                }
                            });
                        });
                    }
                });
            }
            ui.button("Close").clicked()
        });
        if let Some(id) = stop {
            self.stop_workflow(id, None);
        }
        if let Some(id) = forget {
            self.workflows.items.remove(&id);
            self.workflows.save(&self.store);
        }
        if let Some(id) = now {
            if let Some(run) = self.workflows.items.get_mut(&id) {
                run.at = now_seconds();
                run.reason.clear();
                run.phase = Phase::Scheduled;
                self.workflows.save(&self.store);
                ctx.request_repaint();
            }
        }
        if let Some(id) = open {
            match self.workflow_tab(id) {
                Ok(at) => {
                    self.active = at;
                    self.workflows.show = false;
                }
                Err(error) => self.workflows.problem = Some(error),
            }
        }
        if edit {
            if let Some(tab) = self.tabs.get(self.active) {
                self.workflows.draft = Some(Draft {
                    source: tab.chat.clone(),
                    name: String::new(),
                    steps: tab.draft.clone(),
                    check: String::new(),
                    approve_check: false,
                    delay: 0,
                    turns: 4,
                    minutes: 30,
                    tokens: 0,
                });
            }
        }
        if start {
            if let Some(draft) = self.workflows.draft.take() {
                match self.create_workflow(&draft, now_seconds()) {
                    Ok(()) => self.workflows.problem = None,
                    Err(error) => {
                        self.workflows.problem = Some(error);
                        self.workflows.draft = Some(draft);
                    }
                }
            }
        }
        if back {
            self.workflows.draft = None;
        }
        if modal.inner || modal.should_close() {
            self.workflows.show = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(phase: Phase) -> Run {
        Run {
            name: "Sample garden".into(),
            folder: "garden".into(),
            account: "claude".into(),
            mode: "default".into(),
            model: None,
            effort: None,
            max_turns: 3,
            max_minutes: 10,
            max_tokens: 500,
            at: 20,
            steps: vec!["Plan".into(), "Plant".into()],
            check: "cargo test".into(),
            phase,
            begun: None,
            step: 0,
            turns: 0,
            tokens: 0,
            before: 0,
            reported: true,
            exit: None,
            reason: String::new(),
        }
    }

    #[test]
    fn never_replays_an_interrupted_or_missed_job_after_restart() {
        let store = Store::in_memory().unwrap();
        let mut jobs = Workflows::default();
        jobs.items.insert(1, plan(Phase::Running));
        jobs.items.insert(2, plan(Phase::Checking));
        jobs.items.insert(3, plan(Phase::Scheduled));
        let mut future = plan(Phase::Scheduled);
        future.at = 100;
        jobs.items.insert(4, future);
        assert!(jobs.save(&store));
        let loaded = Workflows::load(&store, 30);
        assert_eq!(loaded.items[&1].phase, Phase::Paused);
        assert_eq!(loaded.items[&2].phase, Phase::Paused);
        assert_eq!(loaded.items[&3].phase, Phase::Missed);
        assert_eq!(loaded.items[&4].phase, Phase::Scheduled);
        assert!(!loaded.owns(1) && !loaded.owns(3) && loaded.owns(4));
    }

    #[test]
    fn the_job_list_shows_scheduled_missed_and_paused_jobs() {
        use crate::app::step_five_tests::{sample, shot};
        use egui_kittest::kittest::Queryable;
        let folder = tempfile::tempdir().unwrap();
        let mut h = sample(folder.path(), |app| {
            for (id, phase, name, reason) in [
                (1, Phase::Scheduled, "Plant the peas", ""),
                (2, Phase::Missed, "Check the beans", "Vriksh was closed when this job was due."),
                (3, Phase::Paused, "Review the garden", "The reported token limit was reached."),
            ] {
                let mut job = plan(phase);
                job.at = now_seconds() + 900;
                job.name = name.into();
                job.reason = reason.into();
                app.workflows.items.insert(id, job);
            }
            app.workflows.show = true;
        });
        h.get_by_label_contains("Scheduled · in 15 min");
        h.get_by_label("The reported token limit was reached.");
        shot(&mut h, "workflow-statuses");
    }

    #[test]
    fn checks_retry_only_the_last_step_and_enforce_budgets() {
        let mut run = plan(Phase::Running);
        run.following();
        assert_eq!(run.step, 1);
        run.following();
        assert_eq!(run.phase, Phase::CheckReady);
        run.turns = 2;
        run.checked(7);
        assert_eq!(run.phase, Phase::Ready);
        assert!(run.prompt().contains("code 7"));
        run.tokens = 500;
        assert!(run.budget(50).unwrap().contains("token"));
        run.tokens = 1;
        run.begun = Some(50);
        assert!(run.budget(650).unwrap().contains("time"));
        run.turns = 3;
        run.checked(7);
        assert_eq!(run.phase, Phase::Paused);
        run.checked(0);
        assert_eq!(run.phase, Phase::Done);
    }
}
