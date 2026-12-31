//! The page about tools: MCP servers and skills for all agents, and what the agents have of their own.

use super::added::{Form, Line, Part, Wish};
use super::*;
use crate::controls::{caption, cross_at, field, folder_line};
use egui::{pos2, Rect, Response};
use std::collections::BTreeSet;
use vriksh_core::chosen::{server_item, skill_item};
use vriksh_core::servers::{self, How, Server, BLENDER, BLENDER_VERSION};
use vriksh_core::skills::Theirs;

pub(super) fn words(ui: &mut Ui, text: impl Into<String>, colour: Color32) -> Response {
    ui.add(Label::new(RichText::new(text).color(colour)).wrap())
}

/// Text that comes from a server, in a frame, so that it cannot be taken for words of Vriksh.
pub(super) fn plain_box(ui: &mut Ui, text: &str) {
    Frame::new().fill(look::card()).stroke(look::edge()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(text).monospace()).wrap());
    });
}

/// The two switches of a server or a skill, for the chat on screen.
struct Switches {
    chat: BTreeSet<String>,
    project: BTreeSet<String>,
    everywhere: BTreeSet<String>,
    enabled: bool,
}

impl Switches {
    fn show(&self, ui: &mut Ui, item: &str, name: &str, acts: &mut Vec<Act>) {
        ui.add_enabled_ui(self.enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut one = |ui: &mut Ui, on: &BTreeSet<String>, text: &str, project: bool| {
                    let mut on = on.contains(item);
                    let r = look::switch(ui, &mut on, text);
                    // The names tell them apart for who cannot see the page.
                    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(format!("{name}: {}", text.to_lowercase())));
                    if r.clicked() {
                        acts.push(Act::Item(item.to_owned(), on, project));
                    }
                };
                one(ui, &self.chat, "This chat", false);
                ui.add_space(12.);
                one(ui, &self.project, "On in this project", true);
            });
        });
    }
}

impl VrikshApp {
    pub(super) fn tools_part(&mut self, ui: &mut Ui) {
        let Some(mut page) = self.added.page.take() else { return };
        let mut wish = None;
        let tab = self.tabs.get(self.active);
        let project = tab.map(|t| t.chat.project.clone()).unwrap_or_default();
        let switches = Switches {
            chat: tab.map(|t| t.on.clone()).unwrap_or_default(),
            project: self.store.project_items(&project).unwrap_or_default(),
            everywhere: self.store.everywhere_items().unwrap_or_default(),
            enabled: !project.is_empty(),
        };
        let mut acts = Vec::new();
        if let Some(part) = settings::pick(ui, page.part, &[(Part::Servers, "MCP servers"), (Part::Skills, "Skills"), (Part::Plugins, "Plugins")]) {
            wish = Some(Wish::Show(part));
        }
        ui.add_space(8.);
        let open = page.open.and_then(|id| self.added.server(id));
        let mut shop = page.shop.take_if(|_| page.form.is_none());
        if let Some(shop) = &mut shop {
            self.shop_part(ui, shop, &mut wish);
        }
        let shows_shop = shop.is_some();
        page.shop = shop.or(page.shop.take());
        if open.is_some() && page.form.is_none() && ui.button("Back to all").clicked() {
            wish = Some(Wish::Open(None));
        }
        match (page.part, &mut page.form, open) {
            _ if shows_shop => {}
            (Part::Servers, Some(form), _) => Self::server_form(ui, form, &mut wish),
            (Part::Servers, None, Some(server)) => self.server_part(ui, server, &switches, &mut acts, &mut wish),
            (Part::Servers, None, None) => self.servers_part(ui, &switches, &mut acts, &mut wish),
            (Part::Skills, ..) => self.skills_part(ui, &switches, &mut acts, &mut wish),
            (Part::Plugins, ..) => self.plugins_part(ui, &mut wish),
        }
        if let Some(problem) = &page.problem {
            words(ui, problem, amber());
        }
        if page.form.is_some() {
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if ui.add(look::primary("Save")).clicked() {
                    wish = Some(Wish::Save);
                }
                if ui.button("Cancel").clicked() {
                    wish = Some(Wish::NoForm);
                }
            });
        }
        self.added.page = Some(page);
        self.acts.extend(acts);
        if let Some(wish) = wish {
            self.tools_wish(wish);
        }
    }

    fn needs_project(ui: &mut Ui, switches: &Switches) {
        if !switches.enabled {
            caption(ui, "Open a chat in a project to switch these on.");
        }
    }

    fn servers_part(&self, ui: &mut Ui, switches: &Switches, acts: &mut Vec<Act>, wish: &mut Option<Wish>) {
        words(ui, "Add a server once, and every agent can use its tools. All of them are off until you switch them on, because their descriptions use tokens in each message.", dim());
        Self::needs_project(ui, switches);
        for server in &self.added.servers {
            ui.push_id(server.id, |ui| {
                Frame::new().fill(look::card()).stroke(look::edge()).corner_radius(look::CORNER).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let button = ui.button("Open");
                            ui.ctx().accesskit_node_builder(button.id, |node| node.set_label(format!("Open {}", server.name)));
                            if button.clicked() {
                                *wish = Some(Wish::Open(Some(server.id)));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.label(RichText::new(&server.name).strong());
                                controls::cut(ui, RichText::new(server.command()).color(dim()));
                            });
                        });
                    });
                    let (text, colour) = self.state_of(server);
                    words(ui, text, colour);
                    if server.is_ready() {
                        switches.show(ui, &server_item(server.id), &server.name, acts);
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            if ui.add(look::primary("Add a server")).clicked() {
                *wish = Some(Wish::Form(None));
            }
            if hint(ui.button("Find a server"), "Looks in the official list of MCP servers").clicked() {
                *wish = Some(Wish::Shop(finding::Wish::Open(Part::Servers)));
            }
            let blender = self.added.servers.iter().any(|s| s.name == "blender" || servers::is_blender(s));
            if !blender && hint(ui.button("Add Blender"), "Lets agents look at and change the scene that is open in Blender. Nothing is loaded or run yet.").clicked() {
                *wish = Some(Wish::AddBlender);
            }
        });
        self.their_servers(ui, wish);
        self.their_part(ui, "MCP servers", |theirs| &theirs.servers);
    }

    /// Servers from the settings of the agents that can be added here with a click.
    fn their_servers(&self, ui: &mut Ui, wish: &mut Option<Wish>) {
        let new: Vec<_> = self.added.their_servers.iter().enumerate().filter(|(_, theirs)| {
            // What the user had to fill in is different there.
            let begins = theirs.way.command.split('<').next().unwrap_or_default();
            !self.added.servers.iter().any(|s| s.command().starts_with(begins))
        }).collect();
        if new.is_empty() {
            return;
        }
        ui.separator();
        ui.label(RichText::new("Use for all agents").strong());
        words(ui, "One agent has these by itself. Take one over, and every agent can use it. You see the command first, and nothing runs yet. Vriksh does not copy the values of keys, so you type them again.", dim());
        for (at, theirs) in new {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = ui.button("Take over");
                    ui.ctx().accesskit_node_builder(button.id, |node| node.set_label(format!("Take over {}", theirs.name)));
                    if button.clicked() {
                        *wish = Some(Wish::TakeOver(at));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(&theirs.name).strong());
                        controls::cut(ui, RichText::new(format!("{}   {}", theirs.from.join(", "), servers::visible(&theirs.way.command))).color(dim()));
                    });
                });
            });
        }
    }

    /// One line about how a server is doing.
    fn state_of(&self, server: &Server) -> (String, Color32) {
        let ticked = server.tools.iter().filter(|t| server.is_on(&t.name)).count();
        if self.added.testing.as_ref().is_some_and(|t| t.server == server.id) {
            ("Starting".into(), dim())
        } else if self.added.trouble.contains_key(&server.id) {
            ("Needs a look".into(), amber())
        } else if !server.is_agreed() {
            ("Not run yet. Open it to run it for the first time.".into(), amber())
        } else if server.tools.is_empty() {
            ("Its tools are not known yet. Open it to test it.".into(), amber())
        } else {
            (format!("{ticked} of {} tools, about {} tokens in each message", server.tools.len(), server.total()), dim())
        }
    }

    fn server_part(&self, ui: &mut Ui, server: &Server, switches: &Switches, acts: &mut Vec<Act>, wish: &mut Option<Wish>) {
        let testing = self.added.testing.as_ref().filter(|t| t.server == server.id);
        ui.label(RichText::new(&server.name).strong());
        plain_box(ui, &server.command());
        let program = matches!(server.how, How::Program { .. });
        words(
            ui,
            if program {
                "It runs with your own rights, outside the sandbox of the agents, so it can read and change all your files. It ends with the chat that uses it, and with Vriksh."
            } else {
                "Vriksh connects to this address. Whatever agents give to its tools goes there."
            },
            amber(),
        );
        if !server.plain.is_empty() {
            words(ui, format!("Set by Vriksh: {}", server.plain.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(", ")), dim());
        }
        if !server.keys.is_empty() {
            words(ui, format!("Keys, kept in Windows and never shown: {}", server.keys.join(", ")), dim());
        }
        ui.horizontal(|ui| {
            if let Some(testing) = testing {
                ui.add(look::Spinner(16.));
                ui.label(RichText::new(format!("Starting  {} s", testing.since.elapsed().as_secs())).color(dim()));
                if ui.button("Stop").clicked() {
                    *wish = Some(Wish::StopTest);
                }
                ui.ctx().request_repaint_after(Duration::from_secs(1));
                return;
            }
            let go = if server.is_agreed() { ui.button("Test") } else { ui.add(look::primary("Run for the first time")) };
            if hint(go, "Starts it, looks which tools it has, and ends it").clicked() {
                *wish = Some(Wish::Test(server.id));
            }
            if ui.button("Change").clicked() {
                *wish = Some(Wish::Form(Some(server.id)));
            }
            if ui.button("Remove").clicked() {
                *wish = Some(Wish::Remove(server.id));
            }
        });
        if !program && server.is_agreed() {
            self.sign_in_part(ui, server, wish);
        }
        if let Some(trouble) = self.added.trouble.get(&server.id) {
            words(ui, trouble, amber());
        }
        if server.is_ready() {
            Self::needs_project(ui, switches);
            switches.show(ui, &server_item(server.id), &server.name, acts);
            ui.separator();
            ui.label(RichText::new(format!("Tools: about {} tokens in each message", server.total())).strong());
            words(ui, "Agents get only the ticked ones. Each use asks you first, unless you allow a tool for the chat or work without checks. A chat that may only look gets those that only read.", dim());
            for tool in &server.tools {
                ui.push_id(&tool.name, |ui| {
                    let mut on = server.is_on(&tool.name);
                    let mut name = first_line(&tool.name, 60);
                    if tool.runs_code() {
                        name.push_str(" (may run any code)");
                    }
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut on, name).clicked() {
                            *wish = Some(Wish::Tick(server.id, tool.name.clone(), on));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{} tokens", server.tokens(tool))).small().color(dim())));
                    });
                    let mut about = servers::visible(&first_line(&tool.description, 160));
                    if tool.only_reads {
                        about.push_str(if about.is_empty() { "The server says that it only reads." } else { " (The server says that it only reads.)" });
                    }
                    if !about.is_empty() {
                        let r = ui.indent("about", |ui| ui.add(Label::new(RichText::new(about).small().color(dim())).wrap())).inner;
                        hint(r, servers::visible(&tool.description.chars().take(1500).collect::<String>()));
                    }
                });
            }
        }
        if servers::is_blender(server) {
            self.blender_part(ui);
        }
    }

    /// Signing in happens in the user's own browser, so Vriksh never sees a password.
    fn sign_in_part(&self, ui: &mut Ui, server: &Server, wish: &mut Option<Wish>) {
        if let Some(signing) = self.added.signing.as_ref().filter(|s| s.server == server.id) {
            ui.horizontal(|ui| {
                ui.add(look::Spinner(16.));
                ui.label(RichText::new(if signing.page.is_some() { "Sign in on the page in your browser" } else { "Looking where to sign in" }).color(dim()));
                if let Some(page) = &signing.page {
                    if hint(ui.button("Copy its address"), "If no page has opened").clicked() {
                        ui.ctx().copy_text(page.clone());
                    }
                }
                if ui.button("Stop").clicked() {
                    *wish = Some(Wish::StopSignIn);
                }
            });
            return;
        }
        if server.keys.iter().any(|k| k.eq_ignore_ascii_case("authorization")) {
            return;
        }
        ui.horizontal(|ui| {
            if self.added.signed.contains(&server.id) {
                ui.label(RichText::new("You are signed in").color(dim()));
                if hint(ui.button("Sign out"), "Deletes the sign-in from Windows").clicked() {
                    *wish = Some(Wish::SignOut(server.id));
                }
            } else {
                let button = if server.tools.is_empty() { ui.add(look::primary("Sign in")) } else { ui.button("Sign in") };
                if hint(button, "Opens the maker's page in your browser. Vriksh never sees your password.").clicked() {
                    *wish = Some(Wish::SignIn(server.id));
                }
                caption(ui, "Only if it asks for one. Agents never get the sign-in.");
            }
        });
    }

    fn blender_part(&self, ui: &mut Ui) {
        ui.separator();
        ui.label(RichText::new("Set up Blender").strong());
        words(ui, "Vriksh does not change Blender for you. Do these steps once:", dim());
        words(ui, "1. Install the add-on: run this in a terminal. It puts blender_mcp.py into the add-ons folder of Blender.", ink());
        plain_box(ui, &format!("uvx {BLENDER}@{BLENDER_VERSION} install-addon"));
        words(ui, "2. In Blender, open Edit > Preferences > Add-ons and tick “Interface: MCP for Blender”.", ink());
        words(ui, "3. In the 3D view press N, open the tab “MCP for Blender”, and press Start MCP Server if it is not running.", ink());
        words(ui, "Save your work before an agent changes the scene. While the add-on's server runs, any program on this PC can control Blender through it, without a password.", amber());
        words(ui, "It needs uv and Python 3.10 or newer on this PC. Tools that make or load things online are not ticked at first. Only one chat at a time can have Blender, and another one is told which chat that is.", dim());
        for (name, ..) in self.added.theirs.iter().filter(|(_, kind, t)| *kind == AgentKind::Codex && t.servers.iter().any(|s| s.contains("blender"))) {
            let text = format!(
                "{name} also has a Blender server in its own settings. In a chat where Vriksh's Blender is on, that one is left out. Other chats with {name}, and Codex outside Vriksh, can still start it. Its settings stay as they are."
            );
            words(ui, text, amber());
        }
    }

    fn server_form(ui: &mut Ui, form: &mut Form, wish: &mut Option<Wish>) {
        let labelled = |ui: &mut Ui, label: &str, r: &Response| ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(label));
        ui.label(RichText::new(if form.id == 0 { "Add a server" } else { "Change the server" }).strong());
        let needed: Vec<_> = form.about.iter().filter(|n| n.required || !n.about.is_empty()).collect();
        if !needed.is_empty() {
            words(ui, "What its maker says it needs. These are the maker's words, not Vriksh's:", dim());
            let one = |n: &&vriksh_core::registry::Need| format!("{}{}{}", n.name, if n.required { "" } else { " (if you want)" }, if n.about.is_empty() { String::new() } else { format!(": {}", n.about) });
            plain_box(ui, &needed.iter().take(30).map(one).collect::<Vec<_>>().join("\n"));
        }
        if !form.plain.is_empty() {
            words(ui, format!("It is started with {}.", form.plain.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(" and ")), dim());
        }
        words(ui, "Name", dim());
        let r = ui.add(field(&mut form.name, "Such as blender").desired_width(240.));
        labelled(ui, "Name", &r);
        words(ui, "Command, or an address that begins with https://", dim());
        let r = ui.add(field(&mut form.command, "Such as npx -y some-server@1.2.3").desired_width(f32::INFINITY));
        labelled(ui, "Command", &r);
        words(ui, "Name an exact version, so that no newer one runs without your yes. Never put a key in here: this line is shown and saved.", dim());
        ui.separator();
        ui.label(RichText::new("Keys").strong());
        words(ui, "If the server needs a key, type its name as the server's own guide gives it, and its value. The value goes into the Credential Manager of Windows. No agent, chat or project gets it.", dim());
        let mut gone = None;
        for (at, line) in form.keys.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let r = ui.add(field(&mut line.name, "API_KEY").desired_width(200.));
                labelled(ui, &format!("Name of key {}", at + 1), &r);
                let about = if line.kept.is_some() { "Kept. Type here to replace it" } else { "Value" };
                let r = ui.add(field(&mut line.value, about).password(true).desired_width((ui.available_width() - 44.).max(80.)));
                labelled(ui, &format!("Value of key {}", at + 1), &r);
                if controls::icon(ui, Icon::Close, &format!("Remove key {}", at + 1)).clicked() {
                    gone = Some(at);
                }
            });
        }
        if let Some(at) = gone {
            form.keys.remove(at);
        }
        if ui.button("Add a key").clicked() {
            form.keys.push(Line::default());
        }
        words(ui, "Nothing runs when you save. Vriksh shows you the whole command and asks before the first run.", dim());
        if ui.input(|i| i.key_pressed(Key::Enter)) && !form.command.trim().is_empty() {
            *wish = Some(Wish::Save);
        }
    }

    fn skills_part(&self, ui: &mut Ui, switches: &Switches, acts: &mut Vec<Act>, wish: &mut Option<Wish>) {
        words(ui, "A skill is a folder with a SKILL.md that tells an agent how to do something. Add it once, and switch it on where you want it. Agents follow what it says, and it may hold scripts, so add only skills that you trust.", dim());
        Self::needs_project(ui, switches);
        for skill in &self.added.skills {
            ui.push_id(&skill.name, |ui| {
                let r = folder_line(ui, &skill.name, &skill.description, false, "Skill", false);
                let end = Rect::from_center_size(pos2(r.rect.right() - 17., r.rect.center().y), vec2(26., 26.));
                let change = Rect::from_center_size(end.center() - vec2(28., 0.), end.size());
                if controls::small_icon(ui, change, Icon::Pencil, &format!("Change {}", skill.name), false, true).clicked() {
                    *wish = Some(Wish::ChangeSkill(skill.name.clone()));
                } else if cross_at(ui, end, &format!("Remove {}", skill.name)) {
                    *wish = Some(Wish::RemoveSkill(skill.name.clone()));
                } else if r.clicked() {
                    *wish = Some(Wish::OpenFolder(skill.folder.clone()));
                }
                if !skill.description.is_empty() {
                    hint(r, &skill.description);
                }
                ui.horizontal(|ui| {
                    ui.add_space(controls::PAD);
                    let item = skill_item(&skill.name);
                    let mut on = switches.everywhere.contains(&item);
                    let r = look::switch(ui, &mut on, "Everywhere");
                    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(format!("{}: everywhere", skill.name)));
                    if r.clicked() {
                        acts.push(Act::Everywhere(item.clone(), on));
                    }
                    ui.add_space(12.);
                    switches.show(ui, &item, &skill.name, acts);
                });
            });
        }
        ui.horizontal(|ui| {
            if ui.add(look::primary("Find skills")).clicked() {
                *wish = Some(Wish::Shop(finding::Wish::Open(Part::Skills)));
            }
            if hint(ui.button("Add a skill"), "Copies the folder of a skill on this PC").clicked() {
                *wish = Some(Wish::PickSkill);
            }
        });
        caption(ui, "A folder is copied into Vriksh. The one you choose stays as it is.");
        self.their_part(ui, "Skills", |theirs| &theirs.skills);
    }

    fn plugins_part(&self, ui: &mut Ui, wish: &mut Option<Wish>) {
        words(ui, "A plugin is made for one kind of agent. What most of them hold, skills and servers, works for all agents: Vriksh can take these parts out of a plugin at GitHub, show them to you, and add each one once for every agent. What the agents have by themselves is only shown here, and never changed.", dim());
        if ui.add(look::primary("Take the parts of a plugin")).clicked() {
            *wish = Some(Wish::Shop(finding::Wish::Open(Part::Skills)));
        }
        self.their_part(ui, "Plugins", |theirs| &theirs.plugins);
        ui.separator();
        ui.label(RichText::new("To add or remove a whole one in an agent").strong());
        words(ui, "Claude Code: type /plugin in Claude Code in a terminal.", ink());
        words(ui, "Codex: type /plugins in Codex in a terminal.", ink());
        words(ui, "OpenCode: run opencode plugin with the plugin's name in a terminal.", ink());
        words(ui, "A second account of Codex or Claude Code in Vriksh has a folder of its own, so it does not have the plugins of the first.", dim());
    }

    /// Names only. Nothing else of the agents' settings is read out.
    fn their_part(&self, ui: &mut Ui, what: &str, names: impl Fn(&Theirs) -> &Vec<String>) {
        ui.separator();
        ui.label(RichText::new(format!("{what} that an agent has by itself")).strong());
        words(ui, "From each agent's own settings, by name. They work only in that agent, and Vriksh does not change them.", dim());
        let mut none = Vec::new();
        for (name, _, theirs) in &self.added.theirs {
            let list = names(theirs);
            if list.is_empty() {
                none.push(name.as_str());
                continue;
            }
            words(ui, format!("From {name}: {}", list.iter().map(|n| servers::visible(n)).collect::<Vec<_>>().join(", ")), ink());
        }
        if !none.is_empty() {
            words(ui, format!("None: {}", none.join(", ")), dim());
        }
    }

    /// The switches of a chat, in its own menu.
    pub(super) fn tools_menu(ui: &mut Ui, switches: &[(String, String, String)], on: &BTreeSet<String>, enabled: bool, acts: &mut Vec<Act>) {
        ui.separator();
        caption(ui, "Added tools in this chat");
        for (item, name, about) in switches.iter().take(8) {
            let mut on = on.contains(item);
            ui.horizontal(|ui| {
                ui.add_space(controls::PAD);
                let switch = ui.add_enabled_ui(enabled, |ui| look::switch(ui, &mut on, name)).inner;
                if hint(switch, about).clicked() {
                    acts.push(Act::Item(item.clone(), on, false));
                }
            });
        }
        if Row::new("All tools").show(ui).clicked() {
            acts.push(Act::Settings(settings::Section::Tools));
            ui.close();
        }
    }
}
