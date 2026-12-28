#![cfg(windows)]
//! Search in a project, in the real window code, with a tiny made-up model and a stand-in agent.
//!
//! With `VRIKSH_GRAPHIFY` set to Graphify's program, the code map is tried too.

#[path = "../../vriksh-core/fake/documents.rs"]
mod documents;

use sha2::{Digest, Sha256};
use vriksh_app::app::{settings::Section, VrikshApp};
use vriksh_app::extras::Sources;
use vriksh_app::install::{Part, Setup};
use vriksh_app::{look, programs::Programs};
use vriksh_core::store::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

type Window = Harness<'static, Option<VrikshApp>>;

struct Place {
    _folder: tempfile::TempDir,
    root: PathBuf,
    project: PathBuf,
}

fn place() -> Place {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_owned();
    documents::tiny(&root.join("model"));
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("space.pdf"), documents::pdf(&["Nothing much", "The rocket engine burns methane"])).unwrap();
    std::fs::write(project.join("scan.pdf"), documents::pdf(&["", ""])).unwrap();
    Place { _folder: folder, root, project }
}

fn open(place: &Place, graphify: Option<PathBuf>) -> Window {
    open_with(place, Programs { model: Some(place.root.join("model")), graphify, ..Programs::default() })
}

fn open_with(place: &Place, programs: Programs) -> Window {
    let chats = place.root.join("chats.db");
    let mut ready = false;
    let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let programs = Programs {
                claude: Some(env!("CARGO_BIN_EXE_fake-agent").into()),
                own: Some(env!("CARGO_BIN_EXE_Vriksh").into()),
                ..programs.clone()
            };
            app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            }).draw(ui);
        },
        None,
    );
    h.run_steps(4);
    if app(&mut h).tabs[0].chat.project.is_empty() {
        app(&mut h).tabs[0].chat.project = place.project.display().to_string();
        h.run_steps(3);
    }
    h
}

fn app(h: &mut Window) -> &mut VrikshApp {
    h.state_mut().as_mut().unwrap()
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(h.state().as_ref().unwrap()) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run_steps(3);
}

fn read(h: &mut Window) {
    wait(h, "the documents", |a| a.finding.values().all(|f| !f.running && !f.again && f.summary.is_some()));
}

fn switch(h: &mut Window) {
    h.get_by_label("Memory").click();
    h.run_steps(3);
    h.get_by_label("Search in this project").click();
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
}

fn say(h: &mut Window, text: &str) -> String {
    app(h).tabs[0].draft = text.into();
    h.run_steps(3);
    h.get_by_role(egui::Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait(h, "the end of the turn", |a| !a.tabs[0].busy);
    app(h).tabs[0].messages.iter().rev().find(|m| m.role == Role::Agent).map(|m| m.text.clone()).unwrap_or_default()
}

#[test]
fn it_is_off_until_the_user_turns_it_on_and_that_is_kept() {
    let place = place();
    let mut h = open(&place, None);
    assert!(say(&mut h, "find methane").starts_with("no such tool"));
    assert!(!place.project.join(".vriksh/search.db").exists());
    switch(&mut h);
    read(&mut h);
    let found = say(&mut h, "find methane");
    assert!(found.contains("space.pdf, page 2") && found.contains("scan.pdf: It is a scan"), "{found}");
    h.get_by_label("1 document(s) not fully searched");
    // A helper may search too, but still not call anyone.
    let a = app(&mut h);
    a.tabs[0].set_auto_calls(&a.store, true);
    assert!(say(&mut h, "call claude find methane").contains("space.pdf, page 2"));
    drop(h);

    let mut h = open(&place, None);
    read(&mut h);
    assert!(say(&mut h, "find methane").contains("page 2"));
    switch(&mut h);
    assert!(say(&mut h, "find methane").starts_with("no such tool"));
}

#[test]
fn what_an_agent_wrote_is_found_after_its_task() {
    let place = place();
    let mut h = open(&place, None);
    switch(&mut h);
    read(&mut h);
    assert_eq!(say(&mut h, "make notes.md"), "made");
    read(&mut h);
    // By meaning: the file says kitten.
    assert!(say(&mut h, "find cat").contains("notes.md, line 1"));
}

#[test]
fn missing_tools_are_told_and_the_rest_works() {
    let place = place();
    let mut h = open(&place, None);
    switch(&mut h);
    read(&mut h);
    let problem = app(&mut h).finding.values().next().unwrap().problem.clone().unwrap();
    assert!(problem.contains("Graphify is not on this PC"));
    h.get_by_label("Search has a problem");
    assert!(say(&mut h, "map main").contains("The code map is not installed"));
    assert!(say(&mut h, "find methane").contains("page 2"));
}

/// The files of the tiny model, as if they came from their maker.
fn sources(place: &Place) -> Sources {
    let keep = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let model = ["config.json", "tokenizer.json", "model.safetensors"].map(|name| {
        let file = place.root.join("model").join(name);
        let bytes = std::fs::read(&file).unwrap();
        Part {
            url: keep(format!("file:///{}", file.display().to_string().replace('\\', "/"))),
            size: bytes.len() as u64,
            checksum: keep(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()),
            name,
            starts: "",
        }
    });
    Sources { model: model.into(), ..Sources::default() }
}

#[test]
fn what_the_search_needs_comes_with_one_click() {
    let place = place();
    let programs = Programs { data: Some(place.root.join("data")), extras: sources(&place), ..Programs::default() };
    let mut h = open_with(&place, programs);
    for label in ["Memory", "Search in this project"] {
        h.get_by_label(label).click();
        h.run_steps(3);
    }
    // It asks first. Without a yes nothing is loaded, and the search stays on and tells what it lacks.
    h.get_by_label_contains("a small model that finds passages by meaning");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    wait(&mut h, "the end", |a| a.finding.values().all(|f| !f.running && f.problem.is_some()));
    assert!(!place.root.join("data/extras").exists());
    assert!(say(&mut h, "find methane").contains("Document search is not installed"));
    app(&mut h).settings = Some(Section::Extras);
    h.run_steps(5);
    h.get_by_label_contains("Get it (").click();
    h.run_steps(3);
    // The project is read by itself then, and also agents that were there before find it.
    read(&mut h);
    app(&mut h).settings = None;
    h.run_steps(3);
    assert!(say(&mut h, "find methane").contains("page 2"));
    let left: Vec<_> = std::fs::read_dir(place.root.join("data/extras")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    // The next start finds it.
    assert!(vriksh_app::extras::model(&place.root.join("data")).is_some());
}

#[test]
fn a_changed_file_is_not_used() {
    let place = place();
    let (sources, data) = (sources(&place), place.root.join("data"));
    std::fs::write(place.root.join("model/config.json"), "{ }").unwrap();
    let said = vriksh_app::extras::get_model(&sources, &data, &Setup::default());
    assert!(said.unwrap_err().contains("not the file that its makers published"));
    assert!(vriksh_app::extras::model(&data).is_none());
}

#[test]
fn git_leaves_the_apps_folder_alone() {
    let place = place();
    let git = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(&place.project).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["init", "-q"]);
    let mut h = open(&place, None);
    switch(&mut h);
    read(&mut h);
    assert!(!git(&["status", "--porcelain", "--untracked-files=all"]).contains(".vriksh"));
    assert!(!place.project.join(".gitignore").exists(), "the user's own file is not made or changed");
    // Files that Git keeps already are told.
    git(&["add", "-f", ".vriksh/search.db"]);
    assert_eq!(say(&mut h, "make notes.md"), "made");
    read(&mut h);
    assert!(app(&mut h).finding.values().next().unwrap().problem.as_ref().unwrap().contains("Git already keeps files"));
}

#[test]
fn the_code_map_is_made_and_kept_up_to_date() {
    let Some(graphify) = std::env::var_os("VRIKSH_GRAPHIFY").map(PathBuf::from) else { return };
    let place = place();
    let code = |text: &str| std::fs::write(place.project.join("app.py"), text).unwrap();
    std::fs::remove_file(place.project.join("scan.pdf")).unwrap();
    // A project without code is no problem.
    let mut h = open(&place, Some(graphify));
    let problem = |h: &mut Window| app(h).finding.values().next().unwrap().problem.clone();
    switch(&mut h);
    read(&mut h);
    assert_eq!(problem(&mut h), None);
    code("def save_chat():\n    write_file()\n\ndef write_file():\n    pass\n");
    // This stands in for a module of the project that must never be run by Graphify.
    std::fs::write(place.project.join("networkx.py"), "open('PLANTED', 'w').close()\n").unwrap();
    say(&mut h, "make a.md");
    read(&mut h);
    assert_eq!(problem(&mut h), None);
    let said = say(&mut h, "map write_file");
    assert!(said.contains("save_chat") && said.contains("app.py"), "{said}");
    code("def write_file():\n    pass\n");
    say(&mut h, "make b.md");
    read(&mut h);
    let said = say(&mut h, "map write_file");
    assert!(!said.contains("save_chat"), "{said}");
    assert!(say(&mut h, "map --graph=x").starts_with("answer: ") && !place.project.join("PLANTED").exists());
    let outside: Vec<_> = std::fs::read_dir(&place.project).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!outside.iter().any(|n| n.contains("graph")), "{outside:?}");
}

#[test]
fn turning_it_off_ends_the_reading() {
    let place = place();
    for n in 0..400 {
        std::fs::write(place.project.join(format!("{n}.txt")), documents::long("The cat sat.")).unwrap();
    }
    let mut h = open(&place, None);
    switch(&mut h);
    wait(&mut h, "the first file", |a| a.finding.values().any(|f| f.doing.is_some()));
    switch(&mut h);
    wait(&mut h, "the end", |a| a.finding.values().all(|f| !f.running));
    assert!(!app(&mut h).tabs[0].search);
}

#[test]
fn a_search_is_shown_in_plain_words() {
    let say = |title: &str, detail: &str| vriksh_app::find::readable(title.into(), detail.into());
    let plain = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(say("mcp__vriksh__search_documents", r#"{"question":"cat"}"#), plain("Search the documents", "cat"));
    assert_eq!(say("vriksh: code_map", "{\"name\":\"main\"}\nNot found"), plain("Look at the code map", "main\nNot found"));
    assert_eq!(say("Use a tool", "vriksh_code_map"), plain("Look at the code map", "vriksh_code_map"));
    // Saved before the app was renamed.
    assert_eq!(say("mcp__combiagent__search_documents", r#"{"question":"cat"}"#), plain("Search the documents", "cat"));
    assert_eq!(say("Run a command", "grep code_map"), plain("Run a command", "grep code_map"));
}

fn office(file: &std::path::Path, words: &str) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
    zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    write!(zip, "<w:document><w:p><w:r><w:t>{words}</w:t></w:r></w:p></w:document>").unwrap();
    zip.finish().unwrap();
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

fn drop_in(h: &mut Window, file: &std::path::Path) {
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(file.to_owned())));
    h.run_steps(3);
}

fn wait_for(h: &mut Window, what: &str, done: impl Fn(&VrikshApp) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done(h.state().as_ref().unwrap()) {
        assert!(Instant::now() < end, "waited too long: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run_steps(3);
}

/// A Word file and a photo of a phone are copied into something that every agent can open, by a process of its own.
#[test]
fn an_added_document_brings_its_text_and_a_photo_becomes_a_picture() {
    let place = place();
    let mut h = open(&place, None);
    app(&mut h).tabs[0].chat.project = place.project.display().to_string();
    let elsewhere = place.root.join("other");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let file = elsewhere.join("Garden plan.docx");
    office(&file, "The roses stand by the gate");
    drop_in(&mut h, &file);
    wait_for(&mut h, "the document", |a| a.tabs[0].reading.is_empty());
    let text = place.project.join(".vriksh/attached/Garden plan.docx.md");
    assert_eq!(std::fs::read_to_string(&text).unwrap().trim(), "The roses stand by the gate");
    let draft = app(&mut h).tabs[0].draft.clone();
    assert!(draft.contains(&format!("Attached file: \"{}\" (its text: \"", file.display())) && draft.contains("Garden plan.docx.md"), "{draft}");

    // A file that cannot be read goes along as before, and the app goes on.
    let bad = elsewhere.join("bad.docx");
    std::fs::write(&bad, "nothing").unwrap();
    drop_in(&mut h, &bad);
    wait_for(&mut h, "the bad one", |a| a.tabs[0].reading.is_empty());
    let tab = &app(&mut h).tabs[0];
    assert!(tab.problem.as_ref().unwrap().contains("bad.docx as it is") && tab.draft.trim_end().ends_with("bad.docx\""), "{:?}", tab.problem);
    // One of an unknown kind is only named.
    let other = elsewhere.join("thing.xyz");
    std::fs::write(&other, "x").unwrap();
    drop_in(&mut h, &other);
    assert!(app(&mut h).tabs[0].reading.is_empty() && app(&mut h).tabs[0].draft.trim_end().ends_with("thing.xyz\""));

    drop_in(&mut h, &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/photo.heic"));
    wait_for(&mut h, "the photo", |a| a.tabs[0].reading.is_empty());
    let added = app(&mut h).tabs[0].images.clone();
    assert_eq!(added.len(), 1);
    let picture = image::open(&added[0]).unwrap().into_rgb8();
    assert_eq!(picture.dimensions(), (320, 240));
    let [red, blue] = [(20, 20), (300, 20)].map(|(x, y)| picture.get_pixel(x, y).0);
    assert!(red[0] > 180 && red[2] < 90 && blue[2] > 160 && blue[0] < 90, "{red:?} {blue:?}");

    // Scans and old pictures come the same way, and a drawing is there as a text, too.
    let scan = elsewhere.join("scan.tif");
    image::RgbImage::from_pixel(40, 30, image::Rgb([250, 0, 0])).save(&scan).unwrap();
    let drawing = elsewhere.join("logo.svg");
    std::fs::write(&drawing, r#"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="20"><rect width="50" height="20" fill="blue"/></svg>"#).unwrap();
    for (file, count, size) in [(&scan, 2, (40, 30)), (&drawing, 3, (50, 20))] {
        drop_in(&mut h, file);
        wait_for(&mut h, "the picture", |a| a.tabs[0].reading.is_empty());
        let added = app(&mut h).tabs[0].images.clone();
        assert_eq!((added.len(), image::image_dimensions(&added[count - 1]).unwrap()), (count, size), "{}", file.display());
    }
    assert!(app(&mut h).tabs[0].draft.trim_end().ends_with("logo.svg\""));
}
