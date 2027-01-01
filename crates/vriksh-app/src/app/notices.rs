//! What the app has to tell or ask: the dialogs, the cards above the message bar and the questions of an agent.

use vriksh_core::memory::TooLong;
use super::*;

impl VrikshApp {
    pub(super) fn dialog(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.clone() else { return };
        let working = self.working();
        let (title, text, yes): (_, String, _) = match &modal {
            Modal::Review(project, rows, status) => return self.review_memory(ctx, project, rows, status),
            Modal::Leave => ("Keep the agents working?", format!("{} still working. Vriksh can go on as an icon beside the clock and tell you when they are done. It then does this every time you close the window. You can change that in the settings, under Background.", if working == 1 { "One chat is".to_owned() } else { format!("{working} chats are") }), "Stop and quit"),
            Modal::Quit => ("Quit while an agent is working?", format!("{working} chat(s) will be stopped. Their work so far is kept."), "Stop and quit"),
            Modal::Restart => {
                let stops = if working > 0 { format!("{working} chat(s) will be stopped. Their work so far is kept. ") } else { String::new() };
                let lost = if self.unsaved() { "What you are recording, and settings you have changed but not saved, will be lost." } else { "" };
                ("Restart now?", format!("{stops}{lost}").trim_end().to_owned(), "Restart")
            }
            Modal::CloseTab(_) => ("Close this tab?", "Its agent is still working and will be stopped. The chat is kept.".into(), "Stop and close"),
            Modal::DeleteChat(id) => {
                let standalone = self.saved.iter().any(|chat| chat.id == *id && chat.project.is_empty());
                let text = if standalone { "Its messages and chat notes are removed for good. Files and pictures in its own folder stay on this PC." } else { "Its messages are removed for good. Files in the project stay." };
                ("Delete this chat?", text.into(), "Delete")
            }
            Modal::GoBack(_, later) => self.go_back_question(later),
            Modal::UnsafeMode(_) => (
                "Turn off all checks?",
                "The agent will change and delete files, run commands and go online without asking, also outside this folder.".into(),
                "Turn off checks",
            ),
            Modal::SignOut(id) => (
                "Sign out of this account?",
                self.sign_out_question(id),
                "Sign out",
            ),
            Modal::RemoveProject(id) => {
                let name = self.projects.iter().find(|p| p.id == *id).map(|p| p.name.clone()).unwrap_or_default();
                ("Remove this project?", format!("“{name}” leaves the list. Its folders and files stay as they are, and its chats stay in Recents."), "Remove")
            }
            Modal::GetBrowser(_) => (
                "Get the browser tool?",
                self.browser_question(),
                "Get it",
            ),
            Modal::GetSearch => ("Get what the search needs?", self.search_question(), "Get it"),
            Modal::ClearBrowser => (
                "Forget all sign-ins of the browser?",
                "The browser of Vriksh closes in all chats, and its cookies, sign-ins and stored pages are deleted. Your own browser is not touched.".into(),
                "Forget them",
            ),
            Modal::ClearMemory => (
                "Clear shared memory?",
                "This deletes about-me.md, the shared project notes and the notes of standalone chats. Your chat history and each project's project.md stay.".into(),
                "Clear",
            ),
            Modal::RunServer(id) => ("Run this for the first time?", self.run_question(*id), "Run it"),
            Modal::RemoveServer(_) => ("Remove this server?", "No agent has its tools any more, and its keys are deleted from Windows. What it has loaded stays on this PC.".into(), "Remove"),
            Modal::RemoveSkill(name) => ("Remove this skill?", format!("No agent gets “{name}” any more. Its folder is only moved, to “removed-skills” in Vriksh's folder."), "Remove"),
            Modal::UndoFiles(_, _, files) => {
                const MOST: usize = 8;
                let more = if files.len() > MOST { format!(" and {} more", files.len() - MOST) } else { String::new() };
                let names = files[..files.len().min(MOST)].join(", ");
                ("Undo later changes too?", format!("Changed again after this reply: {names}{more}. Undo makes the files what they were before the reply, so these later changes go too. You can put them back."), "Undo anyway")
            }
            Modal::ClearCopies => ("Delete all copies?", "What agents changed so far can no longer be shown or undone. The files in your projects stay as they are.".into(), "Delete"),
            Modal::EndJob(_) => ("End this job?", "The copies are deleted, with everything in them that you have not taken. The chats stay. The one you are in stays open and works in the project itself from now on.".into(), "End job"),
            Modal::Remove(id) => ("Remove this agent?", self.remove_question(id), "Remove"),
            Modal::SameFolder(_) => (
                "Another chat is working here",
                format!("“{}” may be changing files in the same folder. The two could overwrite each other's work.", self.same_folder().unwrap_or("Another chat")),
                "Send anyway",
            ),
            Modal::Unread(_, why) => ("Some of your rules cannot be read", format!("{why}\n\nThe agent would start without them."), "Send anyway"),
        };
        let (mut answer, mut stay) = (None, false);
        let shown = egui::Modal::new(egui::Id::unique("dialog")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(title).heading());
            // A long command must not push the buttons out of the window.
            let most = (ctx.content_rect().height() - 180.0).max(80.0);
            ScrollArea::vertical().id_salt("question").max_height(most).overlay(ui, |ui| {
                ui.add(Label::new(text).wrap());
            });
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new(RichText::new(yes).color(on_accent()).family(look::bold())).fill(amber())).clicked() {
                    answer = Some(true);
                }
                let other = match &modal {
                    Modal::Leave => Some("Keep working"),
                    Modal::GoBack(_, later) if !later.files.is_empty() => Some("Chat only"),
                    _ => None,
                };
                if other.is_some_and(|other| ui.add(look::primary(other)).clicked()) {
                    (answer, stay) = (Some(true), true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if answer.is_none() && shown.should_close() {
            answer = Some(false);
        }
        let Some(yes) = answer else { return };
        self.modal = None;
        if !yes {
            return;
        }
        match modal {
            Modal::Review(..) => unreachable!(),
            Modal::Leave if stay => {
                self.layout.set_keep_working(true);
                self.persist();
                self.work_without_window(ctx);
            }
            Modal::Leave | Modal::Quit => self.quit(ctx),
            Modal::Restart => {
                self.restart = true;
                self.quit(ctx);
            }
            Modal::GoBack(at, later) => self.go_back(at, !stay && !later.files.is_empty()),
            Modal::CloseTab(id) => self.close_tab(id),
            Modal::EndJob(job) => self.end_job(job),
            Modal::DeleteChat(id) => {
                if let Some(memory) = &self.memory {
                    if let Err(error) = memory.forget_standalone(id) {
                        return self.tell_problem(format!("The chat notes could not be deleted: {error}"));
                    }
                }
                self.layout.unpin(id, &self.store);
                self.forget_asides(id);
                self.close_tab(id);
                if let Some(snapshots) = &self.snapshots {
                    // What is left goes after some time.
                    let _ = snapshots.forget(id);
                }
                let deleted = self.store.delete_chat(id);
                if deleted.is_ok() {
                    self.forget_copy(id);
                }
                if let Err(error) = deleted {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.problem = Some(format!("The chat could not be deleted: {error}"));
                    }
                }
                self.reload();
            }
            Modal::UnsafeMode(id) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.chat.mode = id.into();
                    tab.changed(&self.store);
                }
                self.connect();
            }
            Modal::SameFolder(what) => self.send_with_rules(what),
            Modal::Unread(what, _) => self.send(what),
            Modal::UndoFiles(at, which, _) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.turn_back(&self.store, at, which, true);
                }
            }
            Modal::ClearCopies => self.clear_copies(),
            Modal::SignOut(id) => self.sign_out_of(&id),
            Modal::Remove(id) => self.remove(&id),
            Modal::GetBrowser(chat) => self.get_browser_tool(chat),
            Modal::GetSearch => self.search_lacks().into_iter().for_each(|extra| self.get_extra(extra)),
            Modal::ClearBrowser => self.clear_browser(),
            Modal::ClearMemory => self.clear_memory(),
            Modal::RunServer(id) => self.agree_to_server(id),
            Modal::RemoveServer(id) => self.remove_server(id),
            Modal::RemoveSkill(name) => self.remove_skill(&name),
            Modal::RemoveProject(id) => self.remove_project(id),
        }
    }
}

/// A card above the message box. With `closes` it has a cross, and tells when that was pressed.
pub(super) fn card(ui: &mut Ui, fill: Color32, warning: bool, closes: bool, add: impl FnOnce(&mut Ui)) -> bool {
    look::pane(ui, fill, Margin::same(16), warning, |ui| {
        ui.set_width(ui.available_width());
        let whole = ui.available_rect_before_wrap();
        let line = ui.text_style_height(&egui::TextStyle::Body);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.set_width(whole.width() - if closes { controls::HEIGHT + 6.0 } else { 0.0 });
            add(ui);
        });
        closes && controls::cross(ui, whole.expand2(vec2(6.0, 0.0)), line, "Close this warning")
    })
}

/// The version of this agent failed its trial. The card stays, because it tells why the agent changes nothing.
pub(super) fn only_talks(ui: &mut Ui, kind: AgentKind, title: &str, why: &str, acts: &mut Vec<Act>) {
    card(ui, look::raised(), true, false, |ui| {
        ui.label(RichText::new(title).strong());
        ui.add(Label::new(RichText::new(format!("Vriksh tried this version, because it does not know it. {why} You can go on asking it things. It changes no files and runs no commands.")).color(dim())).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("Use {}", programs::tested(kind))).clicked() {
                acts.push(Act::Program(kind, trials::Wish::Tested));
                acts.push(Act::Settings(settings::Section::Agents));
            }
            if ui.button("Try again").clicked() {
                acts.push(Act::Program(kind, trials::Wish::Again));
            }
            if hint(ui.button("Use it anyway"), "It may change files and run commands although you were not asked").clicked() {
                acts.push(Act::Program(kind, trials::Wish::Allow));
            }
        });
    });
}

pub(super) fn notices(ui: &mut Ui, tab: &Tab, fill: Color32, no_sandbox: bool, same_account: Option<(String, String)>, acts: &mut Vec<Act>) {
    let mut warn = |ui: &mut Ui, what: &'static str, says: String, add: &mut dyn FnMut(&mut Ui, &mut Vec<Act>)| {
        if tab.hidden.get(what) == Some(&says) {
            return;
        }
        if ui.push_id(what, |ui| card(ui, fill, true, true, |ui| add(ui, acts))).inner {
            acts.push(Act::Hide(what, says));
        }
    };
    let quiet = |text: &str| Label::new(RichText::new(text).color(dim())).wrap();
    let account = tab.agent_name();
    if let Some(problem) = &tab.problem {
        warn(ui, "problem", problem.clone(), &mut |ui, _| {
            ui.add(Label::new(problem).wrap());
        });
    }
    if let Some(silent) = tab.quiet() {
        // A new silence, or another reason for it, is told again.
        warn(ui, "quiet", format!("{:?} {:?}", tab.heard, tab.trouble), &mut |ui, acts| {
            ui.label(RichText::new(format!("Nothing from {account} for {} seconds", silent.as_secs())).strong());
            let why = match &tab.trouble {
                Some(trouble) => format!("{trouble}. Check your internet connection."),
                None => "It may still be working on a long answer.".into(),
            };
            ui.add(quiet(&why));
            let said = tab.complaints();
            let last: Vec<&str> = said.lines().rev().take(3).collect();
            for line in last.iter().rev() {
                ui.add(Label::new(RichText::new(first_line(line, 200)).small().monospace().color(dim())).wrap());
            }
            ui.horizontal(|ui| {
                if ui.button("Stop").clicked() {
                    acts.push(Act::Stop);
                }
                if tab.may_try_again() && hint(ui.button("Try again"), "Starts the agent anew and sends the same message").clicked() {
                    acts.push(Act::Again);
                }
            });
        });
    }
    if no_sandbox && tab.chat.agent == AgentKind::Codex && !tab.usual_sandbox && !tab.busy {
        warn(ui, "sandbox", String::new(), &mut |ui, acts| {
            ui.label(RichText::new("Codex cannot run commands safely yet").strong());
            ui.add(quiet("The sandbox Vriksh uses for Codex does not work on this PC, so its commands will fail. Nothing runs without a sandbox."));
            let about = "Windows may ask for admin permission before Codex's first command";
            if hint(ui.button("Use the sandbox from my Codex settings"), about).clicked() {
                acts.push(Act::UsualSandbox);
            }
        });
    }
    if let Some(unsaved) = &tab.unsaved {
        warn(ui, "notes", unsaved.clone(), &mut |ui, acts| {
            let title = if tab.chat.project.is_empty() { "Chat notes are not up to date" } else { "project.md is not up to date" };
            ui.label(RichText::new(title).strong());
            ui.add(quiet(unsaved));
            ui.add(quiet("The new notes are kept in Vriksh and nothing is lost. It tries again when you come back to this window."));
            if ui.button("Try again").clicked() {
                acts.push(Act::WriteNotes);
            }
        });
    }
    if let Some(long) = tab.too_long {
        let (words, moves) = match long {
            TooLong::Own(lines) => (format!("{lines} lines there are not from Vriksh. That is too much to send each time, so agents do not get them. Vriksh can move them to context.md, word for word. With your next message, the agent then puts the rules, decisions and open tasks in them back as short lines."), true),
            TooLong::Sent(tokens) => (format!("New agents receive about {tokens} tokens of project memory."), false),
        };
        // The number changes with every note, and closing it once is enough.
        warn(ui, "long", if moves { "own" } else { "sent" }.into(), &mut |ui, acts| {
            ui.label(RichText::new("project.md is long").strong());
            ui.add(quiet(&words));
            if moves && ui.button("Move old text to context.md").clicked() {
                acts.push(Act::MoveOwnText);
            }
            if !moves && !tab.in_job && tab.side.is_none()
                && hint(ui.button("Auto compact"), "Uses the current agent to review historical notes. Rules and open tasks stay. You can review and undo the changes.").clicked()
            {
                acts.push(Act::CompactMemory);
            }
        });
    }
    let in_git = tab.in_git.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if let Some(words) = in_git {
        warn(ui, "git", words.clone(), &mut |ui, _| {
            ui.label(RichText::new("Private notes are in Git").strong());
            ui.add(quiet(&words));
        });
    }
    if let Some(unkept) = &tab.unkept {
        warn(ui, "memory", unkept.clone(), &mut |ui, acts| {
            ui.label(RichText::new("The memory of all projects is not up to date").strong());
            ui.add(quiet(unkept));
            ui.add(quiet("What is new is kept in Vriksh and nothing is lost. It tries again when you come back to this window."));
            if ui.button("Try again").clicked() {
                acts.push(Act::WriteKept);
            }
        });
    }
    if let Some((other, who)) = same_account {
        warn(ui, SAME, who, &mut |ui, acts| {
            ui.add(Label::new(format!("{account} and {other} are signed in as the same account, so they share its limits.")).wrap());
            if ui.button("Change account").clicked() {
                acts.push(Act::ShowAccounts);
            }
        });
    }
    if let Some(message) = tab.sign_in.as_ref().filter(|_| !tab.signing_in) {
        warn(ui, "sign-in", message.clone(), &mut |ui, acts| {
            ui.label(RichText::new(format!("{account} needs you to sign in")).strong());
            ui.add(quiet(message));
            if hint(ui.button("Sign in"), SIGN_IN_HINT).clicked() {
                acts.push(Act::SignIn);
            }
        });
    }
    let resets_at = tab.resets_at.filter(|_| tab.side.is_none());
    if let Some(message) = tab.limit.as_ref().filter(|_| tab.goes_on_at.is_none()) {
        warn(ui, "limit", message.clone(), &mut |ui, acts| {
            ui.label(RichText::new(format!("{account} has reached its limit")).strong());
            ui.add(quiet(message));
            if let Some(at) = resets_at {
                let about = format!("When its limit starts anew, Vriksh tells {account} to go on. You can take that back.");
                if hint(ui.button(format!("Go on {}", usage_box::moment(at, now_seconds()))), &about).clicked() {
                    acts.push(Act::GoOnLater(Some(at)));
                }
            }
            ui.label(if resets_at.is_some() { "Or who should carry on now?" } else { "Who should carry on?" });
            ui.horizontal_wrapped(|ui| {
                for other in tab.accounts.all().into_iter().filter(|a| a.id != tab.chat.account) {
                    if ui.button(&other.name).clicked() {
                        acts.push(Act::Account(other.id));
                    }
                }
            });
        });
    }
    // These wait for an answer, so they have buttons of their own and no cross.
    if let Some(on) = tab.goes_on_at {
        let when = usage_box::moment(on.at, now_seconds());
        card(ui, fill, false, false, |ui| {
            if on.missed {
                ui.label(RichText::new(format!("The limit of {account} started anew {when}")).strong());
                ui.add(quiet("Vriksh was not open then, so the chat did not go on by itself."));
            } else {
                ui.label(RichText::new(format!("Goes on {when}")).strong());
                ui.add(quiet(&format!("Then the limit of {account} starts anew, and Vriksh tells it to go on. This PC has to be awake and Vriksh open. No other agent or account takes over by itself.")));
            }
            ui.horizontal(|ui| {
                if on.missed && ui.button("Go on now").clicked() {
                    acts.push(Act::GoOnNow);
                }
                if ui.button(if on.missed { "Leave it" } else { "Don't go on by itself" }).clicked() {
                    acts.push(Act::GoOnLater(None));
                }
            });
        });
    }
    if tab.signing_in {
        card(ui, fill, false, false, |ui| {
            let Some(page) = &tab.sign_in_page else {
                ui.label(RichText::new("Getting the sign-in page").color(dim()));
                return;
            };
            ui.label(RichText::new("Finish signing in in your browser").strong());
            ui.add(quiet(&format!("If the wrong account is open there, copy the link and open it in the Chrome profile that you use for {account}.")));
            ui.horizontal(|ui| {
                if ui.button("Copy link").clicked() {
                    ui.ctx().copy_text(page.clone());
                }
                if hint(ui.button("Start again"), "Makes a new link. The old one stops working.").clicked() {
                    acts.push(Act::SignIn);
                }
                if ui.button("Cancel sign-in").clicked() {
                    acts.push(Act::CancelSignIn);
                }
            });
        });
    }
    if tab.unsaved.is_some() && tab.unsaved.as_ref() == tab.hidden.get("notes") {
        let title = if tab.chat.project.is_empty() { "Chat notes are not up to date" } else { "project.md is not up to date" };
        let text = RichText::new(title).small().color(dim());
        let reminder = ui.horizontal(|ui| {
            // In one column with the icon below it.
            ui.add_space(8.0 - ui.spacing().item_spacing.x);
            ui.add(controls::quiet(text))
        });
        if hint(reminder.inner, "The new notes are kept in Vriksh. Click to see why.").clicked() {
            acts.push(Act::Hide("notes", String::new()));
        }
    }
}

/// One small line. The update can wait.
pub(super) fn new_version(ui: &mut Ui, acts: &mut Vec<Act>) {
    small_line(ui, acts, |ui, acts| {
        ui.label(RichText::new("There is an update. Click Restart to update the app.").color(dim()));
        if ui.add(look::primary("Restart")).clicked() {
            acts.push(Act::Restart);
        }
    });
}

/// A line about an update, with a cross.
pub(super) fn small_line(ui: &mut Ui, acts: &mut Vec<Act>, add: impl FnOnce(&mut Ui, &mut Vec<Act>)) {
    let closed = look::pane(ui, look::raised(), Margin::symmetric(14, 8), false, |ui| {
        ui.set_width(ui.available_width());
        let whole = ui.available_rect_before_wrap();
        ui.vertical(|ui| {
            ui.set_width(whole.width() - controls::HEIGHT - 6.0);
            ui.horizontal_wrapped(|ui| add(ui, acts));
        });
        controls::cross(ui, whole.expand2(vec2(6.0, 0.0)), controls::HEIGHT, "Close this message")
    });
    if closed {
        acts.push(Act::HideUpdate);
    }
}

/// The folder has a `project.md` that Vriksh did not make.
pub(super) fn whose_page(ui: &mut Ui, acts: &mut Vec<Act>) {
    look::pane(ui, look::raised(), Margin::same(16), false, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("This folder already has a project.md").strong());
        ui.add(Label::new("May Vriksh add its own part below? Your text stays as it is.").wrap());
        ui.horizontal_wrapped(|ui| {
            let apart = "Vriksh keeps its notes in .vriksh/project.md in this folder and leaves your file alone";
            if ui.add(look::primary("Add below")).clicked() {
                acts.push(Act::Page(PageChoice::Below));
            }
            if hint(ui.button("Use a separate file"), apart).clicked() {
                acts.push(Act::Page(PageChoice::Apart));
            }
            if hint(ui.button("Do not save here"), "Vriksh writes no notes in this project").clicked() {
                acts.push(Act::Page(PageChoice::Not));
            }
        });
    });
}

/// A skill of the user that is off here and fits their draft. Only they switch it on.
pub(super) fn fitting_skill(ui: &mut Ui, name: &str, unwanted: &mut std::collections::BTreeSet<String>, acts: &mut Vec<Act>) {
    look::pane(ui, look::card(), Margin::symmetric(14, 6), false, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(controls::quiet("Not here")).clicked() {
                unwanted.insert(name.to_owned());
            }
            if hint(ui.button("Use it"), "It is on in this chat from the next message on.").clicked() {
                acts.push(Act::Item(vriksh_core::chosen::skill_item(name), true, false));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(format!("Your skill “{name}” may fit this."))));
        }));
    });
}

pub(super) fn asking(ui: &mut Ui, asking: &mut Asking, fill: Color32, acts: &mut Vec<Act>) {
    look::pane(ui, fill, Margin::same(16), false, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        match &asking.ask {
            Ask::Permission { title, detail, reason, can_remember } => {
                // Never quietly: the user decides about all of it, so it says that something is hidden, and shows it.
                let hides = asking.covered.is_some();
                let (title, detail) = asking.covered.as_ref().filter(|_| !asking.uncovered).map_or((title, detail), |(title, detail)| (title, detail));
                ui.label(RichText::new(format!("{title}?")).strong());
                if !reason.is_empty() {
                    ui.add(Label::new(RichText::new(reason).color(dim())).wrap());
                }
                ScrollArea::vertical().id_salt(("ask", &asking.id)).max_height((ui.ctx().content_rect().height() * 0.2).clamp(60.0, 180.0)).overlay_beside(ui, 14.0, |ui| {
                    ui.add(Label::new(RichText::new(detail).monospace()).wrap());
                });
                if hides {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let place = if asking.uncovered { "shown" } else { "hidden" };
                        ui.label(RichText::new(format!("What looks like a password or key is {place} here.")).color(dim()));
                        let show = controls::quiet(RichText::new(if asking.uncovered { "Hide" } else { "Show" }).color(dim()).underline());
                        if hint(ui.add(show), "The agent uses it either way. Look at it if you are not sure what it is.").clicked() {
                            asking.uncovered = !asking.uncovered;
                        }
                    });
                }
                if let Some(choice) = &mut asking.helper_choice {
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Helper model");
                        ui.add(controls::field(&mut choice.model, "Use default").desired_width(150.).char_limit(150)).labelled_by(label.id);
                        let picker = controls::picker(ui, "Known helper models", None, "Known models", !choice.known.is_empty());
                        controls::popup(&picker, egui::RectAlign::BOTTOM_START, 300., true, |ui| {
                            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                for (id, name) in &choice.known {
                                    let label = format!("{name} · {id}");
                                    if controls::Row::new(&label).fill().show(ui).clicked() {
                                        choice.model.clone_from(id);
                                        ui.close();
                                    }
                                }
                            });
                        });
                        let label = ui.label("Effort");
                        ui.add(controls::field(&mut choice.effort, "Optional").desired_width(85.).char_limit(40)).labelled_by(label.id);
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    let mut answer = |answer| {
                        acts.push(match &asking.helper_choice {
                            Some(choice) => Act::HelperAnswer(asking.id.clone(), answer, choice.model.clone(), choice.effort.clone()),
                            None => Act::Answer(asking.id.clone(), answer),
                        });
                    };
                    if ui.add(look::primary("Allow")).clicked() {
                        answer(Answer::Allow);
                    }
                    if *can_remember && hint(ui.button("Allow in this chat"), "Do not ask again for this kind of step in this chat").clicked() {
                        answer(Answer::AllowForChat);
                    }
                    if ui.button("Deny").clicked() {
                        answer(Answer::Deny);
                    }
                });
            }
            Ask::Questions(questions) => {
                for question in questions {
                    ui.add(Label::new(RichText::new(&question.text).strong()).wrap());
                    let chosen = asking.chosen.entry(question.id.clone()).or_default();
                    ui.horizontal_wrapped(|ui| {
                        for (label, about) in &question.options {
                            let on = chosen.contains(label);
                            let r = ui.add(Button::new(label).selected(on));
                            let r = if about.is_empty() { r } else { hint(r, about) };
                            if r.clicked() {
                                if !question.several {
                                    chosen.clear();
                                }
                                if on {
                                    chosen.retain(|c| c != label);
                                } else {
                                    chosen.push(label.clone());
                                }
                            }
                        }
                    });
                    let typed = asking.typed.entry(question.id.clone()).or_default();
                    ui.add(controls::field(typed, "Or write your own answer"));
                }
                ui.horizontal(|ui| {
                    if ui.add(look::primary("Send answer")).clicked() {
                        let mut answers = asking.chosen.clone();
                        for (id, typed) in &asking.typed {
                            if !typed.trim().is_empty() {
                                answers.insert(id.clone(), vec![typed.trim().to_owned()]);
                            }
                        }
                        acts.push(Act::Answer(asking.id.clone(), Answer::Answers(answers)));
                    }
                    if ui.button("Skip").clicked() {
                        acts.push(Act::Answer(asking.id.clone(), Answer::Deny));
                    }
                });
            }
        }
    });
}
