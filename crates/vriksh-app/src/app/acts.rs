//! What each click does.

use super::*;
use crate::tab::git_setting;

impl VrikshApp {
    pub(super) fn act(&mut self, act: Act, ctx: &egui::Context) {
        let active = self.active;
        if matches!(act, Act::Send | Act::SendEdit | Act::Waiting(_, Do::Send | Do::Now | Do::Next) | Act::Wait(_) | Act::Again | Act::GoOnNow | Act::GoOnLater(_) | Act::GoOn(_) | Act::Together | Act::Account(_) | Act::Model(_) | Act::Effort(_) | Act::Mode(_) | Act::Folder) {
            if let Some(tab) = self.tabs.get_mut(active).filter(|tab| self.workflows.owns(tab.chat.id)) {
                tab.problem = Some("This chat belongs to a job. Stop the job before changing settings or sending a separate message.".into());
                return;
            }
        }
        self.mark_search();
        self.mark_tools();
        // These lead to a chat.
        if matches!(act, Act::New | Act::NewIn(_) | Act::Show(_) | Act::Reopen(_) | Act::GoTo(..) | Act::Found(..) | Act::ShowBrowser(true) | Act::ShowAccounts) && self.settings.is_some() {
            self.close_settings();
        }
        match &act {
            Act::Send | Act::Wait(_) => {
                let text = self.tabs.get(active).map(|t| t.draft.trim().to_owned()).unwrap_or_default();
                self.switch_on_called(&text);
            }
            Act::SendEdit | Act::Waiting(_, Do::Send) => {
                let text = self.tabs.get(active).and_then(|t| match &act {
                    Act::Waiting(id, _) => t.queue.iter().find(|w| w.id == *id).map(|w| w.text.clone()),
                    _ => t.editing.as_ref().map(|edit| edit.text.clone()),
                });
                self.switch_on_called(text.unwrap_or_default().trim());
            }
            _ => {}
        }
        match act {
            Act::PutAside => self.put_aside(),
            Act::TakeBack(id) => self.take_back(id, ctx),
            Act::DropAside(id) => self.drop_aside(id),
            Act::ReadAloud(at) => self.read_aloud(at),
            Act::SaveSkill(at) => self.save_as_skill(at),
            Act::Everywhere(item, on) => {
                if let Err(error) = self.store.set_everywhere(&item, on) {
                    self.tell_problem(format!("This choice could not be saved: {error}"));
                }
                self.mark_tools();
            }
            Act::Search(on) => {
                if let Some(project) = self.tabs.get(active).map(|t| t.chat.project.clone()) {
                    self.set_search(&project, on, ctx);
                    if on && !self.search_lacks().is_empty() {
                        self.modal = Some(Modal::GetSearch);
                    }
                }
            }
            Act::Strength(strength) => {
                self.glass.strength = strength;
                if let Err(error) = self.store.set_setting(STRENGTH, strength.name()) {
                    if let Some(tab) = self.tabs.get_mut(active) {
                        tab.problem = Some(format!("This choice could not be saved: {error}"));
                    }
                }
            }
            Act::ShowBrowser(on) => self.show_browser(on),
            Act::Program(kind, wish) => self.trial_wish(kind, wish),
            Act::TakeBrowser(on) => self.take_browser(on),
            Act::CaptureWindow => self.open_capture(),
            Act::DraftComment(text) => self.into_draft(&text),
            Act::BrowserMark(page, png) => {
                if let Some(tab) = self.tabs.get_mut(active) {
                    if pictures::add_picture(tab, &self.programs, &png) {
                        self.into_draft(&format!("Please look at the marked area of this browser page.\n{page}"));
                    }
                }
            }
            Act::Hand(hand) => self.hand(hand),
            Act::LookAt(tab) => self.look_at(tab),
            Act::Download(id, wish) => self.download_wish(id, wish),
            Act::Settings(section) => self.open_settings(section),
            Act::Item(item, on, project) => self.set_item(&item, on, project),
            Act::KeepOut(folder, out) => self.keep_out(&folder, out),
            Act::AskClearBrowser => self.modal = Some(Modal::ClearBrowser),
            Act::New if self.store.accounts.is_empty() => self.start_adding(None),
            Act::New => {
                if let Err(error) = self.new_tab(None, None) {
                    if let Some(tab) = self.tabs.get_mut(active) {
                        tab.problem = Some(format!("A new chat could not be saved: {error}"));
                    }
                }
                self.connect();
            }
            Act::In(chat, inner) => {
                // Whatever is clicked in a column happens in that chat.
                if let Some(at) = self.tabs.iter().position(|t| t.chat.id == chat) {
                    self.active = at;
                    self.act(*inner, ctx);
                }
            }
            Act::Together => self.begin_job(),
            Act::Job(job, wish) => self.job_wish(job, wish),
            Act::Show(at) => {
                self.active = at;
                self.connect();
            }
            Act::Wake => self.wake(),
            Act::Reopen(id) => {
                if let Some(at) = self.tabs.iter().position(|t| t.chat.id == id) {
                    self.active = at;
                } else if let Some(mut chat) = self.saved.iter().find(|c| c.id == id).cloned() {
                    chat.open = true;
                    let saved = self.store.save_chat(&chat);
                    self.open_tab(chat).keep(saved);
                    self.open_mates();
                }
                self.connect();
            }
            Act::Mark(chat, mark, on) => self.mark_wish(chat, mark, on),
            Act::Points(chat) => self.open_points(chat),
            Act::Export(chat) => self.ask_where_to_save(chat),
            Act::GoTo(chat, message) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == chat) {
                    if tab.reach(&self.store, message) {
                        tab.look_at = Some((message, None));
                    } else {
                        tab.problem = Some("This message is too far back to be shown here.".into());
                    }
                }
            }
            Act::Found(chat, message) => self.go_to_found(chat, message),
            Act::OpenNotes(file) => {
                if let Err(error) = programs::open(&file) {
                    self.tell_problem(format!("{} could not be opened: {error}", file.display()));
                }
            }
            Act::CloseTab(id) => {
                if self.tabs.iter().any(|t| t.chat.id == id && t.busy) {
                    self.modal = Some(Modal::CloseTab(id));
                } else {
                    self.close_tab(id);
                }
            }
            Act::NewWith(id) => {
                if let Err(error) = self.new_tab(Some(&id), None) {
                    self.tell_problem(format!("A new chat could not be saved: {error}"));
                }
                self.connect();
            }
            Act::NewIn(_) if self.store.accounts.is_empty() => self.start_adding(None),
            Act::NewIn(id) => {
                let primary = self.projects.iter().find(|p| p.id == id).map(|p| p.primary.clone()).unwrap_or_default();
                if !Path::new(&primary).is_dir() {
                    self.load_projects();
                    return self.tell_problem(format!("The folder of this project was not found: {primary}. Choose another primary folder in its settings."));
                }
                if let Err(error) = self.new_tab(None, Some(id)) {
                    self.tell_problem(format!("A new chat could not be saved: {error}"));
                }
                self.layout.open_project(id);
                self.connect();
            }
            Act::NewProject => self.layout.show_new_project(),
            Act::CreateProject => self.create_project(),
            Act::SaveProject(project) => self.save_project(project),
            Act::AskRemoveProject(id) => self.modal = Some(Modal::RemoveProject(id)),
            Act::PickFolders => self.pick_folders(),
            Act::Folder => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Choose the project folder").pick_folder() {
                    self.choose_folder(&folder);
                }
            }
            Act::Add(kind) => self.start_adding(kind),
            Act::LookUp(id) => {
                self.unclear.remove(&id);
                if let Some(account) = self.store.accounts.get(&id) {
                    self.desks.remove(&id);
                    self.look_up(&account);
                }
            }
            Act::WriteNotes => self.write_notes(active),
            Act::CompactMemory => self.compact_memory(),
            Act::Page(choice) => {
                let Some(tab) = self.tabs.get_mut(active) else { return };
                tab.choose_page(&self.store, choice);
                let project = folder_key(&tab.chat.project);
                // Other chats of the project may have asked the same.
                for tab in self.tabs.iter_mut().filter(|t| t.page_asked && folder_key(&t.chat.project) == project) {
                    tab.write_notes(&self.store);
                }
            }
            Act::DeleteChat(id) => self.modal = Some(Modal::DeleteChat(id)),
            Act::SignOut(id) => self.ask_sign_out(&id),
            Act::SignInTo(id) => self.sign_in_to(&id),
            Act::ShowAccounts => self.layout.show_accounts(),
            Act::HideUpdate if self.new_version == Some(true) => self.new_version = None,
            Act::HideUpdate => self.hide_release(),
            Act::LookForUpdate => self.ask_releases(true),
            Act::GetUpdate => self.get_update(),
            Act::StopUpdate => self.updates.stop(),
            Act::AutoUpdate(on) => self.set_auto_update(on),
            Act::ShortStyle(on) => match self.store.set_setting(STYLE, if on { SHORT_STYLE } else { OWN_STYLE }) {
                Ok(()) => self.programs.short_style = on,
                Err(error) => self.tell_problem(format!("This choice could not be saved: {error}")),
            },
            Act::ShortenQuiet(on) => match self.store.set_setting(SHORTEN, if on { "on" } else { "off" }) {
                Ok(()) => self.shortens_from = on.then_some(crate::tab::rest::LONG),
                Err(error) => self.tell_problem(format!("This choice could not be saved: {error}")),
            },
            Act::GoOn(on) => {
                if let Some(tab) = self.tabs.get_mut(active).filter(|t| !t.busy) {
                    tab.disconnect();
                    tab.go_on(&self.store, on);
                }
                self.connect();
            }
            Act::Quit if self.working() > 0 => self.modal = Some(Modal::Quit),
            Act::Quit => self.quit(ctx),
            Act::Restart if self.working() > 0 || self.unsaved() => self.modal = Some(Modal::Restart),
            Act::Restart => {
                self.restart = true;
                self.quit(ctx);
            }
            Act::Hide(SAME, who) => self.same_hidden = Some(who),
            // It goes out as soon as its files are read.
            Act::Send if self.tabs.get(active).is_some_and(|tab| !tab.reading.is_empty()) => self.tabs[active].sends_then = true,
            Act::Send | Act::SendEdit | Act::Waiting(_, Do::Send) => {
                let what = match act {
                    Act::SendEdit => What::Edit,
                    Act::Waiting(id, _) => What::Waiting(id),
                    _ => What::Draft,
                };
                if self.copy_first(active, what) {
                    // It is sent when the copy is there.
                } else if self.same_folder().is_some() {
                    self.modal = Some(Modal::SameFolder(what));
                } else {
                    self.send_with_rules(what);
                }
            }
            Act::Account(id) => self.switch_agent(active, &id, false),
            Act::Move(id, up) => self.move_account(&id, up),
            Act::LeaveOut(id, on) => self.leave_out(&id, on),
            Act::AskRemove(id) => self.ask_remove(&id),
            Act::ShowSide(on) => self.show_side(on),
            Act::ShowPart(part) => self.show_part(part),
            Act::Side(act) => self.act_beside(*act, ctx),
            Act::Stop if self.tabs.get(active).is_some_and(|tab| self.workflows.active(tab.chat.id)) => {
                self.stop_workflow(self.tabs[active].chat.id, None);
            }
            Act::AskBeside(question) => self.ask_beside(question),
            Act::AddSideToDraft => self.add_side_to_draft(),
            Act::OpenWorkflows => self.workflows.show = true,
            Act::NewSide => self.new_side(),
            Act::AskGoBack(at) => self.ask_go_back(at),
            Act::Branch(at) => self.branch(at),
            Act::Files(at, wish) => self.files_wish(at, wish),
            Act::Quote(picked, beside) => self.quote(picked, beside),
            act => self.act_in(act, false, ctx),
        }
    }

    /// What a click does in the chat on screen, or in its side chat.
    pub(super) fn act_in(&mut self, act: Act, beside: bool, ctx: &egui::Context) {
        let shown = self.tabs.get(self.active).map(|t| t.chat.id).unwrap_or_default();
        let Some(tab) = (if beside { self.sides.get_mut(&shown) } else { self.tabs.get_mut(self.active) }) else { return };
        match act {
            Act::Model(model) => {
                tab.chat.model = Some(model);
                tab.changed(&self.store);
                tab.keep_choice(&self.store);
                tab.connect(&self.programs, &self.tell);
            }
            Act::Effort(effort) => {
                tab.chat.effort = Some(effort);
                tab.changed(&self.store);
                tab.keep_choice(&self.store);
                tab.connect(&self.programs, &self.tell);
            }
            Act::Mode(id) => {
                if modes(tab.chat.agent).iter().any(|m| m.id == id && m.unsafe_mode) {
                    self.modal = Some(Modal::UnsafeMode(id));
                } else {
                    tab.chat.mode = id.into();
                    tab.changed(&self.store);
                    tab.connect(&self.programs, &self.tell);
                }
            }
            Act::Stop => {
                self.added.runner.stop(tab.chat.id);
                tab.stop(&self.store);
            }
            Act::Wait(at_once) => tab.wait(&self.store, at_once),
            Act::Waiting(id, what) => match what {
                Do::Now => tab.add(id),
                Do::Next => tab.wait_again(id),
                Do::Change => {
                    tab.change_waiting(&self.store, id);
                    self.beside.focus = Some(tab.chat.id);
                }
                Do::Drop => _ = tab.drop_waiting(&self.store, id),
                // Above, because another chat may be working in the folder.
                Do::Send => {}
            },
            Act::Again => {
                tab.try_again(&self.store, &self.programs, &self.tell);
                tab.show_end();
            }
            Act::GoOnLater(at) => tab.plan_go_on(&self.store, at),
            Act::GoOnNow => {
                tab.go_on_now(&self.store, &self.programs, &self.tell);
                tab.show_end();
            }
            Act::Attach => {
                for path in rfd::FileDialog::new().set_title("Add photos and files").pick_files().unwrap_or_default() {
                    add_file(tab, &self.programs, &path, ctx);
                }
            }
            Act::AttachFolder => {
                if let Some(path) = rfd::FileDialog::new().set_title("Add a folder").pick_folder() {
                    tab.add_folder(&path);
                }
            }
            Act::DropImage(at) => {
                if at < tab.images.len() {
                    tab.images.remove(at);
                }
            }
            Act::Answer(id, answer) => tab.answer(&self.store, &self.programs, &self.tell, &id, &answer),
            Act::HelperAnswer(id, answer, model, effort) => {
                tab.choose_helper(&id, &model, &effort);
                tab.answer(&self.store, &self.programs, &self.tell, &id, &answer);
            }
            Act::SignIn => tab.sign_in(&self.programs, &self.tell),
            Act::CancelSignIn => tab.cancel_sign_in(),
            Act::Hide("problem", _) => tab.problem = None,
            Act::Hide(what, text) => {
                if what == "git" {
                    // Once is enough, also after the next start.
                    let saved = self.store.set_setting(&git_setting(&tab.chat.project), &text);
                    tab.keep(saved);
                }
                tab.hidden.insert(what, text);
            }
            Act::Like(at, good) => tab.like(&self.store, at, good),
            Act::Remember(id, yes) => tab.answer_proposal(&self.store, id, yes),
            Act::UndoSaved(at) => tab.undo_saved(&self.store, at),
            Act::Open(at, all) => {
                if let Some(shown) = tab.messages.get_mut(at) {
                    let open = if all { &mut shown.steps_open } else { &mut shown.open };
                    *open = !*open;
                    if !all && *open {
                        tab.look_inside(&self.store, at);
                    }
                }
                if at < tab.messages.len() {
                    tab.messages[at].drawn = None;
                    tab.steps_changed(at);
                }
                tab.steady = 4;
            }
            Act::WriteKept => tab.write_kept(&self.store),
            Act::Edit(at) => tab.edit(at),
            Act::CancelEdit => tab.editing = None,
            Act::Unquote => tab.quote = None,
            Act::FoldList => {
                tab.plan_folded ^= true;
                tab.steady = 4;
            }
            Act::OpenRecipes => {
                let folder = memory::home(Path::new(&tab.chat.project)).join(memory::RECIPES);
                if !folder.is_dir() {
                    tab.problem = Some("There are no recipes yet. Press the thumb up below a result you like.".into());
                } else if let Err(error) = programs::open(&folder) {
                    tab.problem = Some(format!("The recipes could not be opened: {error}"));
                }
            }
            Act::AutoCalls(auto) => tab.set_auto_calls(&self.store, auto),
            Act::UsualSandbox => {
                tab.usual_sandbox = true;
                tab.disconnect();
                tab.connect(&self.programs, &self.tell);
            }
            Act::Review => {
                if !tab.can_review(&self.store) {
                    tab.problem = Some("Choose where Vriksh can save project notes before reviewing memory.".into());
                    return;
                }
                let project = PathBuf::from(&tab.chat.project);
                match memory::review::scan(&project) {
                    Ok(items) => self.modal = Some(Modal::Review(project, Arc::new(items), String::new())),
                    Err(error) => tab.problem = Some(error),
                }
            }
            Act::OpenMemory => {
                if tab.chat.project.is_empty() {
                    let file = self.memory.as_ref().map(|memory| memory.standalone_file(tab.chat.id)).transpose().map(Option::flatten);
                    tab.problem = match file {
                        Ok(Some(file)) if file.is_file() => programs::open(&file).err().map(|error| format!("The chat notes could not be opened: {error}")),
                        Ok(_) => Some("There are no notes for this chat yet.".into()),
                        Err(error) => Some(format!("The chat notes could not be opened: {error}")),
                    };
                    return;
                }
                let file = memory::home(Path::new(&tab.chat.project)).join(memory::FILE);
                if !file.is_file() {
                    tab.problem = Some("There is no project.md yet. It is made when there is something worth saving.".into());
                } else if let Err(error) = programs::open(&file) {
                    tab.problem = Some(format!("project.md could not be opened: {error}"));
                }
            }
            Act::MoveOwnText => {
                tab.problem = Some(match memory::move_own_text(Path::new(&tab.chat.project)) {
                    Ok(lines) => format!("{lines} line(s) moved to context.md, word for word. With your next message, the agent puts the rules, decisions and open tasks in them back as short lines. \u{201c}Undo the last change\u{201d} brings them back."),
                    Err(error) => format!("project.md could not be changed: {error}"),
                });
                tab.look_at_length();
            }
            Act::UndoMemory => {
                tab.problem = Some(match memory::undo(Path::new(&tab.chat.project)) {
                    Ok(true) => "The last change to project.md was undone.".into(),
                    Ok(false) => "There is no earlier project.md to go back to.".into(),
                    Err(error) => format!("project.md could not be changed: {error}"),
                });
                tab.look_at_length();
            }
            _ => {}
        }
    }
}
