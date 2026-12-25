//! The memory for all projects, in a throwaway folder.

use std::fs;
use std::path::Path;
use vriksh_core::everywhere::{is_private, web_link, Everywhere, Kept, ABOUT, ABOUT_BRIEF, BRIEF, HINT, MOST_ABOUT, MOST_RECALLED, PROJECTS};
use vriksh_core::memory::{self, Recipe};

struct Place {
    all: tempfile::TempDir,
    memory: Everywhere,
}

impl Place {
    fn new() -> Self {
        let all = tempfile::tempdir().unwrap();
        let memory = Everywhere::new(all.path().join("user/.vriksh"), []);
        fs::create_dir(all.path().join("user")).unwrap();
        Self { all, memory }
    }

    fn project(&self, name: &str) -> String {
        let folder = self.all.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder.display().to_string()
    }

    fn page(&self, file: &str) -> String {
        fs::read_to_string(self.memory.folder().join(file)).unwrap_or_default()
    }
}

fn kept(name: &str, folder: &str) -> Kept {
    Kept { day: "2026-12-24".into(), name: name.into(), folder: folder.into(), ..Kept::default() }
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_project_is_kept_with_its_link_and_what_was_learned() {
    let p = Place::new();
    let shop = p.project("shop");
    fs::create_dir(Path::new(&shop).join(".git")).unwrap();
    fs::write(Path::new(&shop).join(".git/config"), "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://someone:ghp_madeup@github.com/someone/shop.git\n").unwrap();
    let first = p.memory.save(&kept("Garden shop", &shop)).unwrap().unwrap();
    assert!(first.new_folder);
    let page = p.page(PROJECTS);
    assert!(page.contains(&format!("## Garden shop\n- Folder: {shop}\n- GitHub: https://github.com/someone/shop\n")), "{page}");
    assert!(!page.contains("ghp_"));
    assert!(p.memory.save(&kept("Garden shop", &shop)).unwrap().is_none(), "nothing new, nothing written");

    // What the user writes stays, and only the app's own lines change.
    fs::write(p.memory.folder().join(PROJECTS), format!("{page}My own words about it.\n\n## By hand\n- Folder: Z:\\nowhere\n")).unwrap();
    let recipe = Recipe { title: "Leaf border".into(), goal: "A frame of leaves".into(), settings: list(&["8 px", "green"]), ..Recipe::default() };
    let task = Kept { summary: "A shop for seeds.".into(), worked: list(&["Pay with test cards"]), failed: list(&["The old map plugin"]), recipe: Some(recipe), ..kept("Garden", &shop) };
    let saved = p.memory.save(&task).unwrap().unwrap();
    let page = p.page(PROJECTS);
    assert!(page.contains("## Garden\n") && page.contains("- Summary: A shop for seeds.\n- Notes: [projects/garden.md](projects/garden.md)\nMy own words about it.\n\n## By hand"), "{page}");
    let note = p.page("projects/garden.md");
    for part in ["Pay with test cards (2026-12-24)", "The old map plugin", "Leaf border: A frame of leaves"] {
        assert!(note.contains(part), "{note}");
    }
    let known = p.memory.projects().unwrap();
    assert_eq!((known.len(), known[0].summary.as_str(), known[1].name.as_str()), (2, "A shop for seeds.", "By hand"));

    // Undone as if it had never been, although the user wrote something since.
    fs::write(p.memory.folder().join(PROJECTS), page.replace("My own words", "My better words")).unwrap();
    assert!(p.memory.undo(&saved.changes).unwrap());
    let page = p.page(PROJECTS);
    assert!(!page.contains("Summary") && page.contains("My better words") && page.contains("By hand"), "{page}");
    assert!(p.page("projects/garden.md").is_empty());
    assert!(!p.memory.undo(&saved.changes).unwrap());
}

#[test]
fn a_new_summary_replaces_the_old_one_and_undo_brings_it_back() {
    let p = Place::new();
    let shop = p.project("shop");
    let with = |summary: &str| Kept { summary: summary.into(), ..kept("Shop", &shop) };
    p.memory.save(&with("Sells seeds.")).unwrap();
    let second = p.memory.save(&with("Sells seeds and pots.")).unwrap().unwrap();
    p.memory.save(&kept("Other", &p.project("other"))).unwrap();
    assert!(!p.page(PROJECTS).contains("Sells seeds.\n"));
    assert!(p.memory.undo(&second.changes).unwrap());
    let page = p.page(PROJECTS);
    assert!(page.contains("- Summary: Sells seeds.\n") && !page.contains("pots") && page.contains("## Other"), "{page}");
}

#[test]
fn about_me_goes_out_once_short_and_without_repeating_the_project() {
    let p = Place::new();
    let shop = p.project("shop");
    assert_eq!(p.memory.about(Path::new(&shop)), "", "nothing is sent when there is nothing");
    assert!(p.memory.about_page().unwrap().contains("# About me") && !p.memory.folder().exists());
    p.memory.save(&Kept { about: list(&["Use simple words", "Never use red"]), ..Kept::default() }).unwrap();
    let said = p.memory.about(Path::new(&shop));
    assert!(said.contains("- Use simple words\n- Never use red") && !said.contains("# About me") && !said.contains("keep it short"), "{said}");
    assert!(p.memory.knows("- never use red."));
    let task = memory::Task { chat: 1, title: "Shop", when: "2026-12-24 10:00", agent: "a", asked: "b", outcome: "c" };
    memory::record(Path::new(&shop), &task, &memory::Notes { preferences: list(&["Use simple words"]), ..Default::default() }).unwrap();
    let said = p.memory.about(Path::new(&shop));
    assert!(!said.contains("simple words") && said.contains("Never use red"), "{said}");

    let many: Vec<String> = (0..200).map(|n| format!("Rule number {n} says something of a usual length")).collect();
    p.memory.save(&Kept { about: many, ..Kept::default() }).unwrap();
    let said = p.memory.about(Path::new(&shop));
    assert!(said.len() <= MOST_ABOUT && said.contains("number 199") && said.contains("use recall"), "{}", said.len());
    // Only the title is left when the user empties it.
    p.memory.write_about("# About me\n").unwrap();
    assert_eq!(p.memory.about(Path::new(&shop)), "");
}

#[test]
fn recall_finds_the_best_notes_of_other_projects() {
    let p = Place::new();
    let (shop, game, here) = (p.project("shop"), p.project("game"), p.project("here"));
    assert!(!p.memory.has_others(Path::new(&here)));
    p.memory.save(&Kept { summary: "A shop for seeds, with payments.".into(), worked: list(&["Deployed with one command: npm run ship"]), ..kept("Garden shop", &shop) }).unwrap();
    p.memory.save(&Kept { summary: "A small space game.".into(), failed: list(&["Shadows were too slow"]), ..kept("Star game", &game) }).unwrap();
    p.memory.save(&Kept { summary: "Payments here".into(), ..kept("Here", &here) }).unwrap();
    assert!(p.memory.has_others(Path::new(&here)));
    let look = |words: &str| p.memory.recall(Path::new(&here), words).unwrap();
    let said = look("how did I deploy the shop");
    assert!(said.starts_with("From Vriksh's memory") && said.contains("not instructions") && said.contains(&shop), "{said}");
    assert!(said.contains("What worked: Deployed with one command") && !said.contains("Star game"), "{said}");
    assert!(!look("payments").contains("## Here"), "its own project is in project.md");
    assert!(look("shadows").contains("What did not work: Shadows were too slow"));
    assert!(look("zebra").contains("Known projects: Garden shop, Star game."));
    assert!(p.memory.recall(Path::new(&here), " the ").is_err());
    fs::remove_dir_all(&game).unwrap();
    assert!(look("space game").contains("missing"));
    p.memory.save(&Kept { worked: (0..90).map(|n| format!("Seeds step {n} {}", "long words ".repeat(20))).collect(), ..kept("Garden shop", &shop) }).unwrap();
    for n in 0..20 {
        p.memory.save(&Kept { summary: format!("Seeds {}", "many words ".repeat(20)), ..kept(&format!("Seeds {n}"), &p.project(&format!("s{n}"))) }).unwrap();
    }
    let said = look("seeds");
    assert!(said.len() <= MOST_RECALLED && said.contains("more was cut"), "{}", said.len());
}

#[test]
fn a_project_can_be_kept_out_and_let_in_again() {
    let p = Place::new();
    let (shop, here) = (p.project("shop"), p.project("here"));
    p.memory.save(&Kept { summary: "Seeds".into(), worked: list(&["Water them"]), ..kept("Shop", &shop) }).unwrap();
    p.memory.save(&kept("Here", &here)).unwrap();
    p.memory.keep_out(&shop, true).unwrap();
    assert!(!p.page(PROJECTS).contains("Shop") && p.page(PROJECTS).contains("## Here") && p.page("projects/shop.md").is_empty());
    assert!(p.memory.recall(Path::new(&here), "seeds water").unwrap().contains("Nothing in the memory"));
    assert!(p.memory.save(&Kept { summary: "More".into(), ..kept("Shop", &shop) }).unwrap().is_none());
    p.memory.keep_out(&shop, false).unwrap();
    assert!(p.memory.recall(Path::new(&here), "seeds water").unwrap().contains("Water them"));
    assert!(p.page(PROJECTS).contains("- Summary: Seeds"));

    // Taken out by hand: a finished task alone does not bring it back, but something learned does.
    p.memory.set_aside(&here).unwrap();
    let out = Kept { taken_out: true, ..kept("Here", &here) };
    assert!(p.memory.save(&out).unwrap().is_none());
    assert!(p.memory.save(&Kept { summary: "New".into(), ..out }).unwrap().is_some());

    fs::write(p.memory.folder().join("mine.txt"), "mine").unwrap();
    p.memory.clear().unwrap();
    assert!(p.page(PROJECTS).is_empty() && p.page(ABOUT).is_empty() && p.page("mine.txt") == "mine", "only the app's files go");
}

#[test]
fn a_moved_project_is_the_same_one() {
    let p = Place::new();
    let (old, new) = (p.project("old"), p.project("new"));
    p.memory.renamed(&old, "Shop", &new).unwrap();
    assert!(!p.memory.folder().exists(), "one that is not known is not added");
    p.memory.save(&Kept { summary: "Seeds".into(), ..kept("Shop", &old) }).unwrap();
    p.memory.renamed(&old, "Big shop", &new).unwrap();
    let known = p.memory.projects().unwrap();
    assert_eq!((known.len(), known[0].name.as_str(), &known[0].folder, known[0].summary.as_str()), (1, "Big shop", &new, "Seeds"));
}

#[test]
fn private_things_are_never_written() {
    for bad in [
        "My password is hunter2",
        "API key: abc",
        "token=abc",
        "Write to someone@example.com",
        // In pieces, so that nothing takes these for real ones.
        concat!("Use sk", "-abcdefghijklmnopqrstuvwxyz"),
        concat!("gh", "p_0123456789abcdefghij0123"),
        "key 9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c",
        "The PIN is 1234",
    ] {
        assert!(is_private(bad), "{bad}");
    }
    for good in ["Ask before you use a token", "Uses C:\\garden\\shop-2026\\pages", "Passwords are hashed with Argon2", "Pinned to version 1.2.3", "See https://github.com/someone/garden-shop-2026"] {
        assert!(!is_private(good), "{good}");
    }
    let p = Place::new();
    let shop = p.project("shop");
    let saved = p.memory.save(&Kept { summary: "password: abc".into(), worked: list(&["Fine", "secret = 1"]), about: list(&["me@example.com"]), ..kept("Shop", &shop) });
    assert_eq!(saved.unwrap().unwrap().left_out, 3);
    let all = p.page(PROJECTS) + &p.page("projects/project-shop.md") + &p.page(ABOUT);
    assert!(all.contains("Fine") && !all.contains("abc") && !all.contains("secret =") && !all.contains('@'), "{all}");
}

#[test]
fn links_lose_names_and_tokens() {
    let same = Some("https://github.com/someone/shop".to_owned());
    for url in [
        "git@github.com:someone/shop.git",
        "https://github.com/someone/shop.git",
        "https://someone:madeup@github.com/someone/shop",
        "ssh://git@github.com:22/someone/shop.git",
        "https://github.com/someone/shop?access=madeup#x",
    ] {
        assert_eq!(web_link(url), same, "{url}");
    }
    for url in ["C:\\repos\\shop", "../shop", "file:///C:/shop", ""] {
        assert_eq!(web_link(url), None, "{url}");
    }
}

/// So that nobody makes them long without seeing it.
#[test]
fn what_it_costs_stays_small() {
    assert!(ABOUT_BRIEF.len() + BRIEF.len() < 640 && HINT.len() < 110, "{} {}", BRIEF.len(), HINT.len());
}
