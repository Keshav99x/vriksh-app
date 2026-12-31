//! Pick a visible Windows window and preview its picture before attaching it.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static CAPTURING: AtomicBool = AtomicBool::new(false);

struct Window {
    hwnd: usize,
    process: u32,
    title: String,
}

fn windows() -> Vec<Window> {
    unsafe extern "system" fn visit(hwnd: HWND, list: isize) -> i32 {
        // EnumWindows calls this synchronously with the Vec passed below.
        let list = unsafe { &mut *(list as *mut Vec<Window>) };
        let mut process = 0;
        let mut cloaked = 0u32;
        let mut title = [0u16; 512];
        let length = unsafe {
            GetWindowThreadProcessId(hwnd, &mut process);
            if process == std::process::id() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return 1;
            }
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, std::ptr::from_mut(&mut cloaked).cast(), 4);
            GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32)
        };
        if cloaked == 0 && length > 0 {
            list.push(Window { hwnd: hwnd as usize, process, title: String::from_utf16_lossy(&title[..length as usize]) });
        }
        1
    }
    let mut list = Vec::new();
    // User32 borrows the list for the duration of this call.
    unsafe { EnumWindows(Some(visit), std::ptr::from_mut(&mut list) as isize) };
    list
}

fn picture(window: &Window) -> Result<egui::ColorImage, String> {
    let hwnd = window.hwnd as HWND;
    let mut process = 0;
    let mut affinity = 0;
    let mut rect = RECT::default();
    // Handles are rechecked after selection because a window may have closed.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut process);
        if process != window.process
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || IsHungAppWindow(hwnd) != 0
            || GetWindowRect(hwnd, &mut rect) == 0
        {
            return Err("The window is closed, minimized or unresponsive.".into());
        }
        if GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != 0 {
            return Err("This window blocks screenshots.".into());
        }
    }
    let (width, height) = (rect.right.saturating_sub(rect.left), rect.bottom.saturating_sub(rect.top));
    if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 40_000_000 {
        return Err("This window is too large to capture.".into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = std::ptr::null_mut();
    let image = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return Err("Windows could not prepare the capture.".into());
        }
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, std::ptr::null_mut(), 0);
        let mut image = None;
        if !bitmap.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() && old as isize != -1 {
                // Ask the selected window to draw itself, including its frame.
                if PrintWindow(hwnd, dc, 2) != 0 && !pixels.is_null() {
                    GdiFlush();
                    let bytes = std::slice::from_raw_parts(pixels.cast::<u8>(), width as usize * height as usize * 4);
                    if bytes.chunks_exact(4).any(|p| p[..3] != [0, 0, 0]) {
                        let colours = bytes.chunks_exact(4).map(|p| Color32::from_rgb(p[2], p[1], p[0])).collect();
                        image = Some(egui::ColorImage::new([width as usize, height as usize], colours));
                    }
                }
                SelectObject(dc, old);
            }
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        image
    };
    image.ok_or_else(|| "Windows returned no picture. Open the window and try again, or paste a screenshot.".into())
}

pub(super) struct Capture {
    chat: i64,
    windows: Vec<Window>,
    pending: Option<Receiver<Result<egui::ColorImage, String>>>,
    preview: Option<(egui::ColorImage, egui::TextureHandle)>,
    problem: Option<String>,
}

impl VrikshApp {
    pub(super) fn open_capture(&mut self) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.capture = Some(Capture { chat: tab.chat.id, windows: windows(), pending: None, preview: None, problem: None });
        }
    }

    pub(super) fn capture_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut capture) = self.capture.take() else { return };
        if let Some(rx) = &capture.pending {
            match rx.try_recv() {
                Ok(result) => {
                    capture.pending = None;
                    match result {
                        Ok(image) => {
                            let preview = ctx.load_texture("window capture", image.clone(), egui::TextureOptions::LINEAR);
                            capture.preview = Some((image, preview));
                        }
                        Err(error) => capture.problem = Some(error),
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    capture.pending = None;
                    capture.problem = Some("Windows ended the capture.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let mut attached = false;
        let modal = egui::Modal::new(egui::Id::unique("capture window")).frame(Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 90.).clamp(240., 600.));
            ui.heading("Capture a window");
            if let Some((image, preview)) = &capture.preview {
                ui.add(egui::Image::new(preview).max_size(vec2(ui.available_width(), (ctx.content_rect().height() - 220.).max(100.))));
                let back = ui.horizontal_wrapped(|ui| {
                    if ui.add(look::primary("Attach screenshot")).clicked() {
                        match (self.tabs.iter_mut().find(|tab| tab.chat.id == capture.chat), pictures::png(image)) {
                            (Some(tab), Some(png)) => attached = pictures::add_picture(tab, &self.programs, &png),
                            _ => capture.problem = Some("The picture could not be attached to this chat.".into()),
                        }
                    }
                    ui.button("Choose another window").clicked()
                }).inner;
                if back {
                    capture.preview = None;
                }
            } else if capture.pending.is_some() {
                ui.label("Capturing the selected window…");
            } else {
                if capture.windows.is_empty() {
                    ui.label("No other visible windows were found.");
                }
                ScrollArea::vertical().max_height((ctx.content_rect().height() - 250.).max(100.)).overlay(ui, |ui| {
                    for window in &capture.windows {
                        if hint(controls::Row::new(&window.title).fill().show(ui), &window.title).clicked() {
                            if CAPTURING.swap(true, Ordering::AcqRel) {
                                capture.problem = Some("Windows is still processing the previous capture.".into());
                                break;
                            }
                            capture.problem = None;
                            let window = Window { hwnd: window.hwnd, process: window.process, title: String::new() };
                            let (tx, rx) = mpsc::channel();
                            let ctx = ctx.clone();
                            capture.pending = Some(rx);
                            std::thread::spawn(move || {
                                let result = picture(&window);
                                CAPTURING.store(false, Ordering::Release);
                                let _ = tx.send(result);
                                ctx.request_repaint();
                            });
                            break;
                        }
                    }
                });
                if ui.button("Refresh windows").clicked() {
                    capture.windows = windows();
                }
            }
            if let Some(problem) = &capture.problem {
                ui.add(Label::new(problem).wrap());
            }
            ui.button("Cancel").clicked()
        });
        if !attached && !modal.inner && !modal.should_close() {
            self.capture = Some(capture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::step_five_tests::{sample, shot};
    use egui_kittest::kittest::Queryable;

    #[test]
    fn preview_attaches_to_the_original_draft() {
        let folder = tempfile::tempdir().unwrap();
        let mut h = sample(folder.path(), |app| {
            app.capture = Some(Capture {
                chat: app.tabs[0].chat.id,
                windows: vec![Window { hwnd: 0, process: 0, title: "Garden planner".into() }],
                pending: None,
                preview: None,
                problem: None,
            });
        });
        h.get_by_label("Garden planner");
        shot(&mut h, "capture-picker");
        let app = h.state_mut().as_mut().unwrap();
        let capture = app.capture.as_mut().unwrap();
        let image = egui::ColorImage::filled([440, 230], Color32::from_rgb(49, 76, 116));
        let texture = app.ctx.load_texture("test preview", image.clone(), egui::TextureOptions::LINEAR);
        capture.preview = Some((image, texture));
        h.run_steps(6);
        shot(&mut h, "capture-preview");
        h.get_by_label("Attach screenshot").click();
        h.run_steps(6);
        let app = h.state().as_ref().unwrap();
        assert!(app.capture.is_none());
        assert!(app.tabs[0].images[0].is_file());
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn captures_a_separate_native_window() {
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "Add-Type -AssemblyName System.Windows.Forms\n$f = New-Object Windows.Forms.Form\n$f.Text = 'Vriksh sample capture'\n$f.BackColor = [Drawing.Color]::SteelBlue\n[void]$f.ShowDialog()"])
            .creation_flags(0x08000000).spawn().unwrap();
        let result = (|| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < end {
                if let Some(window) = windows().into_iter().find(|w| w.process == child.id() && w.title == "Vriksh sample capture") {
                    return picture(&window);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err("The test window did not open.".into())
        })();
        let _ = child.kill();
        let _ = child.wait();
        let image = result.unwrap();
        assert!(image.pixels().contains(&Color32::from_rgb(70, 130, 180)));
    }
}
