//! Document search with a tiny made-up model, so nothing is downloaded.
//!
//! With `VRIKSH_MODEL` set to the folder of the real one, it is tried too.

#[path = "../fake/documents.rs"]
mod documents;

use vriksh_core::search::{find, looks_secret, names, split, update, Model, Progress, Summary};
use documents::{long, pdf};
use std::fs;
use std::path::Path;

fn tiny(folder: &Path) -> Model {
    documents::tiny(folder);
    Model::load(folder, "tiny").unwrap()
}

/// Updates, and tells which files were read.
fn run(project: &Path, model: &Model) -> (Vec<String>, Summary) {
    let mut read = Vec::new();
    let summary = update(project, model, &mut |p| {
        assert_eq!(Progress::from_line(&p.line()).as_ref(), Some(&p));
        if let Progress::Reading { file, .. } = p {
            read.push(file);
        }
    });
    (read, summary.unwrap())
}

#[test]
fn finds_by_meaning_and_by_word_with_page_and_line() {
    let folder = tempfile::tempdir().unwrap();
    let model = tiny(&folder.path().join("model"));
    let project = folder.path().join("project");
    fs::create_dir_all(project.join("docs")).unwrap();
    fs::write(project.join("docs/space.pdf"), pdf(&["Opening words about nothing", "The rocket engine burns methane"])).unwrap();
    fs::write(project.join("pets.md"), long("A kitten sleeps for twenty hours.")).unwrap();
    let (read, about) = run(&project, &model);
    assert_eq!(read, ["docs/space.pdf", "pets.md"]);
    assert!(about.unreadable.is_empty() && about.files == 2);

    let cat = find(&project, &model, "cat", 1).unwrap();
    assert!(cat.contains("pets.md, line ") && cat.contains("kitten sleeps"), "by meaning: {cat}");
    let methane = find(&project, &model, "methane?", 1).unwrap();
    assert!(methane.contains("docs/space.pdf, page 2"), "by word: {methane}");
    assert!(find(&project, &model, "xylophone", 5).unwrap().starts_with("Nothing in the 2 documents"));
    for odd in ["", "\" OR *", "a:b NEAR(", "'; DROP TABLE files; --"] {
        find(&project, &model, odd, 5).unwrap();
    }
}

#[test]
fn only_new_and_changed_files_are_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let model = tiny(&folder.path().join("model"));
    let project = folder.path().join("project");
    fs::create_dir_all(&project).unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(project.join(name), long("The cat sat.")).unwrap();
    }
    assert_eq!(run(&project, &model).0.len(), 2);
    assert!(run(&project, &model).0.is_empty());
    fs::write(project.join("a.txt"), long("The rocket flew far away.")).unwrap();
    assert_eq!(run(&project, &model).0, ["a.txt"]);
    assert!(find(&project, &model, "rocket", 1).unwrap().contains("a.txt"));
    fs::remove_file(project.join("a.txt")).unwrap();
    assert_eq!(run(&project, &model).1.files, 1);
    assert!(!find(&project, &model, "rocket", 9).unwrap().contains("flew"));
    // Another model starts afresh, and so does a damaged file.
    let other = Model::load(&folder.path().join("model"), "other").unwrap();
    assert_eq!(run(&project, &other).0, ["b.txt"]);
    fs::write(project.join(".vriksh/search.db"), "broken ".repeat(500)).unwrap();
    assert_eq!(run(&project, &other).0, ["b.txt"]);
}

#[test]
fn private_and_ignored_files_are_left_out() {
    let folder = tempfile::tempdir().unwrap();
    let model = tiny(&folder.path().join("model"));
    let project = folder.path().join("project");
    let text = long("The cat sat.");
    for name in [".git/a.md", "target/a.md", "node_modules/x/a.md", "ignored/a.md", ".env.txt", "my-passwords.txt", ".vriksh/a.md", "project.md"] {
        fs::create_dir_all(project.join(name).parent().unwrap()).unwrap();
        fs::write(project.join(name), &text).unwrap();
    }
    fs::write(project.join(".gitignore"), "ignored/\n").unwrap();
    fs::write(project.join("short.md"), "cat").unwrap();
    fs::write(project.join("notes.md"), long(&format!("use sk-{}", "a1".repeat(20)))).unwrap();
    let (read, about) = run(&project, &model);
    assert_eq!(read, ["notes.md"]);
    assert_eq!(about.passages, 0);
    assert!(about.unreadable[0].1.contains("key or password"));
    assert!(looks_secret("a/id_rsa") && looks_secret("x.PEM") && !looks_secret("monkey.md"));
}

#[test]
fn scans_and_damaged_files_are_told() {
    let folder = tempfile::tempdir().unwrap();
    let model = tiny(&folder.path().join("model"));
    let project = folder.path().join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("scan.pdf"), pdf(&["", ""])).unwrap();
    fs::write(project.join("half.pdf"), pdf(&["The cat sat on the mat", ""])).unwrap();
    fs::write(project.join("bad.pdf"), "%PDF-1.4 nonsense").unwrap();
    let about = run(&project, &model).1;
    let why = |name: &str| about.unreadable.iter().find(|u| u.0 == name).map(|u| u.1.clone()).unwrap_or_default();
    assert!(why("scan.pdf").contains("scan or a picture"));
    assert!(why("half.pdf").contains("1 of its 2 pages"));
    assert!(why("bad.pdf").contains("damaged"));
    assert!(find(&project, &model, "cat", 3).unwrap().contains("- scan.pdf: It is a scan"));
}

#[test]
fn passages_are_short_and_lose_nothing() {
    let words: Vec<String> = (0..3000).map(|n| format!("word{n}")).collect();
    let all = split(&words.join(" "));
    assert!(all.iter().all(|p| p.1.len() <= 1400));
    let joined: String = all.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join("\n");
    assert!(words.iter().all(|w| joined.contains(w.as_str())));
    assert!(split(&"語".repeat(5000)).len() > 3);
    assert!(split("\n\n").is_empty());
}

#[test]
fn the_real_model_finds_what_is_meant() {
    let Some(folder) = std::env::var_os("VRIKSH_MODEL") else { return };
    let model = Model::load(Path::new(&folder), "real").unwrap();
    let project = tempfile::tempdir().unwrap();
    let topics = [
        ("cooking.md", "Simmer the lentils with cumin until they are soft, then add salt."),
        ("billing.md", "Customers can get their money back within thirty days of purchase."),
        ("video.md", "Slow camera moves and quiet music give the scene a calm mood."),
    ];
    for (name, line) in topics {
        fs::write(project.path().join(name), format!("{line}\n").repeat(100)).unwrap();
    }
    let start = std::time::Instant::now();
    update(project.path(), &model, &mut |_| {}).unwrap();
    println!("read in {:?}", start.elapsed());
    for (question, name) in [("refund policy", "billing.md"), ("how to make a relaxing film", "video.md"), ("recipe for soup", "cooking.md")] {
        let said = find(project.path(), &model, question, 1).unwrap();
        assert!(said.contains(name), "{question}: {said}");
    }
}

/// Word files of the project, and the texts of files from elsewhere that were added to a message.
#[test]
fn word_files_and_added_ones_are_found_too() {
    use std::io::Write;
    let folder = tempfile::tempdir().unwrap();
    let model = tiny(&folder.path().join("model"));
    let project = folder.path().join("project");
    let attached = project.join(".vriksh").join(vriksh_core::search::ATTACHED);
    fs::create_dir_all(&attached).unwrap();
    fs::write(attached.join("Costs.xlsx.md"), "1: Methane | 12").unwrap();
    fs::write(project.join(".vriksh/other.md"), long("Methane, too")).unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(project.join("Notes.docx")).unwrap());
    zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"<w:document><w:p><w:t>Nothing here</w:t></w:p><w:p><w:t>The rocket burns kerosene</w:t></w:p></w:document>").unwrap();
    zip.finish().unwrap();
    fs::write(project.join("~$Notes.docx"), "a lock of Word").unwrap();
    fs::write(project.join("bad.pptx"), "nothing").unwrap();
    let (read, about) = run(&project, &model);
    assert_eq!(read, [".vriksh/attached/Costs.xlsx.md", "Notes.docx", "bad.pptx"]);
    assert_eq!(about.unreadable, [("bad.pptx".to_owned(), "It is damaged.".to_owned())]);
    let found = find(&project, &model, "kerosene", 1).unwrap();
    assert!(found.contains("Notes.docx, paragraph 1") && found.contains("burns kerosene"), "{found}");
    assert!(find(&project, &model, "methane", 1).unwrap().contains(".vriksh/attached/Costs.xlsx.md, line 1"));
}

#[test]
fn the_names_of_a_project_leave_out_what_nobody_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    for file in ["src/pages/login.rs", ".env", ".github/check.yml", "target/big.o", "node_modules/a/index.js", ".git/HEAD", "Read me.md"] {
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), "x").unwrap();
    }
    fs::write(root.join(".gitignore"), "/target\n").unwrap();
    let names = names(root);
    for seen in ["src/", "src/pages/", "src/pages/login.rs", ".github/check.yml", "Read me.md"] {
        assert!(names.iter().any(|n| n == seen), "{seen} in {names:?}");
    }
    for hidden in ["target", "node_modules", ".git/"] {
        assert!(!names.iter().any(|n| n.starts_with(hidden)), "{hidden} in {names:?}");
    }
}
