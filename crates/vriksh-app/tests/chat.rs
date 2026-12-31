#![cfg(windows)]
//! The chat logic, fed with events as an agent would send them. No agent is started.

use vriksh_app::app::no_remote_pictures;
use vriksh_app::programs::Programs;
use vriksh_app::tab::{first_mode, modes, Tab, Tell, INTERRUPTED, QUIET, STOPPED};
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
    for (id, start) in ["```vriksh-no", "```combi", "```combiagent-notes\n{", "<vri", "<vriksh-notes>\n{\"why", "<!-- vri", "<!-- vriksh-notes\n{\"why"].into_iter().enumerate() {
        tab.apply(&store, text(&id.to_string(), &format!("Fine.\n{start}")));
        assert_eq!(tab.messages[id].visible().trim(), "Fine.", "{start}");
    }
    tab.apply(&store, text("code", "Look:\n```cpp\nint x;"));
    assert!(tab.messages[7].visible().contains("int x;"));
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

    let page = std::fs::read_to_string(folder.path().join("context.md")).unwrap();
    assert!(page.contains("Added a button") && page.contains("Make a button"));
    let again = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    assert_eq!(again.chat.title, "Make a button");
    assert_eq!(again.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["Make a button", "All done.", "Saved to context.md"]);
}

/// GPT-5.6-Luna wrote its notes as a comment, and the user saw them.
#[test]
fn notes_in_a_comment_are_hidden_and_kept() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Make the roses pink".into());
    tab.apply(&store, text("m2", "Done.\n\n<!-- vriksh-notes\n{\"why\":\"decision\",\"decisions\":[\"Roses are pink\"]}\n-->"));
    tab.apply(&store, ended(Outcome::Finished));
    assert_eq!(tab.messages[1].text, "Done.");
    assert!(std::fs::read_to_string(folder.path().join("project.md")).unwrap().contains("Roses are pink"));
}

#[test]
fn a_standalone_reply_writes_notes_that_a_project_can_recall() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(std::path::Path::new(""));
    let memory = Arc::new(vriksh_core::everywhere::Everywhere::new(folder.path().join(".vriksh"), []));
    tab.memory = Some(memory.clone());
    tab.sent(&store, "Balcony herb garden".into());
    tab.apply(&store, text("m1", "Try basil.\n```vriksh-notes\n{\"summary\":\"Balcony herb garden\",\"worked\":[\"Basil grew in the south window\",\"Email fake@example.invalid\"]}\n```"));
    tab.apply(&store, ended(Outcome::Finished));
    let file = memory.standalone_file(tab.chat.id).unwrap().unwrap();
    let note = std::fs::read_to_string(&file).unwrap();
    assert!(note.contains("Basil grew in the south window") && !note.contains("example.invalid"));
    for here in [std::path::Path::new(""), folder.path()] {
        assert!(memory.recall(here, "balcony garden").unwrap().contains("Basil grew in the south window"));
        assert!(memory.recall(here, "basil").unwrap().contains("Basil grew in the south window"));
    }
    memory.forget_standalone(tab.chat.id).unwrap();
    assert!(!file.exists() && !memory.recall(folder.path(), "balcony garden").unwrap().contains("Basil"));
    store.delete_chat(tab.chat.id).unwrap();
    assert!(store.add_chat(&tab.chat).unwrap() > tab.chat.id);
}

#[test]
fn a_limit_never_changes_the_account() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Go on".into());
    tab.apply(&store, Event::LimitReached { message: "Limit".into(), resets_at: None });
    tab.apply(&store, ended(Outcome::Failed));
    assert_eq!((tab.chat.account.as_str(), tab.limit.as_deref(), tab.busy), ("codex-1", Some("Limit"), false));
    assert!(tab.handover().contains("#1 User: Go on"));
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
fn the_same_three_words_mean_the_same_for_every_agent() {
    let folder = tempfile::tempdir().unwrap();
    let (_store, mut tab) = chat(folder.path());
    for kind in AgentKind::ALL {
        let all = modes(kind);
        assert_eq!(all[..3].iter().map(|m| m.label).collect::<Vec<_>>(), LEVELS, "{kind:?}");
        assert!(all[3..].iter().all(|m| !LEVELS.contains(&m.label) && !m.unsafe_mode), "{kind:?}");
        tab.chat.agent = kind;
        // Asks before a file changes, may change files at all, and works without any check.
        for (mode, expected) in all.iter().zip([(true, true, false), (false, true, false), (false, true, true)]) {
            tab.chat.mode = mode.id.into();
            assert_eq!((tab.asks_first(), tab.may_write(), tab.mode().unsafe_mode), expected, "{kind:?} {}", mode.label);
        }
        // A mode that is not known, such as one of a later version, is never one without checks.
        tab.chat.mode = "something new".into();
        assert_eq!(tab.mode().id, first_mode(kind));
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
fn what_no_agent_has_answered_is_told_again() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    tab.draft = "one".into();
    assert!(tab.send(&store, &programs, &tell));
    until_done(&store, &mut tab, &programs, &tell, &news);
    let first = tab.messages.iter().position(|m| m.role == Role::Agent).unwrap();
    tab.like(&store, first, true);
    // The agent ends before it has said anything, as at a limit.
    tab.draft = "two".into();
    assert!(tab.send(&store, &programs, &tell));
    tab.apply(&store, Event::Exited { stderr: "a limit".into(), code: Some(1) });
    assert!(!tab.busy && !tab.messages[first].told);
    tab.draft = "three".into();
    assert!(tab.send(&store, &programs, &tell));
    let said = until_done(&store, &mut tab, &programs, &tell, &news);
    assert!(said.contains("The user liked"), "{said}");
    assert!(tab.messages[first].told);
    tab.draft = "four".into();
    assert!(tab.send(&store, &programs, &tell));
    assert!(!until_done(&store, &mut tab, &programs, &tell, &news).contains("The user liked"));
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
    let page = || ["project.md", "context.md"].map(|name| std::fs::read_to_string(folder.path().join(name)).unwrap_or_default()).concat();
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
    assert_eq!((last.text.as_str(), last.page.as_ref().unwrap().why.as_str()), ("Saved to context.md", "files"));
    assert!(page().contains("Change it"));

    // What was saved can be taken back, also after a restart.
    let mut tab = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    let at = tab.messages.len() - 1;
    tab.undo_saved(&store, at);
    assert_eq!(tab.messages[at].text, "Taken back from context.md");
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
    assert!(said.contains("it needs your GitHub sign-in.\n") && said.contains("github.com/login/device") && said.contains("User: where do i see the code"), "{said}");
    assert!(on_the_way.iter().all(|way| !said.contains(way)) && !said.contains("I look at which programs"), "{said}");
    assert!(said.contains("Files changed: app\\page.js\n") || said.contains("Files changed: app/page.js\n"), "{said}");
    assert!(said.contains("Commands that failed and did not work later: node check.js") && !said.contains("npm run build"), "{said}");
    assert!(!said.contains("hunter22") && said.contains("[hidden: "), "{said}");
}

#[test]
fn the_first_and_last_requests_are_whole_and_those_between_have_a_line() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let long = |word: &str| format!("Begin {word} {} end {word}", "with \u{e4}\u{1f331} words ".repeat(60));
    for n in 0..60 {
        exchange(&store, &mut tab, &long(&format!("wish-{n:02}")), &["On it.", &long(&format!("answer-{n:02}"))], Outcome::Finished);
    }
    let said = tab.handover();
    for n in [0, 1, 58, 59] {
        assert!(said.contains(&long(&format!("wish-{n:02}"))) && said.contains(&format!("end answer-{n:02}")), "{n}: {said}");
    }
    assert!(said.contains(&long("answer-59")) && !said.contains("Begin answer-58"), "only the newest reply is whole");
    assert!(said.contains("The newest 40 of 56.") && said.contains("#55 User: Begin wish-18") && !said.contains("wish-17 ") && !said.contains("On it."), "{said}");
    let numbers = store.messages(tab.chat.id, None, 500).unwrap();
    assert!(numbers[55 - 1].text.starts_with("Begin wish-18"), "the numbers are those of earlier_messages");
    assert!(said.len() < 16_000, "{}", said.len());

    // Requests and answers of any length.
    let (store, mut tab) = chat(folder.path());
    let long = |word: &str| format!("Begin {word} {} end {word}", "with \u{e4}\u{1f331} words ".repeat(1900));
    exchange(&store, &mut tab, &long("one"), &[long("two").as_str()], Outcome::Finished);
    let said = tab.handover();
    for word in ["one", "two"] {
        assert!(said.contains(&format!("Begin {word} ")) && said.contains(&format!("end {word}")), "{word}");
    }
    assert!(said.contains("(#1 is shortened.)") && said.contains("(#2 is shortened.)") && said.len() < 33_000, "{}", said.len());
}

/// Only the newest 2,000 messages are on screen, but the first requests are still told, and the numbers are right.
#[test]
fn a_very_long_chat_still_tells_how_it_began() {
    let folder = tempfile::tempdir().unwrap();
    let (store, tab) = chat(folder.path());
    for n in 0..1100 {
        store.add_message(tab.chat.id, Role::User, &format!("Wish {n}."), &[]).unwrap();
        store.add_message(tab.chat.id, Role::Agent, &format!("Answer {n}."), &[]).unwrap();
    }
    let said = Tab::open(&store, tab.chat.clone()).handover();
    assert!(said.contains("#1 User: Wish 0.") && said.contains("#4 Codex 1: Answer 1.") && said.contains("#2199 User: Wish 1099.") && said.contains("#2200 Codex 1: Answer 1099."), "{said}");
}

#[test]
fn the_output_of_a_command_is_kept_for_later_without_its_keys() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    let store = Store::open(&file).unwrap();
    store.add_first_five().unwrap();
    let mut row = chat(folder.path()).1.chat.clone();
    row.id = store.add_chat(&row).unwrap();
    let mut tab = Tab::open(&store, row);
    tab.sent(&store, "Test it".into());
    let step = |status| Event::Tool { item: "t".into(), title: "Run a command".into(), detail: "cargo test".into(), status };
    tab.apply(&store, step(ToolStatus::Running));
    tab.apply(&store, step(ToolStatus::Done));
    tab.apply(&store, Event::Output { item: "t".into(), text: "212 passed, password: hunter22".into() });
    tab.apply(&store, ended(Outcome::Finished));
    assert!(tab.messages.iter().all(|m| !m.text.contains("212 passed")), "it is not shown in the chat");
    let db = rusqlite::Connection::open(&file).unwrap();
    let kept: String = db.query_row("SELECT text FROM step_outputs", [], |row| row.get(0)).unwrap();
    assert!(kept.contains("212 passed") && !kept.contains("hunter22"), "{kept}");
}

/// The 20 things that an agent must know after a switch, in one made-up chat. The user only says "continue".
#[test]
fn after_a_switch_the_next_agent_knows_all_that_it_must() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let project = folder.path().display().to_string();
    // Another chat of the project was here before.
    let mut film = tab.chat.clone();
    film.id = store.add_chat(&film).unwrap();
    let mut film = Tab::open(&store, film);
    turn(&store, &mut film, "Make a launch film", r#"{"chat": {"objective": "A launch film", "todo": ["Render scene 2"]}, "limits": ["Never touch art/"]}"#, || {});

    let say = |tab: &mut Tab, asked: &str, answer: &str, notes: &str| {
        let block = if notes.is_empty() { String::new() } else { format!("\n```vriksh-notes\n{notes}\n```") };
        exchange(&store, tab, asked, &[&format!("{answer}{block}")], Outcome::Finished);
    };
    say(&mut tab, "Build a quiz page for garden plants", "Planned it in five tasks.", r##"{"chat": {"objective": "A quiz page for garden plants", "todo": ["Build the page", "Build the timer", "Write the tests", "Add the pictures", "Put it online"]}, "decisions": ["Background blue"], "facts": {"Corner radius": "12px"}}"##);
    tab.images = vec![folder.path().join("plan.png")];
    say(&mut tab, "Here is my sketch", "Seen.", "");
    say(&mut tab, "No, the background is #181818 and corners are 8px", "Changed both.", r##"{"decisions": ["Background #181818"], "corrections": ["Corners are 8px, not 12px"], "facts": {"Corner radius": "8px"}, "outdated": ["Background blue"]}"##);
    say(&mut tab, "I do not want React, it is too heavy", "Plain JavaScript then.", r#"{"rejected": ["React: too heavy"], "decisions": ["Plain JavaScript"]}"#);
    say(&mut tab, "Never change data/plants.json. You may install small packages", "Understood.", r#"{"limits": ["Never change data/plants.json", "Allowed: small packages"], "instructions": ["Short words"]}"#);
    tab.sent(&store, "Now do the first tasks".into());
    let path = folder.path().join("page.js").display().to_string();
    tab.apply(&store, step("Change a file", &format!("{path}\n- a\n+ b"), ToolStatus::Done));
    tab.apply(&store, step("Run a command", "npm run lint", ToolStatus::Failed));
    tab.apply(&store, step("Run a command", "npm test\nTimerError: no clock", ToolStatus::Failed));
    tab.apply(&store, step("Run a command", "npm run lint", ToolStatus::Done));
    tab.apply(&store, text("a", "The page and the timer are built.\n```vriksh-notes\n{\"why\": \"decision\", \"chat\": {\"done\": [\"Build the page\", \"Build the timer\"]}, \"state\": \"3 tests pass, the timer test fails.\", \"how\": [\"timer.js counts on the server\"], \"errors\": [\"Timer jumped after sleep: fixed with server time\"]}\n```"));
    tab.apply(&store, ended(Outcome::Finished));
    say(&mut tab, "Write the tests", "I began with the tests for the timer in timer.test.js.", "");
    tab.last_failed = true;

    // The switch.
    store.add_message(tab.chat.id, Role::Note, "Switched from Codex 1 to Claude Code", &[]).unwrap();
    let mut next = Tab::open(&store, tab.chat.clone());
    next.chat.agent = AgentKind::Claude;
    next.tell_again(&store);
    let said = next.continuation("continue");
    let has = |what: &str, words: &[&str]| words.iter().for_each(|word| assert!(said.contains(word), "{what}: {word}\n{said}"));
    let lacks = |what: &str, words: &[&str]| words.iter().for_each(|word| assert!(!said.contains(word), "{what}: {word}\n{said}"));
    has("1 original objective", &["- Objective: A quiz page for garden plants", "#1 User: Build a quiz page for garden plants"]);
    has("2 current request", &["User: Write the tests", "Current user request:\ncontinue"]);
    has("3 history", &["Requests between", "User: I do not want React"]);
    has("4 corrections", &["User corrections:\n- Corners are 8px, not 12px"]);
    has("5 preferences", &["Active instructions:\n- Short words"]);
    has("6 decisions", &["Important decisions:\n- Background #181818\n- Plain JavaScript"]);
    has("7 rejected", &["Rejected approaches:\n- React: too heavy"]);
    has("9 pending", &["- To do: Write the tests", "- To do: Add the pictures", "- To do: Put it online"]);
    lacks("8 finished work is no open task", &["- To do: Build the page", "- To do: Build the timer"]);
    has("10 files", &["Files changed: page.js"]);
    has("11 what failed, and why", &["npm test -> TimerError: no clock", "Timer jumped after sleep: fixed with server time"]);
    lacks("11 what works by now", &["npm run lint"]);
    has("12 test results", &["3 tests pass, the timer test fails."]);
    has("13 structure", &[&format!("Work in {project}.")]);
    has("14 and 15 restrictions and permissions", &["- Never change data/plants.json", "- Allowed: small packages", "- Never touch art/"]);
    has("16 attachments", &["plan.png"]);
    has("17 exact values", &["Corner radius: 8px", "#181818"]);
    has("18 and 20 where to go on", &["I began with the tests for the timer in timer.test.js."]);
    lacks("19 the newest counts", &["- Background blue\n", "Corner radius: 12px"]);
    lacks("another chat", &["Render scene 2"]);
    assert!(said.contains("Other chats have their own parts there: Make a launch film."), "{said}");
    // A question about something else brings what fits it.
    assert!(next.continuation("How does timer.js count the time?").contains("[context.md, How it works now] - timer.js counts on the server"));
    assert!(said.len() < 6000, "a short chat stays short: {}", said.len());
}

#[test]
fn a_reply_that_was_cut_off_shows_where_it_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let steps = ["Step one.", "Step two.", "Step three.", "Step four."];
    for outcome in [Outcome::Stopped, Outcome::Failed, Outcome::Finished] {
        let (store, mut tab) = chat(folder.path());
        exchange(&store, &mut tab, "Build it", &steps, outcome);
        let said = tab.handover();
        assert!(said.contains("Step four."), "{said}");
        for early in &steps[..3] {
            assert_eq!(said.contains(early), outcome != Outcome::Finished, "{outcome:?}: {said}");
        }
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

/// Two agents in a row reach their limits. The third gets all that both said and did, also after a restart.
#[test]
fn all_of_a_reply_that_ended_at_a_limit_goes_to_the_next_agent() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    exchange(&store, &mut tab, "Hello", &["I greet you.", "Hello."], Outcome::Finished);
    let limit = || Event::LimitReached { message: "The limit is reached".into(), resets_at: None };
    tab.sent(&store, "Build it".into());
    for n in 0..9 {
        tab.apply(&store, text(&format!("w{n}"), &format!("Finding {n}. {}", "It is long. ".repeat(40))));
        tab.apply(&store, step("Read a file", &format!("part-{n}.txt"), ToolStatus::Done));
    }
    tab.apply(&store, limit());
    tab.apply(&store, ended(Outcome::Failed));
    assert!(tab.messages.last().unwrap().text.contains("could not finish this reply. It reached its limit."));
    let switched = |tab: &Tab, line: &str| {
        store.add_message(tab.chat.id, Role::Note, line, &[]).unwrap();
        Tab::open(&store, tab.chat.clone())
    };
    let mut tab = switched(&tab, "Switched from Claude Code to Codex 2");
    let all = |said: &str| (0..9).all(|n| said.contains(&format!("Finding {n}.")) && said.contains(&format!("Step: Read a file: part-{n}.txt")));
    assert!(all(&tab.handover()), "{}", tab.handover());
    tab.sent(&store, "Go on".into());
    tab.apply(&store, text("next", "I begin with part 9."));
    tab.apply(&store, limit());
    tab.apply(&store, ended(Outcome::Failed));
    let mut tab = switched(&tab, "Switched from Codex 2 to Codex 1");
    let said = tab.handover();
    assert!(all(&said) && said.contains("Codex 2: I begin with part 9.") && said.contains("Claude Code: Finding 0.") && !said.contains("I greet you."), "{said}");
    assert!(said.find("Finding 3.") < said.find("part-3.txt") && said.find("part-3.txt") < said.find("Finding 4."), "in their order");
    // Once somebody has finished it, its end is enough.
    exchange(&store, &mut tab, "Go on", &["All nine parts are done."], Outcome::Finished);
    assert!(!all(&tab.handover()) && tab.handover().len() < 3000, "{}", tab.handover());
}

#[test]
fn a_limit_before_the_first_word_leaves_no_line() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Build it".into());
    tab.apply(&store, Event::LimitReached { message: "The limit is reached".into(), resets_at: None });
    tab.apply(&store, ended(Outcome::Failed));
    assert_eq!(texts(&tab), ["Build it"]);
}

/// What does not fit is named, never dropped in silence.
#[test]
fn a_huge_reply_that_was_cut_off_says_what_is_left_out() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    let parts: Vec<String> = (0..20).map(|n| format!("Part {n}: {}", "words ".repeat(1000))).collect();
    exchange(&store, &mut tab, "Build it", &parts.iter().map(String::as_str).collect::<Vec<_>>(), Outcome::Stopped);
    let said = tab.handover();
    assert!(said.contains("Part 19: ") && said.contains("Part 11: ") && !said.contains("Part 10: "), "{}", said.len());
    assert!(said.contains("Left out here, because it is very long: 11 older texts, #2 to #12.") && said.len() < 62_000, "{}", said.len());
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
    assert!(page().contains("- Only real past questions") && page().contains("- Live site: https://a.example.app") && page().contains("### only real past questions please <!-- chat ") && page().contains("): Papers read."), "{}", page());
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

fn texts(tab: &Tab) -> Vec<String> {
    tab.messages.iter().map(|m| m.text.clone()).collect()
}

#[test]
fn a_reply_outlives_the_end_of_vriksh_in_the_middle_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Write a long story".into());
    tab.apply(&store, text("m1", "Once upon a time"));
    tab.apply(&store, step("Run a command", "dir", ToolStatus::Running));
    tab.apply(&store, text("m2", "there was a tree"));
    std::thread::sleep(std::time::Duration::from_millis(2100));
    tab.apply(&store, text("m2", " by a river"));
    // Nothing is told to the tab: this is what a crash or a power cut leaves.
    let id = tab.chat.id;
    std::mem::forget(tab);
    let again = Tab::open(&store, store.chat(id).unwrap().unwrap());
    assert_eq!(texts(&again), ["Write a long story", "Once upon a time", "Run a command\ndir", "there was a tree by a river", INTERRUPTED]);
    let told = again.handover();
    assert!(told.contains("Once upon a time") && told.contains("by a river"), "{told}");
    // Once is enough.
    let again = Tab::open(&store, store.chat(id).unwrap().unwrap());
    assert_eq!(again.messages.len(), 5);
}

#[test]
fn closing_in_the_middle_of_a_reply_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab) = chat(folder.path());
    tab.sent(&store, "Tell me".into());
    tab.apply(&store, text("m1", "The first"));
    tab.apply(&store, text("m1", " half"));
    tab.end(&store);
    let again = Tab::open(&store, store.chat(tab.chat.id).unwrap().unwrap());
    assert_eq!(texts(&again), ["Tell me", "The first half", STOPPED]);
}

#[test]
fn a_turn_that_was_cut_off_keeps_its_notes() {
    for outcome in [Outcome::Stopped, Outcome::Failed] {
        let folder = tempfile::tempdir().unwrap();
        let (store, mut tab) = chat(folder.path());
        tab.sent(&store, "Use SQLite".into());
        tab.apply(&store, text("m1", "Ok.\n```vriksh-notes\n{\"why\": \"decision\", \"decisions\": [\"SQLite, not Postgres\"]}\n```"));
        tab.apply(&store, ended(outcome));
        assert!(std::fs::read_to_string(folder.path().join("project.md")).unwrap().contains("SQLite, not Postgres"), "{outcome:?}");
    }
}

#[test]
fn notes_that_did_not_come_are_asked_for_once_with_the_next_message() {
    const ASK: &str = "no notes of the last turn here could be saved";
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news)
    };
    assert!(!say(&mut tab, "One").contains(ASK));
    tab.sent(&store, "Two".into());
    tab.apply(&store, text("b", "Fine.\n```vriksh-notes\n{\"decisions\": [\"Use SQLite\",, ]}\n```"));
    tab.apply(&store, ended(Outcome::Finished));
    assert_eq!(tab.messages.last().unwrap().text, "Fine.", "the block is hidden");
    assert!(say(&mut tab, "Three").contains(ASK));
    assert!(!say(&mut tab, "Four").contains(ASK));
    tab.sent(&store, "Five".into());
    tab.apply(&store, text("c", "I will use"));
    tab.apply(&store, ended(Outcome::Stopped));
    assert!(say(&mut tab, "Six").contains(ASK));
}

/// A second chat in the same project, with its own agent.
fn second_chat(store: &Store, project: &std::path::Path) -> Tab {
    let mut chat = Chat {
        id: 0, title: "Second".into(), project: project.display().to_string(), agent: AgentKind::Codex,
        account: "codex-1".into(), model: None, effort: None, mode: "ask".into(), conversation: None, open: true,
    };
    chat.id = store.add_chat(&chat).unwrap();
    Tab::open(store, chat)
}

/// The chat after Vriksh was closed and opened. The last words of the old agent do not count as those of the new one.
fn again(store: &Store, mut tab: Tab) -> Tab {
    tab.end(store);
    let mut tab = Tab::open(store, store.chat(tab.chat.id).unwrap().unwrap());
    (0..9).for_each(|_| tab.disconnect());
    tab
}

#[test]
fn an_open_chat_learns_a_decision_of_another_one_once() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news)
    };
    say(&mut tab, "One");
    let mut other = second_chat(&store, folder.path());
    turn(&store, &mut other, "Use PostgreSQL", r#"{"why": "decision", "decisions": ["Use PostgreSQL"], "chat": {"todo": ["Write the tests"]}}"#, || {});
    let said = say(&mut tab, "Two");
    assert!(said.contains("Important decisions:\n- Use PostgreSQL]") && !said.contains("Write the tests"), "{said}");
    assert!(!say(&mut tab, "Three").contains("Vriksh"), "it is told once");
    // Also after a restart, and what the agent wrote itself is no news to it.
    turn(&store, &mut tab, "Short words", r#"{"why": "decision", "instructions": ["Short words"]}"#, || {});
    let mut tab = again(&store, tab);
    let said = say(&mut tab, "Four");
    assert!(!said.contains("PostgreSQL") && !said.contains("Short words"), "{said}");
    // The user takes it back in the other chat.
    let at = other.messages.iter().position(|m| m.page.is_some()).unwrap();
    other.undo_saved(&store, at);
    let said = say(&mut tab, "Five");
    assert!(said.contains("No longer holds:\n- Use PostgreSQL]"), "{said}");
}

#[test]
fn a_line_of_the_memory_that_fits_comes_once_with_a_later_message() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news)
    };
    let mut other = second_chat(&store, folder.path());
    turn(&store, &mut other, "Go", r#"{"why": "learned", "how": ["The export is zipped by pack.rs", "The menu reads flowers.json"]}"#, || {});
    assert!(!say(&mut tab, "Hello there").contains("zipped"));
    let said = say(&mut tab, "Why is the zipped export so large?");
    assert!(said.contains("[How it works now] - The export is zipped by pack.rs") && !said.contains("flowers.json"), "{said}");
    let reply = tab.messages.iter().rfind(|m| m.role == Role::Agent).unwrap();
    let sent = reply.sent_memory.clone().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].1.contains("zipped by pack.rs") && !sent[0].1.contains("flowers.json"));
    let reply_id = reply.id;
    assert!(!say(&mut tab, "And why is the zipped export slow?").contains("[How it works now]"), "it knows it");
    assert!(say(&mut tab, "Which menu has flowers.json?").contains("The menu reads flowers.json"));
    // What it wrote itself is no news to it.
    turn(&store, &mut tab, "Go", r#"{"why": "learned", "how": ["The timer lives in clock.rs"]}"#, || {});
    assert!(!say(&mut tab, "Show the timer of clock.rs").contains("[How it works now]"));
    let reopened = again(&store, tab);
    assert_eq!(reopened.messages.iter().find(|m| m.id == reply_id).unwrap().sent_memory.as_ref(), Some(&sent));
}

#[test]
fn going_on_after_a_break_brings_what_is_open() {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news)
    };
    say(&mut tab, "Hello there");
    turn(&store, &mut tab, "Go", r#"{"why": "decision", "decisions": ["The gate is green"], "chat": {"todo": ["Paint the gate"]}}"#, || {});
    assert!(!say(&mut tab, "continue").contains("Paint the gate"), "it has just said so");
    let hours_ago = |tab: &mut Tab, hours: i64| tab.messages.iter_mut().for_each(|m| m.at -= hours * 3600);
    hours_ago(&mut tab, 5);
    let said = say(&mut tab, "continue");
    assert!(said.contains("Still open from this chat") && said.contains("- To do: Paint the gate") && !said.contains("<!--"), "{said}");
    hours_ago(&mut tab, 5);
    assert!(!say(&mut tab, "Why is the sky so blue today?").contains("Still open"), "it is about something else");
}

#[test]
fn rules_come_again_after_the_agent_shortened_the_conversation() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("project.md"), "<!-- vriksh:limits -->\n- Never touch art/\n<!-- /vriksh:limits -->\n").unwrap();
    let (store, mut tab, programs, tell, news) = with_agent(folder.path());
    let given = || std::fs::read_to_string(folder.path().join("given.txt")).unwrap().matches("- Never touch art/").count();
    std::fs::write(folder.path().join("given.txt"), "").unwrap();
    let say = |tab: &mut Tab, words: &str| {
        tab.draft = words.into();
        assert!(tab.send(&store, &programs, &tell));
        until_done(&store, tab, &programs, &tell, &news);
        given()
    };
    assert_eq!((say(&mut tab, "One"), say(&mut tab, "Two")), (1, 1));
    tab.apply(&store, Event::Shortened);
    // Vriksh may be closed before the next message.
    let mut tab = again(&store, tab);
    assert_eq!((say(&mut tab, "Three"), say(&mut tab, "Four")), (2, 2));
    // It happens at the beginning of a turn too, before the first word: what came with that message may be gone.
    tab.sent(&store, "Five".into());
    tab.apply(&store, Event::Shortened);
    tab.apply(&store, text("m", "Fine."));
    tab.apply(&store, ended(Outcome::Finished));
    assert_eq!((say(&mut tab, "Six"), say(&mut tab, "/compact"), say(&mut tab, "Seven")), (3, 3, 4));
}
