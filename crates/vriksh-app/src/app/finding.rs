//! Looking for servers and skills of others: the search, what is told about each one before it is added, and adding it.

use super::added::{Form, Line, Part, Wish as Outer};
use super::extras::megabytes;
use super::tools_page::{plain_box, words};
use super::*;
use crate::controls::{caption, field, folder_line};
use crate::install::Progress;
use crate::shops;
use std::sync::atomic::AtomicU64;
use vriksh_core::registry::{self, Found, Way};
use vriksh_core::servers;
use vriksh_core::skills::shared::{self, Address, Offered, Shelf};

#[derive(Default)]
pub struct Shop {
    pub part: Part,
    typed: String,
    state: State,
    /// The one that is looked at.
    pub open: Option<usize>,
    /// Which answer is still wanted. Older ones are of no use.
    asked: u64,
    progress: Arc<Progress>,
}

#[derive(Default)]
enum State {
    #[default]
    Nothing,
    Asking,
    Servers(String, Vec<Found>),
    Skills(Address, Shelf),
    Failed(String),
}

pub enum Said {
    Servers(String, Result<Vec<Found>, String>),
    Skills(Address, Result<Shelf, String>),
}

pub enum Wish {
    Open(Part),
    Leave,
    /// Search for what is typed, or for this.
    Ask(Option<String>),
    Look(Option<usize>),
    /// Puts this way of the server that is looked at into the form.
    Fill(usize),
    /// The same with a server of a plugin.
    FillFromPlugin(usize),
    Take,
}

/// How many are shown. Nobody reads on after that.
const MOST: usize = 60;

impl VrikshApp {
    fn look_folder(&self) -> Option<PathBuf> {
        self.programs.data.as_ref().map(|data| data.join("tools").join("look"))
    }

    /// Ends what is being loaded, and deletes what was only looked at.
    pub(super) fn leave_shop(&mut self) {
        let Some(shop) = self.added.page.as_mut().and_then(|p| p.shop.take()) else { return };
        shop.progress.stop.store(true, Ordering::Relaxed);
        if let (State::Skills(..), Some(folder)) = (shop.state, self.look_folder()) {
            shops::clear(&folder);
        }
    }

    pub(super) fn shop_wish(&mut self, wish: Wish) {
        if let Wish::Open(part) = wish {
            self.leave_shop();
            if let Some(page) = &mut self.added.page {
                (page.part, page.open, page.shop) = (part, None, Some(Shop { part, ..Shop::default() }));
            }
            return;
        }
        let Some(page) = &mut self.added.page else { return };
        let Some(shop) = &mut page.shop else { return };
        match wish {
            Wish::Open(_) => {}
            Wish::Leave => self.leave_shop(),
            Wish::Look(at) => shop.open = at,
            Wish::Ask(typed) => {
                shop.typed = typed.unwrap_or(std::mem::take(&mut shop.typed));
                self.ask_shop();
            }
            Wish::Fill(way) => {
                let State::Servers(_, all) = &shop.state else { return };
                let Some((found, way)) = shop.open.and_then(|at| all.get(at)).and_then(|f| Some((f, f.ways.get(way)?))) else { return };
                let taken: Vec<&str> = self.added.servers.iter().map(|s| s.name.as_str()).collect();
                page.form = Some(form(registry::short(&found.name, &taken), way));
                (page.part, page.problem) = (Part::Servers, None);
            }
            Wish::FillFromPlugin(at) => {
                let State::Skills(_, shelf) = &shop.state else { return };
                let Some((name, way)) = shelf.servers.get(at) else { return };
                let taken: Vec<&str> = self.added.servers.iter().map(|s| s.name.as_str()).collect();
                page.form = Some(form(registry::short(name, &taken), way));
                (page.part, page.problem) = (Part::Servers, None);
            }
            Wish::Take => {
                let State::Skills(_, shelf) = &shop.state else { return };
                let Some(folder) = shop.open.and_then(|at| shelf.skills.get(at)).map(|s| s.kept.folder.clone()) else { return };
                self.add_skill(&folder);
                // It stays on the page if it could not be added.
                if self.added.page.as_ref().is_some_and(|p| p.problem.is_none()) {
                    if let Some(shop) = self.added.page.as_mut().and_then(|p| p.shop.as_mut()) {
                        shop.open = None;
                    }
                }
            }
        }
    }

    fn ask_shop(&mut self) {
        static ASKED: AtomicU64 = AtomicU64::new(1);
        let folder = self.look_folder();
        let Some(shop) = self.added.page.as_mut().and_then(|p| p.shop.as_mut()) else { return };
        let typed = shop.typed.trim().to_owned();
        shop.progress.stop.store(true, Ordering::Relaxed);
        if typed.is_empty() {
            return;
        }
        (shop.open, shop.asked, shop.progress) = (None, ASKED.fetch_add(1, Ordering::Relaxed), Arc::default());
        let (asked, progress, sources) = (shop.asked, shop.progress.clone(), self.programs.shops.clone());
        let place = match shop.part {
            Part::Servers => None,
            _ => match shared::address(&typed) {
                Ok(address) => Some(address),
                Err(why) => return shop.state = State::Failed(why),
            },
        };
        let Some(folder) = folder else { return shop.state = State::Failed("Vriksh has no data folder.".into()) };
        shop.state = State::Asking;
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let said = match place {
                None => {
                    let found = shops::servers(&sources, &typed);
                    Said::Servers(typed, found)
                }
                Some(address) => {
                    // One at a time has the folder.
                    let shelf = shops::skills(&sources, &address, &folder.join(asked.to_string()), &progress);
                    Said::Skills(address, shelf)
                }
            };
            if progress.stop.load(Ordering::Relaxed) {
                return shops::clear(&folder.join(asked.to_string()));
            }
            let _ = sender.send(News::Shop(asked, said));
            ctx.request_repaint();
        });
    }

    pub(super) fn shop_said(&mut self, asked: u64, said: Said) {
        let Some(shop) = self.added.page.as_mut().and_then(|p| p.shop.as_mut()).filter(|s| s.asked == asked) else { return };
        shop.state = match said {
            Said::Servers(words, Ok(all)) => State::Servers(words, all),
            Said::Skills(address, Ok(shelf)) => State::Skills(address, shelf),
            Said::Servers(_, Err(why)) | Said::Skills(_, Err(why)) => State::Failed(why),
        };
    }

    pub(super) fn shop_part(&self, ui: &mut Ui, shop: &mut Shop, wish: &mut Option<Outer>) {
        let mut own = None;
        ui.horizontal(|ui| {
            if shop.open.is_some() {
                if ui.button("Back to the list").clicked() {
                    own = Some(Wish::Look(None));
                }
            } else if ui.button("Back").clicked() {
                own = Some(Wish::Leave);
            }
        });
        match (&shop.state, shop.open) {
            (State::Servers(_, all), Some(at)) => all.get(at).into_iter().for_each(|found| server(ui, found, &mut own)),
            (State::Skills(address, shelf), Some(at)) => shelf.skills.get(at).into_iter().for_each(|skill| {
                if let Some(folder) = one_skill(ui, address, &shelf.commit, skill, self.added.skills.iter().any(|s| s.name == skill.kept.name), &mut own) {
                    *wish = Some(Outer::OpenFolder(folder));
                }
            }),
            _ => self.search(ui, shop, &mut own),
        }
        if let Some(own) = own {
            *wish = Some(Outer::Shop(own));
        }
    }

    fn search(&self, ui: &mut Ui, shop: &mut Shop, wish: &mut Option<Wish>) {
        let (about, example, name) = match shop.part {
            Part::Servers => ("Looks in the official list of MCP servers at registry.modelcontextprotocol.io. The words you search for go there. Anyone can publish in it: the list checks whose name it is, but nobody checks what a server does.", "Such as notion", "Search for a server"),
            _ => ("Skills lie in open folders at GitHub. Vriksh loads the place you choose and shows you each skill before you add it. Nothing in it is run.", "Such as anthropics/skills, or the address of a page at github.com", "Place at GitHub"),
        };
        words(ui, about, dim());
        if shop.part != Part::Servers {
            ui.horizontal_wrapped(|ui| {
                for (place, maker) in shared::KNOWN {
                    if hint(ui.button(maker), place).clicked() {
                        *wish = Some(Wish::Ask(Some(place.into())));
                    }
                }
            });
            words(ui, "Or another place. For a plugin, type where its code is:", dim());
        }
        ui.horizontal(|ui| {
            let r = ui.add(field(&mut shop.typed, example).desired_width((ui.available_width() - 90.).max(120.)));
            ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(name));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.add(look::primary(if shop.part == Part::Servers { "Search" } else { "Look" })).clicked() || enter {
                *wish = Some(Wish::Ask(None));
            }
        });
        match &shop.state {
            State::Nothing => {}
            State::Asking => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.));
                    let loaded = shop.progress.loaded.load(Ordering::Relaxed);
                    ui.label(RichText::new(if loaded > 0 { format!("Loading  {} MB", megabytes(loaded)) } else { "Asking".into() }).color(dim()));
                });
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            State::Failed(why) => _ = words(ui, why, amber()),
            State::Servers(asked, all) if all.is_empty() => _ = words(ui, format!("No server has “{asked}” in its name. The list searches only the names."), dim()),
            State::Servers(_, all) => {
                for (at, found) in all.iter().enumerate().take(MOST) {
                    ui.push_id(at, |ui| {
                        let (note, cannot) = if found.ways.is_empty() { ("not for Vriksh", "Not for Vriksh. ") } else { ("Server", "") };
                        let about = format!("{cannot}From {}{}{}", found.from, if found.about.is_empty() { "" } else { ". " }, found.about);
                        if hint(folder_line(ui, &found.title, &about, false, note, false), &found.name).clicked() {
                            *wish = Some(Wish::Look(Some(at)));
                        }
                    });
                }
                if all.len() > MOST {
                    caption(ui, &format!("{} more. Search for more of the name to see them.", all.len() - MOST));
                }
            }
            State::Skills(address, shelf) => {
                caption(ui, &format!("{} at {}/{}", if shelf.skills.len() == 1 { "1 skill".into() } else { format!("{} skills", shelf.skills.len()) }, address.owner, address.name));
                for (at, skill) in shelf.skills.iter().enumerate() {
                    ui.push_id(at, |ui| {
                        let have = self.added.skills.iter().any(|s| s.name == skill.kept.name);
                        let about = if have { format!("Added. {}", skill.kept.description) } else { skill.kept.description.clone() };
                        if hint(folder_line(ui, &skill.kept.name, &about, false, "Skill", false), &skill.path).clicked() {
                            *wish = Some(Wish::Look(Some(at)));
                        }
                    });
                }
                if !shelf.servers.is_empty() {
                    ui.separator();
                    words(ui, "Servers of the plugin. They are not run yet:", dim());
                }
                for (at, (name, way)) in shelf.servers.iter().enumerate() {
                    ui.push_id(("server", at), |ui| {
                        if folder_line(ui, name, &way.command, false, "Server", false).clicked() {
                            *wish = Some(Wish::FillFromPlugin(at));
                        }
                    });
                }
            }
        }
    }
}

/// The form for a server that was found. The user still sees and saves it, and is asked before it runs.
pub(super) fn form(name: String, way: &Way) -> Form {
    let needed = way.needs.iter().filter(|n| n.required && !n.inside);
    Form {
        name,
        command: way.command.clone(),
        keys: needed.map(|n| Line { name: n.name.clone(), ..Line::default() }).collect(),
        plain: way.plain.clone(),
        about: way.needs.clone(),
        ..Form::default()
    }
}

fn server(ui: &mut Ui, found: &Found, wish: &mut Option<Wish>) {
    ui.label(RichText::new(&found.title).strong());
    words(ui, format!("{}, version {}. The name belongs to {}, which the list has checked.", found.name, found.version, found.from), dim());
    if !found.about.is_empty() {
        words(ui, &found.about, ink());
    }
    if let Some(page) = &found.page {
        ui.hyperlink_to(page, page);
    }
    if found.ways.is_empty() {
        words(ui, "It runs in a way that Vriksh does not offer, such as Docker. Its own page says how to use it.", amber());
    }
    for (at, way) in found.ways.iter().enumerate() {
        ui.push_id(at, |ui| {
            ui.separator();
            plain_box(ui, &way.command);
            let how = servers::read_how(&way.command);
            let place = how.as_ref().ok().and_then(servers::loads_from);
            words(
                ui,
                match place {
                    Some(place) => format!("Runs a program on this PC, loaded from {place}. It has your own rights, outside the sandbox of the agents: it can read and change all your files and go online."),
                    None => "Nothing runs on this PC. Vriksh connects to this address, and whatever agents give to its tools goes there.".into(),
                },
                amber(),
            );
            if let Some((_, name, page)) = registry::needs_program(&way.command).filter(|(program, ..)| !servers::is_here(program)) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("It needs {name}, which is not on this PC. Get it from")).color(amber()));
                    ui.hyperlink_to(page, page);
                });
            }
            let needs: Vec<&str> = way.needs.iter().filter(|n| n.required).map(|n| n.name.as_str()).collect();
            if !needs.is_empty() {
                words(ui, format!("It needs from you: {}", needs.join(", ")), dim());
            }
            if ui.add(look::primary("Put it in the form")).clicked() {
                *wish = Some(Wish::Fill(at));
            }
        });
    }
    caption(ui, "Nothing is loaded or run yet. You see the whole command again before its first run.");
}

/// Returns the folder if the user wants to see it.
fn one_skill(ui: &mut Ui, address: &Address, commit: &str, skill: &Offered, have: bool, wish: &mut Option<Wish>) -> Option<PathBuf> {
    ui.label(RichText::new(&skill.kept.name).strong());
    let size = if skill.bytes < 1_000_000 { format!("{} KB", skill.bytes.div_ceil(1000)) } else { format!("{} MB", megabytes(skill.bytes)) };
    let state = if commit.is_empty() { String::new() } else { format!(", state {}", &commit[..7]) };
    words(ui, format!("From {}/{} at GitHub{state}. {} files, {size}. Licence: {}", address.owner, address.name, skill.files, if skill.licence.is_empty() { "none named" } else { &skill.licence }), dim());
    for warning in &skill.warnings {
        words(ui, warning, amber());
    }
    if skill.programs.is_empty() {
        words(ui, "It holds no scripts or programs.", dim());
    } else {
        const SHOWN: usize = 12;
        let more = if skill.programs.len() > SHOWN { format!(" and {} more", skill.programs.len() - SHOWN) } else { String::new() };
        words(ui, format!("It holds scripts that an agent may run: {}{more}", skill.programs[..skill.programs.len().min(SHOWN)].join(", ")), amber());
    }
    let mut folder = None;
    ui.horizontal(|ui| {
        if have {
            ui.label(RichText::new("You have a skill of this name").color(dim()));
        } else if ui.add(look::primary("Add this skill")).clicked() {
            *wish = Some(Wish::Take);
        }
        if hint(ui.button("Open its folder"), "To read all its files").clicked() {
            folder = Some(skill.kept.folder.clone());
        }
    });
    words(ui, "What the agents will read:", dim());
    const SHOWN: usize = 60_000;
    plain_box(ui, &skill.text.chars().take(SHOWN).collect::<String>());
    if skill.text.chars().count() > SHOWN {
        words(ui, "The text goes on. Open the folder to read all of it.", amber());
    }
    folder
}
