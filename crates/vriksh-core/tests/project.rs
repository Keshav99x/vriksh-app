use vriksh_core::agent::AgentKind;
use vriksh_core::memory::{record, split_notes, undo, Entry, Notes, Recipe, Task};
use vriksh_core::store::{Chat, Role, Store};
use vriksh_core::{images, memory, relevant};
use std::fs;
use std::path::Path;

fn task(asked: &str) -> Task<'_> {
    Task { when: "2026-12-24 13:44", agent: "Codex 1 · gpt-6.2-sol", asked, outcome: "finished", chat: 1, title: "Video" }
}

fn page(project: &Path) -> String {
    fs::read_to_string(project.join(memory::FILE)).unwrap()
}

fn context(project: &Path) -> String {
    fs::read_to_string(project.join(memory::CONTEXT)).unwrap_or_default()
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
    let (page, context) = (page(folder.path()), context(folder.path()));
    let there = |page: &str| page.lines().filter_map(|line| line.strip_prefix("## ").map(str::to_owned)).collect::<Vec<_>>();
    assert_eq!(there(&page), ["Active instructions", "Chats"], "in their order, and only those that have something");
    assert_eq!(there(&context), ["What worked", "Log"]);
    assert_eq!(page.matches("- Simple words").count(), 1);
    assert!(page.contains("### Video <!-- chat 1 -->\n- Now (2026-12-24): Tabs work\n"), "{page}");
    assert_eq!(context.matches("- 24 fps (2026-12-24)").count(), 1);
    assert!(context.contains("· Make a video · finished"));
    assert!(context.find("Second").unwrap() < context.find("Make a video").unwrap());
}

#[test]
fn keeps_what_the_user_wrote_and_can_undo() {
    let folder = tempfile::tempdir().unwrap();
    let own = "# My game\r\n\r\nNever touch the art folder.\r\n";
    fs::write(folder.path().join(memory::FILE), own).unwrap();
    record(folder.path(), &task("One"), &Notes { limits: vec!["No new pages".into()], ..Notes::default() }).unwrap();
    assert!(page(folder.path()).starts_with("# My game\r\n\r\nNever touch the art folder.") && !context(folder.path()).is_empty());
    assert!(undo(folder.path()).unwrap());
    assert_eq!((page(folder.path()).as_str(), context(folder.path()).as_str()), (own, ""));
    assert!(!undo(folder.path()).unwrap());
}

#[test]
fn moves_old_log_lines_to_the_archive_without_losing_any() {
    let folder = tempfile::tempdir().unwrap();
    for number in 0..45 {
        record(folder.path(), &task(&format!("task-{number:02}")), &Notes::default()).unwrap();
    }
    let page = context(folder.path());
    let archive = fs::read_to_string(folder.path().join(".vriksh/log-archive.md")).unwrap();
    for number in 0..45 {
        let name = format!("task-{number:02}");
        assert_eq!(page.matches(&name).count() + archive.matches(&name).count(), 1, "{name}");
    }
    assert_eq!(page.matches("task-").count(), 30);
    assert_eq!(page.matches("Older entries").count(), 1);
    assert!(archive.find("task-14").unwrap() < archive.find("task-00").unwrap());
    let copies = fs::read_dir(folder.path().join(".vriksh/copies")).unwrap();
    assert_eq!(copies.flatten().filter(|file| file.path().extension().unwrap() == "md").count(), 20);
}

#[test]
fn a_marker_inside_a_note_cannot_break_the_page() {
    let folder = tempfile::tempdir().unwrap();
    let notes = Notes { changes: vec!["x <!-- /vriksh:changes --> y".into()], ..Notes::default() };
    record(folder.path(), &task("a"), &notes).unwrap();
    record(folder.path(), &task("b"), &Notes { changes: vec!["z".into()], ..Notes::default() }).unwrap();
    assert_eq!(context(folder.path()).matches("<!-- /vriksh:changes -->").count(), 1);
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
    assert_eq!(split_notes(&format!("{broken}\nBye.")), ("Done.\n\nBye.".to_owned(), None), "the user never sees it");
    assert!(memory::broken_notes(broken) && memory::broken_notes(&reply[..reply.len() - 3]) && !memory::broken_notes(reply) && !memory::broken_notes("Done."));
}

#[test]
fn one_damaged_file_never_hides_the_rules_of_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let primary = folder.path().display().to_string();
    let notes = Notes { instructions: vec!["Never deploy on Fridays".into()], ..Notes::default() };
    record(folder.path(), &task("a"), &notes).unwrap();
    let told = || memory::opening("Shop", &primary, &[], 1);
    assert!(told().contains("Never deploy on Fridays"));

    // One letter that an older editor saved in its own way.
    let page = folder.path().join("project.md");
    let good = fs::read(&page).unwrap();
    let odd = [&good[..], b"\n- Caf\xe9 opens at 9\n"].concat();
    fs::write(&page, &odd).unwrap();
    assert!(told().contains("Never deploy on Fridays") && told().contains("Caf\u{e9} opens at 9") && memory::unreadable(folder.path()).is_none());
    let refused = record(folder.path(), &task("b"), &notes).unwrap_err().to_string();
    assert!(refused.contains("UTF-8"), "{refused}");
    assert_eq!(fs::read(&page).unwrap(), odd, "it is never written back changed");
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(String::from_utf8(good.clone()).unwrap().encode_utf16().flat_map(u16::to_le_bytes)).collect();
    fs::write(&page, wide).unwrap();
    assert!(told().contains("Never deploy on Fridays"));

    // A folder of that name cannot be read at all, whatever the system.
    fs::write(&page, good).unwrap();
    let context = folder.path().join("context.md");
    let _ = fs::remove_file(&context);
    fs::create_dir(&context).unwrap();
    assert!(told().contains("Never deploy on Fridays"));
    let why = memory::unreadable(folder.path()).unwrap();
    assert!(why.contains("context.md") && !why.contains("project.md") && told().contains("context.md"), "{why}");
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
    assert_eq!((new.matches("## Active instructions").count(), new.matches("## Preferences").count(), new.matches("- Short words").count()), (1, 0, 1));
    assert!(new.starts_with("# Mine\n") && new.contains("- Short words\n- No teal\n"), "{new}");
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
    let line = |state: &str| format!("- Now (2026-12-24): {state}");
    let first = record(project, &task("One"), &notes("Half done", "The menu")).unwrap();
    assert!(!memory::is_the_users(project));
    let second = record(project, &task("Two"), &notes("Done", "The sound")).unwrap();
    let state = second.parts.iter().find(|p| p.title() == "This chat").unwrap();
    assert_eq!((state.added.as_slice(), state.gone.as_slice()), ([line("Done")].as_slice(), [line("Half done")].as_slice()));

    assert!(memory::take_back(project, &second).unwrap());
    let now = page(project) + &context(project);
    assert!(now.contains("Half done") && now.contains("The menu") && !now.contains("The sound") && !now.contains("Two"));
    assert!(!memory::take_back(project, &second).unwrap(), "only once");
    assert!(memory::take_back(project, &first).unwrap());
    assert_eq!((page(project).as_str(), project.join(memory::CONTEXT).exists()), (own, false), "nothing of Vriksh is left");

    // A page that Vriksh made goes with its last line.
    fs::remove_file(project.join(memory::FILE)).unwrap();
    let only = record(project, &task("One"), &notes("Begun", "The menu")).unwrap();
    assert!(memory::take_back(project, &only).unwrap() && !project.join(memory::FILE).exists() && !project.join(memory::CONTEXT).exists());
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
    let said = memory::opening("a", &project.display().to_string(), &[], 1);
    assert!(said.contains("Short words") && said.contains("More is in .vriksh/context.md") && said.contains("user's own"), "{said}");

    // It moves with the project, also to a folder with a page of the user.
    let new = folder.path().join("b");
    fs::create_dir(&new).unwrap();
    fs::write(new.join(memory::FILE), own).unwrap();
    memory::carry_over(&project, &new).unwrap();
    assert_eq!((page(&new), fs::read_to_string(new.join(".vriksh/project.md")).unwrap()), (own.into(), apart));
}

fn started(project: &Path) -> String {
    memory::opening("Test site", &project.display().to_string(), &[], 1)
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
    let list = said.split("Key facts:\n").nth(1).unwrap().split("This chat:").next().unwrap();
    assert!(list.len() < 3700 && list.contains("Goal") && list.contains("180 minutes"), "{} {list}", list.len());
    assert!((context(project) + &fs::read_to_string(project.join(".vriksh/changes-archive.md")).unwrap_or_default()).contains("Choice 39"));
}

fn noted(json: &str) -> Notes {
    split_notes(&format!("Done.\n```vriksh-notes\n{json}\n```")).1.unwrap_or_else(|| panic!("not read: {json}"))
}

#[test]
fn two_facts_may_have_the_same_value_and_a_wrong_one_can_go() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    record(project, &task("a"), &noted(r#"{"facts": {"Dev port": "3000", "Prod port": "8080", "Test site": "https://test.example.app", "Old site": "https://old.example.app"}}"#)).unwrap();
    record(project, &task("b"), &noted(r#"{"facts": {"Prod port": "3000", "Spare port": 3000, "Old site": "https://test.example.app"}}"#)).unwrap();
    let said = started(project);
    for line in ["- Dev port: 3000\n", "- Prod port: 3000\n", "- Spare port: 3000\n", "- Old site: https://test.example.app\n"] {
        assert!(said.contains(line), "{line}{said}");
    }
    let saved = record(project, &task("c"), &noted(r#"{"facts": {"Dev port": "4000"}, "outdated": ["Spare port", "Old site: https"]}"#)).unwrap();
    let said = started(project);
    assert!(said.contains("- Dev port: 4000\n") && !said.contains("Spare port") && !said.contains("Old site"), "{said}");
    // It is told and can be taken back like everything else.
    let part = saved.parts.iter().find(|p| p.title() == "Key facts").unwrap();
    assert_eq!((part.added.len(), part.gone.len()), (1, 3));
    assert!(context(project).contains("No longer: Spare port: 3000"));
}

#[test]
fn notes_in_a_slightly_other_form_are_not_lost() {
    let notes = noted(r#"{"decisions": "Use blue", "facts": {"Dark theme": true, "Beta": false, "Port": 80}, "chat": {"todo": "Write tests"}}"#);
    assert_eq!((notes.decisions.as_slice(), notes.chat.todo.as_slice()), (["Use blue".to_owned()].as_slice(), ["Write tests".to_owned()].as_slice()));
    let has = |name: &str, value: &str| notes.facts.contains(&(name.to_owned(), value.to_owned()));
    assert!(has("Dark theme", "yes") && has("Beta", "no") && has("Port", "80"), "{:?}", notes.facts);
    // Commas too many, a line that breaks inside of the words, and words around it.
    let notes = noted("Here they are:\n{\"decisions\": [\"Use blue, }\",\n],\n\"state\": \"One\ntwo, ]\",\n}");
    assert_eq!((notes.decisions[0].as_str(), notes.state.as_str()), ("Use blue, }", "One two, ]"));
    assert!(split_notes("```vriksh-notes\n{\"decisions\": [\n```").1.is_none());
}

#[test]
fn older_lines_are_not_sent_but_found_when_they_fit() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    for n in 0..45 {
        let failed = if n == 1 { "The parser choked on umlauts, reading as UTF-8 fixed it".to_owned() } else { format!("Error {n} came up") };
        let changes = if n == 2 { "Exports are zipped by pack.rs".to_owned() } else { format!("Change {n}") };
        record(project, &task("a"), &Notes { failed: vec![failed], changes: vec![changes], ..Notes::default() }).unwrap();
    }
    let said = started(project);
    let errors = |said: &str| said.lines().filter(|line| line.starts_with("- Error ")).count();
    assert!(errors(&said) == 12 && said.contains("Error 44 ") && said.contains("Errors and resolutions (the newest 12 of 30):"), "{said}");
    // Both went out of the pages long ago.
    let pieces = memory::context_pieces(project);
    let found = |message: &str| relevant::pick(&pieces, message, 600).into_iter().map(|at| format!("{}: {}", pieces[at].place, pieces[at].text)).collect::<Vec<_>>().join("\n");
    assert!(found("why does the parser fail with umlauts?").contains("Errors and resolutions, older: - The parser choked"));
    assert!(found("zip the exported files").contains("Changes, older: - Exports are zipped"));
    // Those on the page that were not sent are found too.
    assert!(found("error 20").contains("Error 20 "));
}

#[test]
fn many_lines_of_one_task_are_kept_beside() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let many = |word: &str| (0..5).map(|n| format!("{word} number {n}")).collect::<Vec<_>>();
    record(project, &task("a"), &Notes { changes: many("Change"), worked: many("Way"), ..Notes::default() }).unwrap();
    let shown = context(project);
    for line in ["Change number 2", "Also: Change number 3", "Also: Change number 4", "Way number 2", "Also: Way number 4"] {
        assert!(shown.contains(&format!("- {line} (")), "{line}: {shown}");
    }
}

#[test]
fn an_agent_gets_the_part_of_its_own_chat_and_only_the_names_of_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let write = |chat: i64, title: &str, notes: &str| {
        let notes = split_notes(&format!("```vriksh-notes\n{notes}\n```")).1.unwrap();
        record(project, &Task { chat, title, ..task("x") }, &notes).unwrap()
    };
    let told = |chat: i64| memory::opening("P", &project.display().to_string(), &[], chat);
    write(3, "Website", r#"{"chat": {"objective": "A quiz page", "todo": ["Build the timer", "Put it online"], "decisions": ["Blue background"], "rejected": ["React: too heavy"]}, "state": "Begun."}"#);
    write(5, "Film", r#"{"chat": {"objective": "A launch film", "todo": ["Render scene 2"]}, "limits": ["Never touch art/"]}"#);
    let said = told(3);
    assert!(said.contains("This chat:\n- Objective: A quiz page\n- Decision: Blue background\n- Rejected: React: too heavy\n- To do: Build the timer\n- To do: Put it online\n- Now (2026-12-24): Begun.\nOther chats have their own parts there: Film."), "{said}");
    assert!(said.contains("Restrictions and permissions:\n- Never touch art/") && !said.contains("Render scene 2") && !said.contains("<!--"), "{said}");
    assert!(told(5).contains("Render scene 2") && !told(5).contains("timer") && told(9).contains("Film; Website"));

    // A finished task, a new objective and a choice that was changed.
    let saved = write(3, "Website", r##"{"chat": {"objective": "A quiz app", "done": ["Build the timer"], "decisions": ["Background #181818"]}, "outdated": ["Blue background"]}"##);
    let said = told(3);
    assert!(said.contains("- Objective: A quiz page\n- Objective now: A quiz app\n- Decision: Background #181818\n") && !said.contains("Blue") && !said.contains("timer"), "{said}");
    assert!(context(project).contains("- Done: Build the timer (2026-12-24)") && context(project).contains("- No longer: Decision: Blue background"), "{}", context(project));
    assert!(memory::open_tasks(project, 3).contains("Put it online") && !memory::open_tasks(project, 3).contains("timer"));
    assert!(memory::take_back(project, &saved).unwrap() && told(3).contains("Blue background") && told(3).contains("Build the timer") && !told(3).contains("quiz app"));
}

/// The shape of a page of version 0.17, with text of the user's own around it.
#[test]
fn a_page_of_an_earlier_version_is_rearranged_and_no_line_is_lost() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let part = |app: &str, key: &str, title: &str, text: &str| format!("## {title}\n\n_About it._\n\n<!-- {app}:{key} -->\n{text}\n<!-- /{app}:{key} -->\n\n");
    let own = format!("# My handover\n\n{}## Rules\n\nNever commit keys.\n\n", "A long line of mine about how it is built.\n".repeat(90));
    let old = [
        own.clone(),
        part("combiagent", "instructions", "Instructions", "- Rust only"),
        part("combiagent", "preferences", "Preferences", "- Short words"),
        part("vriksh", "facts", "Key facts", "- Goal: A film"),
        part("combiagent", "state", "Current state", "- **Film** (2026-12-24): Scene 2 is next. <!-- chat 3 -->\n- **Earlier**: The papers are read. <!-- chat earlier -->"),
        part("combiagent", "changes", "Changes", "- Cut scene 1 (2026-12-23)\n\nOlder entries: [changes](.vriksh/changes-archive.md)"),
        part("combiagent", "worked", "What worked", "- Slow zoom"),
        part("combiagent", "recipes", "Recipes", "- [Calm](recipes/recipe-calm.md): g"),
        part("combiagent", "failed", "What did not work", "- Fast zoom"),
        part("combiagent", "log", "Log", "- A task"),
    ].concat();
    fs::write(project.join(memory::FILE), &old).unwrap();
    // It is told in the new way at once, and written with the next note.
    let said = memory::opening("P", &project.display().to_string(), &[], 3);
    assert_eq!(page(project), old);
    assert!(said.contains("Active instructions:\n- Rust only\n- Short words\nErrors and resolutions:\n- Fast zoom\nWhat the user said is good:\n- [Calm]"), "{said}");
    assert!(said.contains("This chat:\n- Now (2026-12-24): Scene 2 is next.") && !said.contains("Cut scene 1") && !said.contains("A long line of mine"), "{said}");
    assert!(said.contains("93 line(s) in project.md that are not from Vriksh"), "{said}");
    assert!(matches!(memory::too_long(project, 3), Some(memory::TooLong::Own(_))));

    record(project, &task("One"), &Notes { decisions: vec!["Two scenes".into()], ..Notes::default() }).unwrap();
    let both = page(project) + &context(project);
    for line in ["Never commit keys.", "- Rust only", "- Short words", "- Goal: A film", "Scene 2 is next.", "The papers are read.", "- Cut scene 1", "- Slow zoom", "- [Calm]", "- Fast zoom", "- A task"] {
        assert_eq!(both.matches(line).count(), 1, "{line}: {both}");
    }
    assert!(!both.contains("combiagent") && !both.contains("## Current state") && page(project).starts_with(&own.trim_end()[..200]));

    // The long text moves word for word, and one undo brings all of it back.
    let before = (page(project), context(project));
    assert!(memory::move_own_text(project).unwrap() > 90 && memory::too_long(project, 3).is_none());
    assert!(context(project).contains(own.trim()) && !page(project).contains("mine") && page(project).contains("- Two scenes"));
    assert!(memory::context_pieces(project).iter().any(|p| p.place == "Earlier text" && p.text.contains("Never commit keys.")));
    assert_eq!(memory::move_own_text(project).unwrap(), 0);

    // Its rules must come back, so agents are asked until one says that it is done.
    assert!(memory::unsorted(project).unwrap().contains("in context.md"));
    record(project, &task("Two"), &Notes { limits: vec!["No tabs".into()], ..Notes::default() }).unwrap();
    assert!(memory::unsorted(project).is_some());
    let (_, notes) = memory::split_notes("Ok.\n```vriksh-notes\n{\"limits\": [\"Never commit keys\"], \"sorted\": true}\n```");
    record(project, &task("Three"), &notes.unwrap()).unwrap();
    assert!(memory::unsorted(project).is_none() && page(project).contains("- Never commit keys") && context(project).contains(own.trim()));
    assert!(undo(project).unwrap() && undo(project).unwrap());
    assert!(undo(project).unwrap() && (page(project), context(project)) == before && memory::unsorted(project).is_none());
    assert!(undo(project).unwrap() && page(project) == old && !project.join(memory::CONTEXT).exists());
}

#[test]
fn a_context_file_of_the_user_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    fs::write(project.join(memory::CONTEXT), "My own context\n").unwrap();
    record(project, &task("One"), &Notes { changes: vec!["The menu".into()], ..Notes::default() }).unwrap();
    assert_eq!(context(project), "My own context\n");
    assert!(fs::read_to_string(project.join(".vriksh/context.md")).unwrap().contains("- The menu"));
}

/// Nothing that every agent must know is cut, however much there is.
#[test]
fn long_rules_reach_the_next_agent_and_helpers_in_full() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let rules: Vec<String> = (0..200).map(|n| format!("Rule {n}: a wish of the user with a few more words in it")).collect();
    let long = format!("Because {}the end of the reason", "of many words ".repeat(40));
    record(project, &task("a"), &Notes { instructions: rules.clone(), decisions: vec![long.clone()], ..Notes::default() }).unwrap();
    let said = started(project);
    assert!(rules.iter().all(|rule| said.contains(&format!("- {rule}\n"))));
    assert!(said.contains(&long) && !context(project).contains(&long));
    record(project, &task("b"), &Notes { limits: vec![long.clone()], ..Notes::default() }).unwrap();
    assert!(memory::for_helper(project).contains(&long));
    record(project, &task("b"), &Notes { instructions: (0..60).map(|n| format!("More {n} {}", "words ".repeat(20))).collect(), ..Notes::default() }).unwrap();
    assert!(matches!(memory::too_long(project, 1), Some(memory::TooLong::Sent(4000..))));
}

#[test]
fn compaction_preserves_rules_and_moves_history_word_for_word() {
    use memory::compact::prepare;
    let folder = tempfile::tempdir().unwrap();
    let p = folder.path();
    let original = concat!(
        "# Project memory\n",
        "<!-- vriksh:instructions -->\n- Keep the backups\n- Use square buttons\n- Keep the backups\n<!-- /vriksh:instructions -->\n",
        "<!-- vriksh:failed -->\n- Installer crash; fixed in 0.3.1\n- New timeout is not fixed\n<!-- /vriksh:failed -->\n",
        "<!-- vriksh:facts -->\n- Version: 0.3.1\n- Done 0.1 to 0.3: installer and tabs\n<!-- /vriksh:facts -->\n",
        "<!-- vriksh:chats -->\n### Garden <!-- chat 1 -->\n- To do: Update the readme\n<!-- /vriksh:chats -->\n"
    );
    let old_context = "# Project context\n<!-- vriksh:how -->\n- The layout uses rows\n<!-- /vriksh:how -->\n";
    fs::write(p.join(memory::FILE), original).unwrap();
    fs::write(p.join(memory::CONTEXT), old_context).unwrap();
    let told = memory::Told::now(p, Some(vec![])).unwrap();
    let draft = prepare(p).unwrap();
    let prompt = draft.prompt().unwrap();
    for text in ["Keep the backups", "Update the readme", "Version: 0.3.1", "New timeout"] {
        assert!(!prompt.contains(text));
    }
    let result = draft.apply(Some("[1,2]"), 1).unwrap();
    assert_eq!(result.changes.len(), 3);
    assert!(result.estimates().0 > result.estimates().1);
    assert_eq!(page(p).matches("Keep the backups").count(), 1);
    for text in ["Keep the backups", "Update the readme", "Version: 0.3.1", "New timeout"] {
        assert!(page(p).contains(text));
    }
    for text in ["- Installer crash; fixed in 0.3.1", "- Done 0.1 to 0.3: installer and tabs"] {
        assert!(!page(p).contains(text));
        assert!(memory::context_pieces(p).iter().any(|piece| piece.text == text));
    }
    assert!(told.news(&memory::Told::now(p, Some(vec![])).unwrap(), p).is_empty());
    result.undo().unwrap();
    assert_eq!(page(p), original);
    assert_eq!(context(p), old_context);
}

#[test]
fn compaction_skips_moves_that_would_make_the_handover_longer() {
    let folder = tempfile::tempdir().unwrap();
    let p = folder.path();
    let old = format!("# Project memory\n<!-- vriksh:failed -->\n- Short issue; fixed in 0.3.0\n{}- An older warning. {}\n- Another warning\n<!-- /vriksh:failed -->\n",
        "- Recent warning\n".repeat(11), "Details ".repeat(80));
    fs::write(p.join(memory::FILE), &old).unwrap();
    let result = memory::compact::prepare(p).unwrap().apply(Some("[1]"), 1).unwrap();
    assert!(result.changes.is_empty());
    assert_eq!(page(p), old);
    assert!(!p.join(memory::CONTEXT).exists());
}

#[test]
fn compaction_refuses_invalid_selections_and_concurrent_changes() {
    use memory::compact::prepare;
    let folder = tempfile::tempdir().unwrap();
    let p = folder.path();
    record(p, &task("a"), &noted(r#"{"facts":{"Done 0.3":"Tabs and search"}}"#)).unwrap();
    let original = page(p);
    let original_context = context(p);
    assert!(prepare(p).unwrap().apply(Some("[]"), 1).unwrap().changes.is_empty());
    assert_eq!((page(p), context(p)), (original.clone(), original_context));
    for answer in ["[0]", "[2]", "{\"rewrite\":true}", "I changed it.", "[1] trailing"] {
        assert!(prepare(p).unwrap().apply(Some(answer), 1).is_err());
        assert_eq!(page(p), original);
    }
    let changed = prepare(p).unwrap();
    record(p, &task("b"), &noted(r#"{"instructions":["Keep the old installer"]}"#)).unwrap();
    assert!(changed.apply(Some("[1]"), 1).is_err());
    let result = prepare(p).unwrap().apply(Some("```json\n[1]\n```"), 1).unwrap();
    record(p, &task("c"), &noted(r#"{"instructions":["Keep the old readme"]}"#)).unwrap();
    assert!(result.undo().is_err());
    assert!(page(p).contains("Keep the old readme"));
}

#[test]
fn review_checks_the_files_and_archives_only_the_chosen_chat_task() {
    use memory::review::{apply, scan};
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let manifest = project.join("Cargo.toml");
    fs::write(&manifest, "[workspace.package]\nversion = '2.0.0'").unwrap();
    record(project, &task("a"), &noted(r#"{"facts":{"Version":"1.0.0"}, "chat":{"todo":["Build the garden timer"]}, "instructions":["Use the small garden timer","Do not use the small garden timer"],"changes":["Built the garden timer"]}"#)).unwrap();
    record(project, &Task { chat: 2, title: "Shop", ..task("b") }, &noted(r#"{"chat":{"todo":["Build the garden timer"]}, "decisions":["Read src/garden.rs"]}"#)).unwrap();
    let before = page(project);
    let items = scan(project).unwrap();
    assert_eq!(before, page(project));
    assert!(items.iter().any(|r| r.reason.contains("File missing")));
    assert!(items.iter().any(|r| r.reason.contains("Compare with")));
    let version = items.iter().find(|s| s.action() == "Update").unwrap();
    fs::write(&manifest, "[package]\nversion = '3.0.0'").unwrap();
    assert!(apply(project, version).is_err());
    let items = scan(project).unwrap();
    apply(project, items.iter().find(|s| s.action() == "Update").unwrap()).unwrap();
    assert!(page(project).contains("Version: 3.0.0"));
    let task = items.iter().find(|s| s.source == "Task · Shop").unwrap();
    apply(project, task).unwrap();
    assert!(!memory::opening("Garden", project.to_str().unwrap(), &[], 2).contains("To do: Build"));
    assert!(memory::opening("Garden", project.to_str().unwrap(), &[], 1).contains("To do: Build"));
    assert!(undo(project).unwrap());
    assert_eq!(page(project).matches("To do: Build").count(), 2);
}

#[test]
fn review_spots_an_opposite_rule_and_does_not_choose_for_the_user() {
    let folder = tempfile::tempdir().unwrap();
    let p = folder.path();
    record(p, &task("a"), &noted(r#"{"instructions":["Use rounded buttons","Use square buttons"]}"#)).unwrap();
    let rows = memory::review::scan(p).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].reason.contains("square buttons"));
    assert!(memory::for_helper(p).contains("rounded buttons"));
}

#[test]
fn review_recovers_a_shortened_rule_only_when_the_full_text_survived() {
    let folder = tempfile::tempdir().unwrap();
    let p = folder.path();
    record(p, &task("a"), &noted(r#"{"instructions":["Ask before changing…"],"chat":{"todo":["Prepare release 0.9.0"]}}"#)).unwrap();
    fs::write(p.join("package.json"), r#"{"version":"0.10.0"}"#).unwrap();
    fs::write(p.join(memory::CONTEXT), "<!-- vriksh:done -->\n- In full: Ask before changing colours (2026-12-01)\n<!-- /vriksh:done -->\n").unwrap();
    let rows = memory::review::scan(p).unwrap();
    assert!(rows.iter().any(|s| s.reason.contains("Earlier release")));
    memory::review::apply(p, rows.iter().find(|s| s.action()=="Update").unwrap()).unwrap();
    assert!(memory::for_helper(p).contains("Ask before changing colours"));
}

#[test]
fn only_reviewed_root_instructions_are_shared_and_can_be_undone() {
    use memory::review::{apply, scan};
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    fs::write(project.join("CLAUDE.md"), "Use the garden timer").unwrap();
    fs::write(project.join("AGENTS.md"), "# Rules\n- Use the garden\n  timer\n- Run tests first\n```\nexample\n```").unwrap();
    fs::create_dir(project.join("nested")).unwrap();
    fs::write(project.join("nested/AGENTS.md"), "Only inside this folder").unwrap();
    let items = scan(project).unwrap();
    assert_eq!(items.len(), 2);
    assert!(!project.join(memory::FILE).exists());
    apply(project, &items[0]).unwrap();
    assert!(memory::for_helper(project).contains("Use the garden timer"));
    assert!(!page(project).contains("Run tests first"));
    assert!(apply(project, &items[0]).is_err());
    assert!(undo(project).unwrap());
    assert!(!memory::for_helper(project).contains("garden timer"));
    assert_eq!(fs::read_to_string(project.join("CLAUDE.md")).unwrap(), "Use the garden timer");
}

#[test]
fn an_outdated_line_makes_room_and_is_put_aside() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let first = Notes { preferences: vec!["At least 3 questions per chapter".into()], worked: vec!["Timer runs in the page".into(), "Timer colour is red".into()], ..Notes::default() };
    record(project, &task("a"), &first).unwrap();
    // Said on another day, it is still the same.
    record(project, &Task { when: "2026-12-25 10:00", ..task("b") }, &first).unwrap();
    assert_eq!(context(project).matches("Timer runs in the page").count(), 1);
    // Without a newer wish, a wish of the user stays. Two lines that begin the same both stay.
    let gone = |outdated: &[&str], preferences: &[&str]| Notes { outdated: outdated.iter().map(|s| (*s).into()).collect(), preferences: preferences.iter().map(|s| (*s).into()).collect(), worked: vec!["Timer runs on the server".into()], ..Notes::default() };
    record(project, &task("c"), &gone(&["At least 3 questions", "Timer"], &[])).unwrap();
    assert!(page(project).contains("At least 3") && context(project).contains("runs in the page"));
    let saved = record(project, &task("d"), &gone(&["at least 3 questions", "Timer runs in"], &["At least 5 questions per chapter"])).unwrap();
    let now = page(project);
    assert!(now.contains("At least 5") && !now.contains("At least 3") && !context(project).contains("runs in the page"), "{now}");
    assert!(context(project).contains("- No longer: At least 3 questions per chapter"));
    assert!(fs::read_to_string(project.join(".vriksh/worked-archive.md")).unwrap().contains("Timer runs in the page"));
    assert!(memory::take_back(project, &saved).unwrap() && page(project).contains("- At least 3 questions per chapter"));
}

#[test]
fn notes_stay_few_and_short_and_hold_no_key() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let notes = Notes { worked: (0..9).map(|n| format!("Way {n} {}", "of many words ".repeat(60))).collect(), changes: vec!["Set API_KEY=swordfish77 there".into()], ..Notes::default() };
    record(project, &task("password: hunter2"), &notes).unwrap();
    let now = context(project);
    assert!(now.matches("- Way").count() == 3 && now.lines().all(|l| l.chars().count() < 260), "{now}");
    assert!(!now.contains("swordfish77") && !now.contains("hunter2"), "{now}");
    assert!(memory::may_be_wish("only real past questions, at least 3 per chapter") && memory::may_be_wish("and don\u{2019}t ask me for small things"));
    assert!(!memory::may_be_wish("Make the button blue") && !memory::may_be_wish("Look at the nevertheless page"));
}

#[test]
fn only_what_changed_is_told_later() {
    use memory::Told;
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let now = || Told::now(project, Some(vec!["- Use simple words".into()])).unwrap();
    record(project, &task("a"), &Notes { decisions: vec!["Use SQLite".into()], instructions: vec!["Short words".into()], ..Notes::default() }).unwrap();
    let before = now();
    assert_eq!(before.news(&now(), project), "");

    let notes = Notes { decisions: vec!["Use PostgreSQL".into()], outdated: vec!["Use SQLite".into()], how: vec!["The page asks the server".into()], ..Notes::default() };
    let saved = record(project, &Task { chat: 2, ..task("b") }, &notes).unwrap();
    let news = before.news(&now(), project);
    assert!(news.contains("Important decisions:\n- Use PostgreSQL\nNo longer holds:\n- Use SQLite]") && !news.contains("Short words") && !news.contains("server"), "{news}");
    // The agent that wrote it knows it.
    let mut own = before.clone();
    own.wrote(&saved);
    assert_eq!(own.news(&now(), project), "");

    // Text that only moved still holds, and so does a page that is gone for a while.
    let page = page(project);
    std::fs::write(project.join("project.md"), format!("{page}\nNever touch art/\n")).unwrap();
    let with_own = now();
    assert!(before.news(&with_own, project).contains("Written by the user:\nNever touch art/"));
    memory::move_own_text(project).unwrap();
    assert_eq!(with_own.news(&now(), project), "");
    std::fs::rename(project.join("project.md"), project.join("away.md")).unwrap();
    assert_eq!(with_own.news(&now(), project), "");
    // About the user, for all projects.
    let other = Told::now(project, Some(vec!["- Answer in English".into()])).unwrap();
    let news = with_own.news(&other, project);
    assert!(news.contains("- Answer in English") && news.contains("No longer holds:\n- Use simple words"), "{news}");
    // What cannot be read says nothing about its lines.
    std::fs::create_dir(project.join("project.md")).unwrap();
    assert!(Told::now(project, Some(Vec::new())).is_none() && Told::now(Path::new(""), None).is_none());
}

#[test]
fn a_helper_gets_the_rules_and_nothing_else() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    assert_eq!((memory::for_helper(project), memory::for_helper(Path::new(""))), (String::new(), String::new()));
    let notes = Notes { limits: vec!["Never change data/plants.json".into()], instructions: vec!["Short words".into()], decisions: vec!["Use SQLite".into()], ..Notes::default() };
    record(project, &task("a"), &notes).unwrap();
    let said = memory::for_helper(project);
    assert!(said.contains("- Never change data/plants.json") && said.contains("- Short words") && !said.contains("SQLite"), "{said}");
}

/// Codex wrote its notes so with a light model, and the user saw them.
#[test]
fn notes_in_a_tag_are_hidden_and_kept_too() {
    let json = "{\"why\": \"\", \"changes\": [\"Added a.txt\"]}";
    for block in [format!("<vriksh-notes>\n{json}\n</vriksh-notes>"), format!("<vriksh-notes>{json}</vriksh-notes>"), format!("<vriksh-notes>\n```json\n{json}\n```\n</vriksh-notes>"),
        format!("<vriksh-notes>\n```vriksh-notes\n{json}\n```\n</vriksh-notes>"), format!("<!-- vriksh-notes\n{json}\n-->"), format!("<!-- vriksh-notes {json} -->")] {
        let (shown, notes) = split_notes(&format!("Done.\n\n{block}\n"));
        assert_eq!((shown.as_str(), notes.expect(&block).changes), ("Done.", vec!["Added a.txt".to_owned()]), "{block}");
    }
    let broken = "Done.\n<vriksh-notes>\n{\"why\": \n</vriksh-notes>";
    assert_eq!(split_notes(broken), ("Done.".to_owned(), None));
    assert!(vriksh_core::memory::broken_notes(broken));
    // A reply about the tag stays whole.
    for about in ["Look for `<vriksh-notes>` in memory.rs, then go on.", "Tags:\n<vriksh-notes> is one of them.\nDone.", "Use `<!-- vriksh-notes` for it.", "So:\n<!-- vriksh-notes: see memory.rs -->\nDone."] {
        assert_eq!(split_notes(about), (about.to_owned(), None));
        assert!(!vriksh_core::memory::broken_notes(about));
    }
}

/// Claude Code changed two files in a copy, and the user took one. The memory said both.
#[test]
fn notes_from_a_copy_are_parted_by_what_was_taken() {
    let words = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let facts = vec![("roses.txt".to_owned(), "pink".to_owned()), ("tulips.txt".to_owned(), "orange".to_owned())];
    let notes = Notes {
        decisions: words(&["Roses and tulips.txt are bright"]), changes: words(&["roses.txt: white to pink", "In beds\\Tulips.txt yellow is orange", "wild-tulips.txt is new"]),
        facts, state: "All edits done".into(), ..Notes::default()
    };
    let entry = Entry { when: "2026-12-28".into(), agent: "Claude Code".into(), asked: "x".into(), notes, chat: 1, ..Entry::default() };
    let (now, later) = entry.clone().part(&words(&["roses.txt"]), &words(&["beds/tulips.txt"]));
    assert_eq!(now.notes.changes, words(&["roses.txt: white to pink", "wild-tulips.txt is new"]));
    assert_eq!((now.notes.facts.len(), now.notes.decisions.len()), (1, 1));
    assert!(now.notes.state.ends_with("took only: roses.txt"), "{}", now.notes.state);
    let later = later.unwrap();
    assert_eq!((later.notes.changes.len(), later.notes.facts[0].0.as_str(), later.notes.state.as_str()), (1, "tulips.txt", "All edits done"));
    assert!(later.notes.decisions.is_empty());
    assert_eq!(entry.clone().part(&words(&["roses.txt", "beds/tulips.txt"]), &[]), (entry.clone(), None));
    // With two files of one name only the whole path tells which one is meant.
    let (now, _) = entry.part(&words(&["pots/tulips.txt"]), &words(&["beds/tulips.txt"]));
    assert_eq!((now.notes.facts.len(), now.notes.changes.len()), (2, 2));
}

#[test]
fn what_was_saved_follows_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let names = |all: &[&str]| all.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let save = |state: &str, port: &str, changes: &[&str], done: &[&str]| {
        let chat = memory::ChatNotes { done: names(done), ..Default::default() };
        let notes = Notes { state: state.into(), facts: vec![("Port".into(), port.into())], changes: names(changes), chat, ..Notes::default() };
        record(project, &task(state), &notes).unwrap()
    };
    let all = || (page(project), context(project));
    let chat = memory::ChatNotes { todo: names(&["Write the server file"]), decisions: names(&["No plastic"]), ..Default::default() };
    record(project, &task("Zero"), &Notes { state: "Nothing yet".into(), chat, ..Notes::default() }).unwrap();
    let start = page(project);
    let one = save("The server runs", "80", &["src/server.rs listens", "docs/help.md explains it"], &["Write the server"]);
    let first = all();
    let (server, help) = (names(&["src/server.rs"]), names(&["docs/help.md"]));
    let both = [server.clone(), help.clone()].concat();

    // One file, then the other, and back in another order.
    let part = memory::follow(project, &one, &server, &help, &[], "Video").unwrap();
    assert!(!context(project).contains("server.rs listens") && context(project).contains("help.md explains") && page(project).contains("- Port: 80") && page(project).contains("The server runs"));
    let out = memory::follow(project, &part, &both, &[], &[], "Video").unwrap();
    assert_eq!(page(project), start, "the open task is back too");
    assert!(!context(project).contains("explains it") && !context(project).contains("Done: Write") && context(project).contains("The server runs · finished"), "{}", context(project));
    let part = memory::follow(project, &out, &help, &server, &[], "Video").unwrap();
    assert!(context(project).contains("server.rs listens") && !context(project).contains("help.md explains"));
    let back = memory::follow(project, &part, &[], &both, &[], "Video").unwrap();
    assert_eq!((all(), back.out.len()), (first.clone(), 0));
    assert_eq!(memory::follow(project, &back, &[], &both, &[], "Video").unwrap(), one);

    // Two tasks after another, undone in either order.
    let two = save("The server is fast", "81", &["src/fast.rs is new"], &[]);
    let (second, fast) = (all(), names(&["src/fast.rs"]));
    for oldest_first in [true, false] {
        let (mut a, mut b) = (one.clone(), two.clone());
        for (undo, turn) in [(true, 0), (true, 1), (false, 0), (false, 1)] {
            let of_a = (turn == 0) == (oldest_first == undo);
            let (saved, other, files) = if of_a { (&mut a, &b, &both) } else { (&mut b, &a, &fast) };
            *saved = memory::follow(project, saved, if undo { files } else { &[] }, if undo { &[] } else { files }, &[other], "Video").unwrap();
            if undo && turn == 1 {
                assert_eq!(page(project), start, "oldest first: {oldest_first}");
            }
        }
        assert_eq!(page(project), second.0, "oldest first: {oldest_first}");
        assert!(["server.rs listens", "help.md explains", "fast.rs is new"].iter().all(|line| context(project).contains(line)));
    }

    // What the user changed by hand is theirs.
    fs::write(project.join(memory::FILE), page(project).replace("- Port: 81", "- Port: 9000")).unwrap();
    let gone = memory::follow(project, &two, &fast, &[], &[&one], "Video").unwrap();
    assert!(page(project).contains("- Port: 9000") && page(project).contains("The server runs") && !page(project).contains("- Port: 8\n"));
    fs::write(project.join(memory::FILE), page(project).replace("The server runs", "I stopped it")).unwrap();
    memory::follow(project, &gone, &[], &fast, &[&one], "Video").unwrap();
    assert!(page(project).contains("- Port: 9000") && page(project).contains("I stopped it") && !page(project).contains("is fast"), "{}", page(project));
}

#[test]
fn a_page_that_came_with_the_files_goes_and_comes_with_them() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let saved = record(project, &task("One"), &Notes { state: "a.txt is there".into(), ..Notes::default() }).unwrap();
    let first = page(project);
    let file = vec!["a.txt".to_owned()];
    let out = memory::follow(project, &saved, &file, &[], &[], "Video").unwrap();
    assert!(!project.join(memory::FILE).exists());
    memory::follow(project, &out, &[], &file, &[], "Video").unwrap();
    assert_eq!(page(project), first);
    // The memory's own Undo after the files' one leaves nothing twice.
    let out = memory::follow(project, &saved, &file, &[], &[], "Video").unwrap();
    assert!(memory::take_back(project, &out).unwrap() && !project.join(memory::FILE).exists() && !project.join(memory::CONTEXT).exists());
}

#[cfg(windows)]
#[test]
fn a_page_that_is_held_for_a_moment_is_still_written() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = tempfile::tempdir().unwrap();
    let decided = |what: &str| Notes { decisions: vec![what.into()], ..Notes::default() };
    record(folder.path(), &task("one"), &decided("Red roses")).unwrap();
    // As a virus scanner does: others may read it, and nobody may put another in its place.
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(folder.path().join(memory::FILE)).unwrap();
    let scanner = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        drop(held);
    });
    record(folder.path(), &task("two"), &decided("Old oaks")).unwrap();
    scanner.join().unwrap();
    assert!(page(folder.path()).contains("Red roses") && page(folder.path()).contains("Old oaks"));
}

#[test]
fn work_that_was_never_a_task_goes_with_its_files_too() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path();
    let chat = memory::ChatNotes { done: vec!["Painted roses.txt blue".into()], ..Default::default() };
    let saved = record(project, &task("Paint"), &Notes { changes: vec!["roses.txt is blue".into()], chat, ..Notes::default() }).unwrap();
    let before = context(project);
    assert!(before.contains("- Done: Painted roses.txt blue"));
    let out = memory::follow(project, &saved, &["roses.txt".into()], &[], &[], "Video").unwrap();
    assert!(!context(project).contains("Done: Painted") && !context(project).contains("roses.txt is blue") && context(project).contains("Paint \u{b7} finished"), "{}", context(project));
    memory::follow(project, &out, &[], &["roses.txt".into()], &[], "Video").unwrap();
    assert_eq!(context(project), before);
}
