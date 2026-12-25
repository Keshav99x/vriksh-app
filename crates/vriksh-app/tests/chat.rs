#![cfg(windows)]
//! The chat logic, fed with events as an agent would send them. No agent is started.

use vriksh_app::app::no_remote_pictures;
use vriksh_app::programs::Programs;
use vriksh_app::tab::{first_mode, modes, Tab, Tell, QUIET};
use vriksh_core::agent::*;
use vriksh_core::store::{Chat, Role, Store};
use std::sync::Arc;

fn chat(project: &std::path::Path) -> (Store, Tab) {
    let store = Store::in_memory().unwrap();
    store.add_first_five().unwrap();
    let mut chat = Chat {
        id: 0, title: "New chat".into(), project: project.display().to_string(), agent: AgentKind::Codex,
        account: "codex-1".into(), model: None, effort: None, mode: "ask".into(), conversation: None, open: true,
    };
    chat.id = store.add_chat(&chat).unwrap();
    let tab = Tab::open(&store, chat);
    (store, tab)
}

fn text(item: &str, delta: &str) -> Event {
    Event::Text { item: item.into(), delta: delta.into() }
}
fn ended(outcome: Outcome) -> Event {
    Event::TurnEnded { outcome, message: String::new() }
}

/// An agent that goes on with an old conversation may still use the old name of the block.
#[test]
fn hidden_notes_never_show_while_they_arrive() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    for (id, start) in ["```vriksh-no", "```combi", "```combiagent-notes\n{"].into_iter().enumerate() {
        tab.apply(&store, text(&id.to_string(), &format!("Fine.\n{start}")));
        assert_eq!(tab.messages[id].visible().trim(), "Fine.", "{start}");
    }
    tab.apply(&store, text("code", "Look:\n```cpp\nint x;"));
    assert!(tab.messages[3].visible().contains("int x;"));
}

#[test]
fn a_reply_streams_is_saved_and_updates_project_md() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Make a button".into());
    tab.apply(&store, text("m1", "All "));
    tab.apply(&store, text("m1", "done.\n```vriksh-no"));
    assert_eq!(tab.messages[1].visible().trim(), "All done.");
    tab.apply(&store, text("m1", "tes\n{\"why\": \"asked\", \"changes\": [\"Added a button\"]}\n```"));
    assert_eq!(tab.messages[1].visible().trim(), "All done.");
    tab.apply(&store, ended(Outcome::Finished));
    assert!(!tab.busy);

    let page = std::fs::read_to_string(folder.path().join("project.md")).unwrap();
    assert!(page.contains("Added a button") && page.contains("Make a button"));
    let again = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    assert_eq!(again.chat.title, "Make a button");
    assert_eq!(again.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["Make a button", "All done.", "Saved to project.md"]);
}

#[test]
fn a_limit_never_changes_the_account() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Go on".into());
    tab.apply(&store, Event::LimitReached { message: "Limit".into(), resets_at: None });
    tab.apply(&store, ended(Outcome::Failed));
    assert_eq!((tab.chat.account.as_str(), tab.limit.as_deref(), tab.busy), ("codex-1", Some("Limit"), false));
    assert!(tab.handover().contains("User: Go on"));
}

#[test]
fn stopping_and_a_program_that_ends_are_told() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "One".into());
    tab.apply(&store, Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "ping".into(), status: ToolStatus::Running });
    tab.apply(&store, ended(Outcome::Stopped));
    assert_eq!(tab.messages[1].status, Some(ToolStatus::Failed));
    assert_eq!(tab.messages.last().unwrap().text, "Stopped");
    tab.sent(&store, "Two".into());
    tab.apply(&store, Event::Exited { code: Some(1), stderr: "boom".into() });
    assert!(!tab.busy && tab.messages.last().unwrap().text.contains("boom"));
    assert_eq!(tab.messages.last().unwrap().role, Role::Note);
}

#[test]
fn late_words_of_an_ended_agent_are_ignored() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "One".into());
    tab.disconnect();
    let tell: Tell = Arc::new(|_, _, _| {});
    tab.event(&store, &Programs::default(), &tell, 0, text("old", "late"));
    assert_eq!(tab.messages.len(), 1);
}

#[test]
fn the_same_item_name_in_a_later_turn_is_a_new_message() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    for said in ["first", "second"] {
        tab.sent(&store, "Go".into());
        tab.apply(&store, text("m", said));
        tab.apply(&store, ended(Outcome::Finished));
    }
    let replies: Vec<_> = tab.messages.iter().filter(|m| m.role == Role::Agent).map(|m| m.text.as_str()).collect();
    assert_eq!(replies, ["first", "second"]);
}

#[test]
fn a_missing_program_is_told_and_nothing_is_lost() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let tell: Tell = Arc::new(|_, _, _| {});
    tab.draft = "Hello".into();
    assert!(!tab.send(&store, &Programs::default(), &tell));
    assert!(tab.problem.as_ref().unwrap().contains("not found"));
    assert_eq!(tab.draft, "Hello");
}

#[test]
fn every_agent_starts_in_a_mode_that_checks() {
    for kind in AgentKind::ALL {
        let mode = modes(kind).iter().find(|m| m.id == first_mode(kind)).unwrap();
        assert!(!mode.unsafe_mode);
    }
}

#[test]
fn pictures_in_replies_become_links_but_code_stays() {
    assert_eq!(no_remote_pictures("a ![x](http://a/b.png) b"), "a [x](http://a/b.png) b");
    assert_eq!(no_remote_pictures("wow![1] ok"), "wow![1] ok");
    let code = "```rust\nvec![a](b)\n```\n";
    assert_eq!(no_remote_pictures(code), code);
}

/// Starts the stand-in for Claude Code, which repeats what it was given.
fn with_agent(project: &std::path::Path) -> (Store, Tab, Programs, Tell, std::sync::mpsc::Receiver<(u64, Event)>) {
    let (store, mut tab) = chat(project);
    (tab.chat.agent, tab.chat.account, tab.chat.mode) = (AgentKind::Claude, "claude".into(), "default".into());
    let (sender, news) = std::sync::mpsc::channel();
    let tell: Tell = Arc::new(move |_, run, event| _ = sender.send((run, event)));
    (store, tab, Programs { claude: Some(env!("CARGO_BIN_EXE_fake-agent").into()), ..Programs::default() }, tell, news)
}

fn until_done(store: &Store, tab: &mut Tab, programs: &Programs, tell: &Tell, news: &std::sync::mpsc::Receiver<(u64, Event)>) -> String {
    while tab.busy {
        let (run, event) = news.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        tab.event(store, programs, tell, run, event);
    }
    tab.messages.iter().rfind(|m| m.role == Role::Agent).unwrap().text.clone()
}

#[test]
fn likes_are_told_once_with_the_next_message_and_can_be_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news)
    };
    let last = |tab: &Tab| tab.messages.iter().rposition(|m| m.role == Role::Agent).unwrap();
    say(&mut tab, "one");
    let first = last(&tab);
    tab.like(&store, first, true);
    tab.like(&store, first, true);
    assert_eq!(tab.messages[first].liked, None);
    assert!(!say(&mut tab, "two").contains("Vriksh"), "it was taken back");
    let second = last(&tab);
    tab.like(&store, first, false);
    tab.like(&store, second, true);
    // Also after the chat was closed in between.
    let again = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    assert_eq!((again.messages[first].liked, again.messages[second].liked, again.messages[second].told), (Some(false), Some(true), false));
    assert!(!say(&mut tab, "/compact").contains("Vriksh"), "a command stands alone");
    let said = say(&mut tab, "three");
    assert!(said.contains("disliked the reply \u{201c}did one") && said.contains("liked the reply") && said.contains("recipe"), "{said}");
    assert!(!say(&mut tab, "four").contains("[Vriksh"), "it is told once");
    assert_eq!(tab.messages[second].liked, Some(true));
    let shown = &tab.messages.iter().rfind(|m| m.role == Role::User && m.text.contains("three")).unwrap().text;
    assert_eq!(shown, "three", "the user sees only their own words");
}

#[test]
fn a_changed_message_goes_to_the_end_with_its_pictures_and_leaves_the_draft() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let picture = folder.path().join("a.png");
    std::fs::write(&picture, "").unwrap();
    tab.images = vec![picture.clone()];
    tab.sent(&store, "Make it blue".into());
    tab.apply(&store, text("m", "Blue."));
    tab.apply(&store, ended(Outcome::Finished));
    tab.draft = "half written".into();
    tab.edit(0);
    tab.editing.as_mut().unwrap().text = "Make it green".into();
    tab.send_edit(&store, &programs, &tell);
    assert!(tab.busy && tab.editing.is_none());
    until_done(&store, &mut tab, &programs, &tell, &news);
    let asked: Vec<_> = tab.messages.iter().filter(|m| m.role == Role::User).map(|m| (m.text.as_str(), m.images.len())).collect();
    assert_eq!(asked, [("Make it blue", 1), ("Make it green", 1)]);
    assert_eq!((tab.draft.as_str(), tab.images.len()), ("half written", 0));
    // Nothing is lost when it cannot be sent.
    tab.edit(0);
    tab.disconnect();
    tab.send_edit(&store, &Programs::default(), &tell);
    assert_eq!(tab.editing.as_ref().unwrap().text, "Make it blue");
}

#[test]
fn a_stopped_prompt_comes_back_but_never_over_something_new() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.images = vec!["a.png".into()];
    tab.sent(&store, "One".into());
    tab.apply(&store, ended(Outcome::Stopped));
    assert_eq!((tab.draft.as_str(), tab.images.len()), ("One", 1));
    tab.sent(&store, "Two".into());
    tab.draft = "new words".into();
    tab.apply(&store, ended(Outcome::Stopped));
    assert_eq!((tab.draft.as_str(), tab.images.len()), ("new words", 0));
}

#[test]
fn the_age_of_a_message_is_short() {
    use vriksh_app::app::message::ago;
    let at = 1_800_000_000;
    for (later, words) in [(-5, "now"), (59, "now"), (33 * 60 + 5, "33m ago"), (5 * 3600, "5h ago"), (50 * 3600, "2d ago")] {
        assert_eq!(ago(at, at + later), words);
    }
    assert!(ago(at, at + 30 * 86400).ends_with("Jan 2027"), "{}", ago(at, at + 30 * 86400));
}

#[test]
fn a_recipe_the_agent_wrote_is_saved_and_told() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "This is good".into());
    tab.apply(&store, text("m", "Glad.\n```vriksh-notes\n{\"recipe\": {\"title\": \"Calm intro\", \"goal\": \"g\"}}\n```"));
    tab.apply(&store, ended(Outcome::Finished));
    assert_eq!(tab.messages.last().unwrap().text, "Saved as a recipe: Calm intro");
    assert!(folder.path().join("recipes/recipe-calm-intro.md").is_file());
}

#[test]
fn a_silent_agent_is_told_but_a_running_step_is_left_alone() {
    let project = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(project.path());
    let long_ago = |tab: &mut Tab| tab.heard = std::time::Instant::now().checked_sub(QUIET);
    tab.sent(&store, "what up".into());
    assert!(tab.quiet().is_none() && tab.may_try_again());
    long_ago(&mut tab);
    tab.apply(&store, Event::Waiting("Cannot reach its server".into()));
    // Trying again is no word from the agent, so the silence goes on.
    assert!(tab.quiet().is_some() && tab.trouble.is_some());
    tab.apply(&store, Event::Alive);
    assert!(tab.quiet().is_none() && tab.trouble.is_none());

    let step = |status| Event::Tool { item: "t".into(), title: "Build".into(), detail: String::new(), status };
    tab.apply(&store, step(ToolStatus::Running));
    long_ago(&mut tab);
    assert!(tab.quiet().is_none(), "a long build is no silence");
    tab.apply(&store, step(ToolStatus::Done));
    long_ago(&mut tab);
    assert!(tab.quiet().is_some() && !tab.may_try_again(), "work must not be done twice");
    assert!(tab.busy, "a turn is never ended by itself");
    tab.apply(&store, ended(Outcome::Finished));
    assert!(tab.quiet().is_none() && tab.since.is_none());
}

/// One whole turn. The agent runs a command, and `act` is what that does.
fn turn(store: &Store, tab: &mut Tab, asked: &str, notes: &str, act: impl FnOnce()) {
    std::thread::sleep(std::time::Duration::from_millis(80));
    tab.sent(store, asked.into());
    let step = |status| Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "do it".into(), status };
    tab.apply(store, step(ToolStatus::Running));
    act();
    tab.apply(store, step(ToolStatus::Done));
    let block = if notes.is_empty() { String::new() } else { format!("\n```vriksh-notes\n{notes}\n```") };
    tab.apply(store, text("m", &format!("Done.{block}")));
    tab.apply(store, ended(Outcome::Finished));
}

#[test]
fn a_plain_question_saves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    std::fs::write(folder.path().join("a.txt"), "a").unwrap();
    let page = || std::fs::read_to_string(folder.path().join("project.md")).unwrap_or_default();
    let chatty = r#"{"state": "Looked at everything", "worked": ["Reading"], "summary": "A project"}"#;
    turn(&store, &mut tab, "What is this codebase", chatty, || _ = std::fs::read(folder.path().join("a.txt")));
    assert_eq!(tab.messages.last().unwrap().role, Role::Agent, "nothing is told");
    assert!(page().is_empty() && store.notes(&tab.chat.project).unwrap().is_empty());

    // An empty reason is none, and a reason without anything to keep is none either.
    turn(&store, &mut tab, "And this", r#"{"why": "learned"}"#, || {});
    assert!(page().is_empty());
    turn(&store, &mut tab, "Use blue from now on", r#"{"why": "decision", "preferences": ["Blue"]}"#, || {});
    assert!(page().contains("- Blue") && page().contains("Use blue from now on"));

    // A command that changes a file counts, also when the agent says nothing about it.
    turn(&store, &mut tab, "Change it", "", || std::fs::write(folder.path().join("a.txt"), "b").unwrap());
    let last = tab.messages.last().unwrap();
    assert_eq!((last.text.as_str(), last.page.as_ref().unwrap().why.as_str()), ("Saved to project.md", "files"));
    assert!(page().contains("Change it"));

    // What was saved can be taken back, also after a restart.
    let mut tab = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    let at = tab.messages.len() - 1;
    tab.undo_saved(&store, at);
    assert_eq!(tab.messages[at].text, "Taken back from project.md");
    assert!(!page().contains("Change it") && page().contains("- Blue"));
}

#[test]
fn a_page_of_the_user_is_asked_about_first() {
    use vriksh_app::tab::PageChoice;
    let own = "# Mine\n\nHands off.\n";
    for choice in [PageChoice::Below, PageChoice::Apart, PageChoice::Not] {
        let folder = tempfile::tempdir().unwrap();
        let (store, mut tab) = chat(folder.path());
        let file = folder.path().join("project.md");
        std::fs::write(&file, own).unwrap();
        let notes = r#"{"why": "decision", "preferences": ["Blue"]}"#;
        turn(&store, &mut tab, "Use blue", notes, || {});
        assert!(tab.page_asked && std::fs::read_to_string(&file).unwrap() == own, "it waits for an answer");
        assert!(Tab::open(&store, tab.chat.clone()).page_asked, "also after a restart");
        tab.choose_page(&store, choice);
        assert!(!tab.page_asked && tab.problem.is_none() && store.notes(&tab.chat.project).unwrap().is_empty());
        turn(&store, &mut tab, "Use red too", &notes.replace("Blue", "Red"), || {});
        assert!(!tab.page_asked, "it is asked only once");
        let (page, apart) = (std::fs::read_to_string(&file).unwrap(), std::fs::read_to_string(folder.path().join(".vriksh/project.md")).unwrap_or_default());
        assert!(page.starts_with(own.trim_end()));
        let both = |page: &str| page.contains("- Blue") && page.contains("- Red");
        assert_eq!((both(&page), both(&apart)), (choice == PageChoice::Below, choice == PageChoice::Apart));
        assert!(choice == PageChoice::Below || page == own);
    }
}

#[test]
fn a_failed_step_is_still_known_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Go".into());
    tab.apply(&store, Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "git status".into(), status: ToolStatus::Failed });
    tab.apply(&store, ended(Outcome::Finished));
    let again = Tab::open(&store, tab.chat.clone());
    assert_eq!(again.messages[1].status, Some(ToolStatus::Failed));
}

/// One request, and what the agent said on the way to its answer.
fn exchange(store: &Store, tab: &mut Tab, asked: &str, said: &[&str], outcome: Outcome) {
    tab.sent(store, asked.into());
    for (n, part) in said.iter().enumerate() {
        tab.apply(store, text(&format!("{}-{n}", tab.messages.len()), part));
    }
    tab.apply(store, ended(outcome));
}

fn step(title: &str, detail: &str, status: ToolStatus) -> Event {
    Event::Tool { item: format!("{title}{detail}{status:?}"), title: title.into(), detail: detail.into(), status }
}

/// Made up, in the shape and lengths of a real chat about a website that went from one agent to another.
#[test]
fn a_switch_passes_on_the_request_the_answer_and_the_open_step() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let request = format!(
        "Make a website for a quiz about garden plants from the papers in this folder. It has a timer of two hours, and one page for each question. {}\
         At the end it shows the marks for each part, and I want to share it with a link.",
        "Each question has four choices, a picture where the paper has one, and a mark for the ones to look at again. ".repeat(18)
    );
    let answer = format!(
        "Built the Garden quiz with all 75 questions. {}Not online yet: it needs your GitHub sign-in.",
        "The timer goes on when the page is loaded again, and the marks are counted on the server. ".repeat(13)
    );
    let on_the_way = ["I am reading the papers first.", "The papers have 75 questions. I am taking out the pictures now.", "The pictures are out. I am building the pages."];
    tab.sent(&store, request.clone());
    for (n, said) in on_the_way.iter().enumerate() {
        tab.apply(&store, text(&format!("w{n}"), &format!("{said} {}", "This takes a while, and I check each page twice. ".repeat(4))));
    }
    let page = folder.path().join("app").join("page.js").display().to_string();
    tab.apply(&store, step("Change a file", &format!("{page}\n- a\n+ b"), ToolStatus::Done));
    tab.apply(&store, step("Run a command", "node check.js", ToolStatus::Failed));
    tab.apply(&store, step("Run a command", "npm run build", ToolStatus::Failed));
    tab.apply(&store, step("Run a command", "npm run build", ToolStatus::Done));
    tab.apply(&store, text("answer", &answer));
    tab.apply(&store, ended(Outcome::Finished));
    exchange(&store, &mut tab, "Can you put it online yourself?", &["I look at which programs are here.", "Yes, once you are signed in. Open github.com/login/device and enter the code that the window shows, then tell me."], Outcome::Finished);
    exchange(&store, &mut tab, "where do i see the code", &["In the black window that just opened. The password: hunter22 of the test account is not needed."], Outcome::Finished);

    let said = tab.handover();
    if std::env::var_os("VRIKSH_SHOW").is_some() {
        println!("{said}\n--- {} bytes", said.len());
    }
    assert!(said.contains(&format!("User: {request}")), "the first request is whole: {said}");
    assert!(said.contains("Codex 1: Built the Garden quiz with all 75") && said.contains("it needs your GitHub sign-in.\n") && said.contains("github.com/login/device") && said.contains("User: where do i see the code"), "{said}");
    assert!(on_the_way.iter().all(|way| !said.contains(way)) && !said.contains("I look at which programs"), "{said}");
    assert!(said.contains("Files changed: app\\page.js\n") || said.contains("Files changed: app/page.js\n"), "{said}");
    assert!(said.contains("Commands that failed: node check.js") && !said.contains("npm run build"), "{said}");
    assert!(!said.contains("hunter22") && said.contains("[hidden: "), "{said}");
    assert!(said.len() <= 5250, "{}", said.len());
}

#[test]
fn a_handover_keeps_to_its_limit_and_shortens_the_middle() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    exchange(&store, &mut tab, "Make a mock test from the papers", &["I begin.", "Begun."], Outcome::Finished);
    for n in 0..30 {
        exchange(&store, &mut tab, &format!("wish {n:02} {}", "with many words ".repeat(40)), &[format!("Answer {n:02}. {}", "It is long. ".repeat(90)).as_str()], Outcome::Finished);
    }
    exchange(&store, &mut tab, "Now put it online", &["The newest answer, whole."], Outcome::Finished);
    let said = tab.handover();
    assert!(said.contains("User: Make a mock test from the papers\n") && said.contains("User: Now put it online\n") && said.contains("The newest answer, whole."), "{said}");
    assert!(said.contains("wish 29") && !said.contains("wish 03") && said.len() <= 5250, "{} {said}", said.len());
    // Requests and answers of any length.
    let (store, mut tab) = chat(folder.path());
    let long = |word: &str| format!("Begin {word} {} end {word}", "with \u{e4}\u{1f331} words ".repeat(900));
    exchange(&store, &mut tab, &long("one"), &[long("two").as_str()], Outcome::Finished);
    exchange(&store, &mut tab, &long("three"), &[long("four").as_str()], Outcome::Finished);
    let said = tab.handover();
    for word in ["one", "three", "four"] {
        assert!(said.contains(&format!("Begin {word} ")) && said.contains(&format!("end {word}")), "{word}: {said}");
    }
    assert!(said.len() <= 5250, "{}", said.len());
}

#[test]
fn a_reply_that_was_cut_off_shows_where_it_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let steps = ["Step one.", "Step two.", "Step three.", "Step four."];
    for outcome in [Outcome::Stopped, Outcome::Failed, Outcome::Finished] {
        let (store, mut tab) = chat(folder.path());
        exchange(&store, &mut tab, "Build it", &steps, outcome);
        let said = tab.handover();
        assert!(said.contains("Step four.") && !said.contains("Step one."), "{said}");
        assert_eq!(said.contains("Step two.") && said.contains("Step three."), outcome != Outcome::Finished, "{outcome:?}: {said}");
    }
    // The program went away after a step.
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Build it".into());
    for n in steps {
        tab.apply(&store, text(n, n));
    }
    tab.apply(&store, step("Run a command", "npm run build", ToolStatus::Running));
    assert!(tab.handover().contains("Step two."));
}

/// The request that is sent now comes last, and only once, also when it was sent before and nobody answered.
#[test]
fn the_present_request_is_told_once() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    exchange(&store, &mut tab, "Small one", &["Fine."], Outcome::Finished);
    exchange(&store, &mut tab, "Go to the next part", &[], Outcome::Failed);
    let id = store.add_message(tab.chat.id, Role::Note, "Switched from Claude Code to Codex 1", &[]).unwrap();
    assert!(id > 0);
    let tab = Tab::open(&store, tab.chat.clone());
    let said = tab.continuation("Go to the next part");
    assert!(said.ends_with("Current user request:\nGo to the next part"), "{said}");
    assert_eq!(said.matches("Go to the next part").count(), 1, "{said}");
    assert!(said.contains("User: Small one") && said.contains("Claude Code: Fine."), "{said}");
}

#[test]
fn a_wish_is_kept_without_a_reason_and_each_chat_has_its_state() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let page = || std::fs::read_to_string(folder.path().join("project.md")).unwrap_or_default();
    turn(&store, &mut tab, "only real past questions please", r#"{"preferences": ["Only real past questions"], "facts": {"Live site": "https://a.example.app"}, "state": "Papers read."}"#, || {});
    assert!(page().contains("- Only real past questions") && page().contains("- Live site: https://a.example.app") && page().contains("**only real past questions please**"), "{}", page());
    assert_eq!(tab.messages.last().unwrap().page.as_ref().unwrap().why, "decision");
}

#[test]
fn a_key_in_a_step_is_neither_shown_nor_stored() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Go".into());
    let key = concat!("9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c", "9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c");
    let detail = format!("{{\"do\": \"type\", \"ref\": \"e4\", \"text\": \"{key}\"}}");
    tab.apply(&store, Event::Tool { item: "t".into(), title: "mcp__vriksh__browser".into(), detail, status: ToolStatus::Done });
    tab.apply(&store, ended(Outcome::Finished));
    let stored = store.messages(tab.chat.id, None, 9).unwrap();
    assert!(tab.messages.iter().all(|m| !m.text.contains(key)) && stored.iter().all(|m| !m.text.contains(key)));
    assert!(stored[1].text.contains("[hidden: 64 characters]") && stored[1].text.starts_with("Type into the page"));
    // One from before is shown without it, and stays in the file as it is until the user says otherwise.
    store.set_text(stored[1].id, &format!("Run a command\nset API_KEY={key}")).unwrap();
    let again = Tab::open(&store, tab.chat.clone());
    assert!(again.messages[1].text.contains("API_KEY=[hidden") && store.messages(tab.chat.id, None, 9).unwrap()[1].text.contains(key));
}
