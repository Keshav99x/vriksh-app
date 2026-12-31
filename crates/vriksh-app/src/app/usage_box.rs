//! The ring beside the model, and the box with the limits of the account and the tokens of the chat.

use super::*;
use crate::controls::{popup, HEIGHT};
use crate::tab::now_seconds;
use egui::{pos2, Pos2, Rect, RectAlign, Vec2, WidgetInfo};
use vriksh_core::usage::{Counted, Limits};

/// Each dot of the circle stands for 5 of 100. The first one is at the top.
const DOTS: usize = 20;
/// How far the dots are from the middle, and how large they are.
const FAR: f32 = 12.;
const DOT: f32 = 1.25;
const WIDE: f32 = 320.;
/// A box that opens asks again if the numbers are older than this, in seconds.
const OLD: i64 = 60;

pub(super) fn ring(ui: &mut Ui, tab: &Tab, limits: Option<&Limits>, acts: &mut Vec<Act>) {
    let now = now_seconds();
    let fullest = limits.and_then(|l| l.current(now).map(|u| u.used_percent).reduce(f64::max));
    let (rect, _) = ui.allocate_exact_size(vec2(HEIGHT, HEIGHT), Sense::hover());
    // The same all the time, so that an open box stays when something above the ring comes or goes.
    let r = ui.interact(rect, egui::Id::unique(("usage", tab.chat.id)), Sense::click());
    let said = fullest.map_or("Usage".into(), |used| format!("Usage, {used:.0}%"));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &said));
    controls::plate(ui, &r, true, false);
    // The number moves to its new place for a moment.
    let time = if look::calm(ui.ctx()) { 0. } else { 0.3 };
    let used = ui.ctx().animate_value_with_time(r.id.with("used"), fullest.unwrap_or(0.) as f32, time);
    circle(ui.painter(), rect.center(), used);
    if r.clicked() && limits.is_none_or(|l| now - l.at > OLD) {
        if tab.rests { acts.push(Act::Wake) } else { tab.read_limits() }
    }
    popup(&r, RectAlign::TOP_END, WIDE, true, |ui| {
        ui.set_max_width(WIDE);
        Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| inside(ui, tab, limits, now))
        });
    });
    if !controls::is_open(&r) {
        hint(r, "Usage");
    }
}

/// The dots go around the way a clock goes. A dot that is partly used is filled from its middle, by its area.
fn circle(painter: &egui::Painter, middle: Pos2, used: f32) {
    let colour = colour(used);
    for n in 0..DOTS {
        let at = middle + Vec2::angled((n as f32 / DOTS as f32 - 0.25) * std::f32::consts::TAU) * FAR;
        painter.circle_filled(at, DOT, look::veil(58));
        let part = filled(n, used);
        if part > 0. {
            painter.circle_filled(at, DOT * part.sqrt(), colour);
        }
    }
}

/// How much of a dot is used, from 0 to 1.
fn filled(dot: usize, used: f32) -> f32 {
    let each = 100. / DOTS as f32;
    ((used - dot as f32 * each) / each).clamp(0., 1.)
}

/// Blue at 0, yellow at 70 and red from 90 on. In between it goes along the colour wheel, without a jump.
fn colour(used: f32) -> Color32 {
    // Lightness, strength and hue in OKLCH, in which equal steps look equal and no colour glares.
    const BLUE: [f32; 3] = [0.6571, 0.1666, 257.81];
    const YELLOW: [f32; 3] = [0.815, 0.15, 92.];
    const RED: [f32; 3] = [0.65, 0.193, 26.];
    let (from, to, t) = if used < 70. { (BLUE, YELLOW, used / 70.) } else { (YELLOW, RED, (used - 70.) / 20.) };
    let [light, strong, hue] = std::array::from_fn(|n| egui::lerp(from[n]..=to[n], t.clamp(0., 1.)));
    // Not every hue can be this strong on a screen. Then it is as strong as it can be.
    let (mut low, mut high) = (0., strong);
    if on_screen(light, high, hue).is_none() {
        for _ in 0..16 {
            let half = (low + high) / 2.;
            *(if on_screen(light, half, hue).is_some() { &mut low } else { &mut high }) = half;
        }
        high = low;
    }
    let [r, g, b] = on_screen(light, high, hue).unwrap_or([light; 3]);
    egui::Rgba::from_rgb(r, g, b).into()
}

/// A colour of OKLCH as linear red, green and blue, if a screen has it.
fn on_screen(light: f32, strong: f32, hue: f32) -> Option<[f32; 3]> {
    let (b, a) = hue.to_radians().sin_cos();
    let (a, b) = (a * strong, b * strong);
    let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let rgb = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    rgb.iter().all(|c| (-0.0005..=1.0005).contains(c)).then(|| rgb.map(|c| c.clamp(0., 1.)))
}

fn inside(ui: &mut Ui, tab: &Tab, limits: Option<&Limits>, now: i64) {
    ui.spacing_mut().item_spacing.y = 6.;
    let current: Vec<&Usage> = limits.into_iter().flat_map(|l| l.current(now)).collect();
    let words = |ui: &mut Ui, text: String| ui.add(Label::new(RichText::new(text).size(13.).color(dim())).wrap().selectable(false));
    if current.is_empty() {
        words(ui, no_limits(tab));
    }
    for limit in &current {
        self::limit(ui, limit, now);
        ui.add_space(8.);
    }
    if let Some(at) = limits.map(|l| l.at).filter(|at| !current.is_empty() && now - at > 10 * OLD) {
        words(ui, format!("As {} said {}.", tab.agent_name(), message::ago(at, now)));
    }
    ui.separator();
    words(ui, tokens(tab.tokens.as_ref(), tab.answered(), &tab.agent_name()));
}

/// The name of a limit, how much of it is used, when it begins anew, and a bar.
pub(super) fn limit(ui: &mut Ui, limit: &Usage, now: i64) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 20.), Layout::left_to_right(Align::Center), |ui| {
        ui.add(Label::new(RichText::new(&limit.label).size(13.5)).selectable(false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(Label::new(RichText::new(format!("{:.0}%", limit.used_percent)).size(13.5)).selectable(false));
            if let Some(at) = limit.resets_at {
                ui.add(Label::new(RichText::new(resets(at, now)).size(12.).color(dim())).selectable(false));
            }
        });
    });
    line(ui, limit.used_percent as f32 / 100.);
}

fn line(ui: &mut Ui, part: f32) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
    r.widget_info(|| {
        let mut info = WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(part.into());
        info
    });
    ui.painter().rect_filled(rect, 2.5, look::veil(38));
    if part > 0. {
        let wide = (rect.width() * part.min(1.)).max(rect.height());
        ui.painter().rect_filled(Rect::from_min_max(rect.min, pos2(rect.left() + wide, rect.bottom())), 2.5, colour(part * 100.));
    }
}

fn no_limits(tab: &Tab) -> String {
    let name = tab.agent_name();
    match tab.chat.agent {
        AgentKind::Claude | AgentKind::Codex => format!("{name} has not said yet how much of its limits is used."),
        AgentKind::OpenCode | AgentKind::Grok => format!("{name} does not say how much of its limits is used."),
    }
}

fn resets(at: i64, now: i64) -> String {
    format!("Resets {}", moment(at, now))
}

/// "at 3:00 PM", or with the day if that is not soon.
pub(super) fn moment(at: i64, now: i64) -> String {
    use time::macros::format_description as form;
    let time = message::local(at, form!("[hour repr:12 padding:none]:[minute] [period]"));
    if at - now < 24 * 3600 {
        format!("at {time}")
    } else {
        format!("{}, {time}", message::local(at, form!("[month repr:short] [day padding:none]")))
    }
}

/// One sentence, and more only where the number needs it.
fn tokens(counted: Option<&Counted>, answered: bool, agent: &str) -> String {
    let Some(Counted { tokens, since }) = counted.filter(|c| c.tokens.all() > 0) else {
        let later = "The tokens of this chat are counted from your next message on.";
        return if answered { later } else { "This chat has not used any tokens yet." }.into();
    };
    let about = if tokens.partly { "at least" } else { "about" };
    let mut said = match since {
        Some(at) => {
            format!("Since {}, this chat has used {about} {} tokens", message::day(*at, now_seconds()), number(tokens.all()))
        }
        None => format!("This chat has used {about} {} tokens", number(tokens.all())),
    };
    if tokens.again > 0 {
        said.push_str(&format!(", {} of them re-read from the cache", number(tokens.again)));
    }
    said.push('.');
    if tokens.partly {
        said.push_str(&format!(" {agent} may not report all of them."));
    }
    said
}

/// Rounded to three digits, with commas.
pub(super) fn number(n: u64) -> String {
    let step = 10u64.pow(n.checked_ilog10().unwrap_or(0).saturating_sub(2));
    let digits = ((n + step / 2) / step * step).to_string();
    let mut said = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentence_says_only_what_is_known() {
        assert_eq!([0, 7, 999, 45_163, 1_236_400].map(number), ["0", "7", "999", "45,200", "1,240,000"]);
        assert_eq!(number(999_600), "1,000,000");
        assert_eq!(tokens(None, false, "X"), "This chat has not used any tokens yet.");
        assert_eq!(tokens(None, true, "X"), "The tokens of this chat are counted from your next message on.");
        let counted = |partly, since| Counted { tokens: Tokens { fresh: 5_000, again: 40_000, written: 200, partly }, since };
        assert_eq!(tokens(Some(&counted(false, None)), true, "X"), "This chat has used about 45,200 tokens, 40,000 of them re-read from the cache.");
        let said = tokens(Some(&counted(true, Some(0))), true, "OpenCode");
        assert!(said.starts_with("Since Jan 1, 1970, this chat has used at least 45,200 tokens") && said.ends_with("OpenCode may not report all of them."), "{said}");
    }

    #[test]
    fn dots_fill_one_after_the_other() {
        let all = |used: f32| (0..DOTS).map(|n| filled(n, used)).collect::<Vec<_>>();
        for (used, full, next) in [(0., 0, 0.), (1., 0, 0.2), (3., 0, 0.6), (5., 1, 0.), (7., 1, 0.4), (50., 10, 0.), (98., 19, 0.6), (100., 20, 0.)] {
            let dots = all(used);
            assert!(dots[..full].iter().all(|d| *d == 1.), "{used}");
            if full < DOTS {
                assert!((dots[full] - next).abs() < 1e-5 && dots[full + 1..].iter().all(|d| *d == 0.), "{used}: {dots:?}");
            }
        }
    }

    #[test]
    fn the_colour_goes_from_blue_over_yellow_to_red() {
        let near = |used: f32, to: [u8; 3]| {
            let c = colour(used);
            assert!([c.r(), c.g(), c.b()].iter().zip(to).all(|(a, b)| a.abs_diff(b) < 14), "{used}: {c:?}");
        };
        near(0., [74, 144, 245]);
        near(70., [228, 190, 62]);
        near(90., [238, 80, 76]);
        assert_eq!(colour(90.), colour(100.));
        for step in 0..1000 {
            let (a, b) = (colour(step as f32 / 10.), colour(step as f32 / 10. + 0.1));
            let most = [(a.r(), b.r()), (a.g(), b.g()), (a.b(), b.b())].iter().map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(most <= 6, "{step}: {a:?} {b:?}");
        }
    }

    /// Nothing coloured lies outside the grey dots, at every size of the screen.
    #[test]
    fn the_filling_stays_inside_its_dot() {
        let (behind, folder) = (Color32::from_gray(20), std::env::var_os("VRIKSH_PICTURES").map(PathBuf::from));
        for scale in [1., 1.25, 1.5] {
            let mut h = egui_kittest::Harness::builder().with_size(vec2(30., 30.)).with_pixels_per_point(scale).build_ui_state(
                move |ui, used: &mut f32| {
                    let all = ui.ctx().content_rect();
                    ui.painter().rect_filled(all, 0., behind);
                    circle(ui.painter(), all.center(), *used);
                },
                0.,
            );
            let mut draw = |used: f32| {
                *h.state_mut() = used;
                h.run_steps(2);
                h.render().unwrap()
            };
            let grey = draw(0.);
            for used in [0., 1., 3., 8., 25., 50., 70., 80., 90., 100.] {
                let picture = draw(used);
                let changed = |a: &image::Rgba<u8>, b: &image::Rgba<u8>| (0..3).any(|n| a[n].abs_diff(b[n]) > 6);
                let seen = picture.pixels().zip(grey.pixels()).filter(|(p, g)| changed(p, g)).count();
                assert_eq!(seen > 0, used > 0., "{used}% at {scale}");
                let outside = picture.pixels().zip(grey.pixels()).filter(|(p, g)| changed(p, g) && g[0] <= behind.r()).count();
                assert_eq!(outside, 0, "{used}% at {scale}");
                if let Some(folder) = &folder {
                    picture.save(folder.join(format!("dots-{used:03}-{}.png", scale * 100.))).unwrap();
                }
            }
        }
    }
}
