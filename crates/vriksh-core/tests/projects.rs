//! The list of projects, and how the folders of earlier versions become projects.

use vriksh_core::projects::Project;
use vriksh_core::store::Store;
use rusqlite::Connection;
use std::path::Path;

/// Chats as the version before this one left them, in two ways of writing one folder, and one without a folder.
fn earlier(file: &Path) {
    let store = Store::open(file).unwrap();
    store.add_first_five().unwrap();
    drop(store);
    Connection::open(file)
        .unwrap()
        .execute_batch(
            r#"DROP TABLE projects; DROP TABLE chat_projects; DROP TABLE chat_folders;
            INSERT INTO chats (id, title, project, agent, account, mode, conversation, open, changed) VALUES
                (1, 'Rain', 'C:\made-up\Rain film', 'claude', 'claude', 'default', 'c-1', 1, 100),
                (2, 'Timer', 'C:\made-up\timer', 'codex', 'codex-3', 'ask', 't-3', 0, 300),
                (3, 'Poem', '', 'opencode', 'opencode', 'plan', NULL, 0, 200),
                (4, 'Rain again', 'c:/made-up/rain film/', 'claude', 'claude', 'default', NULL, 1, 50);
            INSERT INTO messages (chat, role, text, images) VALUES (1, 'user', 'Hello', '[]');
            INSERT INTO settings VALUES ('workspace', '{"visible":[true,true],"widths":[226.0,206.0],"pins":[2],"projects":["C:\\made-up\\Rain film"],"small":false}');"#,
        )
        .unwrap();
}

fn project(name: &str, folders: &[&str]) -> Project {
    Project { id: 0, name: name.into(), folders: folders.iter().map(|f| f.to_string()).collect(), primary: folders[0].into(), pinned: false }
}

#[test]
fn folders_with_chats_become_projects_once_and_keep_their_pins() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    let store = Store::open(&file).unwrap();
    let all = store.projects().unwrap();
    assert_eq!(all.iter().map(|p| (p.name.as_str(), p.pinned)).collect::<Vec<_>>(), [("Rain film", true), ("timer", false)]);
    let of = store.chat_projects().unwrap();
    assert_eq!((of.get(&1), of.get(&2), of.get(&3), of.get(&4)), (Some(&all[0].id), Some(&all[1].id), None, Some(&all[0].id)));
    assert_eq!((store.told_folders(1).unwrap(), store.told_folders(4).unwrap()), (Some(vec![]), None));
    assert_eq!(store.chats().unwrap().len(), 4);
    // The copy is from before, and a removed project does not come back.
    let copy = Connection::open(folder.path().join("chats.before-projects.db")).unwrap();
    assert!(!copy.table_exists(None, "projects").unwrap());
    assert_eq!(copy.query_row("SELECT count(*) FROM messages", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
    store.remove_project(all[1].id).unwrap();
    drop(store);
    let store = Store::open(&file).unwrap();
    assert_eq!(store.projects().unwrap().len(), 1);
    assert_eq!(store.chats().unwrap().len(), 4, "its chats stay");
    // An earlier Vriksh still reads every chat with its folder.
    drop(store);
    let db = Connection::open(&file).unwrap();
    assert_eq!(db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)).unwrap(), 1);
    assert_eq!(db.query_row("SELECT project FROM chats WHERE id = 2", [], |row| row.get::<_, String>(0)).unwrap(), r"C:\made-up\timer");
}

#[test]
fn a_new_primary_folder_takes_the_chats_and_what_waits_along() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    let store = Store::open(&file).unwrap();
    let mut rain = store.projects().unwrap().remove(0);
    store.set_searched(&rain.primary, true).unwrap();
    store.add_notes(&rain.primary, &Default::default()).unwrap();
    rain.folders.push(r"D:\sound".into());
    rain.primary = r"D:\sound".into();
    store.save_project(&rain).unwrap();
    let chats = store.chats().unwrap();
    let place = |id: i64| chats.iter().find(|c| c.id == id).unwrap().project.as_str();
    assert_eq!([place(1), place(4), place(2), place(3)], [r"D:\sound", r"D:\sound", r"C:\made-up\timer", ""]);
    assert!(store.searched(r"D:\sound").unwrap());
    assert_eq!(store.notes(r"D:\sound").unwrap().len(), 1);
    let again = &store.projects().unwrap()[0];
    assert_eq!((again.folders.len(), again.others().next().unwrap().as_str()), (2, r"C:\made-up\Rain film"));
}

#[test]
fn a_project_needs_a_name_and_a_primary_folder_of_its_own() {
    let store = Store::in_memory().unwrap();
    let mut one = project("One", &[r"C:\one", r"C:\shared"]);
    one.id = store.add_project(&one).unwrap();
    let all = store.projects().unwrap();
    assert_eq!(all, [one.clone()]);
    assert_eq!(one.problem(&all), None);
    assert!(project(" ", &[r"C:\two"]).problem(&all).unwrap().contains("name"));
    assert!(project("Two", &["c:/ONE/"]).problem(&all).unwrap().contains("“One”"));
    assert_eq!(project("Two", &[r"C:\two", r"C:\shared"]).problem(&all), None, "only the primary one must differ");
    // Newest on top, pinned before them, and a folder never gets two projects.
    let two = store.add_project(&project("Two", &[r"C:\two"])).unwrap();
    assert_eq!(store.projects().unwrap()[0].id, two);
    one.pinned = true;
    store.save_project(&one).unwrap();
    assert_eq!(store.projects().unwrap()[0].id, one.id);
    assert_eq!(store.project_for("c:/two").unwrap().id, two);
    assert_eq!(store.project_for(r"C:\three").unwrap().name, "three");
    assert_eq!(store.projects().unwrap().len(), 3);
}

mod start {
    use vriksh_core::memory::{opening, MOST_HANDED};

    fn page(sections: &[(&str, &str, &str)], own: &str) -> String {
        let mut page = format!("# Project memory\n\n{own}\n");
        for (key, title, text) in sections {
            page.push_str(&format!("\n## {title}\n\n_What it is for._\n\n<!-- vriksh:{key} -->\n{text}\n<!-- /vriksh:{key} -->\n"));
        }
        page
    }

    #[test]
    fn a_chat_starts_with_what_it_must_know_and_the_names_of_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let primary = folder.path().display().to_string();
        let short = opening("Rain film", &primary, &[r"D:\sound"]);
        assert_eq!(short, format!("<project>\nRain film. Work in {primary}. Other folders: D:\\sound. Open those only when the user asks.\n</project>"));
        let text = page(
            &[
                ("instructions", "Instructions", "- 24 fps"),
                ("preferences", "Preferences", "- Short words"),
                ("state", "Current state", "Scene 2 is next."),
                ("changes", "Changes", "- Cut scene 1"),
                ("recipes", "Recipes", ""),
                ("log", "Log", "- A task"),
            ],
            "My own reminder",
        );
        std::fs::write(folder.path().join("project.md"), &text).unwrap();
        let said = opening("Rain film", &primary, &[]);
        assert!(said.contains("Instructions:\n- 24 fps\nPreferences:\n- Short words\nCurrent state:\nScene 2 is next.\n"), "{said}");
        assert!(said.contains("only when a task needs it: changes, log, 1 line(s) that the user wrote there."), "{said}");
        assert!(!said.contains("Cut scene 1") && !said.contains("My own reminder") && !said.contains("recipes"));
    }

    #[test]
    fn a_long_page_is_cut_at_whole_lines_and_keeps_the_newest() {
        let folder = tempfile::tempdir().unwrap();
        let lines = |what: &str| (0..200).map(|n| format!("- {what} rule {n} — with a few more words")).collect::<Vec<_>>().join("\n");
        let state = format!("Now: the roof.\n{}", lines("state"));
        for (instructions, state) in [(lines("i"), state), ("é".repeat(9000), "é".repeat(9000))] {
            let text = page(&[("instructions", "Instructions", &instructions), ("preferences", "Preferences", &lines("p")), ("state", "Current state", &state)], "");
            std::fs::write(folder.path().join("project.md"), text).unwrap();
            let said = opening("A", &folder.path().display().to_string(), &[]);
            assert!(said.len() < MOST_HANDED + 400, "{}", said.len());
            assert!(said.contains("- p rule 199 — with a few more words\n") && !said.contains("- p rule 0 "));
            assert_eq!(said.matches("(more in project.md)").count(), 3);
            if instructions.starts_with('-') {
                assert!(said.contains("- i rule 199 —") && said.contains("Now: the roof."));
                assert!(said.lines().filter(|l| l.starts_with("- ")).all(|l| l.ends_with("words")), "whole lines");
            }
        }
    }
}

#[test]
fn only_a_chat_without_messages_is_removed_quietly() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chats.db");
    earlier(&file);
    let store = Store::open(&file).unwrap();
    assert_eq!((store.delete_if_empty(1).unwrap(), store.delete_if_empty(2).unwrap()), (false, true));
    let left: Vec<i64> = store.chats().unwrap().iter().map(|c| c.id).collect();
    assert!(left.contains(&1) && !left.contains(&2));
}
