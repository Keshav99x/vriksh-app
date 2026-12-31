//! The list of files and earlier chats that opens while a name is written after an @. The agents after an @ stand above it, and
//! work as they always did: see `at.rs`.

use super::*;
use egui::Rect;
use std::time::Instant;

/// So many lines are made at most.
const MOST: usize = 30;
/// The files of a project are looked up again after this time.
const OLD: Duration = Duration::from_secs(20);

/// The files of a project, by their names from its folder.
pub(super) struct Listed {
    names: Vec<String>,
    /// When they were looked up.
    at: Option<Instant>,
    asked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Named {
    File(String),
    Chat(i64, String),
}

/// What was typed, and which line is chosen. After Escape it stays closed until the @ is gone.
#[derive(Debug, Clone, Default)]
struct State {
    typed: String,
    at: Option<usize>,
    /// The arrows were used, so Enter picks and does not send.
    moved: bool,
    shut: bool,
    /// What fits, and among how many. A large project has too many names to go through them for each picture.
    fit: Arc<Vec<Named>>,
    of: usize,
}

pub(super) struct List {
    fit: Arc<Vec<Named>>,
    at: Option<usize>,
    moved: bool,
}

fn key(tab: &Tab) -> egui::Id {
    composer::draft_id(tab.chat.id).with("names")
}

/// Where the word with an @ at the end of the message begins, and what follows the @.
fn typed(draft: &str) -> Option<(usize, &str)> {
    let at = draft.rfind(char::is_whitespace).map_or(0, |at| at + draft[at..].chars().next().map_or(1, char::len_utf8));
    let typed = draft[at..].strip_prefix('@')?;
    (!typed.is_empty()).then_some((at, typed))
}

/// The best first: the name of a file that is the same or begins so, then one that has it, then a folder that has it.
fn fitting(files: &[String], chats: &[(i64, String)], typed: &str) -> Vec<Named> {
    let low = typed.to_lowercase().replace('\\', "/");
    let mut fit: Vec<(usize, usize, Named)> = Vec::new();
    for name in files {
        let path = name.to_lowercase();
        let own = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let rank = if own == low || own.rsplit_once('.').is_some_and(|(front, _)| front == low) {
            0
        } else if own.starts_with(&low) || path.starts_with(&low) {
            1
        } else if own.contains(&low) {
            2
        } else if path.contains(&low) {
            3
        } else {
            continue;
        };
        fit.push((rank, name.len(), Named::File(name.clone())));
    }
    for (id, title) in chats {
        let name = title.to_lowercase();
        let rank = if name.starts_with(&low) {
            1
        } else if name.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(&low)) {
            2
        } else {
            continue;
        };
        fit.push((rank, 0, Named::Chat(*id, title.clone())));
    }
    // A short path is more often meant than a long one.
    fit.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    fit.truncate(MOST);
    fit.into_iter().map(|one| one.2).collect()
}

impl VrikshApp {
    /// Looks up the files of the project while somebody writes an @ in it.
    pub(super) fn list_names(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active).filter(|t| !t.chat.project.is_empty() && typed(&t.draft).is_some()) else { return };
        let place = tab.place();
        let listed = self.names.entry(place.clone()).or_insert_with(|| Listed { names: Vec::new(), at: None, asked: false });
        if listed.asked || listed.at.is_some_and(|at| at.elapsed() < OLD) {
            return;
        }
        listed.asked = true;
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let names = vriksh_core::search::names(Path::new(&place));
            let _ = sender.send(News::Names(place, names));
            ctx.request_repaint();
        });
    }

    pub(super) fn names_listed(&mut self, place: String, names: Vec<String>) {
        self.names.insert(place, Listed { names, at: Some(Instant::now()), asked: false });
    }

    /// The other chats of this project, the newest first.
    pub(super) fn chats_beside(&self, tab: &Tab) -> Vec<(i64, String)> {
        if typed(&tab.draft).is_none() || tab.chat.project.is_empty() {
            return Vec::new();
        }
        let project = folder_key(&tab.chat.project);
        let mine = |c: &&Chat| c.id != tab.chat.id && c.title != "New chat" && folder_key(&c.project) == project;
        self.saved.iter().filter(mine).map(|c| (c.id, c.title.clone())).collect()
    }
}

pub(super) fn files_of<'a>(all: &'a HashMap<String, Listed>, tab: &Tab) -> &'a [String] {
    if tab.chat.project.is_empty() { &[] } else { all.get(&tab.place()).map_or(&[], |listed| &listed.names) }
}

fn put(ctx: &egui::Context, tab: &mut Tab, named: &Named) {
    let Some((at, _)) = typed(&tab.draft) else { return };
    let words = match named {
        Named::File(name) => format!("`{name}` "),
        Named::Chat(id, title) => format!("the earlier chat \u{201c}{title}\u{201d} (chat {id}) "),
    };
    tab.draft.replace_range(at.., &words);
    composer::cursor_to_end(ctx, tab);
}

/// Looks at the keys before the agents and the message box do. Tab picks. Enter sends as always, unless a line was chosen with
/// the arrows. While `agents` are offered, Tab is theirs until then.
pub(super) fn look(ui: &mut Ui, tab: &mut Tab, files: &[String], chats: &[(i64, String)], agents: bool) -> Option<List> {
    let id = composer::draft_id(tab.chat.id);
    if tab.only_talks || !ui.memory(|m| m.has_focus(id)) {
        return None;
    }
    let mut state: State = ui.data(|d| d.get_temp(key(tab))).unwrap_or_default();
    let Some((_, now)) = typed(&tab.draft) else {
        if state.shut || !state.typed.is_empty() {
            ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
        }
        return None;
    };
    if state.shut {
        return None;
    }
    let of = files.len() + chats.len();
    if state.typed != now || state.of != of {
        let same = state.typed == now;
        let (at, moved) = if same { (state.at, state.moved) } else { ((!agents).then_some(0), false) };
        state = State { typed: now.to_owned(), at, moved, shut: false, fit: Arc::new(fitting(files, chats, now)), of };
        ui.data_mut(|d| d.insert_temp(key(tab), state.clone()));
    }
    let fit = state.fit.clone();
    if fit.is_empty() {
        return None;
    }
    if slash::pressed(ui, Key::Escape) {
        state.shut = true;
        ui.data_mut(|d| d.insert_temp(key(tab), state));
        ui.memory_mut(|m| m.request_focus(id));
        return None;
    }
    let mut step = false;
    if slash::pressed(ui, Key::ArrowDown) {
        (state.at, step) = (Some(state.at.map_or(0, |at| (at + 1) % fit.len())), true);
    }
    if slash::pressed(ui, Key::ArrowUp) {
        (state.at, step) = (Some(state.at.map_or(fit.len() - 1, |at| (at + fit.len() - 1) % fit.len())), true);
    }
    state.moved |= step;
    state.at = state.at.map(|at| at.min(fit.len() - 1));
    if let Some(at) = state.at {
        if slash::pressed(ui, Key::Tab) || state.moved && slash::pressed(ui, Key::Enter) {
            put(ui.ctx(), tab, &fit[at]);
            ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
            return None;
        }
    }
    let list = List { at: state.at, moved: step, fit };
    ui.data_mut(|d| d.insert_temp(key(tab), state));
    Some(list)
}

pub(super) fn show(ui: &mut Ui, tab: &mut Tab, list: &List, composer: Rect) {
    let mut picked = None;
    let caption = if list.at.is_some() { "Tab picks one. Enter sends the message. Esc closes the list." } else { "The arrows go into this list." };
    slash::over(ui, key(tab), composer, list.fit.len(), caption, |ui| {
        for (at, one) in list.fit.iter().enumerate() {
            let chosen = list.at == Some(at);
            let r = match one {
                Named::File(path) => {
                    let whole = path.trim_end_matches('/');
                    let (folder, name) = whole.rsplit_once('/').unwrap_or(("", whole));
                    let folder = if path.ends_with('/') { format!("{folder}  Folder") } else { folder.to_owned() };
                    slash::entry(ui, name, folder.trim(), "", chosen)
                }
                Named::Chat(_, title) => slash::entry(ui, title, "Earlier chat", "", chosen),
            };
            if chosen && list.moved {
                r.scroll_to_me(None);
            }
            if r.clicked() {
                picked = Some(one.clone());
            }
        }
    });
    if let Some(named) = picked {
        put(ui.ctx(), tab, &named);
        ui.data_mut(|d| d.remove_temp::<State>(key(tab)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_word_with_an_at_at_the_end_counts() {
        for (draft, wanted) in [("@ma", Some((0, "ma"))), ("look at @src/ma", Some((8, "src/ma"))), ("two\n@x", Some((4, "x"))), ("ü\u{a0}@x", Some((4, "x"))), ("@", None), ("me@home", None), ("@main now", None), ("", None)] {
            assert_eq!(typed(draft), wanted, "{draft}");
        }
    }

    #[test]
    fn the_nearest_file_comes_first() {
        let files: Vec<String> = ["docs/maintain/list.txt", "src/domain.rs", "src/main.rs", "src/main_page.rs", "src/"].map(str::to_owned).into();
        let chats = [(7, "Fix the main page".to_owned()), (8, "Remains".to_owned())];
        let names: Vec<String> = fitting(&files, &chats, "Main").into_iter().map(|n| match n { Named::File(name) => name, Named::Chat(id, _) => id.to_string() }).collect();
        assert_eq!(names, ["src/main.rs", "src/main_page.rs", "7", "src/domain.rs", "docs/maintain/list.txt"]);
        assert_eq!(fitting(&files, &[], "src\\ma").len(), 2);
        assert!(fitting(&files, &chats, "types/node").is_empty());
    }
}
