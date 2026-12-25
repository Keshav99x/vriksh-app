//! The desktop picture, blurred so strongly that only soft patches of its colours are left.
//!
//! Windows' own glass turns grey and goes flat when the window is not in use, so the app blurs the picture itself.
//! It is done once, on a very small copy, and again only when the desktop changes.

use egui::{Color32, ColorImage};
use image::{Rgb, Rgb32FImage, RgbImage};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::core::PCWSTR;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DSS_SLIDESHOW};

/// One pixel of the small copy that is blurred stands for this many on the screen.
const SCALE: f32 = 16.0;
/// The result is made this much finer again, so dark colours pass into each other without steps.
const FINER: u32 = 4;

/// How Windows lays the picture on the screen, with Windows' own numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

impl Fit {
    fn from_windows(number: i32) -> Self {
        [Self::Center, Self::Tile, Self::Stretch, Self::Fit, Self::Fill, Self::Span].get(number as usize).copied().unwrap_or(Self::Fill)
    }
}

/// The blurred picture of each screen.
pub type Blurred = Vec<(Area, ColorImage)>;

/// A place on the desktop, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Screen {
    area: Area,
    picture: Option<(PathBuf, Option<SystemTime>)>,
}

/// What the desktop looks like. Comparing two of these tells whether the blur must be made again.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
    screens: Vec<Screen>,
    fit: Fit,
    colour: [u8; 3],
    /// Windows changes the picture from time to time.
    pub slides: bool,
}

impl Desktop {
    /// Asks Windows. Call it from a thread of its own.
    pub fn now() -> windows::core::Result<Self> {
        unsafe {
            // Already started on this thread is fine too.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            let slides = desktop.GetStatus().is_ok_and(|s| s.0 & DSS_SLIDESHOW.0 != 0);
            let fit = Fit::from_windows(desktop.GetPosition()?.0);
            let colour = desktop.GetBackgroundColor()?.0.to_le_bytes();
            let mut screens = Vec::new();
            for at in 0..desktop.GetMonitorDevicePathCount()? {
                let id = desktop.GetMonitorDevicePathAt(at)?;
                // A screen that is not connected now has no place.
                if let Ok(r) = desktop.GetMonitorRECT(PCWSTR(id.0)) {
                    let area = Area { x: r.left as f32, y: r.top as f32, w: (r.right - r.left) as f32, h: (r.bottom - r.top) as f32 };
                    let path = desktop.GetWallpaper(PCWSTR(id.0)).ok().map(|name| {
                        let path = name.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(name.0.cast()));
                        path
                    });
                    // No name means that there is only a colour, or a slideshow that does not tell its picture.
                    let path = path.filter(|p| !p.is_empty()).or_else(|| windows_copy().filter(|_| slides).map(|p| p.display().to_string()));
                    let picture = path.map(|p| (PathBuf::from(&p), std::fs::metadata(&p).and_then(|m| m.modified()).ok()));
                    screens.push(Screen { area, picture });
                }
                CoTaskMemFree(Some(id.0.cast()));
            }
            Ok(Self { screens, fit, colour: [colour[0], colour[1], colour[2]], slides })
        }
    }

    /// The second value is false when a picture could not be read. Its copy or the desktop's colour is used then.
    pub fn blurred(&self) -> (Blurred, bool) {
        self.blurred_with(windows_copy().as_deref())
    }

    fn blurred_with(&self, copy: Option<&Path>) -> (Blurred, bool) {
        let mut complete = true;
        let whole = whole(self.screens.iter().map(|s| s.area));
        let mut known: Vec<(&Path, Option<Small>)> = Vec::new();
        let screens = self
            .screens
            .iter()
            .map(|screen| {
                let picture = screen.picture.as_ref().and_then(|(path, _)| {
                    if !known.iter().any(|(p, _)| p == path) {
                        let own = small(path);
                        complete &= own.is_some();
                        known.push((path, own.or_else(|| small(copy?))));
                    }
                    known.iter().find(|(p, _)| p == path).and_then(|(_, picture)| picture.as_ref())
                });
                let shown = if self.fit == Fit::Span { whole } else { screen.area };
                (screen.area, blur(picture, self.fit, shown, screen.area, self.colour))
            })
            .collect();
        (screens, complete)
    }
}

/// Windows keeps a plain copy of the picture. It helps when the picture was moved or is of a kind that this app cannot read.
fn windows_copy() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| Path::new(&a).join("Microsoft/Windows/Themes/TranscodedWallpaper")).filter(|p| p.is_file())
}

fn whole(areas: impl Iterator<Item = Area>) -> Area {
    areas
        .reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
        })
        .unwrap_or(Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })
}

/// A small copy of a picture, and the size it really has.
type Small = (RgbImage, [f32; 2]);

fn small(path: &Path) -> Option<Small> {
    let picture = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let size = [picture.width() as f32, picture.height() as f32];
    Some((picture.thumbnail(400, 400).to_rgb8(), size))
}

/// Blurs one picture as it would look when it fills a screen. For tests and sample pictures.
pub fn sample(path: &Path, area: Area) -> Option<ColorImage> {
    Some(blur(Some(&small(path)?), Fit::Fill, area, area, [0; 3]))
}

/// Which part of the picture is at a place on the screen, from 0 to 1. None where only the desktop's colour is.
pub fn part(fit: Fit, size: [f32; 2], shown: Area, x: f32, y: f32) -> Option<[f32; 2]> {
    let (sx, sy) = (shown.w / size[0], shown.h / size[1]);
    let (sx, sy) = match fit {
        Fit::Stretch => (sx, sy),
        Fit::Center | Fit::Tile => (1.0, 1.0),
        Fit::Fit => (sx.min(sy), sx.min(sy)),
        Fit::Fill | Fit::Span => (sx.max(sy), sx.max(sy)),
    };
    if fit == Fit::Tile {
        return Some([((x - shown.x) / size[0]).rem_euclid(1.0), ((y - shown.y) / size[1]).rem_euclid(1.0)]);
    }
    let u = (x - shown.x - shown.w / 2.0) / (size[0] * sx) + 0.5;
    let v = (y - shown.y - shown.h / 2.0) / (size[1] * sy) + 0.5;
    ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some([u, v])
}

fn blur(picture: Option<&Small>, fit: Fit, shown: Area, area: Area, colour: [u8; 3]) -> ColorImage {
    let (w, h) = ((area.w / SCALE).ceil().max(1.0) as u32, (area.h / SCALE).ceil().max(1.0) as u32);
    let small = Rgb32FImage::from_fn(w, h, |x, y| {
        let at = |v: u32, n: u32, start: f32, size: f32| start + (v as f32 + 0.5) / n as f32 * size;
        let pixel = picture.and_then(|(picture, size)| {
            let [u, v] = part(fit, *size, shown, at(x, w, area.x, area.w), at(y, h, area.y, area.h))?;
            let (px, py) = (u * picture.width() as f32, v * picture.height() as f32);
            Some(picture.get_pixel((px as u32).min(picture.width() - 1), (py as u32).min(picture.height() - 1)).0)
        });
        Rgb(pixel.unwrap_or(colour).map(|c| c as f32 / 255.0))
    });
    let soft = image::imageops::blur(&small, w.max(h) as f32 * 0.045);
    let soft = image::imageops::resize(&soft, w * FINER, h * FINER, image::imageops::FilterType::CatmullRom);
    // Half a step of noise, always the same, hides the steps between two shades.
    let noise = |at: usize| (at as u32).wrapping_mul(0x9E37_79B1).rotate_left(13).wrapping_mul(0x85EB_CA77) as f32 / u32::MAX as f32 - 0.5;
    let pixels = soft.pixels().enumerate().map(|(at, p)| {
        let [r, g, b] = tone(p.0).map(|c| (c * 255.0 + noise(at)).round() as u8);
        Color32::from_rgb(r, g, b)
    });
    ColorImage::new([(w * FINER) as usize, (h * FINER) as usize], pixels.collect())
}

/// More colour and less light. The lighter it is, the more is taken away, so white text stays readable on a white desktop
/// and deep colours stay vivid.
pub fn tone(colour: [f32; 3]) -> [f32; 3] {
    let light = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let grey = light(colour);
    let vivid = colour.map(|c| (grey + (c - grey) * 1.5).clamp(0.0, 1.0));
    let keep = 1.3 / (1.0 + 3.2 * light(vivid));
    vivid.map(|c| (c * keep).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area { x: 0.0, y: 0.0, w: 320.0, h: 160.0 };

    fn desktop(picture: Option<&Path>) -> Desktop {
        let picture = picture.map(|p| (p.to_owned(), None));
        Desktop { screens: vec![Screen { area: AREA, picture }], fit: Fit::Fill, colour: [0, 0, 200], slides: false }
    }
    fn middle(screens: &Blurred) -> Color32 {
        let picture = &screens[0].1;
        let [w, h] = picture.resolution();
        picture.pixels()[h / 2 * w + w / 2]
    }

    #[test]
    fn a_desktop_without_a_picture_shows_its_colour() {
        let (screens, complete) = desktop(None).blurred_with(None);
        let c = middle(&screens);
        assert!(complete && c.b() > 100 && c.r() < 5, "{c:?}");
    }

    #[test]
    fn a_missing_or_broken_picture_is_replaced_by_windows_copy_or_the_colour() {
        let folder = tempfile::tempdir().unwrap();
        let (gone, broken, copy) = (folder.path().join("gone.jpg"), folder.path().join("broken.jpg"), folder.path().join("copy"));
        std::fs::write(&broken, b"not a picture").unwrap();
        RgbImage::from_pixel(40, 20, Rgb([200, 0, 0])).save_with_format(&copy, image::ImageFormat::Png).unwrap();
        for picture in [&gone, &broken] {
            let (screens, complete) = desktop(Some(picture)).blurred_with(Some(&copy));
            assert!(!complete && middle(&screens).r() > 100, "{picture:?}");
            let (screens, complete) = desktop(Some(picture)).blurred_with(None);
            assert!(!complete && middle(&screens).b() > 100, "{picture:?}");
        }
    }

    #[test]
    fn a_new_picture_in_the_same_file_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("now.png");
        let at = |seconds| {
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            Desktop { screens: vec![Screen { area: AREA, picture: Some((file.clone(), Some(time))) }], ..desktop(None) }
        };
        assert!(at(1) == at(1) && at(1) != at(2));
    }

    #[test]
    fn windows_tells_what_the_desktop_looks_like() {
        // A PC without a desktop, such as a build server, may refuse.
        if let Ok(desktop) = Desktop::now() {
            assert!(desktop.screens.iter().all(|s| s.area.w > 0.0 && s.area.h > 0.0));
        }
    }
}
