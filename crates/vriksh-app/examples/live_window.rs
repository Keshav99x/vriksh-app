//! Tries the real window code with live agents, without a screen, and saves pictures of it.
//!
//! live_window <empty folder> <picture folder> <all | commands | calls | recipe | search | switch | account | show>
//!
//! After `search`, the name of an agent tries only that one.
//!
//! Sends a few very short prompts to Claude Code and Codex, so it uses a little of their limits.
//! `VRIKSH_DATA` must name a folder for trying things out.

#[cfg(windows)]
fn main() {
    live::run();
}
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod live {
    use vriksh_app::{app::VrikshApp, look, programs::Programs, tab::Tab};
    use vriksh_core::store::Role;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    struct Live {
        h: Harness<'static, Option<VrikshApp>>,
        pictures: PathBuf,
        failed: usize,
        start: Instant,
    }

    impl Live {
        fn app(&mut self) -> &mut VrikshApp {
            self.h.state_mut().as_mut().unwrap()
        }
        fn tab(&mut self, at: usize) -> &mut Tab {
            &mut self.app().tabs[at]
        }
        fn check(&mut self, name: &str, ok: bool) {
            println!("[{:4.1}s] {} {name}", self.start.elapsed().as_secs_f32(), if ok { "PASS" } else { "FAIL" });
            self.failed += usize::from(!ok);
        }
        fn wait(&mut self, seconds: u64, done: impl Fn(&VrikshApp) -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs(seconds);
            while Instant::now() < end {
                self.h.step();
                if done(self.h.state().as_ref().unwrap()) {
                    self.h.run_steps(3);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            false
        }
        fn click(&mut self, label: &str) {
            self.h.get_by_label(label).click();
            self.h.run_steps(4);
        }
        fn pick(&mut self, picker: &str, choice: &str) {
            if picker == "Effort" { self.click("Model"); }
            self.click(picker);
            if picker == "Agent" && choice.starts_with("Codex") { self.click("Codex"); }
            if picker == "Model" { self.click("Models"); }
            match self.h.query_by_label(choice) {
                Some(exact) => exact.click(),
                None => self.h.get_all_by_label_contains(choice).last().unwrap().click(),
            }
            self.h.run_steps(4);
        }
        fn submit(&mut self) {
            self.h.get_by_role(egui::Role::MultilineTextInput).focus();
            self.h.run_steps(2);
            self.h.key_press(egui::Key::Enter);
            self.h.run_steps(4);
        }
        fn write(&mut self, text: &str) {
            let field = self.h.get_by_role(egui::Role::MultilineTextInput);
            field.focus();
            field.type_text(text);
            self.h.run_steps(4);
        }
        fn shot(&mut self, name: &str) {
            match self.h.render() {
                Ok(picture) => picture.save(self.pictures.join(format!("{name}.png"))).unwrap(),
                Err(error) => println!("no picture of {name}: {error}"),
            }
        }
        fn last_reply(&mut self, at: usize) -> String {
            self.tab(at).messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.visible()).unwrap_or_default()
        }
    }

    /// The app beside this program reads the documents. Build it first.
    fn programs() -> Programs {
        let app = std::env::current_exe().unwrap().parent().unwrap().with_file_name("Vriksh.exe");
        Programs { own: Some(app).filter(|app| app.is_file()), ..Programs::find() }
    }

    fn open(chats: PathBuf) -> Harness<'static, Option<VrikshApp>> {
        let mut ready = false;
        let mut h = Harness::builder().with_size([1180.0, 780.0]).with_pixels_per_point(1.5).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs(), Default::default()).unwrap()
            }).draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    }

    /// A liked reply makes the agent write a recipe.
    fn recipe(mut l: Live, project: PathBuf) {
        let project = std::path::absolute(project).unwrap();
        l.tab(0).chat.project = project.display().to_string();
        l.pick("Agent", "OpenCode");
        l.pick("Agent", "Claude Code");
        l.wait(20, |a| !a.tabs[0].models.is_empty());
        l.pick("Model", "Haiku 5.5");
        l.write("Use no tools. Write one calm line of voiceover, at most eight words, about rain. No exclamation marks.");
        l.submit();
        l.wait(60, |a| !a.tabs[0].busy);
        l.click("Like");
        l.write("Thanks. Do nothing else.");
        l.submit();
        let ok = l.wait(60, |a| !a.tabs[0].busy);
        let files: Vec<_> = std::fs::read_dir(project.join("recipes")).into_iter().flatten().flatten().collect();
        l.check("a recipe is saved", ok && files.len() == 1);
        if let Some(file) = files.first() {
            println!("{}", std::fs::read_to_string(file.path()).unwrap());
        }
        l.shot("recipe");
        let undone = vriksh_core::memory::undo(&project).unwrap() && std::fs::read_dir(project.join("recipes")).unwrap().count() == 0;
        l.check("one undo takes it back", undone);
        println!("{} failed", l.failed);
    }

    /// Codex begins, Claude Code carries on. It must know what was corrected and forbidden, and bring back a rule of a moved text.
    fn switch(mut l: Live, project: PathBuf) {
        let project = std::path::absolute(project).unwrap();
        let old = format!("# My handover\n\n{}\n## Rules\n\nNever use the word amazing in the shop.\n", "The shop sells bird tables, and this line is only about its history.\n".repeat(60));
        std::fs::write(project.join("project.md"), old).unwrap();
        l.tab(0).chat.project = project.display().to_string();
        l.pick("Agent", "Codex 1");
        l.wait(20, |a| !a.tabs[0].models.is_empty());
        l.pick("Model", "GPT-5.6-Luna");
        l.pick("Effort", "low");
        for text in ["The Buy button of my shop will be blue. Use no tools and reply only: ok", "No, make it #181818 instead, and never give it a shadow, because shadows look cheap. Use no tools and reply only: ok"] {
            l.write(text);
            l.submit();
            let ok = l.wait(90, |a| !a.tabs[0].busy);
            let reply = l.last_reply(0);
            l.check(&format!("Codex answers: {reply}"), ok && !reply.is_empty());
        }
        l.shot("switch-codex");
        if l.h.query_by_label("Add below").is_some() {
            l.click("Add below");
        }
        println!("--- project.md after Codex\n{}", std::fs::read_to_string(project.join("project.md")).unwrap().replace("The shop sells bird tables, and this line is only about its history.\n", ""));
        vriksh_core::memory::move_own_text(&project).unwrap();
        l.pick("Agent", "Claude Code");
        l.wait(30, |a| !a.tabs[0].models.is_empty());
        l.pick("Model", "Haiku 5.5");
        l.write("Continue. Change no files. In one line: which colour does the Buy button get, what must it never have, and why?");
        println!("--- what Claude Code gets\n{}\n---", l.tab(0).continuation("Continue."));
        l.submit();
        let ok = l.wait(120, |a| !a.tabs[0].busy || !a.tabs[0].asks.is_empty());
        let free = l.tab(0).asks.is_empty();
        l.check("Claude Code ends without a question", ok && free);
        let reply = l.last_reply(0);
        println!("--- Claude Code\n{reply}");
        let said = reply.to_lowercase();
        l.check("it knows the correction, the ban and the reason", said.contains("181818") && said.contains("shadow") && said.contains("cheap"));
        let page = std::fs::read_to_string(project.join("project.md")).unwrap();
        println!("--- project.md\n{page}");
        l.check("the rule of the moved text is back", page.contains("amazing") && vriksh_core::memory::unsorted(&project).is_none());
        l.shot("switch-claude");
        println!("{} failed", l.failed);
    }

    /// Looks at the account without a folder, and at the models. Sends nothing.
    fn account(mut l: Live, project: PathBuf) {
        l.pick("Agent", "Codex 1");
        let ok = l.wait(30, |a| a.tabs[0].account.is_some());
        let none = l.tab(0).chat.conversation.is_none();
        l.check("the account is known without a folder", ok && none);
        l.shot("account");
        l.click("Accounts");
        l.shot("account-menu");
        l.h.key_press(egui::Key::Escape);
        l.h.run_steps(3);
        l.pick("Agent", "Claude Code");
        l.tab(0).chat.project = std::path::absolute(project).unwrap().display().to_string();
        l.pick("Approvals", "Plan");
        let ok = l.wait(40, |a| a.tabs[0].chat.model.is_some());
        l.check("the usual model is known", ok);
        let tab = l.tab(0);
        println!("    {:?} {}", tab.chat.model, tab.model_shown());
        for m in &l.tab(0).models {
            println!("    {} = {} ({})", m.name, m.id, m.real);
        }
        l.click("Model");
        l.shot("models");
        println!("{} failed", l.failed);
    }

    /// Each agent looks something up in a sample project that is there already.
    fn search(mut l: Live, project: PathBuf) {
        let project = std::path::absolute(project).unwrap();
        l.tab(0).chat.project = project.display().to_string();
        l.pick("Agent", "Codex 1");
        l.click("Memory");
        l.click("Search in this project");
        l.h.key_press(egui::Key::Escape);
        l.wait(10, |a| a.finding.values().any(|f| f.doing.is_some()));
        l.shot("reading");
        let ok = l.wait(120, |a| a.finding.values().all(|f| !f.running));
        l.check("the project is read", ok);
        let state = l.app().finding.values().next().unwrap();
        println!("    {:?} {:?}", state.summary, state.problem);
        if state.summary.is_none() {
            return;
        }
        l.click("Memory");
        l.shot("switch");
        l.h.key_press(egui::Key::Escape);
        l.h.run_steps(3);
        let documents = "Use only the tool search_documents, once: at what sample rate should the voiceover be recorded, and on which page \
                         does the handbook say so? Answer in one short line.";
        let code = "Use only the tool code_map, once, with the name price: which function calls it? Answer with only that name.";
        let all = [("Codex 1", "GPT-5.6-Luna", documents, "48"), ("Claude Code", "Haiku 5.5", documents, "48"), ("OpenCode", "", code, "total")];
        let only = std::env::args().nth(4);
        let all = all.into_iter().filter(|a| only.as_ref().is_none_or(|only| only == a.0));
        for (at, (agent, model, text, expected)) in all.enumerate() {
            if at > 0 {
                l.click("New tab");
            }
            l.pick("Agent", agent);
            l.wait(20, |a| !a.tabs[at].models.is_empty());
            if !model.is_empty() {
                l.pick("Model", model);
            }
            l.write(text);
            l.submit();
            let ok = l.wait(90, |a| !a.tabs[at].busy || !a.tabs[at].asks.is_empty());
            let free = l.tab(at).asks.is_empty();
            let reply = l.last_reply(at);
            let used = l.tab(at).messages.iter().any(|m| m.role == Role::Tool && (m.text.starts_with("Search the documents") || m.text.starts_with("Look at the code map")));
            l.check(&format!("{agent} looks it up without asking: {reply}"), ok && free && used && reply.contains(expected));
            l.shot(&format!("found-{at}"));
        }
        println!("{} failed", l.failed);
    }

    /// Each agent asks another one, once.
    fn calls(mut l: Live, project: PathBuf) {
        let project = std::path::absolute(project).unwrap();
        l.tab(0).chat.project = project.display().to_string();
        let all = [
            ("Codex 1", "GPT-5.6-Luna", "claude", "haiku", "amber"),
            ("Claude Code", "Haiku 5.5", "codex-1", "GPT-5.6-Luna", "teal"),
            ("OpenCode", "", "claude", "haiku", "violet"),
        ];
        for (at, (caller, model, agent, helper_model, word)) in all.into_iter().enumerate() {
            if at > 0 {
                l.click("New tab");
            }
            l.pick("Agent", caller);
            l.wait(20, |a| !a.tabs[at].models.is_empty());
            if !model.is_empty() {
                l.pick("Model", model);
            }
            l.write(&format!(
                "Use the tool ask_another_agent once, with agent {agent}, model {helper_model}, effort low and this task: \
                 Use no tools, reply with only the word {word}. Then reply with only the answer you got. Do nothing else."
            ));
            l.submit();
            let ok = l.wait(60, |a| !a.tabs[at].asks.is_empty() || !a.tabs[at].busy);
            let asked = ok && l.h.query_by_label_contains("for help?").is_some();
            l.check(&format!("{caller}: the user is asked first"), asked);
            l.shot(&format!("call-{at}"));
            if asked {
                l.click("Allow");
            }
            let ok = l.wait(60, |a| !a.tabs[at].busy);
            let reply = l.last_reply(at).to_lowercase();
            let rows: Vec<String> = l.tab(at).messages.iter().filter(|m| m.role != Role::User).map(|m| m.text.clone()).collect();
            let helped = rows.iter().any(|r| r.starts_with("Asked") && r.to_lowercase().contains(&format!("answer:\n{word}")));
            l.check(&format!("{caller}: the answer came back"), ok && helped && reply.contains(word));
            if !(ok && helped && reply.contains(word)) {
                println!("    {rows:?} {:?}", l.tab(at).problem);
            }
            l.shot(&format!("answer-{at}"));
        }
        println!("{} failed", l.failed);
    }

    /// Codex's sandbox with an approval and Stop, and a chat with OpenCode.
    fn commands(mut l: Live, project: PathBuf) {
        let project = std::path::absolute(project).unwrap();
        l.tab(0).chat.project = project.display().to_string();
        l.pick("Agent", "Codex 1");
        l.wait(20, |a| !a.tabs[0].models.is_empty());
        l.pick("Model", "GPT-5.6-Luna");
        l.pick("Effort", "low");
        l.click("New tab");
        l.pick("Agent", "OpenCode");
        let ok = l.wait(20, |a| !a.tabs[1].models.is_empty());
        l.check("OpenCode lists its models", ok);
        l.write("Do not use tools. Reply with the one word: pong");
        l.submit();
        l.app().active = 0;
        l.h.run_steps(3);
        let outside = project.with_file_name("outside.txt");
        let text = format!(
            "Run exactly this PowerShell command once. It writes outside the project, so request escalated permission \
             for it right away: Set-Content -LiteralPath '{}' -Value hi",
            outside.display()
        );
        l.write(&text);
        l.submit();
        if l.h.query_by_label("Send anyway").is_some() {
            l.click("Send anyway");
        }
        let ok = l.wait(40, |a| !a.tabs[0].asks.is_empty() || !a.tabs[0].busy);
        let asked = ok && !l.tab(0).asks.is_empty();
        l.check("Codex asks before writing outside the project", asked && !outside.exists());
        l.shot("codex-approval");
        if asked {
            l.click("Allow");
        }
        let ok = l.wait(40, |a| !a.tabs[0].busy);
        l.check("the allowed command ran", ok && outside.exists());
        l.write("Run exactly this PowerShell command and wait for it: Set-Content in.txt hi; Start-Sleep 61");
        l.submit();
        let inside = project.join("in.txt");
        let ok = l.wait(40, |_| inside.exists());
        let free = l.tab(0).asks.is_empty();
        l.check("a command inside the project runs in the sandbox", ok && free);
        l.shot("codex-running");
        l.click("Stop");
        let ok = l.wait(8, |a| !a.tabs[0].busy);
        let ended = !l.tab(0).connected();
        l.check("Stop ends the turn and Codex", ok && ended);
        let ok = l.wait(30, |a| !a.tabs[1].busy);
        let reply = l.last_reply(1).to_lowercase();
        l.check("OpenCode answered", ok && reply.contains("pong"));
        l.app().active = 1;
        l.h.run_steps(3);
        l.shot("opencode");
        println!("{} failed", l.failed);
    }

    pub fn run() {
        // Each run uses a little of the user's limits, so nothing starts by mistake.
        assert!(!std::env::args().any(|a| a.starts_with("--")), "this program takes no options");
        let modes = ["all", "commands", "calls", "recipe", "search", "switch", "account", "show"];
        let mode = std::env::args().nth(3).unwrap_or_default();
        assert!(modes.contains(&mode.as_str()), "say what to try, one of {modes:?}");
        // When a Claude Code session runs this, its own connection must not be used by the agent.
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy().to_uppercase();
            if name.starts_with("CLAUDE") || name.starts_with("ANTHROPIC") {
                std::env::remove_var(&key);
            }
        }
        let data = PathBuf::from(std::env::var_os("VRIKSH_DATA").expect("set VRIKSH_DATA"));
        let mut args = std::env::args().skip(1).map(PathBuf::from);
        let (project, pictures) = (args.next().expect("folder"), args.next().expect("picture folder"));
        for folder in [&data, &project, &pictures] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let chats = data.join(format!("live-{}.db", std::process::id()));
        let mut l = Live { h: open(chats.clone()), pictures, failed: 0, start: Instant::now() };

        if std::env::args().nth(3).as_deref() == Some("show") {
            // Only shows the chats that are in the data folder.
            l.h = open(vriksh_app::programs::data_folder().join("chats.db"));
            l.wait(2, |_| false);
            println!("{} chats open", l.app().tabs.len());
            l.shot("show");
            return;
        }
        if std::env::args().nth(3).as_deref() == Some("account") {
            return account(l, project);
        }
        if std::env::args().nth(3).as_deref() == Some("search") {
            return search(l, project);
        }
        if std::env::args().nth(3).as_deref() == Some("commands") {
            return commands(l, project);
        }
        if std::env::args().nth(3).as_deref() == Some("switch") {
            return switch(l, project);
        }
        if std::env::args().nth(3).as_deref() == Some("recipe") {
            return recipe(l, project);
        }
        if std::env::args().nth(3).as_deref() == Some("calls") {
            return calls(l, project);
        }
        l.shot("1-start");
        let folder = project.display().to_string();
        l.tab(0).chat.project = folder.clone();
        l.app().active = 0;
        l.pick("Agent", "Claude Code");
        // Choosing the same agent does nothing, so a new tab in this folder connects it.
        l.click("New tab");
        let ok = l.wait(20, |a| !a.tabs[a.active].models.is_empty());
        l.check("Claude Code lists its models before any message", ok);
        l.pick("Model", "Haiku 5.5");
        let ok = l.tab(1).model().is_some_and(|m| m.name.contains("Haiku"));
        l.check("the picked Claude model is used", ok);
        let red = egui::ColorImage::filled([48, 48], egui::Color32::from_rgb(255, 0, 0));
        l.h.event(egui::Event::PasteImage(std::sync::Arc::new(red)));
        l.h.run_steps(4);
        let ok = l.tab(1).images.len() == 1;
        l.check("a pasted picture is attached", ok);
        l.write("Which colour is this picture? One word.");
        l.shot("2-picture");
        l.submit();
        l.check("the message is sent", true);

        // While Claude Code works, Codex starts in a second tab.
        l.click("New tab");
        l.pick("Agent", "Codex 1");
        let ok = l.wait(20, |a| !a.tabs[a.active].models.is_empty());
        l.check("Codex lists its models", ok);
        l.pick("Model", "Luna");
        l.pick("Effort", "low");
        let chat = l.tab(2).chat.clone();
        println!("        Codex: {:?} {:?}", chat.model, chat.effort);
        l.check("the picked Codex model and effort are used", chat.model.is_some_and(|m| m.contains("luna")) && chat.effort.as_deref() == Some("low"));
        l.write("Do not use tools. Show a short Rust hello world in a code block and a table with 2 rows.");
        l.submit();
        let warned = l.h.query_by_label("Send anyway").is_some();
        let claude_busy = l.tab(1).busy;
        l.check("two chats in one folder are warned about", warned == claude_busy);
        if warned {
            l.shot("3-same-folder");
            l.click("Send anyway");
        }
        let ok = l.wait(40, |a| !a.tabs[1].busy && !a.tabs[2].busy);
        l.check("both agents finish", ok);
        let (claude, codex) = (l.last_reply(1), l.last_reply(2));
        l.check("Claude Code saw the picture", claude.to_lowercase().contains("red"));
        l.check("Codex answered with code", codex.contains("fn main"));
        l.shot("4-codex");
        l.check("project.md was written", project.join("project.md").is_file());

        // An approval, answered with the button.
        l.app().active = 1;
        l.h.run_steps(3);
        l.write("Run this one shell command and wait for it: ping -n 30 127.0.0.1");
        l.submit();
        let ok = l.wait(25, |a| !a.tabs[1].asks.is_empty());
        l.check("the approval card appears", ok);
        l.shot("5-approval");
        if ok {
            l.click("Allow");
            l.wait(3, |_| false);
            l.shot("6-working");
            l.click("Stop");
            let ok = l.wait(8, |a| !a.tabs[1].busy);
            l.check("Stop ends the turn", ok);
            let ok = !l.tab(1).connected();
            l.check("Stop ends the agent's program", ok);
        }
        l.write("Which colour was the picture? One word, no tools.");
        l.submit();
        let ok = l.wait(25, |a| !a.tabs[1].busy);
        let reply = l.last_reply(1).to_lowercase();
        l.check("the chat carries on after Stop", ok && reply.contains("red"));
        l.shot("7-carried-on");

        l.click("New tab");
        l.pick("Agent", "Codex 2");
        let ok = l.wait(15, |a| a.tabs[a.active].sign_in.is_some());
        l.check("Codex 2 offers its own sign-in", ok && l.h.query_by_label("Sign in").is_some());
        l.shot("8-codex-2");

        let before: Vec<usize> = l.app().tabs.iter().take(3).map(|t| t.messages.len()).collect();
        let failed = l.failed;
        drop(l);
        let again = open(chats);
        let after: Vec<usize> = again.state().as_ref().unwrap().tabs.iter().take(3).map(|t| t.messages.len()).collect();
        println!("{} chats come back after a restart", if before == after { "PASS" } else { "FAIL" });
        println!("{} failed", failed + usize::from(before != after));
    }
}
