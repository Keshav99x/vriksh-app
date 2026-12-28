//! Tools that some parts of Vriksh need and that not everybody wants. Vriksh gets each of them after a click, for itself
//! only: nothing has to be installed by hand, and neither the PATH nor the settings of this PC are touched.

use crate::find;
use crate::install::{self, Part, Setup, Source};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Extra {
    Documents,
    Code,
    Browser,
}

/// Where they come from. Tests have none, so they load nothing.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// The files of the search model.
    pub model: Vec<Part>,
    /// uv, a program that installs Python programs.
    pub uv: Option<Part>,
    pub node: Option<Part>,
}

const MODEL: &str = "search-model-bf8b0566";
const PYTHON: &str = "3.12.16";
/// Each package with its version and its checksum.
const GRAPHIFY: &str = include_str!("../../../scripts/graphify.txt");
const MAP: &str = "graphify-0.9.133";
/// What uv gets once it is there: Python and the packages.
const MAP_SIZE: u64 = 47_000_000;
/// It is written last, so a folder without it is not complete.
const WHOLE: &str = "vriksh-whole";

impl Sources {
    pub fn real() -> Self {
        let model = |name, size, checksum, url| Part { url, size, checksum, name, starts: "" };
        Self {
            model: vec![
                model("config.json", 202, "2a6ac0e9aaa356a68a5688070db78fc3a464fefe85d2f06a1905ce3718687553",
                    "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/config.json"),
                model("tokenizer.json", 683_666, "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50",
                    "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/tokenizer.json"),
                model("model.safetensors", 30_236_760, "f65d0f325faadc1e121c319e2faa41170d3fa07d8c89abd48ca5358d9a223de2",
                    "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/model.safetensors"),
            ],
            uv: Some(Part {
                url: "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip",
                size: 15_809_813,
                checksum: "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f",
                name: "uv-0.14.0",
                starts: "uv.exe",
            }),
            node: Some(Part {
                url: "https://nodejs.org/dist/v26.15.1/win-x64/node.exe",
                size: 100_523_336,
                checksum: "b1ace379282a421fdd144e7b4b6870bec23daba268f8919e3405b307d7c5500e",
                name: "node-26.15.1.exe",
                starts: "",
            }),
        }
    }
}

fn home(data: &Path) -> PathBuf {
    data.join("extras")
}

/// The folder of the search model, if it is whole.
pub fn model(data: &Path) -> Option<PathBuf> {
    let folder = home(data).join(MODEL);
    ["config.json", "tokenizer.json", "model.safetensors"].iter().all(|name| folder.join(name).is_file()).then_some(folder)
}

pub fn graphify(data: &Path) -> Option<PathBuf> {
    let folder = home(data).join(MAP);
    folder.join(WHOLE).is_file().then(|| folder.join("Scripts").join("graphify.exe")).filter(|program| program.is_file())
}

pub fn node(data: &Path, sources: &Sources) -> Option<PathBuf> {
    sources.node.as_ref().map(|part| home(data).join(part.name)).filter(|program| program.is_file())
}

/// What has to be loaded, in bytes.
pub fn size(extra: Extra, sources: &Sources, node: bool, tool: Option<&Source>) -> u64 {
    match extra {
        Extra::Documents => sources.model.iter().map(|part| part.size).sum(),
        Extra::Code => sources.uv.as_ref().map_or(0, |uv| uv.size + MAP_SIZE),
        Extra::Browser => sources.node.as_ref().filter(|_| node).map_or(0, |node| node.size) + tool.map_or(0, |tool| tool.size),
    }
}

/// Returns the folder of the model.
pub fn get_model(sources: &Sources, data: &Path, setup: &Setup) -> Result<PathBuf, String> {
    let folder = home(data).join(MODEL);
    let parts: Vec<&Part> = sources.model.iter().filter(|part| !folder.join(part.name).is_file()).collect();
    install::get_parts(&parts, &folder, setup)?;
    model(data).ok_or_else(|| "A file of the search model is missing.".into())
}

pub fn get_node(sources: &Sources, data: &Path, setup: &Setup) -> Result<PathBuf, String> {
    let part = sources.node.as_ref().ok_or("Vriksh does not know where to get Node.js.")?;
    install::get_parts(&[part], &home(data), setup)?;
    let program = home(data).join(part.name);
    if crate::programs::version(&program).is_none() {
        let _ = std::fs::remove_file(&program);
        return Err("Node.js was loaded, but Windows does not let it run.".into());
    }
    Ok(program)
}

/// The code map runs with a Python of its own. uv gets that and the packages, and checks each of them.
pub fn get_graphify(sources: &Sources, data: &Path, setup: &Setup) -> Result<PathBuf, String> {
    let part = sources.uv.as_ref().ok_or("Vriksh does not know where to get the code map.")?;
    let home = home(data);
    if !home.join(part.name).exists() {
        install::get_parts(&[part], &home, setup)?;
    }
    setup.progress.checking.store(true, Ordering::Relaxed);
    let (uv, place) = (home.join(part.name).join(part.starts), home.join(MAP));
    let cannot = |error: std::io::Error| format!("The folder for it could not be used: {error}");
    // Python keeps the full path of its folder, so it is made where it stays. Only an incomplete one can be there.
    if place.exists() {
        std::fs::remove_dir_all(&place).map_err(cannot)?;
    }
    let list = home.join("graphify.txt");
    std::fs::write(&list, GRAPHIFY).map_err(cannot)?;
    let done = run(uv_command(&uv, &home).args(["venv", "--quiet", "--managed-python", "--python", PYTHON]).arg(&place), setup)
        .and_then(|()| {
            let mut command = uv_command(&uv, &home);
            command.args(["pip", "install", "--quiet", "--no-deps", "--only-binary", ":all:", "--require-hashes", "--default-index", "https://pypi.org/simple"]);
            run(command.arg("--python").arg(place.join("Scripts").join("python.exe")).arg("--requirement").arg(&list), setup)
        })
        .and_then(|()| {
            let mut command = Command::new(place.join("Scripts").join("python.exe"));
            run(command.args(["-I", "-c", "import graphify"]).creation_flags(CREATE_NO_WINDOW), setup)
        })
        .and_then(|()| std::fs::write(place.join(WHOLE), "").map_err(cannot));
    // Only Python and the code map are needed later.
    let _ = std::fs::remove_file(&list);
    let _ = std::fs::remove_dir_all(home.join("uv-cache"));
    if let Err(error) = done {
        let _ = std::fs::remove_dir_all(&place);
        return Err(error);
    }
    let _ = std::fs::remove_dir_all(home.join(part.name));
    graphify(data).ok_or_else(|| "The code map was loaded, but its program is missing.".into())
}

/// uv keeps everything in this folder, and none of the user's own settings reach it.
fn uv_command(uv: &Path, home: &Path) -> Command {
    let mut command = Command::new(uv);
    command.current_dir(home).env_clear().creation_flags(CREATE_NO_WINDOW);
    for name in ["SystemRoot", "SystemDrive", "TEMP", "TMP", "PATH", "PATHEXT", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("UV_PYTHON_INSTALL_DIR", home.join("python"))
        .env("UV_CACHE_DIR", home.join("uv-cache"))
        .env("UV_NO_CONFIG", "1")
        .env("UV_LINK_MODE", "copy")
        .env("UV_PYTHON_INSTALL_BIN", "0")
        .env("UV_PYTHON_INSTALL_REGISTRY", "0");
    command
}

fn run(command: &mut Command, setup: &Setup) -> Result<(), String> {
    let stop = &setup.progress.stop;
    match find::run(command, Duration::from_secs(900), stop, |_| {}) {
        // Nothing is said when the user has stopped it.
        _ if stop.load(Ordering::Relaxed) => Err(String::new()),
        Ok(_) => Ok(()),
        Err(error) => Err(format!("The code map could not be set up. Check your internet connection and try again. {error}")),
    }
}

/// Each file has a fixed version and a checksum. Nothing is loaded.
#[test]
fn everything_comes_from_its_maker_and_is_checked() {
    let sources = Sources::real();
    let (uv, node) = (sources.uv.unwrap(), sources.node.unwrap());
    assert!(uv.url.starts_with("https://github.com/astral-sh/uv/releases/download/") && node.url.starts_with("https://nodejs.org/dist/v"));
    for part in sources.model.iter().chain([&uv, &node]) {
        assert!(part.url.starts_with("https://") && part.checksum.len() == 64 && part.size > 0, "{}", part.name);
    }
    let packages = GRAPHIFY.lines().filter(|line| line.contains("==")).count();
    assert!(packages > 20 && GRAPHIFY.matches("--hash=sha256:").count() >= packages);
    assert!(GRAPHIFY.contains(&MAP.replace("graphify-", "graphifyy==")));
}

/// The real ones, on a PC without Python.
#[test]
#[ignore = "loads 200 MB"]
fn the_real_ones_work() {
    let folder = tempfile::tempdir().unwrap();
    let (data, sources) = (folder.path(), Sources::real());
    for (extra, get) in [(Extra::Documents, get_model as fn(&Sources, &Path, &Setup) -> Result<PathBuf, String>), (Extra::Code, get_graphify), (Extra::Browser, get_node)] {
        let begun = std::time::Instant::now();
        let got = get(&sources, data, &Setup::default()).unwrap_or_else(|why| panic!("{extra:?}: {why}"));
        println!("{extra:?} in {:.0} s: {}", begun.elapsed().as_secs_f32(), got.display());
    }
    let left: Vec<String> = std::fs::read_dir(home(data)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    println!("{left:?}");
    assert!(!left.iter().any(|name| name.starts_with("uv") || name.starts_with("loading")));
    let project = data.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.py"), "def orbit():\n    return burn()\n\ndef burn():\n    return 1\n").unwrap();
    std::fs::write(project.join("b.md"), "The kitten sleeps in the garden.\n".repeat(30)).unwrap();
    let programs = crate::programs::Programs { data: Some(data.into()), ..Default::default() };
    let programs = crate::programs::Programs { model: model(data), graphify: graphify(data), ..programs };
    let (sender, news) = std::sync::mpsc::channel();
    find::update(&programs, project.clone(), Default::default(), move |news| _ = sender.send(news));
    let mapped = news.iter().filter_map(|news| if let find::News::Problem(why) = news { Some(why) } else { None }).collect::<String>();
    // A test is not Vriksh itself, so it cannot start the reader of documents.
    assert!(!mapped.contains("mapped"), "{mapped}");
    assert!(std::fs::read_dir(project.join(".vriksh/graph")).unwrap().flatten().any(|e| e.file_name() == "graph.json"));
    vriksh_core::search::Model::load(&model(data).unwrap(), find::MODEL).unwrap();
}
