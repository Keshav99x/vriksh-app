//! The box that makes a skill out of a message, or changes one: the draft of the agent, and what the user makes of it.
use super::*;
use crate::controls::{caption, field};
use crate::tab::Agent;
use vriksh_core::chosen::skill_item;
use vriksh_core::secrets;
use vriksh_core::session::Session;
use vriksh_core::skills::written::{self, Written};
use vriksh_core::skills;

/// The agent that writes the draft.
struct Writer {
    session: Session<Agent>,
    run: u64,
    said: Vec<(String, String)>,
    limit: Option<String>,
}

pub(super) struct Saving {
    /// The chat of the message. `None` when a skill is changed that is there already.
    chat: Option<i64>,
    message: String,
    agent: String,
    writer: Option<Writer>,
    form: Written,
    /// The fields hold what the agent wrote.
    drafted: bool,
    /// Only in the project of this chat, and else everywhere.
    only_here: bool,
    project: String,
    /// What the agents have by this name, so that a new skill cannot be called.
    taken: Vec<String>,
    problem: Option<String>,
}

/// How a skill is saved whose name is there already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    New,
    Update,
    Both,
}

impl VrikshApp {
    /// Opens the box for a message of the chat on screen. For a reply, the message before it is meant, and the reply shows
    /// how the answer should look.
    pub(super) fn save_as_skill(&mut self, at: usize) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(shown) = tab.messages.get(at) else { return };
        let (message, reply) = match shown.role {
            Role::User => (shown.text.clone(), None),
            _ => {
                let Some(asked) = tab.messages[..at].iter().rfind(|m| m.role == Role::User && !m.text.trim().is_empty()) else { return };
                (asked.text.clone(), Some(shown.visible()))
            }
        };
        let taken = tab.skills.iter().map(|s| s.name.clone()).collect();
        let form = written::exactly(&message);
        let mut saving = Saving {
            chat: Some(tab.chat.id),
            agent: tab.agent_name(),
            project: tab.chat.project.clone(),
            writer: None,
            form,
            drafted: false,
            only_here: false,
            taken,
            problem: None,
            message: message.clone(),
        };
        self.saves += 1;
        // Far from the numbers of the chat's own agent and of its helpers.
        let run = u64::MAX / 4 + self.saves;
        let ask = written::ask(&secrets::hide(&message), reply.map(|reply| secrets::hide(&reply)).as_deref());
        match tab.writer(&self.programs, &self.tell, run, written::BRIEF) {
            Ok(session) => {
                session.with(|agent| agent.send(&Prompt { before: String::new(), text: ask, images: Vec::new() }));
                saving.writer = Some(Writer { session, run, said: Vec::new(), limit: None });
            }
            Err(error) => saving.problem = Some(format!("{error} These are your exact words.")),
        }
        self.saving = Some(saving);
    }

    /// Opens the box for a skill that is there already.
    pub(super) fn change_skill(&mut self, name: &str) -> Result<(), String> {
        let Some(kept) = self.added.skills.iter().find(|s| s.name == name) else { return Ok(()) };
        let form = Written::of(kept).map_err(|error| format!("The skill could not be read: {error}"))?;
        self.saving = Some(Saving {
            chat: None,
            message: String::new(),
            agent: String::new(),
            writer: None,
            form,
            drafted: false,
            only_here: false,
            project: String::new(),
            taken: Vec::new(),
            problem: None,
        });
        Ok(())
    }

    /// Something from an agent that writes a draft. Returns false when it is from another one.
    pub(super) fn drafted(&mut self, run: u64, event: &Event) -> bool {
        let Some(saving) = &mut self.saving else { return false };
        let Some(writer) = saving.writer.as_mut().filter(|w| w.run == run) else { return false };
        let failed = match event {
            Event::Text { item, delta } => {
                match writer.said.iter_mut().find(|s| s.0 == *item) {
                    Some(said) => said.1.push_str(delta),
                    None => writer.said.push((item.clone(), delta.clone())),
                }
                return true;
            }
            Event::Message { item, text } => {
                match writer.said.iter_mut().find(|s| s.0 == *item) {
                    Some(said) => said.1.clone_from(text),
                    None => writer.said.push((item.clone(), text.clone())),
                }
                return true;
            }
            Event::Tokens(used) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| Some(t.chat.id) == saving.chat) {
                    tab.count(&self.store, *used);
                }
                return true;
            }
            // It is to do nothing but write.
            Event::Ask { id, .. } => {
                writer.session.with(|agent| agent.answer(id, &Answer::Deny));
                return true;
            }
            Event::LimitReached { message, .. } => {
                writer.limit = Some(message.clone());
                return true;
            }
            Event::TurnEnded { outcome: Outcome::Finished, .. } => match writer.said.iter().rev().find_map(|said| written::read_answer(&said.1)) {
                Some(form) => {
                    (saving.form, saving.drafted, saving.problem) = (form, true, None);
                    None
                }
                None => Some(format!("{} gave no usable draft.", saving.agent)),
            },
            Event::TurnEnded { message, .. } => Some(match &writer.limit {
                Some(limit) => format!("{} has reached its limit: {limit}", saving.agent),
                None if message.is_empty() => format!("{} could not finish the draft.", saving.agent),
                None => format!("{} could not finish the draft: {message}", saving.agent),
            }),
            Event::SignInNeeded { .. } | Event::Account { signed_in: false, .. } => Some(format!("{} is not signed in.", saving.agent)),
            Event::Exited { .. } => Some(format!("{} ended early.", saving.agent)),
            _ => return true,
        };
        if let Some(failed) = failed {
            saving.problem = Some(format!("{failed} These are your exact words."));
        }
        if let Some(writer) = saving.writer.take() {
            writer.session.end();
        }
        true
    }

    pub(super) fn skill_dialog(&mut self, ctx: &egui::Context) {
        let Some(saving) = &mut self.saving else { return };
        let (mut save, mut close) = (None, false);
        let new = saving.chat.is_some();
        let library = self.programs.skills();
        let shown = egui::Modal::new(egui::Id::unique("save skill")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 80.).min(560.));
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(RichText::new(if new { "Save as skill" } else { "Change this skill" }).heading());
            ui.add_space(4.);
            if saving.writer.is_some() {
                ui.horizontal(|ui| {
                    ui.add(look::Spinner(16.));
                    ui.add(Label::new(RichText::new(format!("{} is writing a draft that you can use again and again. You can change it before you save it.", saving.agent)).color(dim())).wrap());
                });
                ui.add_space(8.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("Cancel").clicked();
                    if hint(ui.button("Use my exact words"), "Stops the agent. Your message becomes the skill as it is.").clicked() {
                        if let Some(writer) = saving.writer.take() {
                            writer.session.end();
                        }
                    }
                });
                return;
            }
            let name = written::slug(&saving.form.name);
            let there = new && library.as_ref().is_some_and(|library| library.join(&name).exists());
            let taken = new && !there && saving.taken.iter().any(|taken| *taken == name);
            let most = (ctx.content_rect().height() - 190.).max(120.);
            ScrollArea::vertical().id_salt("skill").max_height(most).overlay_beside(ui, 10., |ui| {
                ui.label(RichText::new("Name").strong());
                if new {
                    ui.add(field(&mut saving.form.name, "video-editor-analysis"));
                    caption(ui, &if name.is_empty() { "Use letters from a to z, or numbers.".into() } else { format!("You call it with /{name}") });
                } else {
                    ui.label(format!("/{name}"));
                }
                ui.add_space(6.);
                ui.label(RichText::new("When to use it").strong());
                ui.add(text_box(&mut saving.form.when, 2));
                caption(ui, "By this line an agent knows that your short sentence means this skill, also without the /.");
                ui.add_space(6.);
                ui.label(RichText::new("What it does").strong());
                ui.add(text_box(&mut saving.form.what, 9));
            });
            if new && !saving.project.is_empty() {
                ui.add_space(4.);
                hint(look::switch(ui, &mut saving.only_here, "Only in this project"), "Otherwise it is on in every project and chat, for every agent.");
            }
            let mut tell = |text: &str| _ = ui.add(Label::new(RichText::new(text).color(amber())).wrap());
            if let Some(problem) = &saving.problem {
                tell(problem);
            }
            if secrets::holds_one(&saving.form.when) || saving.form.what.lines().any(secrets::holds_one) || secrets::surely_holds_one(&saving.form.what) {
                tell("This looks like it holds a password or a key. Agents read all of it, so take that out before you save.");
            }
            if there {
                tell(&format!("There is a skill called “{name}” already."));
            } else if taken {
                tell(&format!("The agent has a command called “{name}” of its own. Choose another name."));
            }
            ui.add_space(4.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !name.is_empty() && !taken && !saving.form.when.trim().is_empty() && !saving.form.what.trim().is_empty();
                ui.add_enabled_ui(ready, |ui| {
                    if there {
                        if hint(ui.add(look::primary("Update it")), "The earlier version is kept in “removed-skills” in Vriksh's folder.").clicked() {
                            save = Some(How::Update);
                        }
                        if hint(ui.button("Keep both"), "This one gets a number at the end of its name").clicked() {
                            save = Some(How::Both);
                        }
                    } else if ui.add(look::primary("Save")).clicked() {
                        save = Some(if new { How::New } else { How::Update });
                    }
                });
                close = ui.button("Cancel").clicked();
                if saving.drafted && hint(ui.button("Use my exact words"), "Your message becomes the skill as it is.").clicked() {
                    saving.form = written::exactly(&saving.message);
                    saving.drafted = false;
                }
            });
        });
        // A click beside it does not throw the words away. Escape and the button do.
        close |= save.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) && shown.is_top_modal && !shown.any_popup_open;
        if close {
            if let Some(writer) = self.saving.take().and_then(|s| s.writer) {
                writer.session.end();
            }
        } else if let Some(how) = save {
            self.keep_skill(how);
        }
    }

    fn keep_skill(&mut self, how: How) {
        let Some(library) = self.programs.skills() else { return };
        let Some(saving) = &mut self.saving else { return };
        let mut form = saving.form.clone();
        form.name = written::slug(&form.name);
        if how == How::Both {
            form.name = written::free_name(&library, &form.name);
        }
        if saving.chat.is_some() && how == How::Update {
            // What only the file had, such as the tools that it may use, stays.
            form.other = self.added.skills.iter().find(|s| s.name == form.name).and_then(|kept| Written::of(kept).ok()).map(|old| old.other).unwrap_or_default();
        }
        if let Err(error) = form.save(&library, &library.with_file_name("removed-skills")) {
            saving.problem = Some(format!("The skill could not be saved: {error}"));
            return;
        }
        let (chat, project) = (saving.chat, saving.only_here.then(|| saving.project.clone()));
        self.saving = None;
        self.added.skills = skills::own(&library);
        if let Some(chat) = chat {
            let item = skill_item(&form.name);
            let on = match &project {
                Some(project) => self.store.set_project_item(project, &item, true),
                None => self.store.set_everywhere(&item, true),
            };
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) {
                tab.note(&self.store, match on {
                    Ok(()) => format!("Saved as the skill /{}. Type / to use it{}.", form.name, if project.is_some() { " in this project" } else { " in any chat, with any agent" }),
                    Err(error) => format!("Saved as the skill /{}, but it could not be switched on: {error}", form.name),
                });
            }
        }
        // An agent that runs already gets the new words when it starts again.
        self.everyone().filter(|t| !t.busy && t.kit.skills.iter().any(|s| s.name == form.name)).for_each(Tab::disconnect);
        self.mark_tools();
        self.connect();
    }
}

fn text_box(text: &mut String, rows: usize) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text)
        .desired_rows(rows)
        .desired_width(f32::INFINITY)
        .frame(Frame::new().fill(look::sunken(90)).corner_radius(look::CORNER).stroke(look::edge()).inner_margin(Margin::symmetric(controls::PAD as i8, 6)))
}
