//! The browser that the agents share: their questions, the live picture with its tabs, and taking over.

use super::*;
use crate::extras::Extra;
use crate::programs::Browsers;
use base64::Engine;
use egui::{ColorImage, Event as Input, Key, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{RecvTimeoutError, Sender};
use std::sync::{Mutex, TryLockError};
use std::time::Instant;
use vriksh_core::browse::{site, Browser, Download, Hand, Level, User, View, SIZE};
use vriksh_core::link::Browse;
use vriksh_core::session::Jobs;

/// The question that belongs to the browser, among those of a chat.
pub(crate) const BROWSER: &str = "vriksh:browser";

/// An agent waits for the user's answer to a question that Vriksh itself asks.
pub struct OwnAsk {
    pub id: &'static str,
    pub chat: i64,
    pub ask: Ask,
    pub answer: Sender<Answer>,
    /// Nobody waits for it any more.
    pub gone: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Page {
    pub tabs: Vec<vriksh_core::browse::Tab>,
    /// The tab in the picture, and the one that the agent uses.
    pub seen: usize,
    active: usize,
    /// It is a file, such as a PDF, that can be saved.
    file: bool,
    picture: Option<TextureHandle>,
}

/// The size of a page in points, and how many pixels of the screen one point has.
pub type Fit = ((u32, u32), f32);
/// Narrower pages look like those of a phone.
const NARROWEST: f32 = 1024.;

/// The newest picture of each chat. Older ones that nobody has drawn are left out.
type Pictures = Arc<Mutex<HashMap<i64, ColorImage>>>;

struct Mark {
    chat: i64,
    site: String,
    image: Arc<ColorImage>,
    texture: TextureHandle,
    start: Option<Pos2>,
    area: Option<Rect>,
}

#[derive(Default)]
pub struct Browsing {
    running: Option<Browser>,
    /// Counts the starts, so that the last words of an ended one are not taken for the new one's.
    run: u64,
    pub pages: HashMap<i64, Page>,
    pictures: Pictures,
    latest: Option<(i64, Arc<ColorImage>)>,
    mark: Option<Mark>,
    /// The chat whose picture is large.
    pub big: Option<i64>,
    /// The chat whose browser the user has taken over.
    pub taken: Option<i64>,
    watched: Option<(i64, Option<Fit>)>,
    /// The place for the large picture, and since when it has this size.
    fit: Option<(Fit, Instant)>,
    pub downloads: Vec<Download>,
    /// The folder that the user has picked for each of them.
    pub places: HashMap<u64, super::downloads::Place>,
    /// What agents want from the browser while its tool is still missing. The card for it was shown.
    waiting: Vec<Browse>,
    card_shown: bool,
    /// The user wanted to see the browser, and needs its tool first.
    open_after: bool,
    address: String,
    /// The chat that needs the tool which is being loaded.
    for_chat: Option<i64>,
    /// The last click in the picture, for telling a double click.
    click: Option<(Instant, Pos2, u32)>,
}

pub(super) fn level(tab: &Tab) -> Level {
    if !tab.may_write() {
        Level::Look
    } else if tab.mode().unsafe_mode {
        Level::Free
    } else {
        Level::Ask
    }
}

fn picture(data: &str) -> Option<ColorImage> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgb8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgb(size, image.as_raw()))
}

/// An agent pays for the size of a picture, so it gets no larger one because the window is large.
fn smaller(picture: &mut vriksh_core::browse::Picture) {
    let engine = base64::engine::general_purpose::STANDARD;
    let Some(image) = engine.decode(&picture.data).ok().and_then(|bytes| image::load_from_memory(&bytes).ok()) else { return };
    if image.width() <= SIZE.0 && image.height() <= SIZE.1 {
        return;
    }
    let small = image.resize(SIZE.0, SIZE.1, image::imageops::FilterType::Triangle).to_rgb8();
    let mut bytes = Vec::new();
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 60).encode_image(&small).is_ok() {
        (picture.mime, picture.data) = ("image/jpeg".into(), engine.encode(bytes));
    }
}

impl VrikshApp {
    /// The browser, started if it does not run.
    fn browser(&mut self) -> Result<Browser, String> {
        if let Some(browser) = self.browsing.running.as_ref().filter(|b| !b.ended()) {
            return Ok(browser.clone());
        }
        let data = self.programs.data.clone().ok_or("Vriksh has no data folder.")?;
        let port = self.links.as_ref().map(|l| l.port()).unwrap_or_default();
        let command = self.programs.browsers.command(&data, port)?;
        self.browsing.run += 1;
        let (sender, ctx, pictures, run) = (self.sender.clone(), self.ctx.clone(), self.browsing.pictures.clone(), self.browsing.run);
        let browser = Browser::start(command, port, &Jobs, move |view| {
            match view {
                View::Picture { chat, picture: data } => {
                    let Some(image) = picture(&data) else { return };
                    pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat, image);
                }
                view => _ = sender.send(News::Browser(run, view)),
            }
            ctx.request_repaint();
        });
        let browser = browser.map_err(|error| format!("The browser could not be started: {error}"))?;
        self.browsing.watched = None;
        self.browsing.running = Some(browser.clone());
        Ok(browser)
    }

    /// An agent wants something from the browser. It can take long, so it runs beside the window.
    pub(super) fn browse(&mut self, wish: Browse) {
        let can_get = self.can_get(Extra::Browser).is_some();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.chat.id == wish.chat) else { return };
        if let Some(missing) = self.programs.browsers.missing() {
            if missing != Missing::Browser && can_get {
                return self.browsing.waiting.push(wish);
            }
            tab.problem = Some(missing.words().into());
            return wish.reply.send(Err(missing.words().into()));
        }
        let (agent, level, project) = (tab.agent_name(), level(tab), tab.working_folder(&self.programs).unwrap_or_default());
        let browser = match self.browser() {
            Ok(browser) => browser,
            Err(error) => return wish.reply.send(Err(error)),
        };
        browser.set_up(wish.chat, level, &project, self.usual_folder(wish.chat));
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        let turn = self.jobs.browser(wish.chat);
        std::thread::spawn(move || {
            let Browse { chat, given, reply } = wish;
            let gone = || reply.gone();
            // Of several agents on one job only one uses the browser at a time.
            let _turn = loop {
                match turn.as_ref().map(|turn| turn.try_lock()) {
                    Some(Err(TryLockError::WouldBlock)) if gone() => return,
                    Some(Err(TryLockError::WouldBlock)) => std::thread::sleep(Duration::from_millis(100)),
                    Some(Err(TryLockError::Poisoned(turn))) => break Some(turn.into_inner()),
                    Some(Ok(turn)) => break Some(turn),
                    None => break None,
                }
            };
            let ask = |ask: Ask| {
                let (answer, wait) = channel();
                let given_up = Arc::new(AtomicBool::new(false));
                let _ = sender.send(News::OwnAsk(OwnAsk { id: BROWSER, chat, ask, answer, gone: given_up.clone() }));
                ctx.request_repaint();
                loop {
                    match wait.recv_timeout(Duration::from_millis(300)) {
                        Ok(answer) => return matches!(answer, Answer::Allow),
                        Err(RecvTimeoutError::Timeout) if !gone() => {}
                        // The chat was closed or stopped, or nobody waits any more.
                        Err(_) => {
                            given_up.store(true, Ordering::Relaxed);
                            ctx.request_repaint();
                            return false;
                        }
                    }
                }
            };
            let mut done = browser.run(chat, &given, &User { agent: &agent, ask: &ask, gone: &gone });
            done.iter_mut().flat_map(|said| &mut said.pictures).for_each(smaller);
            reply.send(done);
        });
    }

    pub(super) fn browser_says(&mut self, run: u64, view: View) {
        if run != self.browsing.run {
            return;
        }
        match view {
            View::Page { chat, tabs, seen, active, file } => {
                // A chat that was closed gets no page back by a late message.
                if self.tabs.iter().any(|t| t.chat.id == chat) {
                    let page = self.browsing.pages.entry(chat).or_default();
                    if page.tabs.get(page.seen).map(|tab| &tab.url) != tabs.get(seen).map(|tab| &tab.url) {
                        self.browsing.latest = None;
                    }
                    (page.tabs, page.seen, page.active, page.file) = (tabs, seen, active, file);
                }
            }
            View::Download(download) => self.download_says(download),
            View::Ended { why } => {
                self.browsing.running = None;
                (self.browsing.big, self.browsing.taken, self.browsing.watched) = (None, None, None);
                for tab in self.tabs.iter_mut().filter(|t| !why.is_empty() && self.browsing.pages.contains_key(&t.chat.id)) {
                    tab.problem = Some(why.clone());
                }
                self.browsing.pages.clear();
                self.browsing.downloads.retain(|d| !d.is_open());
            }
            View::Picture { .. } => {}
        }
    }

    /// Shows the card about the missing tool once, and answers those who wait for it.
    fn update_waiting(&mut self) {
        self.browsing.waiting.retain(|wish| !wish.reply.gone());
        let Some(chat) = self.browsing.waiting.first().map(|w| w.chat) else { return };
        if self.extras.busy(Extra::Browser) || matches!(self.modal, Some(Modal::GetBrowser(_))) || (self.modal.is_some() && !self.browsing.card_shown) {
            return;
        }
        if std::mem::replace(&mut self.browsing.card_shown, true) {
            self.answer_waiting("The user did not want the browser tool now. Carry on without the browser.");
        } else {
            self.modal = Some(Modal::GetBrowser(chat));
        }
    }

    /// Whether an agent of this chat waits for a yes about the browser or a download.
    pub(super) fn waits_for_yes(&self, chat: i64) -> bool {
        self.browsing.waiting.iter().any(|wish| wish.chat == chat) && !self.extras.busy(Extra::Browser) || self.browsing.asks(chat)
    }

    /// Nobody sees the picture of the browser now, so it is not sent.
    pub(super) fn look_away(&mut self) {
        if let (Some(browser), Some((chat, _))) = (&self.browsing.running, self.browsing.watched.take()) {
            browser.watch(chat, false);
        }
    }

    fn answer_waiting(&mut self, why: &str) {
        self.browsing.card_shown = false;
        for wish in std::mem::take(&mut self.browsing.waiting) {
            wish.reply.send(Err(why.into()));
        }
    }

    /// After the user said yes to the download.
    pub(super) fn get_browser_tool(&mut self, chat: i64) {
        self.browsing.for_chat = Some(chat);
        self.get_extra(Extra::Browser);
    }

    pub(super) fn got_browser_tool(&mut self, failed: Option<String>) {
        let chat = self.browsing.for_chat.take();
        if let Some(error) = failed.or(self.programs.browsers.missing().map(|m| m.words().into())) {
            self.browsing.open_after = false;
            self.answer_waiting(&error);
            if let Some(tab) = self.tabs.iter_mut().find(|t| Some(t.chat.id) == chat) {
                tab.problem = Some(error);
            }
            return;
        }
        self.browsing.card_shown = false;
        for wish in std::mem::take(&mut self.browsing.waiting) {
            self.browse(wish);
        }
        if std::mem::take(&mut self.browsing.open_after) {
            self.show_browser(true);
        }
    }

    /// Closes the pages of a chat, and the browser with the last one.
    pub(super) fn end_browsing(&mut self, chat: i64) {
        self.browsing.pages.remove(&chat);
        self.browsing.downloads.retain(|d| d.chat != chat);
        if self.browsing.taken == Some(chat) {
            self.browsing.taken = None;
        }
        if self.browsing.big == Some(chat) {
            self.browsing.big = None;
        }
        if self.browsing.running.as_ref().is_some_and(|b| b.close(chat)) {
            self.browsing.watched = None;
            // It writes its sign-ins down first, and the window does not wait for that.
            if let Some(browser) = self.browsing.running.take() {
                std::thread::spawn(move || browser.end());
            }
        }
    }

    pub(super) fn clear_browser(&mut self) {
        if let Some(browser) = self.browsing.running.take() {
            browser.end();
        }
        self.browsing.pages.clear();
        (self.browsing.big, self.browsing.taken, self.browsing.watched) = (None, None, None);
        let Some(folder) = self.programs.data.as_deref().map(Browsers::profile) else { return };
        let mut cleared = Ok(());
        // Windows lets go of the files a moment after the browser has ended.
        for _ in 0..20 {
            cleared = if folder.exists() { std::fs::remove_dir_all(&folder) } else { Ok(()) };
            if cleared.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.tell_problem(match cleared {
            Ok(()) => "The browser of Vriksh has forgotten its sign-ins, cookies and pages.".into(),
            Err(error) => format!("The browser data could not be deleted: {error}. Start Vriksh again and try once more."),
        });
    }

    /// The user wants the large picture, or no longer. Without a page they get an empty one that they can use at once.
    pub(super) fn show_browser(&mut self, on: bool) {
        let Some(chat) = self.tabs.get(self.active).map(|t| t.chat.id) else { return };
        self.take_browser(false);
        self.browsing.big = None;
        if !on {
            return;
        }
        if self.programs.browsers.program.is_some() && self.can_get(Extra::Browser).is_some() {
            self.browsing.open_after = true;
            return self.modal = Some(Modal::GetBrowser(chat));
        }
        let browser = match self.browser() {
            Ok(browser) => browser,
            Err(error) => return self.tell_problem(error),
        };
        let tab = &self.tabs[self.active];
        let folder = tab.working_folder(&self.programs).unwrap_or_default();
        browser.set_up(chat, level(tab), &folder, self.usual_folder(chat));
        self.browsing.big = Some(chat);
        self.layout.open_beside(true);
        self.persist();
        self.browsing.fit = None;
        if self.browsing.pages.get(&chat).is_none_or(|p| p.tabs.is_empty()) {
            self.browsing.pages.entry(chat).or_default();
            self.take_browser(true);
        }
    }

    pub(super) fn take_browser(&mut self, on: bool) {
        let Some(browser) = &self.browsing.running else { return };
        match (on, self.browsing.big) {
            (true, Some(chat)) => {
                browser.take(chat, true);
                self.browsing.taken = Some(chat);
            }
            _ => {
                if let Some(chat) = self.browsing.taken.take() {
                    browser.take(chat, false);
                }
            }
        }
    }

    pub(super) fn hand(&self, hand: Hand) {
        if let (Some(browser), Some(chat)) = (&self.browsing.running, self.browsing.taken) {
            browser.hand(chat, hand);
        }
    }

    /// Another tab in the picture. Without taking over, the agent goes on in its own.
    pub(super) fn look_at(&mut self, tab: usize) {
        if let (Some(browser), Some(chat)) = (&self.browsing.running, self.browsing.big) {
            browser.look(chat, tab);
        }
    }

    /// Pictures are only made while they are seen, and nobody keeps the browser of a chat they have left.
    pub(super) fn update_browsing(&mut self, ctx: &egui::Context) {
        self.update_waiting();
        let shown = self.tabs.get(self.active).map(|t| t.chat.id);
        if self.browsing.big.is_some() && self.browsing.big != shown {
            self.take_browser(false);
            self.browsing.big = None;
        }
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        let mut wanted = shown.filter(|chat| !hidden && self.layout.beside() && self.settings.is_none() && self.browsing.pages.contains_key(chat)).map(|chat| (chat, None));
        if let Some((chat, fit)) = wanted.as_mut().filter(|(chat, _)| self.browsing.big == Some(*chat)) {
            // While the window is being resized, the page keeps its size.
            let before = self.browsing.watched.filter(|(old, _)| old == chat).and_then(|(_, fit)| fit);
            *fit = match self.browsing.fit {
                Some((new, since)) if before.is_none() || since.elapsed() > RESTING => Some(new),
                Some(_) => {
                    ctx.request_repaint_after(RESTING);
                    before
                }
                None => before,
            };
        }
        if self.browsing.watched != wanted {
            if let Some(browser) = &self.browsing.running {
                if let Some((chat, _)) = self.browsing.watched.filter(|(old, _)| wanted.is_none_or(|(new, _)| new != *old)) {
                    browser.watch(chat, false);
                }
                match wanted {
                    Some((chat, Some((size, scale)))) => browser.watch_large(chat, size, scale),
                    Some((chat, None)) => browser.watch(chat, true),
                    None => {}
                }
                self.browsing.watched = wanted;
            }
        }
        let new = std::mem::take(&mut *self.browsing.pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if self.browsing.latest.as_ref().is_some_and(|(chat, _)| Some(*chat) != self.browsing.big) {
            self.browsing.latest = None;
        }
        for (chat, image) in new {
            let Some(page) = self.browsing.pages.get_mut(&chat) else { continue };
            // The large one has a pixel for each of the screen, and the small one is scaled down.
            let small = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
            let options = if self.browsing.big == Some(chat) {
                self.browsing.latest = Some((chat, Arc::new(image.clone())));
                TextureOptions::NEAREST
            } else { small };
            match &mut page.picture {
                Some(texture) => texture.set(image, options),
                None => page.picture = Some(ctx.load_texture(format!("browser {chat}"), image, options)),
            }
        }
    }

    /// Its lines in the menu of the chat.
    pub(super) fn browser_menu(ui: &mut Ui, getting: bool, acts: &mut Vec<Act>) {
        ui.separator();
        if getting {
            return controls::caption(ui, "Getting the browser tool");
        }
        if controls::Row::new("Open the browser").show(ui).clicked() {
            acts.push(Act::ShowBrowser(true));
            ui.close();
        }
        if controls::Row::new("Forget its sign-ins").show(ui).clicked() {
            acts.push(Act::AskClearBrowser);
            ui.close();
        }
    }
}

/// How long the place for the picture must keep its size before the page gets it.
const RESTING: Duration = Duration::from_millis(150);

impl Browsing {
    /// Ends the browser, after it has written its sign-ins down.
    pub fn end(&mut self) {
        if let Some(browser) = self.running.take() {
            browser.end();
        }
    }

    pub(super) fn running(&self) -> Option<Browser> {
        self.running.clone()
    }

    /// The line about the browser in the chat, while the panel is closed.
    pub(super) fn line(&self, ui: &mut Ui, chat: i64, acts: &mut Vec<Act>) {
        let Some(page) = self.pages.get(&chat).filter(|p| !p.url().is_empty()) else { return };
        let r = ui.add(controls::quiet(RichText::new(format!("Browser: {}", first_line(&page.place(), 60))).color(dim())));
        if hint(r, "Shows the browser beside this chat").clicked() {
            acts.push(Act::ShowSide(true));
        }
    }

    /// The live picture above the side chat, at most this high. Returns whether there is one.
    pub(super) fn small(&self, ui: &mut Ui, chat: i64, most: f32, acts: &mut Vec<Act>) -> bool {
        let Some(page) = self.pages.get(&chat).filter(|p| !p.url().is_empty()) else { return false };
        let shape = SIZE.1 as f32 / SIZE.0 as f32;
        let width = ui.available_width().min((most - 30.).max(60.) / shape);
        let height = width * shape;
        let (rect, r) = ui.allocate_exact_size(vec2(width, height + 30.), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Open the browser picture"));
        let corner = look::CORNER;
        ui.painter().rect_filled(rect, corner, look::card());
        let top = Rect::from_min_size(rect.min, vec2(width, height));
        page.paint(ui, top, corner, true);
        let line = Rect::from_min_max(egui::pos2(rect.left() + 10., top.bottom()), egui::pos2(rect.right() - 10., rect.bottom()));
        let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(line).layout(Layout::left_to_right(Align::Center)));
        controls::cut(&mut foot, RichText::new(page.place()).small().color(dim()));
        let edge = if r.hovered() || r.has_focus() { Stroke::new(1.5, look::veil(120)) } else { look::edge() };
        ui.painter().rect_stroke(rect, corner, edge, egui::StrokeKind::Inside);
        if hint(r, "The browser of this chat. Click to see it large and to take over.").clicked() {
            acts.push(Act::ShowBrowser(true));
        }
        true
    }

    /// The large picture in the panel, with the address above it.
    pub(super) fn large(&mut self, ui: &mut Ui, chat: i64, acts: &mut Vec<Act>) {
        let taken = self.taken == Some(chat);
        let Some(page) = self.pages.get(&chat) else { return };
        let area = ui.max_rect().shrink2(vec2(12., 0.));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(area.min, area.max)).id_salt(("browser", chat)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 8.;
        page.strip(ui, taken, acts);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if tool(ui, controls::Icon::Back, "Back", taken) {
                acts.push(Act::Hand(Hand::Back));
            }
            if tool(ui, controls::Icon::Reload, "Reload", taken) {
                acts.push(Act::Hand(Hand::Reload));
            }
            if page.file && hint(ui.add_enabled(taken, Button::new("Save file")), "Downloads the file in this tab").clicked() {
                acts.push(Act::Hand(Hand::Save));
            }
            let latest = self.latest.as_ref().filter(|(id, _)| *id == chat);
            if ui.add_enabled(latest.is_some(), Button::new("Mark area")).clicked() {
                if let Some((_, image)) = latest {
                    let texture = ui.ctx().load_texture("mark browser area", image.as_ref().clone(), TextureOptions::LINEAR);
                    self.mark = Some(Mark { chat, site: site(page.url()).unwrap_or_default(), image: image.clone(), texture, start: None, area: None });
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let words = if taken { "Give back" } else { "Take over" };
                if ui.add(look::primary(words)).clicked() {
                    acts.push(Act::TakeBrowser(!taken));
                }
                // The user must be able to check it before typing a password, so the site itself is never cut off.
                if taken {
                    let field = ui.add(controls::field(&mut self.address, "Type an address"));
                    if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.address.trim().is_empty() {
                        acts.push(Act::Hand(Hand::Go(self.address.trim().to_owned())));
                    }
                    if !field.has_focus() && !field.lost_focus() {
                        page.url().clone_into(&mut self.address);
                    }
                } else {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, RichText::new(page.url())));
                }
            });
        });
        ui.horizontal(|ui| {
            let site = site(page.url()).unwrap_or_else(|| "No page yet".into());
            ui.label(RichText::new(site).strong());
            let (words, colour) = if taken {
                ("You have the browser. The agent waits and sees nothing until you give it back.", look::amber())
            } else {
                ("You are watching. Take over to click and type yourself.", dim())
            };
            controls::cut(ui, RichText::new(words).color(colour));
        });
        let Some(page) = self.pages.get(&chat) else { return };
        let mut room = ui.available_rect_before_wrap();
        room.max.y -= 12.;
        // The page gets the size of this place in pixels of the screen, so that nothing is stretched.
        let ppp = ui.ctx().pixels_per_point();
        let pixels = (room.size().max(vec2(80., 60.)) * ppp).floor();
        let scale = ppp.min(pixels.x / NARROWEST);
        let size = ((pixels.x / scale + 0.01) as u32, ((pixels.y / scale) as u32).max(200));
        if self.fit.is_none_or(|(fit, _)| fit != (size, scale)) {
            self.fit = Some(((size, scale), Instant::now()));
        }
        let points = vec2(size.0 as f32, size.1 as f32);
        let whole = page.picture.as_ref().map(|p| p.resolution_vec2());
        // An old picture of another size is shown as well as it goes, until the new one is there.
        let shown = match whole {
            Some(whole) if (whole - points * scale).abs().max_elem() < 2.5 => whole / ppp,
            Some(whole) => whole * (room.width() / whole.x).min(room.height() / whole.y),
            None => points * scale / ppp,
        };
        let corner = egui::pos2(room.center().x - shown.x / 2., room.top());
        let rect = Rect::from_min_size((corner.to_vec2() * ppp).round().to_pos2() / ppp, shown);
        let r = ui.interact(rect, ui.scope_id().with("page"), if taken { Sense::click_and_drag() } else { Sense::hover() });
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "The page"));
        page.paint(ui, rect, 0, false);
        ui.painter().rect_stroke(rect, 0, if taken { Stroke::new(2., look::amber()) } else { look::edge() }, egui::StrokeKind::Outside);
        if taken {
            self.pass_on(ui, &r, rect, rect.width() / points.x, acts);
        }
    }

    pub(super) fn mark_dialog(&mut self, ctx: &egui::Context, chat: Option<i64>, acts: &mut Vec<Act>) {
        let Some(mut mark) = self.mark.take().filter(|mark| Some(mark.chat) == chat) else { return };
        let mut attach = false;
        let modal = egui::Modal::new(egui::Id::unique("mark browser area")).frame(Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
            ui.heading("Mark an area");
            ui.label("Drag a box around the part to show the agent.");
            let original = vec2(mark.image.resolution()[0] as f32, mark.image.resolution()[1] as f32);
            let room = (ctx.content_rect().size() - vec2(90., 230.)).max(vec2(160., 140.));
            let size = original * (room.x / original.x).min(room.y / original.y).min(1.);
            let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Browser annotation canvas"));
            egui::Image::new(&mark.texture).paint_at(ui, rect);
            let normalized = |point: Pos2| {
                let offset = rect.clamp(point) - rect.min;
                egui::pos2(offset.x / rect.width(), offset.y / rect.height())
            };
            if r.drag_started() {
                mark.start = ui.input(|i| i.pointer.press_origin()).map(normalized);
            }
            if r.dragged() || r.drag_stopped() {
                if let (Some(start), Some(at)) = (mark.start, r.interact_pointer_pos()) {
                    mark.area = Some(Rect::from_two_pos(start, normalized(at)));
                }
            }
            let mut ready = false;
            if let Some(area) = mark.area {
                let screen = |p: Pos2| rect.min + p.to_vec2() * rect.size();
                let area = Rect::from_min_max(screen(area.min), screen(area.max));
                ui.painter().rect_stroke(area, 0., Stroke::new(3., Color32::from_rgb(255, 103, 70)), egui::StrokeKind::Inside);
                ready = area.width() >= 4. && area.height() >= 4.;
            }
            ui.horizontal(|ui| {
                attach = ui.add_enabled(ready, look::primary("Attach marked image")).clicked();
                ui.button("Cancel").clicked()
            }).inner
        });
        if attach {
            if let Some(png) = mark.area.and_then(|area| pictures::png(&marked(&mark.image, area))) {
                acts.push(Act::BrowserMark(mark.site, png));
            }
        } else if !modal.inner && !modal.should_close() {
            self.mark = Some(mark);
        }
    }

    /// Mouse and keys go into the page. Nothing of it is kept.
    fn pass_on(&mut self, ui: &Ui, r: &egui::Response, rect: Rect, scale: f32, acts: &mut Vec<Act>) {
        if r.is_pointer_button_down_on() {
            r.request_focus();
        }
        // Tab, the arrows and Escape belong to the page and not to the window.
        let all = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, all));
        ui.data_mut(|d| d.insert_temp(searching::own_keys(), r.id));
        let typing = r.has_focus();
        let over = r.contains_pointer();
        let place = |at: Pos2| ((at - rect.min) / scale).to_pos2();
        let mut moved = None;
        for event in ui.input(|i| i.events.clone()) {
            match event {
                Input::PointerMoved(at) if over || r.dragged() => moved = Some(place(rect.clamp(at))),
                Input::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if over || r.dragged() || r.drag_stopped() => {
                    let at = place(rect.clamp(pos));
                    if pressed {
                        let again = self.click.filter(|(when, old, _)| when.elapsed() < Duration::from_millis(400) && old.distance(at) < 6.);
                        self.click = Some((Instant::now(), at, again.map_or(1, |c| c.2 % 3 + 1)));
                    }
                    let clicks = self.click.map_or(1, |c| c.2);
                    acts.push(Act::Hand(if pressed { Hand::Down(at.x, at.y, clicks) } else { Hand::Up(at.x, at.y, clicks) }));
                }
                Input::MouseWheel { unit, delta, .. } if over => {
                    let step = match unit {
                        egui::MouseWheelUnit::Point => 1. / scale,
                        egui::MouseWheelUnit::Line => 40.,
                        egui::MouseWheelUnit::Page => SIZE.1 as f32,
                    };
                    let at = ui.input(|i| i.pointer.hover_pos()).map_or(Pos2::ZERO, place);
                    acts.push(Act::Hand(Hand::Wheel(at.x, at.y, -delta.x * step, -delta.y * step)));
                }
                Input::Text(text) | Input::Paste(text) | Input::Ime(egui::ImeEvent::Commit(text)) if typing => acts.push(Act::Hand(Hand::Text(text))),
                Input::Key { key, pressed: true, modifiers, .. } if typing => {
                    if let Some(name) = key_name(key, modifiers) {
                        acts.push(Act::Hand(Hand::Key(name)));
                    }
                }
                _ => {}
            }
        }
        if let Some(at) = moved {
            acts.push(Act::Hand(Hand::Move(at.x, at.y)));
        }
    }
}

fn marked(image: &ColorImage, area: Rect) -> ColorImage {
    let mut image = image.clone();
    let [w, h] = image.resolution();
    let bound = |point: Pos2| (
        (point.x * w as f32) as usize,
        (point.y * h as f32) as usize,
    );
    let (left, top) = bound(area.min);
    let (right, bottom) = bound(area.max);
    for y in top..bottom.min(h) {
        for x in left..right.min(w) {
            let edge = (x - left).min(right - 1 - x).min(y - top).min(bottom - 1 - y);
            if edge < 4 {
                image.pixels_mut()[y * w + x] = if edge == 3 { Color32::BLACK } else { Color32::from_rgb(255, 103, 70) };
            }
        }
    }
    image
}

fn tool(ui: &mut Ui, icon: controls::Icon, label: &str, enabled: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(controls::HEIGHT, controls::HEIGHT), Sense::hover());
    controls::icon_at(ui, rect, icon, label, enabled).clicked()
}

/// How the browser calls a key that types nothing. Letters come as text.
fn key_name(key: Key, modifiers: egui::Modifiers) -> Option<String> {
    let name = match key {
        Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Enter | Key::Tab | Key::Backspace | Key::Delete | Key::Home
        | Key::End | Key::PageUp | Key::PageDown | Key::Escape => format!("{key:?}"),
        Key::A | Key::Z | Key::Y if modifiers.command && !modifiers.alt => format!("Key{key:?}"),
        _ => return None,
    };
    let held = [(modifiers.command, "Control+"), (modifiers.shift, "Shift+")];
    Some(held.iter().filter(|h| h.0).map(|h| h.1).collect::<String>() + &name)
}

impl Page {
    fn tab(&self) -> Option<&vriksh_core::browse::Tab> {
        self.tabs.get(self.seen)
    }

    pub fn url(&self) -> &str {
        self.tab().map_or("", |t| if t.url == "about:blank" { "" } else { &t.url })
    }

    fn place(&self) -> String {
        let site = site(self.url()).unwrap_or_else(|| self.url().to_owned());
        let more = if self.tabs.len() > 1 { format!(", {} tabs", self.tabs.len()) } else { String::new() };
        match self.tab().map_or("", |t| &t.title) {
            "" => format!("{site}{more}"),
            title => format!("{site}{more} · {title}"),
        }
    }

    /// The tabs in one line. Looking at one is always possible, and closing and opening only for who has the browser.
    fn strip(&self, ui: &mut Ui, taken: bool, acts: &mut Vec<Act>) {
        let height = controls::HEIGHT;
        let end = if taken { height + 6. } else { 0. };
        let whole = ui.available_width();
        let width = ((whole - end) / self.tabs.len().max(1) as f32 - 4.).clamp(120., 220.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            // The wheel of a mouse only goes up and down.
            ui.style_mut().always_scroll_the_only_direction = true;
            ScrollArea::horizontal().id_salt("tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).max_width(whole - end).show(ui, |ui| {
                for (at, tab) in self.tabs.iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                    let name = match (tab.title.trim(), site(&tab.url)) {
                        ("", None) => "New tab".to_owned(),
                        ("", Some(site)) => site,
                        (title, _) => title.to_owned(),
                    };
                    let chosen = at == self.seen;
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, chosen, format!("Tab {}: {name}", at + 1)));
                    let fill = if chosen { 34 } else if r.hovered() || r.has_focus() { 22 } else { 9 };
                    ui.painter().rect_filled(rect, look::CORNER, look::veil(fill));
                    let mut inner = rect.shrink2(vec2(10., 0.));
                    // Where the agent works, if the user looks at something else.
                    if at == self.active && self.active != self.seen {
                        ui.painter().circle_filled(egui::pos2(inner.left() + 3., rect.center().y), 3., look::amber());
                        inner.min.x += 12.;
                    }
                    if taken {
                        inner.max.x -= height - 14.;
                    }
                    let mut words = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
                    let colour = if chosen { ink() } else { dim() };
                    words.add(Label::new(RichText::new(&name).color(colour)).selectable(false).truncate());
                    let about = if at == self.active && self.active != self.seen { format!("{name}\n{}\nThe agent is working in this tab", tab.url) } else { format!("{name}\n{}", tab.url) };
                    if chosen && ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(ui.scope_id().with("shown tab"), (usize::MAX, false)), (at, taken))) != (at, taken) {
                        r.scroll_to_me(None);
                    }
                    let cross = Rect::from_center_size(egui::pos2(rect.right() - height / 2., rect.center().y), egui::Vec2::splat(height - 8.));
                    if taken && ui.push_id(("close tab", at), |ui| controls::cross_at(ui, cross, &format!("Close tab {}", at + 1))).inner {
                        acts.push(Act::Hand(Hand::CloseTab(at)));
                    } else if hint(r, about).clicked() && !chosen {
                        acts.push(Act::LookAt(at));
                    }
                }
            });
            if taken && controls::icon(ui, controls::Icon::Plus, "New browser tab").clicked() {
                acts.push(Act::Hand(Hand::NewTab));
            }
        });
    }

    fn paint(&self, ui: &Ui, rect: Rect, corner: u8, fill: bool) {
        if fill || self.picture.is_none() {
            ui.painter().rect_filled(rect, corner, look::still());
        }
        if let Some(picture) = &self.picture {
            egui::Image::new(picture).corner_radius(corner).paint_at(ui, rect);
        }
    }
}

/// Why there is no browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Browser,
    Node,
    Tool,
}

impl Missing {
    pub fn words(self) -> &'static str {
        match self {
            Self::Browser => "Neither Microsoft Edge nor Google Chrome was found on this PC, and the browser needs one of them.",
            Self::Node => "The browser needs Node.js 20 or newer, which was not found. Install it from nodejs.org, start Vriksh again and try once more.",
            Self::Tool => "The browser tool is not here, and this version of Vriksh does not know where to get it.",
        }
    }
}

impl VrikshApp {
    /// For pictures only: the tool is there, without loading it.
    #[doc(hidden)]
    pub fn pretend_browser(&mut self, tool: PathBuf) {
        self.programs.browsers.playwright = Some(tool);
    }
}
