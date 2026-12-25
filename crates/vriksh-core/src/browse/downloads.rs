//! Files that pages send. Each waits in a folder of the browser until it is complete and the user has said where it goes.

use super::{clean_site, lock, saving, Browser, Inner, Level, User, View};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// How long an agent waits for a file that is coming in. It can ask again.
const LONGEST: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub id: u64,
    pub chat: i64,
    pub name: String,
    /// The site it comes from.
    pub site: String,
    pub got: u64,
    /// 0 if the site does not say.
    pub total: u64,
    pub stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// Where should it go? The agent may have named a folder, and the last one may not have worked.
    Asking { wish: Option<PathBuf>, problem: String },
    Loading(PathBuf),
    Saved(PathBuf),
    Failed(String),
    /// The user does not want it.
    Dropped,
}

impl Download {
    pub fn is_open(&self) -> bool {
        matches!(self.stage, Stage::Asking { .. } | Stage::Loading(_))
    }
}

pub(super) struct Load {
    about: Download,
    /// The complete file, where it waits.
    file: Option<PathBuf>,
    /// The user started it, so no agent waits for it.
    by_user: bool,
}

/// A size in plain words.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

impl Browser {
    /// The user has chosen where a file goes. `always` is for the other files of this chat too.
    pub fn save(&self, id: u64, folder: &Path, always: bool) {
        let chat = self.0.change(id, |load| load.about.stage = Stage::Loading(folder.to_owned()));
        if let Some(chat) = chat.filter(|_| always) {
            self.0.place(chat, |place| place.folder = Some(folder.to_owned()));
        }
        self.0.finish(id);
    }

    /// The user does not want this file, or no longer.
    pub fn drop_download(&self, id: u64) {
        self.0.drop_download(id);
    }

    pub(super) fn wait_for_files(&self, chat: i64, user: &User) {
        let mine = |open: &dyn Fn(&Load) -> bool| lock(&self.0.downloads).iter().filter(|l| l.about.chat == chat && !l.by_user && open(l)).map(|l| l.about.clone()).collect::<Vec<_>>();
        let since = Instant::now();
        loop {
            let open = mine(&|load| load.about.is_open());
            if open.is_empty() || self.ended() {
                return;
            }
            if (user.gone)() {
                // The agent was stopped, so nobody needs an answer any more.
                return open.iter().filter(|d| matches!(d.stage, Stage::Asking { .. })).for_each(|d| self.0.drop_download(d.id));
            }
            let asks = open.iter().any(|d| matches!(d.stage, Stage::Asking { .. }));
            if !asks && since.elapsed() > LONGEST {
                for file in open {
                    let much = if file.total > 0 { format!("{} of {}", size(file.got), size(file.total)) } else { size(file.got) };
                    self.0.place(chat, |place| place.news.push(format!("“{}” is still loading: {much}. Wait for it with do=wait.", file.name)));
                }
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Inner {
    pub(super) fn is_loading(&self, chat: i64) -> bool {
        lock(&self.downloads).iter().any(|l| l.about.chat == chat && l.about.is_open())
    }

    /// Changes an open download and tells the window. Returns its chat, if there is such a download.
    fn change(&self, id: u64, act: impl FnOnce(&mut Load)) -> Option<i64> {
        let mut all = lock(&self.downloads);
        let load = all.iter_mut().find(|l| l.about.id == id && l.about.is_open())?;
        act(load);
        let about = load.about.clone();
        drop(all);
        let chat = about.chat;
        (self.tell)(View::Download(about));
        Some(chat)
    }

    fn news(&self, chat: i64, text: String) {
        self.place(chat, |place| place.news.push(text));
    }

    fn name(&self, id: u64) -> String {
        lock(&self.downloads).iter().find(|l| l.about.id == id).map(|l| l.about.name.clone()).unwrap_or_default()
    }

    pub(super) fn drop_download(&self, id: u64) {
        if let Some(chat) = self.change(id, |load| load.about.stage = Stage::Dropped) {
            self.say(json!({ "do": "cancel", "download": id }));
            self.news(chat, format!("The user did not want to save “{}”.", self.name(id)));
        }
    }

    pub(super) fn forget_downloads(&self, chat: i64) {
        let open: Vec<u64> = lock(&self.downloads).iter().filter(|l| l.about.chat == chat && l.about.is_open()).map(|l| l.about.id).collect();
        open.into_iter().for_each(|id| self.drop_download(id));
        lock(&self.downloads).retain(|l| l.about.chat != chat);
    }

    pub(super) fn hear_download(self: &Arc<Self>, id: u64, message: &Value) {
        let number = |name: &str| message[name].as_u64().unwrap_or_default();
        let word = |name: &str| message[name].as_str().unwrap_or_default();
        if let Some(name) = message["name"].as_str() {
            return self.begin(id, number("chat") as i64, name, word("from"), number("total"));
        }
        if let Some(file) = message["done"].as_str() {
            let whole = std::fs::metadata(file).map(|m| m.len()).unwrap_or_default();
            self.change(id, |load| {
                load.file = Some(file.into());
                (load.about.got, load.about.total) = (whole, whole);
            });
            return self.finish(id);
        }
        if let Some(why) = message["failed"].as_str() {
            let why = if why.is_empty() { "The download was stopped." } else { why };
            if let Some(chat) = self.change(id, |load| load.about.stage = Stage::Failed(why.into())) {
                self.news(chat, format!("“{}” was not saved. {why}", self.name(id)));
            }
            return;
        }
        self.change(id, |load| (load.about.got, load.about.total) = (number("got"), number("total")));
    }

    fn begin(self: &Arc<Self>, id: u64, chat: i64, name: &str, from: &str, total: u64) {
        let (by_user, level, wish, project, usual) = self.place(chat, |p| (p.taken, p.level, p.wish.clone(), p.project.clone(), p.folder.clone()));
        let wish = Some(wish).filter(|w| !by_user && !w.is_empty());
        let inside = wish.as_deref().and_then(|w| saving::in_project(&project, w));
        let named = inside.clone().or(wish.map(PathBuf::from).filter(|w| w.is_absolute()));
        // Who only looks changes nothing without a question.
        let known = inside.or(usual.filter(|_| named.is_none())).filter(|_| level != Level::Look);
        let stage = known.map_or(Stage::Asking { wish: named, problem: String::new() }, Stage::Loading);
        let about = Download { id, chat, name: saving::clean(name), site: clean_site(from), got: 0, total, stage };
        lock(&self.downloads).push(Load { about: about.clone(), file: None, by_user });
        (self.tell)(View::Download(about));
    }

    /// Puts a file where it belongs, once it is complete and its folder is known.
    fn finish(self: &Arc<Self>, id: u64) {
        let ready = {
            let mut all = lock(&self.downloads);
            let load = all.iter_mut().find(|l| l.about.id == id);
            load.and_then(|load| match &load.about.stage {
                Stage::Loading(folder) => {
                    let folder = folder.clone();
                    load.file.take().map(|file| (load.about.clone(), folder, file))
                }
                _ => None,
            })
        };
        let Some((about, folder, file)) = ready else { return };
        let inner = self.clone();
        // To another drive this can take long.
        thread::spawn(move || match saving::put(&file, &folder, &about.name, &about.site) {
            Ok(place) => {
                inner.say(json!({ "do": "forget", "download": id }));
                inner.news(about.chat, format!("Saved: {} ({})", place.display(), size(about.got)));
                inner.change(id, |load| load.about.stage = Stage::Saved(place));
            }
            // The file is still there, so another folder can be tried.
            Err(error) => {
                let problem = saving::why(&error, &folder);
                inner.place(about.chat, |place| place.folder = place.folder.take().filter(|usual| *usual != folder));
                inner.change(id, |load| {
                    load.file = Some(file);
                    load.about.stage = Stage::Asking { wish: None, problem };
                });
            }
        });
    }
}
