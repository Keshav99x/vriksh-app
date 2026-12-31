#![cfg(windows)]
//! The colours have no hue of their own, and text can be read over any desktop.

use vriksh_app::app::VrikshApp;
use vriksh_app::backdrop::{part, tone, Area, Fit};
use vriksh_app::glass::Glass;
use vriksh_app::look::{self, Strength};
use vriksh_app::programs::Programs;
use vriksh_core::store::Store;
use egui::{Color32, ColorImage};
use egui_kittest::{kittest::Queryable, Harness};

fn grey(c: Color32) -> bool {
    c.r() == c.g() && c.g() == c.b()
}

#[test]
fn no_colour_has_a_hue_but_the_warnings() {
    in_both(no_hue);
}

/// First dark, then light.
fn in_both(check: impl Fn()) {
    for light in [false, true] {
        look::set_light(&egui::Context::default(), light);
        assert_eq!(look::is_light(), light);
        check();
    }
}

fn no_hue() {
    let base = if look::is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    let mut style = egui::Style { visuals: base, ..Default::default() };
    look::style(&mut style);
    let v = &mut style.visuals;
    assert_eq!((v.warn_fg_color, v.error_fg_color), (look::amber(), look::red()));
    (v.warn_fg_color, v.error_fg_color) = (look::ink(), look::ink());
    // Every colour that egui has, also ones that are added later.
    let all = format!("{v:?}");
    let colours: Vec<&str> = all.split('#').skip(1).map(|rest| rest.split(|c: char| !c.is_ascii_hexdigit() && c != '_').next().unwrap()).collect();
    assert!(colours.len() > 20, "{all}");
    for colour in colours {
        let part: Vec<&str> = colour.split('_').collect();
        assert!(part[0] == part[1] && part[1] == part[2], "#{colour} in {all}");
    }
    for strength in Strength::ALL.map(|s| s.0) {
        assert!(grey(look::pane_fill(strength, true)) && grey(look::pane_fill(strength, false)));
    }
    for colour in [look::accent(), look::on_accent(), look::ink(), look::dim(), look::link(), look::behind(), look::menu(), look::card(), look::chosen(), look::edge().color] {
        assert!(grey(colour), "{colour:?}");
    }
}

/// What is seen when a see-through colour lies on another.
fn over(top: Color32, below: [f32; 3]) -> [f32; 3] {
    let through = 1.0 - top.a() as f32 / 255.0;
    [0, 1, 2].map(|n| top[n] as f32 / 255.0 + below[n] * through)
}

/// As WCAG measures it. 4.5 is enough for small text.
fn contrast(text: Color32, below: [f32; 3]) -> f32 {
    let light = |c: [f32; 3]| {
        let [r, g, b] = c.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(over(text, below)), light(below));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn text_can_be_read_over_every_desktop() {
    in_both(readable);
}

/// The colours of the user's choice, and strong contrast, which has to do more than the others.
#[test]
fn text_can_be_read_in_every_colour() {
    let ctx = egui::Context::default();
    for (tint, name) in look::Tint::ALL {
        for light in [false, true] {
            look::set_tint(&ctx, light, tint);
            println!("{name}, light: {light}");
            readable();
            if tint == look::Tint::Strong {
                let ground = over(look::pane_fill(Strength::Solid, true), over(look::behind(), [0.0; 3]));
                assert!(contrast(look::ink(), ground) >= 15.0 && contrast(look::dim(), ground) >= 7.0);
            }
        }
    }
    look::set_tint(&ctx, false, look::Tint::None);
}

fn readable() {
    let steps = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut worst = (f32::MAX, String::new());
    let mut check = |what: &str, text: Color32, below: [f32; 3], desktop: [f32; 3]| {
        let now = contrast(text, below);
        if now < worst.0 {
            worst = (now, format!("{what} over a desktop of {desktop:?}"));
        }
    };
    for desktop in steps.iter().flat_map(|&r| steps.iter().flat_map(move |&g| steps.map(|b| [r, g, b]))) {
        for strength in [Strength::Clear, Strength::Normal, Strength::Solid] {
            let behind = if strength == Strength::Solid { over(look::behind(), [0.0; 3]) } else { tone(desktop) };
            for calm in [false, true] {
                let pane = over(look::pane_fill(strength, calm), behind);
                let control = over(look::veil(24), pane);
                for (what, text) in [("text", look::ink()), ("dim text", look::dim()), ("a warning", look::amber()), ("an error", look::red()), ("a link", look::link())] {
                    check(what, text, pane, desktop);
                }
                check("a button", look::ink(), control, desktop);
                check("a dangerous mode", look::red(), control, desktop);
                check("dim text on a card", look::dim(), over(look::card(), pane), desktop);
                check("the chosen chat", look::ink(), over(look::chosen(), pane), desktop);
                check("a button below the pointer", look::ink(), over(look::veil(44), pane), desktop);
            }
        }
    }
    let menu = over(look::menu(), [0.0; 3]);
    check("a menu", look::dim(), menu, [0.0; 3]);
    check("the chosen line of a menu", look::ink(), over(look::veil(60), menu), [0.0; 3]);
    for light in [look::accent(), look::amber()] {
        check("a white button", look::on_accent(), over(light, [0.0; 3]), [0.0; 3]);
    }
    println!("the least contrast is {:.2}: {}", worst.0, worst.1);
    assert!(worst.0 >= 4.5, "{worst:?}");
}

#[test]
fn a_colourful_desktop_stays_colourful() {
    for desktop in [[0.9, 0.2, 0.4], [0.2, 0.3, 0.9], [0.9, 0.6, 0.2]] {
        let c = tone(desktop);
        let (most, least) = (c.into_iter().fold(0.0, f32::max), c.into_iter().fold(1.0, f32::min));
        assert!(most > 0.35 && (most - least) / most > 0.6, "{desktop:?} became {c:?}");
    }
    let [r, g, b] = tone([1.0; 3]);
    assert!(r == g && g == b && r < 0.35, "white became {r}");
}

#[test]
fn the_blur_lies_where_windows_puts_the_picture() {
    let screen = Area { x: 100.0, y: 0.0, w: 200.0, h: 100.0 };
    let square = [100.0, 100.0];
    let close = |fit, x, y, to: Option<[f32; 2]>| {
        let got = part(fit, square, screen, x, y);
        let same = match (got, to) {
            (Some(a), Some(b)) => (a[0] - b[0]).abs() < 0.001 && (a[1] - b[1]).abs() < 0.001,
            (a, b) => a.is_none() && b.is_none(),
        };
        assert!(same, "{fit:?} at {x}, {y}: {got:?}");
    };
    for fit in [Fit::Center, Fit::Stretch, Fit::Fit, Fit::Fill, Fit::Span] {
        close(fit, 200.0, 50.0, Some([0.5, 0.5]));
    }
    // A square picture that fills a wide screen loses its upper and lower quarter.
    close(Fit::Fill, 100.0, 0.0, Some([0.0, 0.25]));
    close(Fit::Stretch, 100.0, 0.0, Some([0.0, 0.0]));
    // Beside it there is only the desktop's colour.
    close(Fit::Fit, 110.0, 50.0, None);
    close(Fit::Center, 110.0, 50.0, None);
    close(Fit::Tile, 250.0, 25.0, Some([0.5, 0.25]));
}

#[test]
fn the_glass_strength_is_kept_and_solid_when_windows_wants_it() {
    let folder = tempfile::tempdir().unwrap();
    let chats = folder.path().join("chats.db");
    let open = |chats: std::path::PathBuf| {
        let mut ready = false;
        let mut h = Harness::builder().with_size([1180.0, 780.0]).allow_missing_glyphs().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    return;
                }
                let area = Area { x: 0.0, y: 0.0, w: 1180.0, h: 780.0 };
                let glass = Glass::over(ui.ctx(), ColorImage::filled([4, 4], Color32::RED), area);
                app.get_or_insert_with(|| {
                vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, Programs::default(), glass).unwrap()
            }).draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    };
    let mut h = open(chats.clone());
    h.get_by_label("Settings").click();
    h.run_steps(4);
    h.get_by_label("Glass strength");
    h.get_by_label("Clear").click();
    h.run_steps(4);
    drop(h);
    assert_eq!(Store::open(&chats).unwrap().setting("glass strength").unwrap().as_deref(), Some("Clear"));
    let mut h = open(chats);
    h.get_by_label("Settings").click();
    h.run_steps(4);
    // Without anything to look through to, it is solid whatever was chosen.
    let mut none = Glass::default();
    none.strength = Strength::Clear;
    assert_eq!(none.now(), Strength::Solid);
}

/// Every font that is offered can be read and drawn, and one that is gone from the PC is not missed.
#[test]
fn every_offered_font_works() {
    let (texts, codes) = look::letters();
    let all = texts.into_iter().map(|name| (Some(name), None)).chain(codes.into_iter().map(|name| (None, Some(name)))).chain([(Some("No such font"), Some("Neither")), (None, None)]);
    for (text, code) in all {
        let mut frame = 0;
        let mut h = Harness::builder().allow_missing_glyphs().build_ui(move |ui| {
            if frame == 0 {
                look::apply(ui.ctx());
                look::set_letters(ui.ctx(), text, code);
            } else {
                ui.label("Words 123");
                ui.label(egui::RichText::new("let a = 1;").monospace());
                ui.label(egui::RichText::new("Heavy").family(look::bold()));
            }
            frame += 1;
        });
        h.run_steps(3);
        assert!(h.get_by_label("Words 123").rect().width() > 30.0, "{text:?} {code:?}");
    }
}
