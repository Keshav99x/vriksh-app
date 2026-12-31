//! Chrome, navigation, and independent sidebar widths.
use super::settings::Section;
use super::*;
use crate::controls::{caption, context_menu, hint, icon, icon_at, popup, under, HEIGHT, PAD, ROW, TEXT_AT};
use egui::{pos2, Rect, RectAlign, Stroke, ViewportCommand as Window};
use std::collections::HashSet;

#[derive(serde::Serialize, serde::Deserialize)]
struct Preferences {
    visible: [bool; 2],
    widths: [f32; 2],
    pins: HashSet<i64>,
    /// The pinned folders of versions before there were projects, which still read this.
    projects: HashSet<String>,
    small: bool,
    #[serde(default)]
    projects_closed: bool,
    #[serde(default)]
    open_projects: HashSet<i64>,
    /// The panel beside the chat, and how wide it is with the side chat and with a page. 0 until the user has moved its edge.
    #[serde(default)]
    beside: bool,
    #[serde(default)]
    beside_width: f32,
    #[serde(default)]
    page_width: f32,
    /// The open chats stand in a column at the right, not in the title bar.
    #[serde(default)]
    side_tabs: bool,
    /// Ctrl+Tab does not go through the open chats.
    #[serde(default)]
    no_tab_key: bool,
    /// Closing the window lets the agents work on, without asking.
    #[serde(default)]
    keep_working: bool,
    #[serde(default)]
    no_notices: bool,
    /// Notices of Windows may say what a chat is about.
    #[serde(default)]
    notice_words: bool,
    /// The PC may sleep although an agent works.
    #[serde(default)]
    may_sleep: bool,
    /// The larger model for dictation without an NVIDIA card.
    #[serde(default)]
    dictation_exact: bool,
    #[serde(default)]
    dictation_language: Option<String>,
    /// The words come only at the end.
    #[serde(default)]
    dictation_at_end: bool,
    #[serde(default)]
    theme: Theme,
    /// In percent. 0 is not chosen yet, which is 100.
    #[serde(default)]
    zoom: u32,
    #[serde(default)]
    letters: Option<String>,
    #[serde(default)]
    code_letters: Option<String>,
    #[serde(default)]
    tint: look::Tint,
    #[serde(default)]
    less_animations: bool,
    /// Shortcuts that the user has changed.
    #[serde(default)]
    keys: shortcuts::Changed,
    /// A very long paste stays in the message.
    #[serde(default)]
    whole_pastes: bool,
    /// Names and words that dictation should know.
    #[serde(default)]
    dictation_words: String,
    /// The voice that reads aloud, and its speed in percent. 0 is not chosen yet, which is 100.
    #[serde(default)]
    voice: Option<String>,
    #[serde(default)]
    voice_speed: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// As Windows shows its own apps.
    Windows,
}

/// Downsample the strip under the header and enlarge it with linear filtering.
/// The callback runs after messages and before the controls on the native Glow renderer.
pub(super) fn blur(ui: &Ui, mut rect: Rect) {
    use eframe::{
        egui_glow,
        glow::{self, HasContext},
    };
    rect.max.y = rect.min.y + 46.;
    let callback = egui_glow::CallbackFn::new(|info, painter| {
        let gl = painter.gl();
        let v = info.viewport_in_pixels();
        let (x, y, w, h) = (v.left_px, v.from_bottom_px, v.width_px, v.height_px);
        if w < 16 || h < 16 {
            return;
        }
        let (sw, sh) = (w / 12, h / 12);
        // SAFETY: the painter owns the current context on this thread. Restore
        // all bindings and the scissor test before egui resumes drawing.
        unsafe {
            let Ok(fb) = gl.create_framebuffer() else { return };
            let Ok(rb) = gl.create_renderbuffer() else {
                gl.delete_framebuffer(fb);
                return;
            };
            let read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            let draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let old = gl.get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, sw, sh);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fb));
            gl.framebuffer_renderbuffer(glow::DRAW_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(rb));
            if gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                gl.blit_framebuffer(x, y, x + w, y + h, 0, 0, sw, sh, glow::COLOR_BUFFER_BIT, glow::LINEAR);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fb));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
                gl.blit_framebuffer(0, 0, sw, sh, x, y, x + w, y + h, glow::COLOR_BUFFER_BIT, glow::LINEAR);
            }
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read);
            gl.bind_renderbuffer(glow::RENDERBUFFER, old);
            if scissor {
                gl.enable(glow::SCISSOR_TEST)
            }
            gl.delete_renderbuffer(rb);
            gl.delete_framebuffer(fb);
        }
    });
    ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(callback) });
}
/// The smallest and the largest zoom, in percent. With more, the smallest window has no room for its controls.
const ZOOM: (u32, u32) = (80, 160);

pub(super) struct Workspace {
    prefs: Preferences,
    query: String,
    searching: bool,
    /// The field was just opened, and gets the keyboard.
    fresh: bool,
    /// Another part of the window asked for the Accounts menu.
    pub open_accounts: bool,
    /// The same for the box that makes a project.
    pub open_new_project: bool,
    history: Vec<i64>,
    /// The chats that are put away are shown.
    away_open: bool,
    /// The chat that the tabs were last moved to, and how many there were.
    pub in_view: Option<(i64, usize)>,
}
impl Workspace {
    pub fn load(store: &Store) -> Self {
        let prefs = store.setting("workspace").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Preferences {
            visible: [true, true],
            widths: [226., 206.],
            pins: Default::default(),
            projects: Default::default(),
            small: false,
            projects_closed: false,
            open_projects: Default::default(),
            beside: false,
            beside_width: 0.,
            page_width: 0.,
            side_tabs: false,
            no_tab_key: false,
            keep_working: false,
            no_notices: false,
            notice_words: false,
            may_sleep: false,
            dictation_exact: false,
            dictation_language: None,
            dictation_at_end: false,
            theme: Theme::Dark,
            zoom: 0,
            letters: None,
            code_letters: None,
            tint: Default::default(),
            less_animations: false,
            keys: Default::default(),
            whole_pastes: false,
            dictation_words: String::new(),
            voice: None,
            voice_speed: 0,
        });
        Self { prefs, query: String::new(), searching: false, fresh: false, open_accounts: false, open_new_project: false, away_open: false, in_view: None, history: store.history("").unwrap_or_default() }
    }
    pub fn refresh(&mut self, store: &Store) {
        self.history = store.history("").unwrap_or_default();
    }
    /// What the user searches in all chats.
    pub fn sought(&self) -> Option<&str> {
        Some(self.query.trim()).filter(|query| self.searching && !query.is_empty())
    }
    pub fn unpin(&mut self, id: i64, store: &Store) {
        if self.prefs.pins.remove(&id) {
            if let Ok(s) = serde_json::to_string(&self.prefs) {
                let _ = store.set_setting("workspace", &s);
            }
        }
    }
    /// Opens the Accounts menu, also when the sidebar is hidden.
    pub fn show_accounts(&mut self) {
        self.prefs.visible[0] = true;
        self.open_accounts = true;
    }
    /// Opens the box that makes a project, also when the sidebar is hidden or narrow.
    pub fn show_new_project(&mut self) {
        self.prefs.visible[0] = true;
        self.prefs.widths[0] = self.prefs.widths[0].max(210.);
        (self.searching, self.open_new_project) = (false, true);
        self.query.clear();
    }
    /// Shows the list and the chats of this project. It is saved with the next change.
    pub fn open_project(&mut self, id: i64) {
        self.prefs.projects_closed = false;
        self.prefs.open_projects.insert(id);
    }
    /// Whether the panel beside the chat is open.
    pub fn beside(&self) -> bool {
        self.prefs.beside
    }
    pub fn open_beside(&mut self, on: bool) {
        self.prefs.beside = on;
    }
    pub fn theme(&self) -> Theme {
        self.prefs.theme
    }
    pub fn zoom(&self) -> u32 {
        if self.prefs.zoom == 0 { 100 } else { self.prefs.zoom.clamp(ZOOM.0, ZOOM.1) }
    }
    pub fn letters(&self) -> (Option<&str>, Option<&str>) {
        (self.prefs.letters.as_deref(), self.prefs.code_letters.as_deref())
    }
    pub fn dictation(&self) -> whisper::Choice {
        let prefs = &self.prefs;
        whisper::Choice { small: prefs.small, exact: prefs.dictation_exact, language: prefs.dictation_language.clone(), no_live: prefs.dictation_at_end, words: prefs.dictation_words.clone() }
    }
    pub fn tint(&self) -> look::Tint {
        self.prefs.tint
    }
    pub fn less_animations(&self) -> bool {
        self.prefs.less_animations
    }
    pub fn keys(&self) -> &shortcuts::Changed {
        &self.prefs.keys
    }
    pub fn set_keys(&mut self, keys: shortcuts::Changed) {
        self.prefs.keys = keys;
    }
    pub fn pastes_files(&self) -> bool {
        !self.prefs.whole_pastes
    }
    pub fn set_pastes_files(&mut self, on: bool) {
        self.prefs.whole_pastes = !on;
    }
    pub fn voice(&self) -> crate::speak::Voice {
        let speed = if self.prefs.voice_speed == 0 { 100 } else { self.prefs.voice_speed };
        crate::speak::Voice { name: self.prefs.voice.clone(), speed: f64::from(speed) / 100. }
    }
    pub fn set_voice(&mut self, voice: &crate::speak::Voice) {
        self.prefs.voice.clone_from(&voice.name);
        self.prefs.voice_speed = (voice.speed * 100.).round() as u32;
    }
    /// All chats, the newest first.
    pub fn chats(&self) -> &[i64] {
        &self.history
    }
    /// Opens the field that searches all chats, wide enough to write in it.
    pub fn search(&mut self) {
        (self.searching, self.fresh, self.prefs.visible[0]) = (true, true, true);
        self.prefs.widths[0] = self.prefs.widths[0].max(210.);
    }
    pub fn search_for(&mut self, words: String) {
        self.query = words;
        self.search();
    }
    /// Shows the list of chats, or hides it.
    pub fn turn_list(&mut self) {
        self.prefs.visible[0] ^= true;
    }
    pub fn side_tabs(&self) -> bool {
        self.prefs.side_tabs
    }
    pub fn tab_key(&self) -> bool {
        !self.prefs.no_tab_key
    }
    pub fn keep_working(&self) -> bool {
        self.prefs.keep_working
    }
    pub fn set_keep_working(&mut self, on: bool) {
        self.prefs.keep_working = on;
    }
    pub fn notices(&self) -> bool {
        !self.prefs.no_notices
    }
    pub fn set_notices(&mut self, on: bool) {
        self.prefs.no_notices = !on;
    }
    pub fn notice_words(&self) -> bool {
        self.prefs.notice_words
    }
    pub fn set_notice_words(&mut self, on: bool) {
        self.prefs.notice_words = on;
    }
    pub fn stay_awake(&self) -> bool {
        !self.prefs.may_sleep
    }
    pub fn set_stay_awake(&mut self, on: bool) {
        self.prefs.may_sleep = !on;
    }
}
fn section(ui: &mut Ui, label: &str) {
    ui.add_space(8.);
    caption(ui, label);
}
/// The sign of an agent, everywhere in the window. It has letters. The makers' own logos are only in a
/// build with the feature `own-logos`: passing them on needs the permission of the makers.
#[cfg(feature = "own-logos")]
fn logo_file(kind: AgentKind) -> egui::ImageSource<'static> {
    match kind {
        AgentKind::Claude => egui::include_image!("../../icons/private/claude-color.png"),
        AgentKind::Codex => egui::include_image!("../../icons/private/codex-color.png"),
        AgentKind::OpenCode => egui::include_image!("../../icons/private/opencode.png"),
        // Its maker allows no use of its logo in writing, so it gets letters in every version.
        AgentKind::Grok => egui::include_image!("../../icons/plain-grok.png"),
    }
}
#[cfg(not(feature = "own-logos"))]
fn logo_file(kind: AgentKind) -> egui::ImageSource<'static> {
    match kind {
        AgentKind::Claude => egui::include_image!("../../icons/plain-claude.png"),
        AgentKind::Codex => egui::include_image!("../../icons/plain-codex.png"),
        AgentKind::OpenCode => egui::include_image!("../../icons/plain-opencode.png"),
        AgentKind::Grok => egui::include_image!("../../icons/plain-grok.png"),
    }
}
pub(super) fn logo(kind: AgentKind) -> egui::Image<'static> {
    egui::Image::new(logo_file(kind))
    .fit_to_exact_size(vec2(19., 19.))
}
pub(super) fn region(ui: &mut Ui, id: &str, rect: Rect, draw: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(rect);
    draw(&mut child);
}
/// The full name of a chat and when it was last used, beside its row.
fn about_chat(r: &egui::Response, store: &Store, chat: &Chat) {
    controls::beside(r, |ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.add(Label::new(RichText::new(&chat.title).size(13.5).color(ink())).wrap());
        if let Ok(at) = store.last_used(chat.id) {
            ui.add(Label::new(RichText::new(message::day(at, now_seconds())).small().color(dim())));
        }
    });
}

impl VrikshApp {
    pub(super) fn persist(&mut self) {
        if let Ok(json) = serde_json::to_string(&self.layout.prefs) {
            if let Err(e) = self.store.set_setting("workspace", &json) {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.problem = Some(e.to_string())
                }
            }
        }
    }
    pub fn set_theme(&mut self, theme: Theme) {
        self.layout.prefs.theme = theme;
        self.persist();
    }
    pub fn set_tint(&mut self, tint: look::Tint) {
        self.layout.prefs.tint = tint;
        self.persist();
    }
    pub fn set_less_animations(&mut self, less: bool) {
        self.layout.prefs.less_animations = less;
        self.persist();
    }
    pub(super) fn set_zoom(&mut self, percent: u32) {
        self.layout.prefs.zoom = percent;
        self.ctx.set_zoom_factor(percent as f32 / 100.);
        self.persist();
    }
    pub(super) fn set_letters(&mut self, text: Option<String>, code: Option<String>) {
        look::set_letters(&self.ctx, text.as_deref(), code.as_deref());
        (self.layout.prefs.letters, self.layout.prefs.code_letters) = (text, code);
        self.persist();
    }
    /// Light or dark as it was chosen, and as large. The keys Ctrl and plus, minus or 0 are egui's own and are kept here.
    pub(super) fn follow_look(&mut self, ctx: &egui::Context) {
        let light = match self.layout.theme() {
            Theme::Dark => false,
            Theme::Light => true,
            Theme::Windows => crate::glass::windows_is_light(),
        };
        let anew = light != look::is_light() || light == ctx.global_style().visuals.dark_mode || self.layout.tint() != look::tint();
        if anew {
            look::set_tint(ctx, light, self.layout.tint());
        }
        if look::calm(ctx) != self.layout.less_animations() {
            look::set_calm(ctx, self.layout.less_animations());
        }
        let zoom = (ctx.zoom_factor() * 100.).round() as u32;
        if zoom != self.layout.zoom() {
            let right = zoom.clamp(ZOOM.0, ZOOM.1);
            if right != zoom {
                ctx.set_zoom_factor(right as f32 / 100.);
            }
            if right != self.layout.zoom() {
                self.layout.prefs.zoom = right;
                self.persist();
            }
        }
    }
    pub(super) fn choose_dictation(&mut self, choice: whisper::Choice) {
        let prefs = &mut self.layout.prefs;
        (prefs.small, prefs.dictation_exact, prefs.dictation_language, prefs.dictation_at_end) = (choice.small, choice.exact, choice.language.clone(), choice.no_live);
        prefs.dictation_words.clone_from(&choice.words);
        self.voice.choice = choice;
        self.persist();
    }
    /// Puts the open chats in a column at the right, or in the title bar.
    pub fn set_side_tabs(&mut self, side: bool) {
        self.layout.prefs.side_tabs = side;
        // Whoever asks for the column wants to see it.
        self.layout.prefs.visible[1] |= side;
        self.persist();
    }
    pub fn set_tab_key(&mut self, on: bool) {
        self.layout.prefs.no_tab_key = !on;
        self.persist();
    }
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        self.voice.poll(&mut self.tabs, ui.ctx());
        let all = ui.ctx().content_rect();
        ui.set_clip_rect(all);
        ui.painter().rect_filled(all, 0., look::pane_fill(self.glass.now(), true));
        if let Some(section) = self.settings {
            self.settings_page(ui, section);
            return self.title_and_edges(ui, all, settings::list_width(all.width()));
        }
        let mut main = all;
        let mut widths = self.layout.prefs.widths;
        let shown = [self.layout.prefs.visible[0], self.layout.prefs.visible[1] && self.layout.prefs.side_tabs];
        for (i, w) in widths.iter_mut().enumerate() {
            *w = w.clamp(58., 380.) * look::moved(ui.ctx(), egui::Id::unique(("sidebar", i)), shown[i], 0.22);
        }
        // The panel gets its room first. The lists give way to it, down to their icons.
        let open = self.layout.prefs.beside && !self.tabs.is_empty();
        let shown = look::moved(ui.ctx(), egui::Id::unique("beside"), open, 0.24);
        let shown = shown * shown * (3. - 2. * shown);
        let page = self.browsing.big.is_some() || self.beside.part != beside::Part::Side;
        let paged = look::moved(ui.ctx(), egui::Id::unique("beside page"), page, 0.24);
        let room = (all.width() - beside::CHAT).max(0.);
        let wide = |own: f32, usual: f32, least: f32| {
            let own = if own > 0. { own } else { usual };
            own.min(room - widths[0] - widths[1]).max(least).min((room - 116.).max(0.))
        };
        let chat_wide = wide(self.layout.prefs.beside_width, 380., beside::NARROWEST);
        let page_wide = wide(self.layout.prefs.page_width, (all.width() * 0.5).max(560.), beside::NARROWEST_PAGE);
        let panel = egui::lerp(chat_wide..=page_wide, paged);
        let budget = egui::lerp(all.width() - 486.0..=room - panel, shown).max(116.);
        widths[1] = widths[1].min((budget - widths[0]).max(58.));
        widths[0] = widths[0].min(budget - widths[1]);
        main.min.x += widths[0];
        main.max.x -= widths[1];
        let mut left = all;
        left.max.x = main.min.x;
        let mut right = all;
        right.min.x = main.max.x;
        right.min.y += 46.;
        for (i, panel) in [left, right].into_iter().enumerate() {
            if panel.width() < 1. {
                continue;
            }
            let edge = if i == 0 { panel.right() } else { panel.left() };
            let p = ui.painter();
            if i == 0 {
                p.rect_filled(panel, 0., look::veil(8));
                let mut gradient = egui::Mesh::default();
                for pos in [panel.left_top(), panel.right_top(), panel.right_bottom(), panel.left_bottom()] {
                    gradient.colored_vertex(pos, look::veil(if pos.y == panel.top() { 7 } else { 0 }));
                }
                gradient.add_triangle(0, 1, 2);
                gradient.add_triangle(0, 2, 3);
                p.add(gradient);
            }
            if panel.width() > 42. {
                region(ui, if i == 0 { "library" } else { "sessions" }, panel.shrink(8.), |ui| {
                    ui.spacing_mut().item_spacing = vec2(4., 2.);
                    if i == 0 {
                        self.library(ui)
                    } else {
                        self.sessions(ui)
                    }
                });
            }
            // Keep the resize target on the sidebar side of the chat scrollbar.
            let grip_x = if i == 0 { edge } else { edge + 3. };
            let grip = Rect::from_center_size(pos2(grip_x, panel.center().y), vec2(8., panel.height()));
            let r = ui.interact(grip, ui.scope_id().with(("grip", i)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            ui.painter().vline(
                edge,
                panel.y_range(),
                Stroke::new(1., look::veil(if r.hovered() || r.dragged() { 56 } else { 21 })),
            );
            if r.dragged() {
                self.layout.prefs.widths[i] = (panel.width() + r.drag_delta().x * if i == 0 { 1. } else { -1. })
                    .clamp(58., (budget - widths[1 - i]).clamp(58., 380.));
            }
            if r.drag_stopped() {
                self.persist()
            }
        }
        if shown > 0. {
            // It slides in from the right, already as wide as it will be.
            let mut place = main;
            place.min.x = main.max.x - panel * shown;
            place.min.y += 46.;
            main.max.x = place.min.x;
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt("panel").max_rect(Rect::from_min_size(place.min, vec2(panel, place.height()))));
            child.set_clip_rect(place);
            self.panel(&mut child);
            let grip = Rect::from_center_size(pos2(place.left() + 3., place.center().y), vec2(8., place.height()));
            let r = ui.interact(grip, ui.scope_id().with("panel grip"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let line = look::veil(if r.hovered() || r.dragged() { 56 } else { 21 });
            ui.painter().vline(place.left(), place.y_range(), Stroke::new(1., line));
            if r.dragged() {
                let least = if page { beside::NARROWEST_PAGE } else { beside::NARROWEST };
                let width = (panel - r.drag_delta().x).min(room - 116.).max(least);
                *(if page { &mut self.layout.prefs.page_width } else { &mut self.layout.prefs.beside_width }) = width;
            }
            if r.drag_stopped() {
                self.persist()
            }
        }
        region(ui, "chat", main, |ui| match self.job() {
            Some(job) => self.job_page(ui, job),
            None => self.chat(ui, None),
        });
        self.title_and_edges(ui, all, main.left() - all.left());
    }

    fn title_and_edges(&mut self, ui: &mut Ui, all: Rect, beside: f32) {
        let mut title = all;
        title.min.x += beside;
        title.max.y = title.min.y + 46.;
        region(ui, "title", title, |ui| self.title(ui));
        if !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
            resize(ui, all);
        }
    }

    fn title(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let alpha = if self.glass.blur_header() { 226 } else { 255 };
        ui.painter().rect_filled(rect, 0., look::header(alpha));
        ui.painter().hline(rect.x_range(), rect.bottom() - 1., Stroke::new(1., look::veil(21)));
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        // Above the settings it is only there to move and close the window.
        let plain = self.settings.is_some();
        let drag = ui.interact(rect, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(Window::StartDrag)
        }
        if drag.double_clicked() {
            ui.ctx().send_viewport_cmd(Window::Maximized(!max))
        }
        ui.spacing_mut().item_spacing.x = 4.;
        ui.allocate_ui_with_layout(rect.size(), Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(4.);
            if !plain && icon(ui, Icon::PanelLeft, if self.layout.prefs.visible[0] { "Hide chat list" } else { "Show chat list" }).clicked() {
                self.layout.prefs.visible[0] ^= true;
                self.persist()
            }
            let side = self.layout.prefs.side_tabs;
            // The tabs need the room more than a name that cannot be changed any more.
            let tight = !side && rect.width() < 640.;
            if let Some(tab) = self.tabs.get(self.active).filter(|_| !plain) {
                let folder = match &tab.project {
                    _ if tab.chat.project.is_empty() && tab.started() => "No project".to_string(),
                    _ if tab.chat.project.is_empty() => "Choose folder".to_string(),
                    Some(project) => project.name.clone(),
                    None => folder_name(&tab.chat.project),
                };
                if !tight || !tab.started() {
                    let mut r = ui.add_enabled(!tab.started() && !tab.in_job, controls::quiet(first_line(&folder, 17)));
                    if !tab.chat.project.is_empty() {
                        r = hint(r, &tab.chat.project);
                    }
                    if r.clicked() {
                        self.acts.push(Act::Folder)
                    }
                }
                let finding = self.finding.get(&folder_key(&tab.chat.project));
                let acts = &mut self.acts;
                let menu = icon(ui, Icon::Dots, "Memory");
                popup(&menu, RectAlign::BOTTOM_START, 230., false, |ui| {
                    caption(ui, "Memory");
                    let standalone = tab.chat.project.is_empty();
                    let label = if standalone { "Open chat notes" } else { "Open project.md" };
                    let actions = [(!standalone && !tab.in_job).then_some(("Review memory", Act::Review)),
                        Some((label, Act::OpenMemory)), (!standalone).then_some(("Open recipes", Act::OpenRecipes)),
                        (!standalone).then_some(("Undo the last change", Act::UndoMemory))];
                    for (label, act) in actions.into_iter().flatten() {
                        if Row::new(label).show(ui).clicked() {
                            acts.push(act);
                            ui.close();
                        }
                    }
                    ui.separator();
                    let mut on = tab.search;
                    let about =
                        "Agents can search the PDFs, long texts and code of this project. Everything stays on this PC and uses no limits.";
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.add_space(PAD);
                        let has_project = !tab.chat.project.is_empty();
                        let switch = ui.add_enabled_ui(has_project, |ui| look::switch(ui, &mut on, "Search in this project")).inner;
                        if hint(switch, about).clicked() {
                            acts.push(Act::Search(on));
                        }
                        ui.add_space(PAD);
                    });
                    if let Some(about) = finding.filter(|f| f.on).and_then(|f| f.summary.as_ref()) {
                        caption(ui, &format!("{} documents, {} passages", about.files, about.passages));
                    }
                    ui.separator();
                    for (words, part) in [("Open Git", beside::Part::Git), ("Open the terminal", beside::Part::Terminal)] {
                        if (part != beside::Part::Git || !tab.chat.project.is_empty()) && Row::new(words).show(ui).clicked() {
                            acts.push(Act::ShowPart(part));
                            ui.close();
                        }
                    }
                    Self::browser_menu(ui, self.extras.busy(crate::extras::Extra::Browser), acts);
                    Self::tools_menu(ui, &self.added.switches(), &tab.on, !tab.chat.project.is_empty(), acts);
                });
                let remaining = (ui.available_width() - if side { 5. } else { 4. } * (HEIGHT + 4.) - 12.).max(1.);
                if side {
                    ui.allocate_ui_with_layout(vec2(remaining, HEIGHT), Layout::left_to_right(Align::Center), |ui| {
                        controls::cut(ui, RichText::new(&tab.chat.title).color(dim()));
                    });
                } else {
                    self.strip(ui, remaining);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.);
                Self::window_buttons(ui, max);
                if !plain && side && icon(ui, Icon::PanelRight, if self.layout.prefs.visible[1] { "Hide active chats" } else { "Show active chats" }).clicked() {
                    self.layout.prefs.visible[1] ^= true;
                    self.persist()
                }
                let open = self.layout.beside();
                if !plain && !self.tabs.is_empty() && icon(ui, Icon::Chat, if open { "Close side chat" } else { "Open side chat" }).clicked() {
                    self.acts.push(Act::ShowSide(!open));
                }
            });
        });
    }

    fn library(&mut self, ui: &mut Ui) {
        let compact = ui.available_width() < 119.;
        let mut dirty = false;
        // Its middle is the middle of the title bar beside it.
        ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(HEIGHT);
            // The tree stands above the icons of the lines below, and the name above their words.
            let middle = if compact { ui.max_rect().center() } else { pos2(ui.max_rect().left() + 19., ui.max_rect().center().y) };
            egui::Image::new(egui::include_image!("../../icons/vriksh.png")).tint(if look::is_light() { ink() } else { Color32::WHITE }).paint_at(ui, Rect::from_center_size(middle, vec2(24., 24.)));
            if !compact {
                ui.add_space(38.);
                crate::wordmark::show(ui, look::ink());
            }
        });
        ui.add_space(8.);
        let nav = |ui: &mut Ui, icon: Icon, label: &'static str| Row::new(label).icon(icon).fill().only_icon(compact).show(ui).clicked();
        if nav(ui, Icon::Plus, "New chat") {
            self.acts.push(Act::New)
        }
        if nav(ui, Icon::Search, "Search") {
            self.layout.searching ^= true;
            if !self.layout.searching {
                self.layout.query.clear();
                self.search_chats();
            } else {
                self.layout.fresh = true;
                self.layout.prefs.widths[0] = self.layout.prefs.widths[0].max(210.);
                dirty = true;
            }
        }
        if self.layout.searching && !compact {
            let r = ui.add(controls::field(&mut self.layout.query, "Search chats"));
            if r.changed() {
                self.search_chats();
            }
            if std::mem::take(&mut self.layout.fresh) {
                r.request_focus();
            }
        }
        let sought = self.layout.sought().is_some() && !compact;
        if !sought && self.projects_line(ui, self.layout.prefs.projects_closed, compact) {
            self.layout.prefs.projects_closed ^= true;
            if compact {
                self.layout.prefs.projects_closed = false;
                self.layout.prefs.widths[0] = 226.;
            }
            dirty = true;
        }
        let finding = self.tabs.get(self.active).and_then(|t| self.finding.get(&folder_key(&t.chat.project))).filter(|f| f.on).cloned();
        let unread = finding.as_ref().and_then(|f| f.summary.as_ref()).map_or(0, |s| s.unreadable.len());
        // The two lines at the bottom always keep their full height.
        let mut foot = ui.max_rect();
        foot.min.y = foot.max.y - 2. * ROW - 2.;
        let room = foot.top() - 8. - ui.cursor().top();
        ScrollArea::vertical().id_salt("history").max_height(room.max(24.)).auto_shrink([false, false]).overlay(
            ui,
            |ui| {
                if compact {
                    return;
                }
                if !sought {
                    look::unfold(ui, "projects", !self.layout.prefs.projects_closed, |ui| dirty |= self.project_list(ui));
                }
                let current = self.tabs.get(self.active).map(|t| t.chat.id);
                let chats: HashMap<_, _> = self.saved.iter().map(|c| (c.id, c)).collect();
                let mut recent = Vec::new();
                let mut pinned = Vec::new();
                let mut away = Vec::new();
                let marks = &self.marks_of;
                let busy: HashSet<i64> = self.tabs.iter().filter(|t| t.busy).map(|t| t.chat.id).collect();
                let history = if sought { &[][..] } else { &self.layout.history };
                for id in history {
                    let Some(c) = chats.get(id).copied().filter(|c| c.title != "New chat") else { continue };
                    // A search finds all.
                    if marks.is_away(*id) && !self.layout.searching {
                        away.push(c)
                    } else if self.layout.prefs.pins.contains(id) {
                        pinned.push(c)
                    } else {
                        recent.push(c)
                    }
                }
                let prefs = &mut self.layout.prefs;
                let mut row = |ui: &mut Ui, c: &Chat, hit: Option<&vriksh_core::look_up::Hit>| {
                    ui.push_id(c.id, |ui| {
                        let (unread, chosen) = (marks.is_unread(c.id), current == Some(c.id));
                        let r = match hit.filter(|hit| hit.message.is_some()) {
                            Some(hit) => searching::line(ui, &c.title, &hit.line, &hit.words, chosen, unread),
                            None => Row::new(&c.title).unread(unread).chosen(chosen).fill().boxed().show(ui),
                        };
                        if r.clicked() {
                            self.acts.push(Act::Reopen(c.id));
                            self.acts.extend(hit.map(|hit| Act::Found(c.id, hit.message)));
                        }
                        about_chat(&r, &self.store, c);
                        context_menu(&r, |ui| {
                            let pinned = prefs.pins.contains(&c.id);
                            if Row::new(if pinned { "Unpin" } else { "Pin chat" }).show(ui).clicked() {
                                if pinned {
                                    prefs.pins.remove(&c.id);
                                } else {
                                    prefs.pins.insert(c.id);
                                }
                                dirty = true;
                                ui.close();
                            }
                            marks.menu(ui, &mut self.acts, c.id, busy.contains(&c.id));
                            if Row::new(points::NAME).show(ui).clicked() {
                                self.acts.push(Act::Points(c.id));
                                ui.close();
                            }
                            if Row::new(export::NAME).show(ui).clicked() {
                                self.acts.push(Act::Export(c.id));
                                ui.close();
                            }
                            if Row::new("Delete chat").show(ui).clicked() {
                                self.acts.push(Act::DeleteChat(c.id));
                                ui.close()
                            }
                        });
                    });
                };
                if !pinned.is_empty() {
                    section(ui, "Pinned");
                }
                for c in pinned {
                    row(ui, c, None)
                }
                section(ui, if self.layout.searching { "Results" } else { "Recents" });
                for c in recent {
                    row(ui, c, None);
                }
                if sought {
                    let mut none = true;
                    for hit in &self.searching.hits {
                        // One that was deleted since is not in the list any more.
                        let Some(c) = chats.get(&hit.chat).copied() else { continue };
                        none = false;
                        row(ui, c, Some(hit));
                    }
                    if none && self.searching.answered && self.searching.problem.is_none() {
                        under(ui, 0., RichText::new("No chat has these words").small().color(dim()));
                    }
                    if let Some(problem) = &self.searching.problem {
                        hint(under(ui, 0., RichText::new("The search has a problem").small().color(amber())), problem);
                    }
                }
                if !away.is_empty() {
                    let count = away.len().to_string();
                    let line = Row::new(marks::PUT_AWAY).icon(Icon::Box).note(count).arrow(Some(self.layout.away_open)).dim().fill();
                    self.layout.away_open ^= ui.push_id("put away", |ui| line.show(ui)).inner.clicked();
                    look::unfold(ui, "away", self.layout.away_open, |ui| away.into_iter().for_each(|c| row(ui, c, None)));
                }
                if sought && !self.searching.notes.is_empty() {
                    section(ui, "Project memory");
                    self.found_notes(ui);
                }
                if let Some(find) = &finding {
                    if let Some((doing, part)) = &find.doing {
                        caption(ui, doing);
                        look::bar(ui, *part, accent());
                    }
                    if let Some(problem) = &find.problem {
                        hint(under(ui, 0., RichText::new("Search has a problem").small().color(amber())), problem);
                    }
                    if unread > 0 {
                        let list = find.summary.iter().flat_map(|s| &s.unreadable).take(12).map(|(name, why)| format!("{name}: {why}"));
                        let text = RichText::new(format!("{unread} document(s) not fully searched")).small().color(amber());
                        hint(under(ui, 0., text), list.collect::<Vec<_>>().join("\n"));
                    }
                }
                for (short, words) in self.odd_versions() {
                    hint(under(ui, 0., RichText::new(short).small().color(amber())), words);
                }
            },
        );
        let mut foot = ui.new_child(egui::UiBuilder::new().id_salt("foot").max_rect(foot));
        let ui = &mut foot;
        self.accounts_menu(ui, compact);
        let r = Row::new("Settings").icon(Icon::Gear).fill().only_icon(compact).show(ui);
        if r.clicked() {
            self.acts.push(Act::Settings(Section::Look));
        }
        if dirty {
            self.persist()
        }
    }
    /// The projects, and below each open one its chats. Returns whether one was opened or closed.
    fn project_list(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        if self.projects.is_empty() {
            controls::under(ui, TEXT_AT - PAD, RichText::new("No projects yet").small().color(dim()));
        }
        for project in self.projects.clone() {
            ui.push_id(("project", project.id), |ui| {
                if self.project_line(ui, &project) {
                    changed = true;
                    if !self.layout.prefs.open_projects.remove(&project.id) {
                        self.layout.prefs.open_projects.insert(project.id);
                    }
                }
                let open = self.layout.prefs.open_projects.contains(&project.id);
                look::unfold(ui, "chats", open, |ui| {
                    let current = self.tabs.get(self.active).map(|t| t.chat.id);
                    let mine = |c: &&Chat| self.chat_projects.get(&c.id) == Some(&project.id) && c.title != "New chat" && !self.marks_of.is_away(c.id);
                    let mut none = true;
                    for chat in self.saved.iter().filter(mine) {
                        none = false;
                        let row = Row::new(&chat.title).unread(self.marks_of.is_unread(chat.id)).indent(TEXT_AT - PAD + 12.).chosen(current == Some(chat.id)).fill().boxed();
                        let r = ui.push_id(chat.id, |ui| row.show(ui)).inner;
                        if r.clicked() {
                            self.acts.push(Act::Reopen(chat.id))
                        }
                        about_chat(&r, &self.store, chat);
                        context_menu(&r, |ui| {
                            self.marks_of.menu(ui, &mut self.acts, chat.id, self.tabs.iter().any(|t| t.busy && t.chat.id == chat.id));
                            if Row::new(points::NAME).show(ui).clicked() {
                                self.acts.push(Act::Points(chat.id));
                                ui.close();
                            }
                            if Row::new(export::NAME).show(ui).clicked() {
                                self.acts.push(Act::Export(chat.id));
                                ui.close();
                            }
                            if Row::new("Delete chat").show(ui).clicked() {
                                self.acts.push(Act::DeleteChat(chat.id));
                                ui.close()
                            }
                        });
                    }
                    if none {
                        controls::under(ui, TEXT_AT - PAD + 12., RichText::new("No chats yet").small().color(dim()));
                    }
                });
            });
        }
        changed
    }
    /// The logo of a chat's agent with a mark that says how the chat stands. Returns the word for it.
    pub(super) fn sign(&self, ui: &Ui, p: &egui::Painter, center: egui::Pos2, t: &Tab) -> &'static str {
        logo(t.chat.agent).paint_at(ui, Rect::from_center_size(center, vec2(15., 15.)));
        let (status, mark, color) = if !t.asks.is_empty() || t.waiting.is_some() || self.browsing.asks(t.chat.id) {
            ("Waiting", None, amber())
        } else if t.busy {
            ("Working", None, ink())
        } else if t.problem.is_some() || t.limit.is_some() || t.sign_in.is_some() || t.last_failed {
            ("Attention", Some(Icon::Alert), red())
        } else if t.messages.last().is_some_and(|m| m.role == Role::Note && m.text == STOPPED) {
            ("Stopped", None, dim())
        } else if self.marks_of.is_unread(t.chat.id) {
            ("Unread", None, accent())
        } else if t.started() {
            ("Finished", Some(Icon::Check), ink())
        } else {
            ("Ready", None, dim())
        };
        let calm = look::calm(ui.ctx());
        let time = if calm { 0. } else { ui.input(|i| i.time as f32) };
        if !calm && matches!(status, "Working" | "Waiting") {
            look::go_on(ui.ctx());
        }
        if status == "Working" {
            let pts = (0..19).map(|n| center + egui::Vec2::angled(time * 4. + n as f32 * 0.23) * 12.).collect();
            p.add(egui::Shape::line(pts, Stroke::new(1.4, ink())));
        } else if status == "Waiting" {
            p.circle_filled(center + vec2(10., -9.), 3.2 + 0.6 * (time * 5.).sin(), color);
        } else if status == "Unread" {
            p.circle_filled(center + vec2(10., -9.), 3.4, color);
        } else if let Some(mark) = mark {
            // Two thirds of the usual size, beside the logo.
            let mut shapes = egui::Shape::Vec(mark.shapes(egui::Pos2::ZERO, color, 0.));
            shapes.transform(egui::emath::TSTransform::new(center.to_vec2() + vec2(11., -9.), 0.62));
            p.add(shapes);
        }
        if let Some(sign) = self.store.accounts.badge(&t.chat.account) {
            controls::badge(p, center + vec2(8., 8.), &sign);
        }
        status
    }

    fn sessions(&mut self, ui: &mut Ui) {
        let compact = ui.available_width() < 123.;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), Layout::right_to_left(Align::Center), |ui| {
            if compact {
                ui.add_space(((ui.available_width() - HEIGHT) / 2.).max(0.));
            }
            if icon(ui, Icon::Plus, "New tab").clicked() {
                self.acts.push(Act::New)
            }
            if !compact {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(PAD);
                    ui.add(Label::new(RichText::new("Active chats").color(dim())).selectable(false));
                });
            }
        });
        ui.add_space(6.);
        ScrollArea::vertical().id_salt("running").overlay(ui, |ui| {
            for (at, t) in self.tabs.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
                let p = ui.painter().with_clip_rect(rect);
                if r.hovered() || at == self.active {
                    p.rect_filled(rect, look::CORNER, look::veil(if r.hovered() { 40 } else { 25 }));
                }
                let center = if compact { rect.center() } else { pos2(rect.left() + 21., rect.center().y) };
                let status = self.sign(ui, &p, center, t);
                if !compact {
                    let fade = ((rect.width() - 122.) / 36.).clamp(0., 1.);
                    let room = rect.width() - 44. - HEIGHT - 6.;
                    let cut = |words: String, size: f32, color: Color32| {
                        let mut job = egui::text::LayoutJob::simple_singleline(words, egui::FontId::proportional(size), color.gamma_multiply(fade));
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        p.layout_job(job)
                    };
                    let below = if rect.width() < 179. { status.to_string() } else { format!("{status} · {}", t.agent_name()) };
                    for (words, up) in [(cut(first_line(&t.chat.title, 80), 14., ink()), -9.), (cut(below, 11.5, dim()), 10.)] {
                        p.galley(pos2(rect.left() + 44., rect.center().y + up - words.size().y / 2.), words, ink());
                    }
                    let place = Rect::from_center_size(rect.right_center() - vec2(HEIGHT / 2. + 4., 0.), vec2(HEIGHT, HEIGHT));
                    let x = ui.push_id(t.chat.id, |ui| icon_at(ui, place, Icon::Close, "Close tab", true)).inner;
                    if x.clicked() {
                        self.acts.push(Act::CloseTab(t.chat.id));
                        continue;
                    }
                }
                if r.clicked() {
                    self.acts.push(Act::Show(at))
                }
                if r.middle_clicked() {
                    self.acts.push(Act::CloseTab(t.chat.id))
                }
                context_menu(&r, |ui| {
                    self.marks_of.menu(ui, &mut self.acts, t.chat.id, t.busy);
                    if Row::new(points::NAME).show(ui).clicked() {
                        self.acts.push(Act::Points(t.chat.id));
                        ui.close();
                    }
                    if Row::new(export::NAME).show(ui).clicked() {
                        self.acts.push(Act::Export(t.chat.id));
                        ui.close();
                    }
                    if Row::new("Close chat").show(ui).clicked() {
                        self.acts.push(Act::CloseTab(t.chat.id));
                        ui.close()
                    }
                });
                hint(r, format!("{}\n{} · {}\n{status}", t.chat.title, t.agent_name(), t.model_shown()));
            }
        });
    }
}
fn resize(ui: &mut Ui, rect: Rect) {
    use egui::ResizeDirection::*;
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else { return };
    let x = if pos.x < rect.left() + 5. {
        -1
    } else if pos.x > rect.right() - 5. {
        1
    } else {
        0
    };
    let y = if pos.y < rect.top() + 5. {
        -1
    } else if pos.y > rect.bottom() - 5. {
        1
    } else {
        0
    };
    let dir = match (x, y) {
        (-1, 0) => West,
        (1, 0) => East,
        (0, -1) => North,
        (0, 1) => South,
        (-1, -1) => NorthWest,
        (1, -1) => NorthEast,
        (-1, 1) => SouthWest,
        (1, 1) => SouthEast,
        _ => return,
    };
    ui.ctx().set_cursor_icon(match (x, y) {
        (0, _) => egui::CursorIcon::ResizeVertical,
        (_, 0) => egui::CursorIcon::ResizeHorizontal,
        _ if x == y => egui::CursorIcon::ResizeNwSe,
        _ => egui::CursorIcon::ResizeNeSw,
    });
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(Window::BeginResize(dir))
    }
}
