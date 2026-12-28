//! What is behind the panes: the blurred desktop, or a plain dark surface when Windows has transparency turned off.

use crate::backdrop::{Area, Blurred, Desktop};
use crate::look::{self, Strength};
use egui::{pos2, vec2, Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often a slideshow is looked at, as Windows need not tell when it goes on.
const SLIDE: Duration = Duration::from_secs(20);
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Shown {
    area: Area,
    picture: ColorImage,
    texture: TextureHandle,
}

/// Without a window there is nothing behind the panes and they are solid. Tests start like that.
#[derive(Default)]
pub struct Glass {
    pub strength: Strength,
    window: Option<isize>,
    screens: Vec<Shown>,
    allowed: bool,
    changed: Arc<AtomicBool>,
    reading: Option<Receiver<(Desktop, Blurred, bool)>>,
    known: Option<Desktop>,
    slides: bool,
    looked: Option<Instant>,
    caption: Option<Color32>,
    /// Whether Windows was told that the window is light.
    light: bool,
}

impl Glass {
    /// Only the native window uses Glow. Offscreen previews use another renderer.
    pub(crate) fn blur_header(&self) -> bool {
        self.window.is_some() && self.now() != Strength::Solid
    }

    pub fn of(window: &impl HasWindowHandle, ctx: &Context) -> Self {
        let mut glass = Self::default();
        let Some(RawWindowHandle::Win32(handle)) = window.window_handle().ok().map(|h| h.as_raw()) else { return glass };
        let hwnd = handle.hwnd.get();
        glass.window = Some(hwnd);
        show_icon(hwnd as HWND);
        glass.changed.store(true, Ordering::Relaxed);
        set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        let watch = Box::new(Watch { ctx: ctx.clone(), changed: glass.changed.clone() });
        unsafe { SetWindowSubclass(hwnd as HWND, Some(watched), 1, Box::into_raw(watch) as usize) };
        glass
    }

    /// Glass over one given picture, for pictures of the app that are made without a window.
    pub fn over(ctx: &Context, picture: ColorImage, area: Area) -> Self {
        let mut glass = Self { allowed: true, ..Self::default() };
        glass.show(ctx, vec![(area, picture)]);
        glass
    }

    /// The strength in use. It is solid whenever there is nothing to look through to.
    pub fn now(&self) -> Strength {
        if self.allowed && !self.screens.is_empty() { self.strength } else { Strength::Solid }
    }

    fn show(&mut self, ctx: &Context, screens: Blurred) {
        let load = |(area, picture): (Area, ColorImage)| {
            let texture = ctx.load_texture("backdrop", picture.clone(), TextureOptions::LINEAR);
            Shown { area, picture, texture }
        };
        self.screens = screens.into_iter().map(load).collect();
    }

    /// Follows the desktop. Nothing runs while nothing changes.
    fn update(&mut self, ctx: &Context) {
        if let Some(done) = &self.reading {
            use std::sync::mpsc::TryRecvError::*;
            match done.try_recv() {
                Ok((desktop, screens, complete)) => {
                    self.slides = desktop.slides;
                    // An unreadable picture is tried again the next time.
                    self.known = complete.then_some(desktop);
                    self.show(ctx, screens);
                }
                Err(Empty) => {}
                Err(Disconnected) => self.reading = None,
            }
        }
        if self.slides {
            if self.looked.is_some_and(|at| at.elapsed() >= SLIDE) {
                self.changed.store(true, Ordering::Relaxed);
            }
            ctx.request_repaint_after(SLIDE);
        }
        if self.window.is_none() || self.reading.is_some() || !self.changed.swap(false, Ordering::Relaxed) {
            return;
        }
        self.looked = Some(Instant::now());
        self.allowed = transparency_wanted();
        let (tell, done) = channel();
        self.reading = Some(done);
        let (ctx, mut known) = (ctx.clone(), self.known.clone());
        std::thread::spawn(move || {
            // Windows tells of a new picture a moment before it is ready, so look twice.
            for wait in [0, 1500] {
                std::thread::sleep(Duration::from_millis(wait));
                let Some(desktop) = Desktop::now().ok().filter(|d| known.as_ref() != Some(d)) else { continue };
                let (screens, complete) = desktop.blurred();
                known = complete.then(|| desktop.clone());
                let _ = tell.send((desktop, screens, complete));
                ctx.request_repaint();
            }
            drop(tell);
            ctx.request_repaint();
        });
    }

    /// Draws what is behind everything, lined up with the desktop.
    pub fn draw(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        self.update(ctx);
        let (all, scale) = (ctx.content_rect(), ctx.pixels_per_point());
        ui.painter().rect_filled(all, 0.0, look::behind());
        let mut caption = look::behind();
        if self.now() != Strength::Solid {
            let mut corner = POINT { x: 0, y: 0 };
            if let Some(hwnd) = self.window {
                unsafe { ClientToScreen(hwnd as HWND, &mut corner) };
            }
            for Shown { area, picture, texture } in &self.screens {
                let at = pos2((area.x - corner.x as f32) / scale, (area.y - corner.y as f32) / scale);
                let place = Rect::from_min_size(at, vec2(area.w, area.h) / scale);
                ui.painter().image(texture.id(), place, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                if place.contains(all.center_top()) {
                    caption = top_colour(picture, place, all);
                }
            }
        }
        if let Some(hwnd) = self.window.filter(|_| self.light != look::is_light()) {
            self.light = look::is_light();
            set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(!self.light));
        }
        if let Some(hwnd) = self.window.filter(|_| self.caption != Some(caption)) {
            // The title bar takes the colour that is just below it.
            set(hwnd, DWMWA_CAPTION_COLOR, i32::from_le_bytes([caption.r(), caption.g(), caption.b(), 0]));
            self.caption = Some(caption);
        }
    }
}

/// The mean colour along the upper edge of the window.
fn top_colour(picture: &ColorImage, place: Rect, window: Rect) -> Color32 {
    let [w, h] = picture.resolution();
    let (mut sum, count) = ([0u32; 3], 16);
    for n in 0..count {
        let x = window.left() + window.width() * (n as f32 + 0.5) / count as f32;
        let u = ((x - place.left()) / place.width() * w as f32).clamp(0.0, w as f32 - 1.0) as usize;
        let v = ((window.top() - place.top()) / place.height() * h as f32).clamp(0.0, h as f32 - 1.0) as usize;
        let c = picture.pixels()[v * w + u];
        for (sum, c) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
            *sum += c as u32;
        }
    }
    let [r, g, b] = sum.map(|s| (s / count as u32) as u8);
    Color32::from_rgb(r, g, b)
}

/// The program's own icon for the window, the taskbar and Alt+Tab, each in the size that was drawn for it.
fn show_icon(window: HWND) {
    unsafe {
        let dpi = GetDpiForWindow(window);
        for (which, wide, high) in [(ICON_SMALL, SM_CXSMICON, SM_CYSMICON), (ICON_BIG, SM_CXICON, SM_CYICON)] {
            let size = (GetSystemMetricsForDpi(wide, dpi), GetSystemMetricsForDpi(high, dpi));
            // The number that `build.rs` gives it. Windows takes a small number in place of a name.
            let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), std::ptr::without_provenance(1), IMAGE_ICON, size.0, size.1, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

fn set(hwnd: isize, attribute: DWMWINDOWATTRIBUTE, value: i32) {
    // Windows versions that lack one of these keep their usual title bar.
    unsafe { DwmSetWindowAttribute(hwnd as HWND, attribute as u32, (&raw const value).cast(), size_of::<i32>() as u32) };
}

/// One of the switches in the Windows settings under Colours. All of them are on in a new Windows.
fn windows_switch(name: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide(name));
    let (mut on, mut size) = (1u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut on).cast(), &mut size) };
    read != ERROR_SUCCESS || on != 0
}

/// Whether apps are light in Windows. egui is told of a change only while it has no wish of its own, so Vriksh looks itself.
pub fn windows_is_light() -> bool {
    windows_switch("AppsUseLightTheme")
}

/// Whether the user lets windows be see-through, and no battery saver asks for less.
fn transparency_wanted() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    let saving = unsafe { GetSystemPowerStatus(&mut power) } != 0 && power.SystemStatusFlag == 1;
    windows_switch("EnableTransparency") && !saving
}

/// What Windows told since the last look: [`MINIMISED`], [`ASLEEP`]. It comes also while nothing is drawn.
pub static AWAY: AtomicU8 = AtomicU8::new(0);
pub const MINIMISED: u8 = 1;
pub const ASLEEP: u8 = 2;

struct Watch {
    ctx: Context,
    changed: Arc<AtomicBool>,
}

/// Hears from Windows when the window moves or the desktop changes.
unsafe extern "system" fn watched(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, id: usize, watch: usize) -> LRESULT {
    let known = &*(watch as *const Watch);
    match (message, w as u32) {
        (WM_SIZE, SIZE_MINIMIZED) => _ = AWAY.fetch_or(MINIMISED, Ordering::Relaxed),
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => _ = AWAY.fetch_or(ASLEEP, Ordering::Relaxed),
        _ => {}
    }
    match message {
        WM_MOVE => known.ctx.request_repaint(),
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_POWERBROADCAST | WM_ACTIVATE => {
            known.changed.store(true, Ordering::Relaxed);
            known.ctx.request_repaint();
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(watched), id);
            drop(Box::from_raw(watch as *mut Watch));
        }
        _ => {}
    }
    DefSubclassProc(hwnd, message, w, l)
}

#[test]
fn windows_tells_that_the_window_was_minimised_or_the_pc_goes_to_sleep() {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let none = std::ptr::null_mut();
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 9, 9, none, none, none, std::ptr::null());
        let watch = Box::new(Watch { ctx: Context::default(), changed: Arc::default() });
        SetWindowSubclass(hwnd, Some(watched), 1, Box::into_raw(watch) as usize);
        for (message, w, told) in [(WM_SIZE, SIZE_RESTORED, 0), (WM_SIZE, SIZE_MINIMIZED, MINIMISED), (WM_POWERBROADCAST, PBT_APMSUSPEND, ASLEEP)] {
            SendMessageW(hwnd, message, w as usize, 0);
            assert_eq!(AWAY.swap(0, Ordering::Relaxed), told);
        }
        DestroyWindow(hwnd);
    }
}
