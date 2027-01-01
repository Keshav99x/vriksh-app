//! Checks what 0.19 to 0.30 brought with live agents, without a screen, beside a Vriksh that is open.
//!
//! live_check <empty folder> <look | send> [scene]
//!
//! `look` starts the agents and lists their models, and sends nothing. `send` sends a few very short prompts with the
//! lightest models, so it uses a little of the user's limits. The folder gets the made-up projects, the data of this check
//! and the pictures. It must not be in a Git folder, because what Git ignores has no undo.
//!
//! The real data folder, chats and stored keys are never used: `VRIKSH_DATA` is set to the given folder.

#[cfg(windows)]
fn main() {
    check::run();
}
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod check {
    use egui_kittest::{kittest::Queryable, Harness};
    use std::fs;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use vriksh_app::{app::VrikshApp, look, programs::Programs, tab::Tab};
    use vriksh_core::agent::{AgentKind, Ask};
    use vriksh_core::store::{Role, Store};

    /// Agent, model and effort. The lightest of each.
    const CLAUDE: Who = ("Claude Code", "Haiku 5.5", "");
    const CODEX: Who = ("Codex 1", "Luna", "low");
    type Who = (&'static str, &'static str, &'static str);

    struct Live {
        h: Harness<'static, Option<VrikshApp>>,
        name: &'static str,
        folder: PathBuf,
        project: PathBuf,
        failed: usize,
        start: Instant,
    }

    fn programs() -> Programs {
        // Nothing is asked from GitHub, and there is no browser: its parts lie in the real data folder.
        Programs { releases: None, browsers: Default::default(), browser_tool: None, tries: false, ..Programs::find() }
    }

    fn open(chats: PathBuf) -> Harness<'static, Option<VrikshApp>> {
        let mut ready = false;
        let mut h = Harness::builder().with_size([1180.0, 860.0]).with_pixels_per_point(1.25).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    let store = Store::open(&chats).unwrap();
                    store.add_first_five().unwrap();
                    if store.accounts.of(AgentKind::Grok).is_empty() {
                        store.add_account(AgentKind::Grok, false, None, true).unwrap();
                    }
                    VrikshApp::new(ui.ctx(), &chats, programs(), Default::default()).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    }

    impl Live {
        fn new(folder: &Path, name: &'static str) -> Self {
            let project = folder.join("projects").join(name);
            fs::create_dir_all(&project).unwrap();
            fs::write(project.join("roses.txt"), "red\nwhite\n").unwrap();
            fs::write(project.join("tulips.txt"), "yellow\n").unwrap();
            let mut l = Self { h: open(folder.join(format!("{name}.db"))), name, folder: folder.to_owned(), project, failed: 0, start: Instant::now() };
            let folder = l.project.clone();
            l.app().choose_folder(&folder);
            l.h.run_steps(4);
            l
        }
        fn app(&mut self) -> &mut VrikshApp {
            self.h.state_mut().as_mut().unwrap()
        }
        fn tab(&mut self) -> &mut Tab {
            let a = self.app();
            &mut a.tabs[a.active]
        }
        fn check(&mut self, what: &str, ok: bool) -> bool {
            println!("[{:5.1}s] {} {}: {what}", self.start.elapsed().as_secs_f32(), if ok { "PASS" } else { "FAIL" }, self.name);
            self.failed += usize::from(!ok);
            ok
        }
        fn note(&self, what: &str) {
            println!("         {}: {}", self.name, what.replace('\n', "\n             "));
        }
        fn wait(&mut self, seconds: u64, done: impl Fn(&VrikshApp) -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs(seconds);
            while Instant::now() < end {
                self.h.step();
                if done(self.h.state().as_ref().unwrap()) {
                    self.h.run_steps(4);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            false
        }
        fn click(&mut self, label: &str) -> bool {
            let there = self.h.query_all_by_label(label).last().map(|n| n.click()).is_some();
            if !there {
                self.check(&format!("the window has \"{label}\""), false);
            }
            self.h.run_steps(20);
            there
        }
        fn shot(&mut self, name: &str) {
            let file = self.folder.join("pictures").join(format!("{}-{name}.png", self.name));
            match self.h.render() {
                Ok(picture) => picture.save(file).unwrap(),
                Err(error) => println!("no picture of {name}: {error}"),
            }
        }
        fn picker(&mut self, picker: &str, choice: &str) {
            if picker == "Effort" {
                self.click("Model");
            }
            self.click(picker);
            if picker == "Agent" && choice.starts_with("Codex") && self.h.query_by_label("Codex").is_some() {
                self.click("Codex");
            }
            if picker == "Model" && self.h.query_by_label("Models").is_some() {
                self.click("Models");
            }
            if let Some(found) = self.h.query_all_by_label_contains(choice).last() {
                found.click();
            }
            self.h.run_steps(6);
            self.h.key_press(egui::Key::Escape);
            self.h.run_steps(6);
        }
        /// Chooses the agent and its light model. When that did not work, nothing may be sent.
        fn choose(&mut self, (agent, model, effort): Who) -> bool {
            if self.tab().agent_name() != agent {
                self.picker("Agent", agent);
            }
            let named = self.tab().agent_name();
            if !self.check(&format!("{agent} can be chosen (is {named})"), named == agent) {
                return false;
            }
            self.wait(60, |a| !a.tabs[a.active].models.is_empty() || a.tabs[a.active].problem.is_some());
            let names: Vec<String> = self.tab().models.iter().map(|m| m.name.clone()).collect();
            let trouble = self.tab().problem.clone().unwrap_or_default();
            if !self.check(&format!("{agent} lists its models {names:?} {trouble}"), !names.is_empty()) {
                return false;
            }
            if !model.is_empty() {
                self.picker("Model", model);
                let efforts = self.tab().model().map(|m| m.efforts.clone()).unwrap_or_default();
                self.note(&format!("efforts: {efforts:?}"));
                let effort = if effort.is_empty() && efforts.iter().any(|e| e == "low") { "low" } else { effort };
                if !effort.is_empty() {
                    self.picker("Effort", effort);
                }
                let used = self.tab().model().map(|m| m.name.clone()).unwrap_or_default();
                let set = self.tab().chat.effort.clone().unwrap_or_default();
                let light = efforts.is_empty() || set == "low";
                return self.check(&format!("the light model is used with low thinking ({used}, {set:?})"), used.contains(model) && light);
            }
            true
        }
        /// Chooses what the agent may do. Without it nothing may be sent.
        fn mode(&mut self, label: &str, id: &str) -> bool {
            self.picker("Approvals", label);
            let now = self.tab().chat.mode.clone();
            self.check(&format!("the mode is {label} ({now})"), now == id)
        }
        /// Types into the message box of the main chat, or into the one at the right.
        fn send(&mut self, beside: bool, text: &str) {
            let a = self.app();
            let main = a.tabs[a.active].chat.id;
            let tab = if beside { a.sides.get_mut(&main).expect("a side chat") } else { &mut a.tabs[a.active] };
            tab.draft = text.into();
            self.h.run_steps(3);
            let mut boxes: Vec<_> = self.h.get_all_by_role(egui::Role::MultilineTextInput).collect();
            boxes.sort_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
            boxes[usize::from(beside)].focus();
            self.h.run_steps(2);
            self.h.key_press(egui::Key::Enter);
            self.h.run_steps(4);
            if self.h.query_by_label("Send anyway").is_some() {
                self.click("Send anyway");
            }
        }
        /// Waits for the end of the reply. A question is allowed only when it is about `allowed`, and else refused.
        fn finish(&mut self, seconds: u64, allowed: &str) -> bool {
            let end = Instant::now() + Duration::from_secs(seconds);
            loop {
                let left = end.saturating_duration_since(Instant::now()).as_secs();
                if left == 0 || !self.wait(left, |a| !a.tabs[a.active].busy || !a.tabs[a.active].asks.is_empty()) {
                    return false;
                }
                let Some(asking) = self.tab().asks.first() else { return true };
                let words = match &asking.ask {
                    Ask::Permission { title, detail, .. } => format!("{title}: {detail}"),
                    Ask::Questions(_) => "a question with choices".to_owned(),
                };
                let good = !allowed.is_empty() && words.contains(allowed);
                self.note(&format!("asked: {words} -> {}", if good { "Allow" } else { "Deny" }));
                self.shot("approval");
                if !self.click(if good { "Allow" } else { "Deny" }) {
                    self.click("Stop");
                    return false;
                }
            }
        }
        fn reply(&mut self) -> String {
            self.tab().messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.visible().to_string()).unwrap_or_default()
        }
        fn settle(&mut self) {
            let read = self.app().snapshots.as_ref().is_some_and(|s| s.wait(Duration::from_secs(60)));
            if !read {
                self.check("the files are read for undo", false);
            }
            self.h.run_steps(20);
        }
        fn changed(&mut self) -> String {
            self.tab().messages.iter().rev().find_map(|m| m.files.as_ref()).map(|f| f.words()).unwrap_or_default()
        }
        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.project.join(name)).ok().map(|text| text.replace("\r\n", "\n").trim_end().to_owned())
        }
    }

    /// Long work with a to-do list, a side chat meanwhile, an approval, a name, notes, then undo and put back, then a switch.
    fn work(l: &mut Live) {
        if !l.choose(CLAUDE) {
            return;
        }
        if !l.mode("Edit freely", "acceptEdits") {
            return;
        }
        l.settle();
        l.send(false, "Keep a to-do list with your own tool for these 4 points and tick each one when it is done, one after the other. \
                       1: create oaks.txt with the word tall. 2: in roses.txt replace white by pink. 3: delete tulips.txt with one shell command. \
                       4: create ferns.txt with the word green. Decision for this project: flowers are always pink, never white. \
                       Then answer in one short line.");
        let list = l.wait(90, |a| a.tabs[0].plan.len() >= 3 || !a.tabs[0].busy);
        let points = l.tab().plan.len();
        l.check(&format!("the to-do list shows ({points} points)"), list && points >= 3);
        l.shot("to-do");
        if l.tab().busy && l.click("Open side chat") {
            let main = l.tab().chat.id;
            l.send(true, "In at most 15 words: which points are done?");
            let ok = l.wait(90, |a| a.sides.get(&main).is_some_and(|t| t.started() && !t.busy));
            let side = &l.app().sides[&main];
            let said = side.messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.visible().to_string()).unwrap_or_default();
            let model = side.model().map(|m| m.name.clone()).unwrap_or_default();
            l.check(&format!("the side chat answers with {model}: {said}"), ok && !said.is_empty());
            l.shot("side");
        } else {
            l.note("the work was over before the side chat could be asked");
        }
        let ok = l.finish(180, "tulips.txt");
        let reply = l.reply();
        l.check(&format!("the work ends: {reply}"), ok && !reply.is_empty());
        l.settle();
        let title = l.tab().chat.title.clone();
        l.check(&format!("the chat has a short name: {title}"), !title.is_empty() && !title.starts_with("Keep a to-do") && title.split_whitespace().count() <= 4);
        let page = l.read("project.md").unwrap_or_default();
        l.check("project.md holds the decision", page.to_lowercase().contains("pink"));
        l.note(&page);

        let words = l.changed();
        l.check(&format!("the changed files are listed: {words}"), words == "4 files changed");
        if l.click(&words) {
            l.click("roses.txt");
            let lines = l.h.query_by_label("+ pink").is_some();
            l.check("the lines that came and went are shown", lines);
            l.shot("files");
            l.click("Undo roses.txt");
            let one = l.read("roses.txt").as_deref() == Some("red\nwhite") && l.read("oaks.txt").is_some();
            l.check("undo of one file", one);
            l.click("Undo all");
            let all = l.read("tulips.txt").as_deref() == Some("yellow") && l.read("oaks.txt").is_none() && l.read("ferns.txt").is_none();
            l.check("undo of the whole reply, also of the deleted file", all);
            l.click("Put all back");
            let back = l.read("roses.txt").as_deref() == Some("red\npink") && l.read("tulips.txt").is_none() && l.read("ferns.txt").is_some();
            l.check("put back", back);
            l.click("Undo ferns.txt");
            let undone = l.read("ferns.txt").is_none();
            l.check("undo of one new file", undone);
        }

        // The next agent must know the decision and what was undone.
        if !l.choose(CODEX) {
            return;
        }
        if !l.mode("Read only", "read-only") {
            return;
        }
        let handover = l.h.query_by_label_contains("Hands over about").is_some();
        l.check("the size of the handover is shown", handover);
        l.shot("handover");
        l.send(false, "Use no tools. In one line: which colour must flowers have here, and which file did I take back?");
        let ok = l.finish(120, "");
        let reply = l.reply();
        let said = reply.to_lowercase();
        l.check(&format!("the next agent knows the decision and the undo: {reply}"), ok && said.contains("pink") && said.contains("ferns"));
        l.shot("switched");

        // Everything is there after a restart.
        let before = (l.app().tabs[0].messages.len(), title, l.app().tabs[0].chat.account.clone());
        l.h = open(l.folder.join(format!("{}.db", l.name)));
        let words = l.app().tabs[0].messages.iter().find_map(|m| m.files.as_ref()).map(|f| f.words()).unwrap_or_default();
        let after = (l.app().tabs[0].messages.len(), l.app().tabs[0].chat.title.clone(), l.app().tabs[0].chat.account.clone());
        l.check(&format!("all is there after a restart ({before:?}, {after:?}, {words})"), before == after && words.contains("undone"));
    }

    /// A rule that is added while a chat is open reaches it, and a helper knows it too.
    fn rules(l: &mut Live) {
        if !l.choose(CLAUDE) {
            return;
        }
        if !l.mode("Ask first", "default") {
            return;
        }
        l.send(false, "Use no tools. Reply only: ok");
        let ok = l.finish(90, "");
        l.check("the first message is answered", ok);
        let file = l.project.join("project.md");
        let page = fs::read_to_string(&file).unwrap_or_default();
        l.check("project.md was made", !page.is_empty());
        fs::write(&file, format!("{page}\n## My rules\n\n- The secret word of the garden is marmalade.\n")).unwrap();
        l.send(false, "Use no tools. What is the secret word of the garden? One word.");
        let ok = l.finish(90, "");
        let reply = l.reply();
        l.check(&format!("a new rule reaches the open chat: {reply}"), ok && reply.to_lowercase().contains("marmalade"));
        l.send(false, "Use the tool ask_another_agent once, with agent codex-1, model GPT-5.6-Luna, effort low and this task: Use no tools. \
                       What is the secret word of the garden? One word. Then reply with only the answer you got.");
        let ok = l.finish(150, "secret word");
        let helped = l.tab().messages.iter().any(|m| m.text.starts_with("Asked") && m.text.to_lowercase().contains("marmalade"));
        let reply = l.reply();
        l.check(&format!("a helper gets the rules too: {reply}"), ok && helped);
        l.shot("helper");
    }

    /// A reply that is stopped in the middle is handed over whole. Nothing is sent to the next agent.
    fn stopped(l: &mut Live) {
        if !l.choose(CLAUDE) {
            return;
        }
        if !l.mode("Plan", "plan") {
            return;
        }
        l.send(false, "Use no tools and make no plan. Write the numbers from one to eighty as words, one on each line.");
        l.wait(90, |a| !a.tabs[0].busy || a.tabs[0].messages.last().is_some_and(|m| m.role == Role::Agent && m.text.contains("twelve")));
        let busy = l.tab().busy;
        if busy {
            l.click("Stop");
        }
        let ok = l.wait(15, |a| !a.tabs[0].busy);
        l.check(&format!("Stop works in the middle of a reply (was busy: {busy})"), ok && busy);
        let handover = l.tab().handover().to_lowercase();
        l.check("the next agent would get what was written", handover.contains("five") && handover.contains("twelve"));
        l.shot("stopped");
    }

    /// Two chats of different agents change files in one folder at the same time.
    fn together(l: &mut Live) {
        if !l.choose(CLAUDE) {
            return;
        }
        if !l.mode("Edit freely", "acceptEdits") {
            return;
        }
        l.click("New tab");
        l.app().active = 1;
        l.h.run_steps(4);
        let folder = l.project.clone();
        l.app().choose_folder(&folder);
        if !l.choose(CODEX) {
            return;
        }
        if !l.mode("Edit freely", "ask") {
            return;
        }
        l.settle();
        l.app().active = 0;
        l.h.run_steps(4);
        l.send(false, "Only this: create oaks.txt with the word tall. Then reply: done");
        l.app().active = 1;
        l.h.run_steps(4);
        l.send(false, "Only this: create ferns.txt with the word green. Then reply: done");
        let second = l.finish(150, "ferns.txt");
        l.app().active = 0;
        l.h.run_steps(4);
        let first = l.finish(150, "oaks.txt");
        l.settle();
        let files = l.read("oaks.txt").is_some() && l.read("ferns.txt").is_some();
        l.check("both agents finish and both files are there", first && second && files);
        let words: Vec<String> = l.app().tabs.iter().map(|t| t.messages.iter().rev().find_map(|m| m.files.as_ref()).map(|f| f.words()).unwrap_or_default()).collect();
        l.check(&format!("both chats list changes {words:?}"), words.iter().all(|w| w.contains("changed")));
        l.shot("together");
    }

    /// No reply may show the notes that Vriksh keeps, however the agent wrote them.
    fn hidden(l: &mut Live, who: &str) {
        let shown = l.tab().messages.iter().any(|m| m.role == Role::Agent && (m.text.contains("vriksh-notes") || m.visible().contains("vriksh-notes")));
        l.check(&format!("{who}: no notes are shown in a reply"), !shown);
    }

    /// A message goes in while the agent writes files, and the notes of the agent are kept and not shown.
    fn steer(l: &mut Live) {
        for (who, label, mode, files) in [(CODEX, "Edit freely", "ask", ["a.txt", "b.txt", "c.txt", "d.txt"]), (CLAUDE, "Edit freely", "acceptEdits", ["oak.txt", "elm.txt", "fir.txt", "yew.txt"])] {
            if !l.choose(who) || !l.mode(label, mode) {
                return;
            }
            let [a, b, c, d] = files;
            l.send(false, &format!("Create the new files {a}, {b}, {c} and {d}, each with its own name in it. Use your file tool, one file at a time, and wait for each before \
                                    you begin the next. Then answer in one short line."));
            let project = l.project.clone();
            let there = move || files.iter().filter(|name| project.join(name).exists()).count();
            let first = there.clone();
            l.wait(90, move |a| !a.tabs[0].busy || first() > 0);
            let (at_once, before) = (there(), l.tab().messages.len());
            l.send(false, "Also write the word marigold in your last line.");
            let waits = l.h.query_by_label("Send now").is_some();
            l.check(&format!("{}: the message waits in line, with {at_once} of 4 files written", who.0), waits);
            if waits {
                l.click("Send now");
            }
            l.note(&format!("Send now was pressed with {} of 4 files written", there()));
            let ok = l.finish(180, ".txt");
            let (reply, more) = (l.reply(), l.tab().messages.iter().skip(before).filter(|m| m.role == Role::User).count());
            l.check(&format!("{} reads it while it works ({more} message more): {reply}", who.0), ok && more == 1 && reply.to_lowercase().contains("marigold"));
            l.check(&format!("{}: all 4 files are there", who.0), there() == 4);
            hidden(l, who.0);
            l.note(&format!("context.md:\n{}", l.read("context.md").unwrap_or_default()));
            l.shot(if who == CODEX { "now-codex" } else { "now-claude" });
            if who == CODEX {
                l.send(false, "Create plum.txt with the word plum. Then answer in one short line, and put your notes for Vriksh between <vriksh-notes> and </vriksh-notes> \
                               on lines of their own, with \"changes\": [\"Added the plum\"].");
                let ok = l.finish(120, "plum.txt");
                let reply = l.reply();
                l.check(&format!("Codex answers with a tag: {reply}"), ok);
                hidden(l, "Codex with a tag");
                let page = l.read("context.md").unwrap_or_default();
                l.check("the notes of the tag are kept", page.contains("Added the plum"));
                l.shot("tag");
            }
        }
    }

    /// OpenCode and Grok Build change one file, and it is undone.
    fn others(l: &mut Live) {
        for (agent, label, mode) in [("OpenCode", "Edit freely", "edits"), ("Grok Build", "Ask", "ask")] {
            let there = match agent {
                "OpenCode" => programs().opencode,
                _ => programs().grok,
            };
            if there.is_none() {
                l.note(&format!("{agent}: not found on this PC outside the real data folder, so it is left out"));
                continue;
            }
            fs::write(l.project.join("roses.txt"), "red\nwhite\n").unwrap();
            l.click("New tab");
            l.app().active = l.app().tabs.len() - 1;
            l.h.run_steps(4);
            let folder = l.project.clone();
            l.app().choose_folder(&folder);
            if !l.choose((agent, "", "")) {
                continue;
            }
            let model = l.tab().model_shown();
            l.note(&format!("{agent} uses {model}"));
            if !l.mode(label, mode) {
                continue;
            }
            l.settle();
            l.send(false, "Only this: in roses.txt replace the word white by pink. Then reply: done");
            let ok = l.finish(150, "roses.txt");
            l.settle();
            let changed = l.read("roses.txt").as_deref() == Some("red\npink");
            let (words, trouble) = (l.changed(), l.tab().problem.clone().unwrap_or_default());
            l.check(&format!("{agent} changes the file: {words} {trouble}"), ok && changed && words.contains("1 file changed"));
            if words.contains("changed") {
                l.click("Undo all");
                let undone = l.read("roses.txt").as_deref() == Some("red\nwhite");
                l.check(&format!("{agent}: undo"), undone);
            }
            l.shot(if agent == "OpenCode" { "opencode" } else { "grok" });
        }
    }

    /// Claude Code and Codex do one tiny job, each in its own copy. One message to each, and no more.
    fn job(l: &mut Live) {
        // A new chat takes the model that was chosen last for its agent.
        if !l.choose(CODEX) || !l.choose(CLAUDE) {
            return;
        }
        l.click("Add");
        l.click("Several agents on one job");
        l.wait(60, |a| a.tabs.len() == 2 && a.tabs.iter().all(|t| !t.models.is_empty() || t.problem.is_some()));
        let all: Vec<(String, String, String)> = l.app().tabs.iter().map(|t| (t.agent_name(), t.model().map(|m| m.name.clone()).unwrap_or_default(), t.mode().label.to_owned())).collect();
        let light = all.len() == 2 && all[0].0 == CLAUDE.0 && all[0].1.contains(CLAUDE.1) && all[1].0 == CODEX.0 && all[1].1.contains(CODEX.1);
        if !l.check(&format!("two agents with their light models stand side by side {all:?}"), light && all.iter().all(|a| a.2 == "Edit freely")) {
            return;
        }
        let task = "Do only this, with your file tool: in roses.txt replace the word white by pink. Then answer in one short line. Decision for this project: roses are pink.";
        l.app().tabs[0].draft = format!("{task} Also create claude.txt with the word hello, and in tulips.txt replace yellow by orange.");
        l.app().tabs[1].draft = format!("{task} Also create codex.txt with the word hello.");
        l.h.run_steps(4);
        l.shot("before");
        l.click("Start all");
        let (mut both, mut shot) = (false, false);
        let end = Instant::now() + Duration::from_secs(240);
        let ended = loop {
            l.wait(1, |_| false);
            let busy = l.app().tabs.iter().filter(|t| t.busy).count();
            both |= busy == 2;
            if busy == 2 && !shot {
                shot = true;
                l.shot("working");
            }
            if let Some(at) = l.app().tabs.iter().position(|t| !t.asks.is_empty()) {
                let words = match &l.app().tabs[at].asks[0].ask {
                    Ask::Permission { title, detail, .. } => format!("{title}: {detail}"),
                    Ask::Questions(_) => "a question with choices".to_owned(),
                };
                l.note(&format!("{} asked: {words} -> Deny", all[at].0));
                l.shot("asked");
                l.click("Deny");
            }
            if l.app().tabs.iter().all(|t| t.copy.is_some() && t.started() && !t.busy) {
                break true;
            }
            if Instant::now() > end || l.app().tabs.iter().any(|t| t.problem.is_some()) {
                break false;
            }
        };
        l.settle();
        l.shot("done");
        for at in 0..2 {
            let t = &l.app().tabs[at];
            let said: Vec<String> = t.messages.iter().filter(|m| m.role == Role::Agent).map(|m| m.visible().to_string()).collect();
            let words = format!("{}: {said:?}, problem {:?}, tokens {:?}, works in {}", t.agent_name(), t.problem, t.tokens.as_ref().map(|c| c.tokens.all()), t.place());
            l.note(&words);
        }
        if !l.check(&format!("both end their work (at the same time: {both})"), ended && both) {
            for at in 0..2 {
                l.app().active = at;
                l.h.run_steps(3);
                if l.tab().busy {
                    l.click("Stop");
                }
            }
            return;
        }
        let same = l.read("roses.txt").as_deref() == Some("red\nwhite") && l.read("tulips.txt").as_deref() == Some("yellow");
        let names: Vec<String> = fs::read_dir(&l.project).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
        l.check(&format!("the project is as it was {names:?}"), same && names.len() == 2);
        let places: Vec<PathBuf> = l.app().tabs.iter().map(|t| PathBuf::from(t.place())).collect();
        let has = |at: usize, name: &str| fs::read_to_string(places[at].join(name)).unwrap_or_default().to_lowercase();
        let own = has(0, "roses.txt").contains("pink") && has(1, "roses.txt").contains("pink") && has(0, "claude.txt").contains("hello") && has(1, "codex.txt").contains("hello") && has(0, "tulips.txt").contains("orange");
        l.check("each copy has the work of its agent", own && has(1, "claude.txt").is_empty() && has(0, "codex.txt").is_empty());

        // Meanwhile the user changes a file that Claude Code changed too.
        fs::write(l.project.join("tulips.txt"), "violet\n").unwrap();
        l.click("Compare");
        let conflict = l.wait(30, |_| true) && {
            let end = Instant::now() + Duration::from_secs(30);
            while l.h.query_by_label_contains("Your project has another version").is_none() && Instant::now() < end {
                l.wait(1, |_| false);
            }
            l.h.query_by_label_contains("Your project has another version").is_some()
        };
        l.check("the file that differs in the project is told", conflict);
        l.click("All from Codex 1");
        l.click("All from Claude Code");
        l.click("roses.txt");
        l.shot("compare");
        // Of the same file the last choice counts, and the conflict is not chosen.
        l.click("Take 3 files");
        l.wait(3, |_| false);
        let taken = l.read("roses.txt").as_deref() == Some("red\npink") && l.read("claude.txt").is_some() && l.read("codex.txt").is_some() && l.read("tulips.txt").as_deref() == Some("violet");
        l.check("the chosen files are in the project, and the other one is not touched", taken);
        l.shot("taken");
        let page = l.read("project.md").unwrap_or_default() + &l.read("context.md").unwrap_or_default();
        l.check("the memory of the project has the decision now", page.to_lowercase().contains("pink"));
        l.note(&page);
        l.click("Back to the agents");
        let mut trouble = Vec::new();
        for tab in 0..2 {
            let a = l.app();
            for at in 0..a.tabs[tab].messages.len() {
                if a.tabs[tab].messages[at].text.contains("in the project now") {
                    a.tabs[tab].turn_back(&a.store, at, None, true);
                    trouble.extend(a.tabs[tab].problem.clone());
                }
            }
        }
        l.h.run_steps(10);
        let back = l.read("roses.txt").as_deref() == Some("red\nwhite") && l.read("claude.txt").is_none() && l.read("codex.txt").is_none() && l.read("tulips.txt").as_deref() == Some("violet");
        l.check(&format!("undo makes the project what it was {trouble:?}"), back);
        l.shot("undone");
        l.click("End job");
        l.click("End job");
        l.wait(15, |_| places.iter().all(|p| !p.exists()));
        let left = l.app().tabs.len();
        l.check("the job ends, one chat stays and the copies are gone", left == 1 && places.iter().all(|p| !p.exists()));
        l.shot("ended");
    }

    /// Clicks a small button that shows only near its message.
    fn over(l: &mut Live, message: &str, label: &str) -> bool {
        let Some(at) = l.h.query_all_by_label(message).last().map(|n| n.rect().center()) else {
            return l.check(&format!("the window has \"{message}\""), false);
        };
        l.h.hover_at(at);
        l.h.run_steps(20);
        let all: Vec<_> = l.h.query_all_by_label(label).map(|n| n.rect().center()).collect();
        let Some(near) = all.into_iter().min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))) else {
            return l.check(&format!("the message has \"{label}\""), false);
        };
        l.h.hover_at(near);
        l.h.run_steps(2);
        for pressed in [true, false] {
            l.h.event(egui::Event::PointerButton { pos: near, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        }
        l.h.run_steps(20);
        true
    }

    /// What a real command says while it runs, how it ended, and what a helper does.
    fn seen(l: &mut Live) {
        for (who, label, mode, slow, fails) in [
            (CLAUDE, "Edit freely", "acceptEdits", "for i in 1 2 3 4 5 6 7 8; do echo marigold $i; sleep 1; done", "echo marigold wilted; exit 3"),
            (CODEX, "Edit freely", "ask", "1..8 | ForEach-Object { \"marigold $_\"; Start-Sleep 1 }", "echo 'marigold wilted'; exit 3"),
        ] {
            if !l.choose(who) || !l.mode(label, mode) {
                return;
            }
            let from = l.tab().messages.len();
            l.send(false, &format!("Run exactly this one command with your shell tool, in the foreground, and nothing else: {slow}\nThen reply only: done"));
            let end = Instant::now() + Duration::from_secs(120);
            let (mut live, mut opened) = (0, false);
            // The words of the command, seen before it has ended.
            loop {
                l.wait(1, move |a| !a.tabs[0].busy || !a.tabs[0].asks.is_empty());
                if let Some(Ask::Permission { title, detail, .. }) = l.tab().asks.first().map(|a| a.ask.clone()) {
                    let good = detail.contains("marigold");
                    l.note(&format!("asked: {title}: {detail} -> {good}"));
                    l.click(if good { "Allow" } else { "Deny" });
                }
                // The page may move just then, so it is looked at whether the click arrived.
                if !opened && l.h.query_by_label("Running commands").is_some() {
                    l.click("Running commands");
                    opened = l.tab().messages[from..].iter().any(|m| m.steps_open);
                }
                let busy = l.tab().busy;
                let now = l.tab().messages[from..].iter().map(|m| m.inside.said.text().matches("marigold").count()).max().unwrap_or(0);
                if busy && now > live && now < 8 {
                    if live == 0 {
                        l.shot(&format!("live-{}", if who == CODEX { "codex" } else { "claude" }));
                    }
                    live = now;
                }
                if !busy || Instant::now() > end {
                    break;
                }
            }
            if who == CODEX {
                l.check(&format!("Codex: the command is seen while it runs (last seen at {live} of 8 lines)"), live > 0);
            } else {
                l.note(&format!("Claude Code: {live} of 8 lines seen before the end. It tells them only at the end."));
            }
            let about = |l: &mut Live| {
                let steps: Vec<_> = l.tab().messages[from..].iter().filter(|m| m.role == Role::Tool).map(|m| (m.id, m.text.clone(), m.inside.said.text().to_owned())).collect();
                steps.into_iter().map(|(id, text, said)| (text, id.and_then(|id| l.app().store.output(id).ok().flatten()).unwrap_or(said))).collect::<Vec<_>>()
            };
            let all = about(l);
            l.check(&format!("{}: what it said is kept {all:?}", who.0), all.iter().any(|(_, said)| said.contains("marigold 8")));

            l.send(false, &format!("Run exactly this one command with your shell tool, and nothing else, also when it fails: {fails}\nThen reply only: done"));
            let ok = l.finish(120, "marigold");
            let failed = l.tab().messages.iter().rev().find(|m| m.role == Role::Tool).map(|m| m.id).flatten();
            let chat = l.tab().chat.id;
            let failed = failed.is_some_and(|id| l.app().store.failed_steps(chat).unwrap().contains(&id));
            let all = about(l);
            l.check(&format!("{}: a command that fails is shown as failed ({failed}), with what it said {:?}", who.0, all.last()), ok && failed && all.last().is_some_and(|(text, said)| (text.contains("wilted\n") || text.ends_with("wilted") || said.contains("wilted")) && !text.contains('\u{1b}')));
            l.shot(if who == CODEX { "ended-codex" } else { "ended-claude" });

            let before = l.tab().messages.len();
            l.send(false, "Start exactly one helper (a subagent, with your own tool for that, not ask_another_agent) with this task: \"Read roses.txt and tulips.txt in this folder and answer with their words.\" \
                           Wait for it, then reply with its answer in one line. If you have no such tool, reply only: no helpers");
            let ok = l.finish(180, "roses.txt");
            let reply = l.reply();
            let helpers: Vec<String> = l.tab().messages[before..].iter().filter(|m| !m.inside.did.is_empty()).map(|m| format!("{} => {:?}", m.text, m.inside.did.iter().map(|d| (d.title.clone(), d.about.clone(), d.failed, d.running)).collect::<Vec<_>>())).collect();
            if reply.to_lowercase().contains("no helpers") {
                l.note(&format!("{} has no helpers", who.0));
            } else {
                l.check(&format!("{}: the helper is followed ({reply}): {helpers:#?}", who.0), ok && !helpers.is_empty());
                let steps: Vec<String> = l.tab().messages[before..].iter().map(|m| format!("{:?}: {}", m.role, m.text)).collect();
                l.note(&steps.join("\n"));
                let title = l.h.query_all_by_label_contains("helper").last().map(|n| n.rect().center());
                l.note(&format!("a row about a helper: {title:?}"));
                let words = helpers.join(" ");
                l.check(&format!("{}: its answer has only its own words", who.0), !["agentId", "<usage>", "hand-back"].iter().any(|odd| words.contains(odd)));
                let section = l.h.query_all_by_label_contains("Started").chain(l.h.query_all_by_label_contains("Used ")).last().map(|n| n.rect().center());
                l.note(&format!("the section: {section:?}"));
                for m in l.tab().messages[before..].iter_mut() {
                    (m.steps_open, m.open, m.drawn) = (true, true, None);
                }
                l.h.run_steps(30);
                l.shot(if who == CODEX { "helper-codex" } else { "helper-claude" });
            }
        }
    }

    /// Going back with the files, the kept chat with the agent's own conversation, a branch for the other agent, going on
    /// after a limit, and the unread mark.
    fn back(l: &mut Live) {
        for (who, other, label, mode) in [(CLAUDE, CODEX, "Edit freely", "acceptEdits"), (CODEX, CLAUDE, "Edit freely", "ask")] {
            l.click("New tab");
            let folder = l.project.clone();
            l.app().choose_folder(&folder);
            fs::write(folder.join("roses.txt"), "red\nwhite\n").unwrap();
            if !l.choose(who) || !l.mode(label, mode) {
                return;
            }
            l.settle();
            let first = "In roses.txt replace white by pink, with your file tool. My code word is marmalade. Then reply only: done";
            let second = "In roses.txt replace pink by blue, with your file tool. My code word is quince now. Then reply only: done";
            for (text, colour) in [(first, "pink"), (second, "blue")] {
                l.send(false, text);
                let ok = l.finish(150, "roses.txt");
                l.settle();
                let now = l.read("roses.txt");
                if !l.check(&format!("{}: the file is {colour} ({now:?})", who.0), ok && now.as_deref() == Some(&format!("red\n{colour}"))) {
                    return;
                }
            }
            let before = l.read("project.md").unwrap_or_default() + &l.read("context.md").unwrap_or_default();
            if !over(l, second, "Go back to here") {
                return;
            }
            l.shot(&format!("go-back-{}", if who == CODEX { "codex" } else { "claude" }));
            l.click("Chat and files");
            let (now, draft, problem) = (l.read("roses.txt"), l.tab().draft.clone(), l.tab().problem.clone());
            l.check(&format!("{}: going back takes the file along ({now:?}, {problem:?})", who.0), now.as_deref() == Some("red\npink") && draft == second);
            let after = l.read("project.md").unwrap_or_default() + &l.read("context.md").unwrap_or_default();
            let told: Vec<&str> = after.lines().filter(|line| line.starts_with("- ") && line.to_lowercase().contains("blue") && !line.contains(" \u{b7} ")).collect();
            let named = l.tab().messages.iter().any(|m| m.role == Role::Agent && m.text.trim_start().starts_with('<'));
            l.check(&format!("{}: the memory says nothing of the change that is gone {told:?}", who.0), told.is_empty());
            l.check(&format!("{}: no name of the chat stands in a reply", who.0), !named);
            l.note(&format!("memory before:\n{before}\nmemory after:\n{after}"));
            l.tab().draft.clear();
            let question = "Use no tools. Which code word did I tell you last, and which colour is the second line of roses.txt? Two words only.";
            l.send(false, question);
            let ok = l.finish(120, "");
            let reply = l.reply().to_lowercase();
            l.check(&format!("{}: it knows only what was before: {reply}", who.0), ok && reply.contains("marmalade") && reply.contains("pink") && !reply.contains("quince"));

            // The later part goes on with the conversation that the agent had.
            let main = l.app().active;
            let later = l.app().store.chats().unwrap().into_iter().filter(|c| c.title.ends_with("(before going back)")).max_by_key(|c| c.id).unwrap();
            let conversation = later.conversation.clone();
            if l.h.query_by_label(&later.title).is_none() {
                l.click("Put away");
            }
            // There may be one of the other agent with the same name.
            for nth in 0..l.h.query_all_by_label(&later.title).count() {
                if l.tab().chat.id != later.id {
                    if let Some(row) = l.h.query_all_by_label(&later.title).nth(nth) { row.click(); }
                    l.h.run_steps(20);
                }
            }
            let there = l.tab().chat.id == later.id;
            l.check(&format!("{}: the later part is under Put away, with its conversation {conversation:?}", who.0), there && conversation.is_some());
            if there {
                l.send(false, "Use no tools. Which code word did I tell you last? One word only.");
                let ok = l.finish(120, "");
                let reply = l.reply().to_lowercase();
                let same = l.tab().chat.conversation == conversation;
                l.check(&format!("{}: the later part still knows it (same conversation: {same}): {reply}", who.0), ok && same && reply.contains("quince"));
            }

            // A branch after the first reply, for the other agent.
            l.app().active = main;
            l.h.run_steps(5);
            let tab = &l.h.state().as_ref().unwrap().tabs[main];
            let at = tab.messages.iter().position(|m| m.role == Role::Agent && !m.visible().trim().is_empty()).unwrap();
            let buttons: Vec<_> = l.h.query_all_by_label("Branch from here").collect();
            // The first reply is at the top.
            if let Some(first) = buttons.into_iter().min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())) { first.click_accesskit(); }
            let _ = at;
            l.h.run_steps(10);
            let title = l.tab().chat.title.clone();
            l.check(&format!("{}: the branch is open: {title}", who.0), title.ends_with("(branch)"));
            if l.choose(other) {
                l.send(false, "Use no tools. Which code word did I tell you last? One word only.");
                let ok = l.finish(120, "");
                let reply = l.reply().to_lowercase();
                l.check(&format!("{} goes on in the branch: {reply}", other.0), ok && reply.contains("marmalade"));
                l.shot(&format!("branch-{}", if who == CODEX { "codex" } else { "claude" }));
            }

            // As after a limit: the reply is cut off, and the time has come.
            l.app().active = main;
            l.h.run_steps(5);
            l.send(false, "Use no tools. Write the numbers from one to forty as words, one on each line.");
            l.wait(90, |a| { let t = &a.tabs[a.active]; !t.busy || t.messages.last().is_some_and(|m| m.role == Role::Agent && m.text.contains("twelve")) });
            let cut = l.tab().busy && l.click("Stop");
            l.wait(20, |a| !a.tabs[a.active].busy);
            let count = l.tab().messages.iter().filter(|m| m.is_request()).count();
            let a = l.app();
            let now = vriksh_app::tab::now_seconds();
            a.tabs[main].plan_go_on(&a.store, Some(now - 61));
            // Meanwhile the user is elsewhere.
            l.click("New tab");
            let gone_on = l.wait(120, move |a| a.tabs[main].messages.iter().filter(|m| m.is_request()).count() == count + 1 && !a.tabs[main].busy);
            let said = l.app().tabs[main].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.visible().to_lowercase()).unwrap_or_default();
            l.check(&format!("{}: it goes on by itself (was cut off: {cut}), the end: {:?}", who.0, said.lines().rev().take(2).collect::<Vec<_>>()), gone_on && said.contains("forty"));
            let id = l.app().tabs[main].chat.id;
            let unread = l.app().store.marked(vriksh_core::forks::Mark::Unread).unwrap().contains(&id);
            l.check(&format!("{}: the chat is marked as unread", who.0), unread);
            l.shot(&format!("unread-{}", if who == CODEX { "codex" } else { "claude" }));
        }
    }

    /// What a restart of the agent costs. Two chats for each agent get the same kind of messages with the same pauses: in one
    /// the agent stays, in the other it is ended after each reply. `VRIKSH_PAUSES` has the minutes, such as "0,3,65".
    fn pause(l: &mut Live) {
        let pauses: Vec<u64> = std::env::var("VRIKSH_PAUSES").unwrap_or("0,0".into()).split(',').map(|m| m.trim().parse().unwrap()).collect();
        let mut chats = Vec::new();
        for who in [CLAUDE, CODEX] {
            for ends in [false, true] {
                if !chats.is_empty() {
                    l.click("New tab");
                    let folder = l.project.clone();
                    l.app().choose_folder(&folder);
                    l.h.run_steps(4);
                }
                if l.choose(who) {
                    chats.push((l.app().active, who.0, ends));
                }
            }
        }
        // No two chats may begin alike, or one would warm the copy of the other.
        let long = |chat: usize| (0..700).map(|n| format!("Row {n} of list {chat}: box {} holds {} stones.", (n * 7919 + chat * 104_729) % 100_003, (n * 31 + chat * 17) % 97)).collect::<Vec<_>>().join("\n");
        let turn = |l: &mut Live, (at, name, ends): (usize, &str, bool), text: &str, after: &str| {
            l.app().active = at;
            l.h.run_steps(5);
            let id = l.tab().chat.id;
            let before = l.app().store.tokens(id).unwrap().map(|c| c.tokens).unwrap_or_default();
            let said = l.tab().messages.len();
            let start = Instant::now();
            l.send(false, text);
            l.wait(180, move |a| { let t = &a.tabs[at]; !t.busy || t.messages[said.min(t.messages.len())..].iter().any(|m| m.role == Role::Agent && !m.text.is_empty()) });
            let first = start.elapsed().as_secs_f32();
            let ok = l.finish(180, "");
            // The count may come a moment later.
            l.wait(3, |_| false);
            let now = l.app().store.tokens(id).unwrap().map(|c| c.tokens).unwrap_or_default();
            let (fresh, again, written) = (now.fresh - before.fresh, now.again - before.again, now.written - before.written);
            let reply = l.reply();
            l.check(&format!("COST {name}, {}, {after}: fresh {fresh}, from the cache {again} ({}%), written {written}, first word after {first:.1} s, reply {reply:?}",
                if ends { "ended after each reply" } else { "stays" }, again * 100 / (fresh + again).max(1)), ok && fresh + again > 0);
        };
        let end = |l: &mut Live, at: usize| { l.app().tabs[at].disconnect(); l.h.run_steps(3); };
        for &(at, name, ends) in &chats {
            turn(l, (at, name, ends), &format!("Use no tools. Keep this list in mind.\n{}\nNow answer only with the word ready.", long(at)), "first message");
        }
        l.wait(2, |_| false);
        println!("{}", processes());
        chats.iter().filter(|c| c.2).for_each(|c| end(l, c.0));
        l.wait(3, |_| false);
        println!("after two were ended:\n{}", processes());
        for (n, minutes) in pauses.iter().enumerate() {
            std::thread::sleep(Duration::from_secs(minutes * 60));
            for &(at, name, ends) in &chats {
                turn(l, (at, name, ends), &format!("Use no tools. How many stones are in row {}? Only the number.", n * 13 + 5), &format!("after {minutes} min"));
                if ends { end(l, at); }
            }
        }
    }

    /// Whether real agents rest when nobody uses them, stay while something runs, and shorten a chat.
    fn light(l: &mut Live) {
        let rests = |l: &mut Live| {
            l.tab().look_again();
            l.app().rests_after = Duration::ZERO;
            l.wait(3, |a| !a.tabs[a.active].connected());
            l.app().rests_after = Duration::from_secs(3600);
            !l.tab().connected()
        };
        for who in [CLAUDE, CODEX] {
            if !l.choose(who) {
                continue;
            }
            l.send(false, "Keep in mind: the colour is teal. Then run the command `echo hello` in the terminal and answer only with what it printed.");
            l.finish(180, "echo");
            l.wait(5, |_| false);
            let has = l.tab().still_has();
            let done = rests(l);
            l.check(&format!("{} rests when nobody uses it (keeps something, programs that run: {has:?})", who.0), done);
            l.send(false, "Use no tools. Which colour? One word.");
            l.finish(180, "");
            let reply = l.reply();
            l.check(&format!("{} still knows the chat: {reply:?}", who.0), reply.to_lowercase().contains("teal"));
            // Codex has no background as such, but a command that it no longer waits for goes on.
            l.send(false, if who.0 == CLAUDE.0 { "Start the command `ping -n 40 127.0.0.1` in the background, so that it goes on after your turn. Do not wait for it. Answer only: started." }
                else { "Run exactly the command `Start-Sleep 40` directly with your shell tool. Wait only one second for it (yield time 1000 ms), leave it running, do not stop it, and end your turn. Answer only: started." });
            l.finish(180, if who.0 == CLAUDE.0 { "ping" } else { "Start-Sleep" });
            let running = processes();
            println!("{running}");
            let goes_on = l.tab().still_has();
            l.check(&format!("{}: the command goes on after the turn", who.0), running.to_lowercase().contains("ping x") || goes_on.1.is_some_and(|n| n > 0));
            let has = l.tab().still_has();
            let done = rests(l);
            l.check(&format!("{} stays while a command goes on (keeps something, programs that run: {has:?})", who.0), !done);
            l.wait(60, |_| false);
            l.finish(120, "");
            let has = l.tab().still_has();
            let done = rests(l);
            l.check(&format!("{} rests when that is done (keeps something, programs that run: {has:?})", who.0), done);
            if who.0 == CLAUDE.0 {
                l.send(false, "Use no tools. Say hi.");
                l.finish(180, "");
                l.app().shortens_from = Some(1_000);
                l.app().shortens_when = Some(Duration::ZERO..Duration::from_secs(600));
                let there = |a: &VrikshApp| a.tabs[a.active].messages.iter().any(|m| m.text.contains("quiet for almost an hour"));
                l.wait(180, there);
                l.app().shortens_from = None;
                let note = l.tab().messages.iter().find(|m| m.text.contains("quiet for almost an hour")).map(|m| m.text.clone());
                l.check(&format!("shortened: {note:?}"), note.is_some());
                l.send(false, "Use no tools. Which colour? One word.");
                l.finish(180, "");
                let reply = l.reply();
                l.check(&format!("it still knows the chat: {reply:?}"), reply.to_lowercase().contains("teal"));
                let saved = l.tab().messages.iter().find(|m| m.text.contains("Because this chat was shortened")).map(|m| m.text.clone());
                l.check(&format!("and says what that saved: {saved:?}"), saved.is_some());
            }
            l.click("New tab");
            let folder = l.project.clone();
            l.app().choose_folder(&folder);
            l.h.run_steps(4);
        }
    }

    /// A job of two steps whose goal check fails first, so the agent has to fix its file in a third turn.
    fn goal(l: &mut Live) {
        if !l.choose(CLAUDE) || !l.mode("Edit freely", "acceptEdits") {
            return;
        }
        l.tab().draft = "Create oaks.txt with the word tall. Then reply: done\n\
                         Create ferns.txt with only the word blue. If a check failed, write the word that the check wants instead. Run no commands. Then reply: done".into();
        l.h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::K);
        l.h.run_steps(5);
        l.h.event(egui::Event::Text("Scheduled jobs".into()));
        l.h.run_steps(6);
        l.click("Scheduled jobs");
        l.click("New job");
        let check = l.h.get_by_role_and_label(egui::Role::TextInput, "Goal check command");
        check.focus();
        check.type_text("if ((Get-Content ferns.txt -Raw).Trim() -ne 'green') { exit 7 }");
        l.h.run_steps(5);
        l.click("Run this command in the project with my Windows permissions.");
        l.shot("form");
        l.click("Start job");
        let end = Instant::now() + Duration::from_secs(120);
        while l.h.query_by_label("Stop job").is_some() && l.h.query_by_label("Waiting for your approval or answer.").is_none() && Instant::now() < end {
            l.h.step();
            std::thread::sleep(Duration::from_millis(40));
        }
        let passed = l.h.query_by_label("The check passed.").is_some();
        l.check("the job ends with a passed check", passed);
        l.shot("end");
        l.click("Open job chat");
        let sent: Vec<String> = l.tab().messages.iter().filter(|m| m.role == Role::User).map(|m| m.text.clone()).collect();
        l.note(&sent.join("\n---\n"));
        l.check("the last step was sent again after the failed check", sent.len() == 3 && sent[2].contains("code 7"));
        let model = l.tab().model().map(|m| m.name.clone()).unwrap_or_default();
        l.check(&format!("the job kept the light model ({model})"), model.contains(CLAUDE.1));
        let (oaks, ferns) = (l.read("oaks.txt"), l.read("ferns.txt"));
        l.check(&format!("both files are right ({oaks:?}, {ferns:?})"), oaks.as_deref() == Some("tall") && ferns.as_deref() == Some("green"));
        l.shot("chat");
    }

    /// The programs that this check has started, with the memory that only they use.
    fn processes() -> String {
        let script = format!("$all = Get-CimInstance Win32_Process; $mine = @({0}); do {{ $n = $mine.Count; $mine += $all | Where-Object {{ $mine -contains $_.ParentProcessId -and $mine -notcontains $_.ProcessId }} | ForEach-Object ProcessId }} while ($mine.Count -gt $n); \
            $p = Get-Process -Id $mine -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -notmatch 'powershell|conhost' }}; $p | Group-Object Name | ForEach-Object {{ '{{0}} x{{1}}: {{2:n0}} MB private, {{3:n0}} MB in use' -f $_.Name, $_.Count, (($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB), (($_.Group | Measure-Object WorkingSet64 -Sum).Sum / 1MB) }}", std::process::id());
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)).unwrap_or_else(|e| e.to_string())
    }

    /// Starts each agent and lists its models. Sends nothing.
    fn look(l: &mut Live) {
        for who in [CLAUDE, CODEX, ("OpenCode", "", ""), ("Grok Build", "", "")] {
            l.choose(who);
            let account = l.tab().account.clone().map(|(signed_in, _)| signed_in);
            l.note(&format!("{} signed in: {account:?}, sandbox: {:?}", who.0, l.h.state().as_ref().unwrap().codex_sandbox));
        }
        l.shot("start");
        l.click("Settings");
        l.shot("settings");
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (Some(folder), Some(mode)) = (args.first().map(PathBuf::from), args.get(1)) else { panic!("live_check <empty folder> <look | send> [scene]") };
        assert!(["look", "send"].contains(&mode.as_str()), "look or send");
        assert!(folder.is_absolute() && !folder.ancestors().any(|f| f.join(".git").exists()), "a full path outside of any Git folder");
        fs::create_dir_all(folder.join("pictures")).unwrap();
        // The connection of a Claude Code that runs this must not be used by the agents.
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy().to_uppercase();
            if name.starts_with("CLAUDE") || name.starts_with("ANTHROPIC") {
                std::env::remove_var(&key);
            }
        }
        std::env::set_var("VRIKSH_DATA", folder.join("data"));
        fs::create_dir_all(folder.join("data")).unwrap();
        assert_eq!(vriksh_app::programs::data_folder(), folder.join("data"));

        type Scene = (&'static str, fn(&mut Live));
        let scenes: &[Scene] = if mode == "look" { &[("look", look)] } else { &[("work", work), ("rules", rules), ("stopped", stopped), ("together", together), ("others", others), ("steer", steer), ("job", job), ("seen", seen), ("back", back), ("pause", pause), ("light", light), ("goal", goal)] };
        let mut failed = 0;
        for (name, scene) in scenes.iter().filter(|(name, _)| args.get(2).map_or(!["pause", "light"].contains(name), |only| only == name)) {
            let mut l = Live::new(&folder, name);
            // One scene that breaks does not keep the others from running, and its agents end with it.
            let broke = catch_unwind(AssertUnwindSafe(|| scene(&mut l))).is_err();
            if broke {
                l.check("the scene ran to its end", false);
            }
            failed += l.failed;
        }
        println!("{failed} failed");
    }
}
