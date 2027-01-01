//! The box that finds a chat, a project, a setting, a skill or something to do by a few letters of it.

use super::*;
use shortcuts::Doing;

/// So many lines are made at most. With more, a few more letters help better than scrolling.
const MOST: usize = 60;
/// Without any letters, so many of the newest chats are shown.
const NEWEST: usize = 6;

/// Where a line leads.
enum To {
    Doing(Doing),
    Act(Act),
    /// Puts the skill at the beginning of the message.
    Skill(String),
    /// A message that was put aside.
    Aside(u64),
    /// Searches these words in all messages.
    Search(String),
}

struct Item {
    icon: Icon,
    name: String,
    note: String,
    to: To,
}

#[derive(Default)]
pub(super) struct Menu {
    typed: String,
    fit: Vec<Item>,
    at: usize,
    begun: bool,
}

/// How well a name fits, the best is 0. All words must be in it, or in the words beside it.
fn rank(name: &str, also: &str, words: &[String]) -> Option<usize> {
    let (name, also) = (name.to_lowercase(), also.to_lowercase());
    let of = |word: &String| {
        if name == *word {
            Some(0)
        } else if name.starts_with(word.as_str()) {
            Some(1)
        } else if name.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(word.as_str())) {
            Some(2)
        } else if name.contains(word.as_str()) {
            Some(3)
        } else {
            also.contains(word.as_str()).then_some(4)
        }
    };
    let all: Option<Vec<usize>> = words.iter().map(of).collect();
    let all = all?;
    // The whole of what was typed, as it was typed, is the best.
    let whole = words.len() > 1 && name.starts_with(&words.join(" "));
    Some(if whole { 0 } else { all.into_iter().max().unwrap_or(0) })
}

impl VrikshApp {
    pub(super) fn open_menu(&mut self) {
        self.menu = Some(Menu { fit: self.found_by(""), ..Menu::default() });
    }

    /// Everything that fits, the best first. The newest chats come first among equals.
    fn found_by(&self, typed: &str) -> Vec<Item> {
        let words: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let mut all: Vec<(usize, Item)> = Vec::new();
        let mut add = |name: &str, also: &str, make: &dyn Fn() -> Item| {
            if let Some(rank) = rank(name, also, &words) {
                all.push((rank, make()));
            }
        };
        let item = |icon, name: &str, note: &str, to| Item { icon, name: name.to_owned(), note: first_line(note, 34), to };
        let now = self.tabs.get(self.active).map(|t| t.chat.id);
        let projects: HashMap<i64, &str> = self.projects.iter().map(|p| (p.id, p.name.as_str())).collect();
        let mut chats: HashMap<i64, &Chat> = self.saved.iter().map(|c| (c.id, c)).collect();
        for tab in &self.tabs {
            chats.insert(tab.chat.id, &tab.chat);
        }
        let mut newest = 0;
        for id in self.layout.chats() {
            let Some(chat) = chats.get(id).filter(|c| c.title != "New chat" && Some(c.id) != now) else { continue };
            if words.is_empty() {
                newest += 1;
                if newest > NEWEST || self.marks_of.is_away(*id) {
                    continue;
                }
            }
            let project = self.chat_projects.get(id).and_then(|p| projects.get(p)).copied().unwrap_or_default();
            add(&chat.title, project, &|| item(Icon::Chat, &chat.title, project, To::Act(Act::Reopen(*id))));
        }
        for one in &self.asides {
            let words = one.words();
            add(&words, "put aside message draft", &|| item(Icon::Bookmark, &first_line(&words, 80), "Put aside", To::Aside(one.id)));
        }
        for doing in Doing::all().filter(|doing| *doing != Doing::Menu) {
            let also = match doing {
                Doing::Read => "speak voice listen",
                Doing::Dictate => "voice microphone speak",
                Doing::Keys => "keyboard keys hotkeys",
                Doing::Chats => "sidebar",
                _ => "",
            };
            let icon = match doing {
                Doing::New => Icon::Plus,
                Doing::Search | Doing::Find => Icon::Search,
                Doing::Dictate => Icon::Microphone,
                Doing::Settings | Doing::Keys => Icon::Gear,
                Doing::Stop => Icon::Stop,
                Doing::Close => Icon::Close,
                Doing::Side => Icon::Chat,
                Doing::Aside => Icon::Bookmark,
                Doing::Chats => Icon::PanelLeft,
                _ => Icon::Right,
            };
            let name = if doing == Doing::Dictate { "Dictate" } else { doing.words() };
            add(name, also, &|| item(icon, name, &self.keys_for(doing).unwrap_or_default(), To::Doing(doing)));
        }
        if !words.is_empty() {
            for project in &self.projects {
                add(&project.name, "new chat in project folder", &|| item(Icon::Folder, &project.name, "New chat in this project", To::Act(Act::NewIn(project.id))));
            }
            for account in self.store.accounts.all() {
                let name = format!("New chat with {}", account.name);
                add(&name, "agent account", &|| item(Icon::Plus, &name, "", To::Act(Act::NewWith(account.id.clone()))));
            }
            for section in settings::Section::ALL {
                let (name, title, about) = section.words();
                add(name, &format!("settings {title} {about}"), &|| item(section.icon(), name, "Settings", To::Act(Act::Settings(section))));
            }
            self.more(&mut add, &item);
        }
        all.sort_by_key(|one| one.0);
        all.truncate(MOST);
        let mut fit: Vec<Item> = all.into_iter().map(|one| one.1).collect();
        if !words.is_empty() {
            let typed = typed.trim();
            fit.push(item(Icon::Search, &format!("Search \u{201c}{}\u{201d} in all messages", first_line(typed, 40)), "", To::Search(typed.to_owned())));
        }
        fit
    }

    /// What can be done with the chat on screen, and what has no keys.
    fn more(&self, add: &mut dyn FnMut(&str, &str, &dyn Fn() -> Item), item: &dyn Fn(Icon, &str, &str, To) -> Item) {
        let mut act = |icon, name: &str, also: &str, make: &dyn Fn() -> Act| add(name, also, &|| item(icon, name, "", To::Act(make())));
        act(Icon::Folder, "New project", "create folder", &|| Act::NewProject);
        act(Icon::Person, "Add an agent", "account sign in", &|| Act::Add(None));
        act(Icon::Blocks, "Scheduled jobs", "schedule automation goal steps tasks", &|| Act::OpenWorkflows);
        let Some(tab) = self.tabs.get(self.active) else { return };
        let (id, own) = (tab.chat.id, !tab.chat.project.is_empty());
        act(Icon::Globe, "Open the browser", "web page", &|| Act::ShowBrowser(true));
        if own {
            act(Icon::Branch, "Open Git", "commit changes", &|| Act::ShowPart(beside::Part::Git));
            act(Icon::Book, "Open recipes", "memory", &|| Act::OpenRecipes);
        }
        let notes = if own { "Open project.md" } else { "Open chat notes" };
        act(Icon::Book, notes, "memory", &|| Act::OpenMemory);
        if tab.started() {
            act(Icon::Bookmark, points::NAME, "this chat", &|| Act::Points(id));
            act(Icon::Load, export::NAME, "this chat export markdown", &|| Act::Export(id));
        }
        if !tab.in_job && own {
            act(Icon::Book, "Review memory", "rules AGENTS.md CLAUDE.md", &|| Act::Review);
            act(Icon::Person, jobs::NAME, "together parallel", &|| Act::Together);
        }
        for choice in slash::all(tab, &self.added.skills) {
            let name = format!("/{}", choice.name);
            add(&name, &choice.about, &|| item(Icon::Blocks, &name, if choice.off { "Skill, off here" } else { "Skill" }, To::Skill(choice.name.clone())));
        }
    }

    pub(super) fn draw_menu(&mut self, ctx: &egui::Context) {
        let Some(mut menu) = self.menu.take() else { return };
        let id = egui::Id::unique("menu of everything");
        let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let count = menu.fit.len().max(1);
        let mut moved = !std::mem::replace(&mut menu.begun, true);
        let down = i32::from(key(Key::ArrowDown)) - i32::from(key(Key::ArrowUp));
        if down != 0 {
            menu.at = if down > 0 { (menu.at + 1) % count } else { (menu.at + count - 1) % count };
            moved = true;
        }
        let mut picked = key(Key::Enter).then_some(menu.at);
        // The same keys close it again.
        let mut close = self.pressed(ctx, Doing::Menu, false);
        let window = ctx.content_rect();
        let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, vec2(0., (window.height() * 0.12).min(110.)));
        let shown = egui::Modal::new(id).area(area).frame(Frame::popup(&ctx.global_style()).inner_margin(8)).show(ctx, |ui| {
            ui.set_width(560.0_f32.min(window.width() - 40.));
            let field = ui.add(controls::field(&mut menu.typed, "Find a chat, a project or something to do").id(id.with("words")).desired_width(f32::INFINITY));
            // Nothing else here takes the keyboard.
            if !field.has_focus() {
                field.request_focus();
            }
            if field.changed() {
                (menu.fit, menu.at, moved) = (self.found_by(&menu.typed), 0, true);
            }
            ui.add_space(4.);
            ui.spacing_mut().item_spacing.y = 0.;
            let most = (window.height() - 230.).clamp(90., 420.);
            ScrollArea::vertical().id_salt("found").max_height(most).overlay_beside(ui, 8., |ui| {
                if menu.typed.trim().is_empty() && menu.fit.first().is_some_and(|one| matches!(one.to, To::Act(Act::Reopen(_)))) {
                    controls::caption(ui, "Newest chats");
                }
                let mut chats = true;
                for (at, one) in menu.fit.iter().enumerate() {
                    if chats && !matches!(one.to, To::Act(Act::Reopen(_))) {
                        chats = false;
                        if menu.typed.trim().is_empty() {
                            controls::caption(ui, "What you can do");
                        }
                    }
                    let r = ui.push_id(at, |ui| Row::new(&one.name).icon(one.icon).note(&one.note).chosen(at == menu.at).fill().show(ui)).inner;
                    if at == menu.at && moved {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        picked = Some(at);
                    }
                }
            });
        });
        close |= shown.should_close();
        match picked.filter(|at| *at < menu.fit.len()) {
            Some(at) => {
                let to = menu.fit.swap_remove(at).to;
                self.go_where(to, ctx);
            }
            None if close => self.beside.focus = self.tabs.get(self.active).map(|t| t.chat.id),
            None => self.menu = Some(menu),
        }
    }

    fn go_where(&mut self, to: To, ctx: &egui::Context) {
        let chat = self.tabs.get(self.active).map(|t| t.chat.id);
        // The keyboard goes back to where it was, unless the line leads elsewhere.
        self.beside.focus = chat;
        // A line may lead to another chat, which is there only afterwards.
        self.writes_next = matches!(to, To::Act(Act::Reopen(_) | Act::NewIn(_) | Act::NewWith(_)));
        match to {
            To::Doing(doing) => {
                if matches!(doing, Doing::Search | Doing::Find | Doing::Terminal | Doing::Side) {
                    self.beside.focus = None;
                }
                self.do_it(doing, ctx);
            }
            To::Act(act) => {
                if self.settings.is_some() && !matches!(act, Act::Settings(_)) {
                    self.close_settings();
                }
                self.acts.push(act);
            }
            To::Skill(name) => {
                self.close_settings();
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.draft = format!("/{name} {}", tab.draft.trim_start());
                    composer::cursor_to_end(ctx, tab);
                }
            }
            To::Aside(id) => {
                self.close_settings();
                self.take_back(id, ctx);
            }
            To::Search(words) => {
                self.close_settings();
                self.beside.focus = None;
                self.layout.search_for(words);
                self.persist();
                self.search_chats();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(name: &str, also: &str, typed: &str) -> Option<usize> {
        rank(name, also, &typed.to_lowercase().split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn the_nearest_name_is_the_best() {
        assert_eq!(fits("New chat", "", "new chat"), Some(0));
        assert_eq!(fits("Settings", "", "set"), Some(1));
        assert_eq!(fits("Fix the login page", "", "login"), Some(2));
        assert_eq!(fits("Reloading", "", "load"), Some(3));
        assert_eq!(fits("Fix the login page", "Shop", "shop fix"), Some(4));
        assert_eq!(fits("Fix the login page", "Shop", "bank"), None);
        assert_eq!(fits("Größe ändern", "", "GRÖSSE"), None);
        assert_eq!(fits("Größe ändern", "", "ÄND"), Some(2));
        assert_eq!(fits("anything", "", ""), Some(0));
    }
}
