//! Getting the extra tools: what is being loaded, the page in the settings that shows them all, and what happens once
//! one is there.

use super::settings::{group, quiet, Section};
use super::*;
use crate::extras::{self, Extra};
use crate::install::Setup;

/// What the window knows about the extra tools.
#[derive(Default)]
pub struct Extras {
    getting: HashMap<Extra, Getting>,
    problems: HashMap<Extra, String>,
}

struct Getting {
    setup: Arc<Setup>,
    size: u64,
}

/// What came of it.
pub enum Got {
    Model(PathBuf),
    Graphify(PathBuf),
    /// Node.js, if it was missing, and Playwright.
    Browser(Option<PathBuf>, PathBuf),
}

impl Extras {
    pub fn busy(&self, extra: Extra) -> bool {
        self.getting.contains_key(&extra)
    }
}

fn name(extra: Extra) -> &'static str {
    match extra {
        Extra::Documents => "search in documents",
        Extra::Code => "code map",
        Extra::Browser => "browser tool",
    }
}

pub(super) fn megabytes(bytes: u64) -> u64 {
    (bytes as f64 / 1e6).round().max(1.) as u64
}

impl VrikshApp {
    pub(super) fn has_extra(&self, extra: Extra) -> bool {
        match extra {
            Extra::Documents => self.programs.model.is_some(),
            Extra::Code => self.programs.graphify.is_some(),
            Extra::Browser => self.programs.browsers.node.is_some() && self.programs.browsers.playwright.is_some(),
        }
    }

    /// How large it is, if Vriksh can get it.
    pub(super) fn can_get(&self, extra: Extra) -> Option<u64> {
        let (programs, browsers) = (&self.programs, &self.programs.browsers);
        let known = match extra {
            Extra::Documents => !programs.extras.model.is_empty(),
            Extra::Code => programs.extras.uv.is_some(),
            Extra::Browser => (browsers.node.is_some() || programs.extras.node.is_some()) && (browsers.playwright.is_some() || programs.browser_tool.is_some()),
        };
        let tool = programs.browser_tool.as_ref().filter(|_| browsers.playwright.is_none());
        (known && programs.data.is_some() && !self.has_extra(extra)).then(|| extras::size(extra, &programs.extras, browsers.node.is_none(), tool))
    }

    /// After a click that named the size.
    pub(super) fn get_extra(&mut self, extra: Extra) {
        let (Some(size), Some(data)) = (self.can_get(extra), self.programs.data.clone()) else { return };
        if self.extras.busy(extra) {
            return;
        }
        let setup = Arc::new(Setup::default());
        self.extras.problems.remove(&extra);
        self.extras.getting.insert(extra, Getting { setup: setup.clone(), size });
        let (sender, ctx, programs) = (self.sender.clone(), self.ctx.clone(), self.programs.clone());
        std::thread::spawn(move || {
            let sources = &programs.extras;
            let got = match extra {
                Extra::Documents => extras::get_model(sources, &data, &setup).map(Got::Model),
                Extra::Code => extras::get_graphify(sources, &data, &setup).map(Got::Graphify),
                Extra::Browser => {
                    let node = programs.browsers.node.is_none().then(|| extras::get_node(sources, &data, &setup)).transpose();
                    node.and_then(|node| match (programs.browsers.playwright, programs.browser_tool) {
                        (Some(tool), _) => Ok(Got::Browser(node, tool)),
                        (None, Some(source)) => {
                            let file = crate::install::get(&source, &data, &setup.progress)?;
                            Ok(Got::Browser(node, file.parent().map(Path::to_owned).unwrap_or_default()))
                        }
                        (None, None) => Err("The browser tool is missing.".into()),
                    })
                }
            };
            let _ = sender.send(News::Extra(extra, got));
            ctx.request_repaint();
        });
    }

    pub(super) fn got_extra(&mut self, extra: Extra, got: Result<Got, String>, ctx: &egui::Context) {
        self.extras.getting.remove(&extra);
        let failed = match got {
            Ok(Got::Model(folder)) => {
                self.programs.model = Some(folder);
                None
            }
            Ok(Got::Graphify(program)) => {
                self.programs.graphify = Some(program);
                None
            }
            Ok(Got::Browser(node, tool)) => {
                let browsers = &mut self.programs.browsers;
                (browsers.node, browsers.playwright) = (node.or(browsers.node.take()), Some(tool));
                None
            }
            Err(error) => Some(error),
        };
        // Nothing is said when the user has stopped it.
        if let Some(error) = failed.clone().filter(|error| !error.is_empty()) {
            self.extras.problems.insert(extra, error);
        }
        if extra == Extra::Browser {
            return self.got_browser_tool(failed);
        }
        if failed.is_none() {
            // Projects that waited for it are read again.
            let projects: HashSet<String> = self.tabs.iter().map(|t| t.chat.project.clone()).filter(|p| !p.is_empty()).collect();
            for project in projects {
                self.update_search(&project, ctx);
            }
        }
    }

    /// What the search in a project still lacks and Vriksh can get.
    pub(super) fn search_lacks(&self) -> Vec<Extra> {
        [Extra::Documents, Extra::Code].into_iter().filter(|extra| self.can_get(*extra).is_some() && !self.extras.busy(*extra)).collect()
    }

    pub(super) fn search_question(&self) -> String {
        let lacks = self.search_lacks();
        let size = |extra| lacks.contains(&extra).then(|| megabytes(self.can_get(extra).unwrap_or_default()));
        let mut parts = Vec::new();
        if let Some(size) = size(Extra::Documents) {
            parts.push(format!("For documents: a small model that finds passages by meaning ({size} MB from huggingface.co)."));
        }
        if let Some(size) = size(Extra::Code) {
            parts.push(format!("For code: Graphify, which knows what belongs together, with a Python of its own (about {size} MB from github.com and pypi.org)."));
        }
        format!("{}\n\nEverything goes into Vriksh's own folder and runs on this PC. Nothing of your project is sent out.", parts.join("\n\n"))
    }

    pub(super) fn browser_question(&self) -> String {
        let browsers = &self.programs.browsers;
        let mut needs = Vec::new();
        if let Some(node) = self.programs.extras.node.as_ref().filter(|_| browsers.node.is_none()) {
            needs.push(format!("Node.js, a free program that runs scripts ({} MB from nodejs.org)", megabytes(node.size)));
        }
        if browsers.playwright.is_none() {
            needs.push("Playwright, a free tool made by Microsoft (3.3 MB from registry.npmjs.org)".to_owned());
        }
        let place = if needs.len() > 1 { "Both go" } else { "It goes" };
        format!("The browser needs {}. {place} into Vriksh's own folder. The browser itself is the Edge or Chrome of this PC, with a profile of its own.", needs.join(", and "))
    }

    pub(super) fn extras_part(&mut self, ui: &mut Ui) {
        self.extra(ui, Extra::Documents, "Search in documents", "Agents find passages in PDFs and long texts of a project, by meaning and by word.",
            "It is the model potion-base-8M from minishlab, free with the MIT license, and comes from huggingface.co.");
        self.extra(ui, Extra::Code, "Code map", "Agents see which parts of the code belong together, without opening every file.",
            "It is Graphify, free with the Apache license, with a Python of its own. They come from github.com and pypi.org.");
        quiet(ui, "Both are used in projects where “Search in this project” is on. The three dots above a chat have that switch.");
        ui.add_space(8.);
        self.extra(ui, Extra::Browser, "Browser of the agents", "Agents open websites in the Edge or Chrome of this PC, with a profile of its own.",
            "It is Playwright from Microsoft and, if this PC does not have it, Node.js. Both are free, and come from registry.npmjs.org and nodejs.org.");
        let ready = whisper::engine(&self.voice.choice, self.programs.data.as_deref()).is_ok();
        group(ui, "Dictation", "Speak instead of typing. Your voice never leaves this PC.", |ui| {
            quiet(ui, if ready { "Ready." } else { "Not set up yet." });
            if ui.button("Open the page for it").clicked() {
                self.acts.push(Act::Settings(Section::Dictation));
            }
        });
    }

    fn extra(&mut self, ui: &mut Ui, extra: Extra, title: &str, about: &str, from: &str) {
        group(ui, title, about, |ui| {
            if let Some(Getting { setup, size }) = self.extras.getting.get(&extra) {
                let (loaded, all) = (setup.loaded().min(*size), (*size).max(1));
                look::bar(ui, loaded as f32 / all as f32, accent());
                let stopping = setup.progress.stop.load(Ordering::Relaxed);
                let words = if setup.progress.checking.load(Ordering::Relaxed) { "Setting it up. This can take a few minutes.".into() } else { format!("{} of {} MB", megabytes(loaded), megabytes(all)) };
                quiet(ui, if stopping { "Stopping".into() } else { words });
                if ui.add_enabled(!stopping, Button::new("Stop")).clicked() {
                    setup.progress.stop.store(true, Ordering::Relaxed);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                return;
            }
            if self.has_extra(extra) {
                return quiet(ui, "Ready.");
            }
            if let Some(why) = self.extras.problems.get(&extra) {
                ui.add(Label::new(RichText::new(why).color(amber())).wrap());
            }
            let Some(size) = self.can_get(extra) else { return quiet(ui, "It is not on this PC, and this copy of Vriksh does not know where to get it.") };
            let button = ui.add(look::primary(&format!("Get it ({} MB)", megabytes(size))));
            if hint(button, format!("Get the {}", name(extra))).clicked() {
                self.get_extra(extra);
            }
            quiet(ui, from);
        });
    }
}
