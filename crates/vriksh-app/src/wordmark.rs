//! The name in the sidebar. Its six letters are drawn here, so it needs no font.

use egui::{pos2, vec2, Color32, Pos2, Rect, Shape, Stroke, Ui, WidgetInfo};

/// How high the letters are.
const HIGH: f32 = 12.;
/// The width of a line and the room between two letters, for letters of the height 1.
const LINE: f32 = 0.2;
const GAP: f32 = 0.3;

/// One corner or end of a line: across, down, and how round it is.
type Point = (f32, f32, f32);
/// How wide it is, and its lines. What reaches past the top or the foot is cut off straight.
type Letter = (f32, &'static [&'static [Point]]);

const LETTERS: [Letter; 6] = [
    (1.05, &[&[(-0.06, -0.1, 0.), (0.525, 1.04, 0.12), (1.11, -0.1, 0.)]]),
    (1.05, &[&[(0., 0., 0.), (0., 1., 0.)], &[(0.12, 0., 0.), (1.05, 0., 0.3), (1.05, 0.62, 0.3), (0.36, 0.62, 0.)], &[(0.65, 0.69, 0.), (1.05, 1.1, 0.)]]),
    (0., &[&[(0., 0., 0.), (0., 1., 0.)]]),
    (1., &[&[(0., 0., 0.), (0., 1., 0.)], &[(1., -0.1, 0.), (0.31, 0.5, 0.1), (1., 1.1, 0.)]]),
    (1.05, &[&[(1.05, 0., 0.), (0., 0., 0.26), (0., 0.5, 0.26), (1.05, 0.5, 0.26), (1.05, 1., 0.26), (0., 1., 0.)]]),
    (1.05, &[&[(0., 0., 0.), (0., 1., 0.)], &[(1.05, 0., 0.), (1.05, 1., 0.)], &[(0.12, 0.5, 0.), (0.93, 0.5, 0.)]]),
];

/// The name, beginning at the left end of the free room and as large as fits.
pub fn show(ui: &mut Ui, colour: Color32) {
    let whole = LETTERS.iter().map(|l| l.0 * (1. - LINE) + LINE + GAP).sum::<f32>() - GAP;
    let high = HIGH.min(ui.available_width() / whole);
    let (rect, r) = ui.allocate_exact_size(vec2(whole * high, HIGH), egui::Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, "Vriksh"));
    // Counted in pixels of the screen, so that every upright and level line is sharp.
    let pixels = ui.ctx().pixels_per_point();
    let line = (LINE * high * pixels).round().max(1.);
    let tall = (high * pixels).round();
    let start = vec2((rect.left() * pixels).round(), (rect.center().y * pixels - tall / 2.).round());
    let mut x = start.x;
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(Rect::from_min_size(
        pos2(rect.left() - 1., start.y / pixels),
        vec2(rect.width() + 10., tall / pixels),
    )));
    let size = tall - line;
    for (wide, lines) in LETTERS {
        for points in lines {
            // Corners lie on whole pixels too. Those outside only give a slanted line its direction.
            let sharp = points.iter().all(|p| p.0 >= 0. && (0. ..=1.).contains(&p.1));
            let whole = |n: f32| if sharp { (n * size).round() } else { n * size };
            let points: Vec<Point> = points.iter().map(|p| (whole(p.0), whole(p.1), p.2 * size)).collect();
            let mut path = rounded(&points);
            reach(&mut path, line / 2.);
            let place = |p: Pos2| pos2(x + line / 2. + p.x, start.y + line / 2. + p.y) / pixels;
            painter.add(Shape::line(path.into_iter().map(place).collect(), Stroke::new(line / pixels, colour)));
        }
        x += (wide * size).round() + line + (GAP * high * pixels).round();
    }
}

/// Makes both ends longer.
fn reach(path: &mut [Pos2], by: f32) {
    let last = path.len() - 1;
    for (end, next) in [(0, 1), (last, last - 1)] {
        path[end] += (path[end] - path[next]).normalized() * by;
    }
}

fn rounded(points: &[Point]) -> Vec<Pos2> {
    let at = |p: &Point| pos2(p.0, p.1);
    let mut path = vec![at(&points[0])];
    for three in points.windows(3) {
        let (corner, round) = (at(&three[1]), three[1].2);
        let toward = |other: Pos2| corner + (other - corner).normalized() * round.min(corner.distance(other) / 2.);
        let (from, to) = (toward(at(&three[0])), toward(at(&three[2])));
        path.extend((0..=8).map(|step| {
            let t = step as f32 / 8.;
            let (a, b) = (from.lerp(corner, 0.5523), to.lerp(corner, 0.5523));
            let (one, two, three) = (from.lerp(a, t), a.lerp(b, t), b.lerp(to, t));
            one.lerp(two, t).lerp(two.lerp(three, t), t)
        }));
    }
    path.extend(points.last().map(at));
    path
}
