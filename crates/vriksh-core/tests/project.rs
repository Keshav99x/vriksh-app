use vriksh_core::agent::AgentKind;
use vriksh_core::memory::{record, split_notes, undo, Notes, Recipe, Task};
use vriksh_core::store::{Chat, Role, Store};
use vriksh_core::{images, memory};
use std::fs;
use std::path::Path;

fn task(asked: &str) -> Task<'_> {
    Task { when: "2026-12-24 13:44", agent: "Codex 1 · gpt-6.2-sol", asked, outcome: "finished", chat: 1, title: "Video" }
}

fn page(project: &Path) -> String {
    fs::read_to_string(project.join(memory::FILE)).unwrap()
}

#[test]
fn makes_a_labelled_page_and_adds_each_task() {
    let folder = tempfile::tempdir().unwrap();
    let notes = Notes {
        preferences: vec!["Simple words".into()],
        state: "Tabs work".into(),
        worked: vec!["24 fps".into()],
        ..Notes::default()
    };
    record(folder.path(), &task("Make\na video"), &notes).unwrap();
    record(folder.path(), &task("Second"), &notes).unwrap();
    let page = page(folder.path());
    let there: Vec<&str> = page.lines().filter_map(|line| line.strip_prefix("## ")).collect();
    assert_eq!(there, ["Preferences", "Current state", "What worked", "Log"], "in their order, and only those that have something");
    assert_eq!(page.matches("- Simple words").count(), 1);
    assert_eq!(page.matches("- 24 fps (2026-12-24)").count(), 1);
    assert!(page.contains("· Make a video · finished"));
    assert!(page.find("Second").unwrap() < page.find("Make a video").unwrap());
}

#[test]
fn keeps_what_the_user_wrote_and_can_undo() {
    let folder = tempfile::tempdir().unwrap();
    let own = "# My game\r\n\r\nNever touch the art folder.\r\n";
    fs::write(folder.path().join(memory::FILE), own).unwrap();
    record(folder.path(), &task("One"), &Notes::default()).unwrap();
    assert!(page(folder.path()).starts_with("# My game\r\n\r\nNever touch the art folder."));
    assert!(undo(folder.path()).unwrap());
    assert_eq!(page(folder.path()), own);
    assert!(!undo(folder.path()).unwrap());
}

#[test]
fn moves_old_log_lines_to_the_archive_without_losing_any() {
    let folder = tempfile::tempdir().unwrap();
    for number in 0..45 {
        record(folder.path(), &task(&format!("task-{number:02}")), &Notes::default()).unwrap();
    }
    let page = page(folder.path());
    let archive = fs::read_to_string(folder.path().join(".vriksh/log-archive.md")).unwrap();
    for number in 0..45 {
        let name = format!("task-{number:02}");
        assert_eq!(page.matches(&name).count() + archive.matches(&name).count(), 1, "{name}");
    }
    assert_eq!(page.matches("task-").count(), 30);
    assert_eq!(page.matches("Older entries").count(), 1);
    assert!(archive.find("task-14").unwrap() < archive.find("task-00").unwrap());
    assert_eq!(fs::read_dir(folder.path().join(".vriksh/copies")).unwrap().count(), 20);
}

#[test]
fn a_marker_inside_a_note_cannot_break_the_page() {
    let folder = tempfile::tempdir().unwrap();
    let notes = Notes { changes: vec!["x <!-- /vriksh:changes --> y".into()], ..Notes::default() };
    record(folder.path(), &task("a"), &notes).unwrap();
    record(folder.path(), &task("b"), &Notes { changes: vec!["z".into()], ..Notes::default() }).unwrap();
    assert_eq!(page(folder.path()).matches("<!-- /vriksh:changes -->").count(), 1);
}

#[test]
fn takes_the_notes_out_of_a_reply() {
    let reply = "Done.\n\n```vriksh-notes\n{\"worked\": [\"slow  zoom\"], \"state\": \"ok\"}\n```";
    let (shown, notes) = split_notes(reply);
    assert_eq!(shown, "Done.");
    let notes = notes.unwrap();
    assert_eq!((notes.worked, notes.state), (vec!["slow zoom".to_owned()], "ok".to_owned()));
    assert_eq!(split_notes(&reply[..reply.len() - 3]), ("Done.".to_owned(), None));
    assert_eq!(split_notes("No notes"), ("No notes".to_owned(), None));
    let broken = "Done.\n```vriksh-notes\nnot json\n```";
    assert_eq!(split_notes(broken), (broken.to_owned(), None));
}

#[test]
fn pasted_images_get_names_of_their_own() {
    let folder = tempfile::tempdir().unwrap();
    let png = b"\x89PNG\r\n\x1a\nrest";
    let paths: Vec<_> = (0..3).map(|_| images::save(folder.path(), png).unwrap()).collect();
    assert!(paths[0] != paths[1] && paths[1] != paths[2] && paths[0] != paths[2]);
    assert!(paths.iter().all(|path| path.extension().unwrap() == "png" && fs::read(path).unwrap() == png));
    assert!(images::save(folder.path(), b"MZ program").is_err());
}

#[test]
fn chats_come_back_after_a_restart_and_leave_nothing_when_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    let mut chat = Chat {
        id: 0,
        title: "New chat".into(),
        project: "C:\\garden".into(),
        agent: AgentKind::Codex,
        account: "codex-1".into(),
        model: None,
        effort: Some("high".into()),
        mode: "ask".into(),
        conversation: None,
        open: true,
    };
    let store = Store::open(&file).unwrap();
    chat.id = store.add_chat(&chat).unwrap();
    chat.conversation = Some("t1".into());
    store.save_chat(&chat).unwrap();
    for number in 0..5 {
        store.add_message(chat.id, Role::User, &number.to_string(), &["a.png".into()]).unwrap();
    }
    drop(store);
    let store = Store::open(&file).unwrap();
    assert_eq!(store.chats().unwrap(), [chat.clone()]);
    let last = store.messages(chat.id, None, 2).unwrap();
    assert_eq!(last.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["3", "4"]);
    assert_eq!(last[0].images, ["a.png"]);
    assert_eq!(store.messages(chat.id, Some(last[0].id), 9).unwrap().len(), 3);
    store.delete_chat(chat.id).unwrap();
    assert!(store.messages(chat.id, None, 9).unwrap().is_empty());
}

#[test]
fn a_recipe_gets_a_file_a_link_and_one_undo() {
    let folder = tempfile::tempdir().unwrap();
    let reply = r#"Saved.
```vriksh-notes
{"recipe": {"title": "Soft: zoom / intro", "goal": "A calm intro", "sample": "ref.png", "settings": ["24 fps"],
 "steps": ["Draw", "Zoom"], "rejected": ["Fast zoom: made it hectic"]}}
```"#;
    let notes = split_notes(reply).1.unwrap();
    assert_eq!(notes.recipe.as_ref().unwrap().sample, ["ref.png"]);
    record(folder.path(), &task("a"), &notes).unwrap();
    record(folder.path(), &task("b"), &notes).unwrap();
    let first = folder.path().join("recipes/recipe-soft-zoom-intro.md");
    let second = folder.path().join("recipes/recipe-soft-zoom-intro-2.md");
    let text = fs::read_to_string(&second).unwrap();
    for part in ["## Goal\n\nA calm intro", "- 24 fps", "2. Zoom", "- Fast zoom: made it hectic", "## Style\n\nNot noted."] {
        assert!(text.contains(part), "{part}");
    }
    // The one with the same title takes its place, and the old one is put aside.
    assert!(!first.exists() && second.is_file());
    assert!(page(folder.path()).contains("- [Soft: zoom / intro](recipes/recipe-soft-zoom-intro-2.md): A calm intro (2026-12-24)"));
    assert_eq!(page(folder.path()).matches("](recipes/").count(), 1);
    assert!(undo(folder.path()).unwrap());
    assert!(first.is_file() && !second.exists() && page(folder.path()).contains("recipes/recipe-soft-zoom-intro.md"));
    let again = record(folder.path(), &task("c"), &notes).unwrap();
    assert!(!first.exists() && memory::take_back(folder.path(), &again).unwrap() && first.is_file());
    assert!(page(folder.path()).contains("recipes/recipe-soft-zoom-intro.md"));
}

#[test]
fn odd_recipe_titles_stay_inside_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    for title in ["../../out", "con", "???", "C:\\x"] {
        let recipe = Recipe { title: title.into(), goal: "g".into(), ..Recipe::default() };
        record(folder.path(), &task("a"), &Notes { recipe: Some(recipe), ..Notes::default() }).unwrap();
    }
    assert_eq!(fs::read_dir(folder.path().join("recipes")).unwrap().count(), 4);
}

#[test]
fn without_a_chosen_folder_nothing_is_written() {
    use vriksh_core::{images, memory};
    let png = b"\x89PNG\r\n\x1a\n1234";
    for project in ["", "made-up-folder", "./made-up-folder"].map(std::path::Path::new) {
        let entry = memory::Entry { when: "2026-12-24".into(), agent: "Codex".into(), asked: "Hello".into(), outcome: "Finished".into(), ..memory::Entry::default() };
        assert!(entry.write(project).is_err() && memory::undo(project).is_err());
        assert!(memory::private_folder(project).is_err() && images::save(project, png).is_err());
    }
    for name in ["project.md", "recipes", ".vriksh", "pasted-images", "made-up-folder"] {
        assert!(!std::path::Path::new(name).exists(), "{name}");
    }
}

/// The app was called CombiAgent before.
#[test]
fn a_project_from_before_the_new_name_goes_on_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    fs::create_dir(project.join(".combiagent")).unwrap();
    let old = "# Mine\n\n## Preferences\n\n<!-- combiagent:preferences -->\n- Short words\n<!-- /combiagent:preferences -->\n";
    fs::write(project.join(memory::FILE), old).unwrap();
    let notes = Notes { preferences: vec!["Short words".into(), "No teal".into()], ..Notes::default() };
    record(project, &task("One"), &notes).unwrap();
    let new = page(project);
    assert_eq!((new.matches("## Preferences").count(), new.matches("- Short words").count()), (1, 1));
    let inside = new.split("combiagent:preferences -->").nth(1).unwrap();
    assert!(inside.contains("- No teal"));
    assert!(project.join(".combiagent/copies").is_dir() && !project.join(".vriksh").exists());
    assert!(undo(project).unwrap());
    assert_eq!(page(project), old);
}

#[test]
fn an_old_conversation_may_still_write_the_old_block() {
    let block = |name: &str| format!("Done.\n```{name}-notes\n{{\"state\": \"{name}\"}}\n```");
    for name in ["vriksh", "combiagent"] {
        let (shown, notes) = split_notes(&block(name));
        assert_eq!((shown.as_str(), notes.unwrap().state.as_str()), ("Done.", name));
    }
    // The last one counts, whichever name it has.
    assert_eq!(split_notes(&format!("{}\n{}", block("combiagent"), block("vriksh"))).1.unwrap().state, "vriksh");
}

#[test]
fn one_task_can_be_taken_back_and_the_rest_stays() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let own = "# My game\n\nNever touch the art folder.\n";
    fs::write(project.join(memory::FILE), own).unwrap();
    assert!(memory::is_the_users(project));
    let notes = |state: &str, change: &str| Notes { why: "files".into(), state: state.into(), changes: vec![change.into()], ..Notes::default() };
    let line = |state: &str| format!("- **Video** (2026-12-24): {state} <!-- chat 1 -->");
    let first = record(project, &task("One"), &notes("Half done", "The menu")).unwrap();
    assert!(!memory::is_the_users(project));
    let second = record(project, &task("Two"), &notes("Done", "The sound")).unwrap();
    let state = second.parts.iter().find(|p| p.title() == "Current state").unwrap();
    assert_eq!((state.added.as_slice(), state.gone.as_slice()), ([line("Done")].as_slice(), [line("Half done")].as_slice()));

    assert!(memory::take_back(project, &second).unwrap());
    let now = page(project);
    assert!(now.contains("Half done") && now.contains("The menu") && !now.contains("The sound") && !now.contains("Two"));
    assert!(!memory::take_back(project, &second).unwrap(), "only once");
    assert!(memory::take_back(project, &first).unwrap());
    assert_eq!(page(project), own, "nothing of Vriksh is left");

    // A page that Vriksh made goes with its last line.
    fs::remove_file(project.join(memory::FILE)).unwrap();
    let only = record(project, &task("One"), &notes("", "The menu")).unwrap();
    assert!(memory::take_back(project, &only).unwrap() && !project.join(memory::FILE).exists());
}

#[test]
fn a_separate_page_leaves_the_users_own_alone() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path().join("a");
    fs::create_dir(&project).unwrap();
    let own = "My own words\n";
    fs::write(project.join(memory::FILE), own).unwrap();
    memory::keep_apart(&project).unwrap();
    let recipe = Recipe { title: "Calm".into(), goal: "g".into(), ..Recipe::default() };
    let notes = Notes { preferences: vec!["Short words".into()], recipe: Some(recipe), ..Notes::default() };
    record(&project, &task("One"), &notes).unwrap();
    assert_eq!(page(&project), own);
    let apart = fs::read_to_string(project.join(".vriksh/project.md")).unwrap();
    assert!(apart.contains("- Short words") && project.join(".vriksh/recipes/recipe-calm.md").is_file());
    let said = memory::opening("a", &project.display().to_string(), &[]);
    assert!(said.contains("Short words") && said.contains("More is in .vriksh/project.md") && said.contains("user's own"), "{said}");

    // It moves with the project, also to a folder with a page of the user.
    let new = folder.path().join("b");
    fs::create_dir(&new).unwrap();
    fs::write(new.join(memory::FILE), own).unwrap();
    memory::carry_over(&project, &new).unwrap();
    assert_eq!((page(&new), fs::read_to_string(new.join(".vriksh/project.md")).unwrap()), (own.into(), apart));
}

fn started(project: &Path) -> String {
    memory::opening("Test site", &project.display().to_string(), &[])
}

#[test]
fn key_facts_stay_until_the_same_thing_gets_a_new_value() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let facts = |reply: &str| split_notes(&format!("```vriksh-notes\n{{\"facts\": {reply}, \"state\": \"x {}\"}}\n```", reply.len())).1.unwrap();
    record(project, &task("a"), &facts(r#"{"Live site": "https://test.example.app", "Goal": "A mock test for one student", "Exam time": "120 minutes"}"#)).unwrap();
    for n in 0..20 {
        record(project, &task("b"), &Notes { state: format!("Step {n}"), changes: vec![format!("Change {n}")], worked: vec![format!("Way {n}")], ..Notes::default() }).unwrap();
    }
    let said = started(project);
    assert!(said.contains("Key facts:\n- Goal: A mock test for one student\n") && said.contains("- Live site: https://test.example.app\n"), "{said}");
    // Another way of writing the name, and the same address under another name.
    let saved = record(project, &task("c"), &facts(r#"["exam TIME: 180 minutes", "Website: https://test.example.app"]"#)).unwrap();
    let part = saved.parts.iter().find(|p| p.title() == "Key facts").unwrap();
    assert_eq!((part.added.as_slice(), part.gone.as_slice()), (["- exam TIME: 180 minutes".to_owned()].as_slice(), ["- Exam time: 120 minutes".to_owned()].as_slice()));
    let said = started(project);
    assert!(said.contains("180 minutes") && !said.contains("120 minutes") && said.matches("test.example.app").count() == 1, "{said}");

    // There is an end to it, but nothing that is there makes room, and what does not fit is not lost.
    let many = Notes { facts: (0..40).map(|n| (format!("Choice {n}"), format!("some words about {n} ").repeat(20))).collect(), ..Notes::default() };
    record(project, &task("d"), &many).unwrap();
    let said = started(project);
    let list = said.split("Key facts:\n").nth(1).unwrap().split("Current state:").next().unwrap();
    assert!(list.len() < 1200 && list.contains("Goal") && list.contains("180 minutes"), "{} {list}", list.len());
    assert!(page(project).contains("- Choice 39: some words") || fs::read_to_string(project.join(".vriksh/changes-archive.md")).unwrap().contains("Choice 39"));
}

#[test]
fn each_chat_has_its_own_state() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    fs::write(project.join(memory::FILE), "# P\n\n## Current state\n\n<!-- vriksh:state -->\nThe papers are read.\nTwo are left.\n<!-- /vriksh:state -->\n").unwrap();
    let write = |chat: i64, title: &str, state: &str| {
        let task = Task { chat, title, ..task("x") };
        record(project, &task, &Notes { state: state.into(), ..Notes::default() }).unwrap();
        started(project).split("Current state:\n").nth(1).unwrap().split("\nMore is").next().unwrap().to_owned()
    };
    assert_eq!(write(3, "Website", "The page works."), "- **Website** (2026-12-24): The page works.\n- **Earlier**: The papers are read. Two are left.");
    assert_eq!(write(5, "Formulas", "Half done."), "- **Formulas** (2026-12-24): Half done.\n- **Website** (2026-12-24): The page works.\n- **Earlier**: The papers are read. Two are left.");
    let now = write(3, "Website", "It is online.");
    assert!(now.starts_with("- **Website** (2026-12-24): It is online.\n- **Formulas** (2026-12-24): Half done.\n") && !now.contains("The page works"), "{now}");
    for chat in 10..14 {
        write(chat, "New", &format!("Work {chat}"));
    }
    let now = write(14, "Last", &"long words ".repeat(200));
    assert!(now.lines().count() == 4 && now.len() < 700, "{now}");
    let old = fs::read_to_string(project.join(".vriksh/state-archive.md")).unwrap();
    assert!(["The papers are read", "Half done", "It is online"].iter().all(|line| old.contains(line)), "{old}");
}

#[test]
fn an_outdated_line_makes_room_and_is_put_aside() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let first = Notes { preferences: vec!["At least 3 questions per chapter".into()], worked: vec!["Timer runs in the page".into(), "Timer colour is red".into()], ..Notes::default() };
    record(project, &task("a"), &first).unwrap();
    // Said on another day, it is still the same.
    record(project, &Task { when: "2026-12-25 10:00", ..task("b") }, &first).unwrap();
    assert_eq!(page(project).matches("Timer runs in the page").count(), 1);
    // Without a newer wish, a wish of the user stays. Two lines that begin the same both stay.
    let gone = |outdated: &[&str], preferences: &[&str]| Notes { outdated: outdated.iter().map(|s| (*s).into()).collect(), preferences: preferences.iter().map(|s| (*s).into()).collect(), worked: vec!["Timer runs on the server".into()], ..Notes::default() };
    record(project, &task("c"), &gone(&["At least 3 questions", "Timer"], &[])).unwrap();
    assert!(page(project).contains("At least 3") && page(project).contains("runs in the page"));
    let saved = record(project, &task("d"), &gone(&["at least 3 questions", "Timer runs in"], &["At least 5 questions per chapter"])).unwrap();
    let now = page(project);
    assert!(now.contains("At least 5") && !now.contains("At least 3") && !now.contains("runs in the page"), "{now}");
    assert!(fs::read_to_string(project.join(".vriksh/worked-archive.md")).unwrap().contains("Timer runs in the page"));
    assert!(memory::take_back(project, &saved).unwrap() && page(project).contains("- At least 3 questions per chapter"));
}

#[test]
fn notes_stay_few_and_short_and_hold_no_key() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let notes = Notes { worked: (0..9).map(|n| format!("Way {n} {}", "of many words ".repeat(60))).collect(), changes: vec!["Set API_KEY=swordfish77 there".into()], ..Notes::default() };
    record(project, &task("password: hunter2"), &notes).unwrap();
    let now = page(project);
    assert!(now.matches("- Way").count() == 3 && now.lines().all(|l| l.chars().count() < 260), "{now}");
    assert!(!now.contains("swordfish77") && !now.contains("hunter2"), "{now}");
    assert!(memory::may_be_wish("only real past questions, at least 3 per chapter") && memory::may_be_wish("and don\u{2019}t ask me for small things"));
    assert!(!memory::may_be_wish("Make the button blue") && !memory::may_be_wish("Look at the nevertheless page"));
}
