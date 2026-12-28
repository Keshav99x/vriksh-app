//! Renaming, moving and removing a connected agent, from its line in the Accounts menu.
use super::*;

/// How long a folder may still be held by a program that was just ended.
const PATIENCE: u32 = 40;

/// Deletes a sign-in folder, or leaves it as it was when a program still holds it.
/// Returns the folder that is left when only a part could be deleted.
fn delete_folder(home: &Path) -> Result<Option<PathBuf>, String> {
    let going = home.with_extension("removed");
    // What an earlier attempt left.
    let _ = std::fs::remove_dir_all(&going);
    for tries in 0.. {
        match std::fs::rename(home, &going) {
            Ok(()) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) if tries < PATIENCE => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => return Err(format!("Its sign-in folder is still in use: {}. {error}", home.display())),
        }
    }
    Ok(std::fs::remove_dir_all(&going).err().map(|_| going))
}

impl VrikshApp {
    /// What can be done with an agent on the list.
    pub(super) fn account_options(&mut self, ui: &mut Ui, account: &Account) {
        let all = self.store.accounts.all();
        let at = all.iter().position(|a| a.id == account.id).unwrap_or_default();
        let id = || account.id.clone();
        if Row::new("Rename").show(ui).clicked() {
            self.renaming = Some((id(), account.name.clone()));
            ui.close();
        }
        for (label, up, may) in [("Move up", true, at > 0), ("Move down", false, at + 1 < all.len())] {
            if ui.add_enabled_ui(may, |ui| Row::new(label).show(ui)).inner.clicked() {
                self.acts.push(Act::Move(id(), up));
            }
        }
        let names = left_out(account.kind);
        if !names.is_empty() {
            let r = Row::new("Leave out Windows settings").mark(account.leaves_out.then_some(Icon::Check)).show(ui);
            let about = format!("{} can send {} to another server, key or model.", names.join(", "), account.name);
            if hint(r, about).clicked() {
                self.acts.push(Act::LeaveOut(id(), !account.leaves_out));
            }
        }
        ui.separator();
        if Row::new("Remove").show(ui).clicked() {
            self.acts.push(Act::AskRemove(id()));
            ui.close();
        }
    }

    pub(super) fn move_account(&mut self, id: &str, up: bool) {
        let moved = self.store.move_account(id, up);
        self.changed_list(moved);
    }

    pub(super) fn leave_out(&mut self, id: &str, on: bool) {
        if self.account_works(id) {
            return self.tell_working(&self.store.accounts.name(id), "change this");
        }
        let changed = self.store.set_leaves_out(id, on);
        // They start again with the next message, and with the new choice.
        self.desks.remove(id);
        self.everyone().filter(|t| t.chat.account == id && !t.signing_in).for_each(Tab::disconnect);
        self.changed_list(changed);
        self.connect();
    }

    fn changed_list(&mut self, changed: Result<(), impl std::fmt::Display>) {
        if let Err(error) = changed {
            self.tell_problem(format!("The change could not be saved: {error}"));
        }
        self.tell_agents();
    }

    pub(super) fn ask_remove(&mut self, id: &str) {
        let name = self.store.accounts.name(id);
        if self.account_works(id) {
            self.tell_working(&name, "remove it");
        } else if self.signs_in(id) {
            self.tell_problem(format!("{name} is signing in. Finish or cancel that before you remove it."));
        } else {
            self.modal = Some(Modal::Remove(id.into()));
        }
    }

    fn signs_in(&self, id: &str) -> bool {
        self.windows_open.contains(id)
            || self.desks.get(id).is_some_and(|d| d.tab.signing_in)
            || self.tabs.iter().chain(self.sides.values()).any(|t| t.chat.account == id && t.signing_in)
    }

    /// What is deleted and what stays, before it happens.
    pub(super) fn remove_question(&self, id: &str) -> String {
        let Some(account) = self.store.accounts.get(id) else { return String::new() };
        let (kind, name) = (account.kind.name(), &account.name);
        let effect = match (account.folder.is_some(), account.kind) {
            (false, _) => format!("{name} leaves the list. It uses the usual {kind} sign-in of this PC, which stays as it is."),
            (true, AgentKind::OpenCode) => format!("{name} leaves the list. Its sign-in folder is deleted for good, with its providers and {kind}'s own history of its work."),
            (true, _) => format!("{name} leaves the list. Its sign-in folder is deleted for good, with its own settings, skills and {kind}'s own history of its work."),
        };
        format!("{effect} Your chats stay in Vriksh, and another agent can carry on with them.")
    }

    /// After the user said yes. The folder goes first: if that fails, the agent stays on the list.
    pub(super) fn remove(&mut self, id: &str) {
        self.ask_remove(id);
        // Something may have started while the question was open.
        if self.modal.take().is_none() {
            return;
        }
        let Some(account) = self.store.accounts.get(id) else { return };
        self.desks.remove(id);
        self.everyone().filter(|t| t.chat.account == id).for_each(Tab::disconnect);
        // Only a folder that this app made for this agent, and never a usual one.
        let own = account.folder.as_deref().filter(|f| *f == format!("accounts/{id}"));
        let Some(home) = own.and_then(|f| self.programs.data.as_ref().map(|data| data.join(f))) else {
            return self.removed(id, Ok(None));
        };
        self.removing.insert(id.into());
        let (sender, ctx, id) = (self.sender.clone(), self.ctx.clone(), id.to_owned());
        std::thread::spawn(move || {
            let _ = sender.send(News::Removed(id, delete_folder(&home)));
            ctx.request_repaint();
        });
    }

    pub(super) fn removed(&mut self, id: &str, deleted: Result<Option<PathBuf>, String>) {
        self.removing.remove(id);
        let name = self.store.accounts.name(id);
        let left = match deleted {
            Ok(left) => left,
            Err(error) => return self.tell_problem(format!("{name} could not be removed. {error}")),
        };
        if let Err(error) = self.store.remove_account(id) {
            return self.tell_problem(format!("{name} could not be taken off the list: {error}"));
        }
        self.known.remove(id);
        self.accounts.remove(id);
        self.limits.remove(id);
        let _ = self.store.forget_limits(id);
        self.unclear.remove(id);
        self.tell_agents();
        // A side chat goes on with an agent that is there.
        let gone: Vec<i64> = self.sides.iter().filter(|(_, side)| side.chat.account == id).map(|(main, _)| *main).collect();
        gone.into_iter().for_each(|main| self.end_side(main));
        // Chats without a message yet have nothing to keep of it.
        let next = self.store.accounts.all().into_iter().next();
        let empty: Vec<i64> = self.tabs.iter().filter(|t| t.chat.account == id && !t.started()).map(|t| t.chat.id).collect();
        for chat in empty {
            let Some(at) = self.tabs.iter().position(|t| t.chat.id == chat) else { continue };
            match &next {
                Some(next) => self.switch_agent(at, &next.id, false),
                None if self.tabs[at].draft.trim().is_empty() => self.close_tab(chat),
                None => {}
            }
        }
        if let Some(left) = left {
            self.tell_problem(format!("{name} was removed, but a part of its folder could not be deleted: {}. You can delete it yourself.", left.display()));
        }
    }

    pub(super) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, mut name)) = self.renaming.clone() else { return };
        let mut save = false;
        let mut close = false;
        let shown = egui::Modal::new(egui::Id::unique("rename")).frame(Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(380.);
            ui.label(RichText::new(format!("Rename {}", self.store.accounts.name(&id))).heading());
            let r = ui.add(controls::field(&mut name, "Name").char_limit(add::LONGEST));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Name"));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            let problem = self.name_problem(&id, &name);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.label(RichText::new(problem.as_deref().unwrap_or(" ")).color(amber()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui.add_enabled(problem.is_none(), look::primary("Save")).clicked() || (enter && problem.is_none());
                close = ui.button("Cancel").clicked();
            });
        });
        if save {
            let renamed = self.store.rename_account(&id, name.trim());
            self.changed_list(renamed);
        }
        self.renaming = (!save && !close && !shown.should_close()).then_some((id, name));
    }
}
