//! All styles share one continuous track and a 480 x 270 design space.
//! Toon and Comic anchor the upper lip; Cutout and MouthPark open around the centre.
use super::{Art, FillRule, PathBuilder, Style, paint};
mod flat;
use crate::motion::Mouth;

struct Design {
    asymmetry: f32,
    half_width: f32,
    depth: f32,
    smile: f32,
    outline: f32,
    ink: [u8; 3],
    enamel: [u8; 3],
    shadow: [u8; 3],
    tongue: [u8; 3],
    highlight: [u8; 3],
}

const TOON: Design = Design {
    asymmetry: 0.,
    half_width: 98.,
    depth: 106.,
    smile: 6.,
    outline: 5.,
    ink: [49, 48, 52],
    enamel: [255, 254, 252],
    shadow: [229, 227, 229],
    tongue: [239, 55, 66],
    highlight: [255, 100, 103],
};

const COMIC: Design = Design {
    half_width: 112.,
    depth: 120.,
    smile: 15.,
    outline: 6.,
    asymmetry: 1.,
    ..TOON
};

pub(super) fn draw(art: &mut Art, style: Style, mouth: Mouth) {
    match style {
        Style::Toon => TOON.draw(art, mouth),
        Style::Comic => COMIC.draw(art, mouth),
        Style::Cutout => flat::cutout(art, mouth),
        Style::MouthPark => flat::park(art, mouth),
    }
}

fn closed(a: &mut Art, width: f32, thickness: f32, color: [u8; 3]) {
    let mut p = PathBuilder::new();
    p.move_to(-width, 0.);
    p.line_to(width, 0.);
    let original = p.finish().unwrap();
    let edge = a.bend.path(&original);
    a.line(&edge, thickness, color);
}

impl Design {
    fn draw(&self, a: &mut Art, m: Mouth) {
        let r = m.round;
        let h = self.depth * m.open;
        let w = self.half_width * (0.74 + 0.38 * m.spread) * (1. - 0.65 * r.powf(1.35));
        let smile = self.smile * (0.65 + m.spread) * (1. - r) * (1. - m.press);
        let y = 0.51 * r * h - smile;
        let lift = self.asymmetry * (1. - r) * (1. - m.press);
        let left = y + lift * 6.;
        let right = y - lift * 10.;
        let skew = lift * w * 0.17 * m.open;
        let mut path = PathBuilder::new();
        if h < 3. {
            closed(a, w, self.outline + 3. * m.press, self.ink);
            return;
        }

        // Two curved lip corners and a jaw that travels downward. The FV
        // contact lifts the middle of the lower lip without scaling the head.
        let tangent = (0.12 + 0.41 * r) * y.max(0.);
        let chin = h * (1. - 0.22 * m.bite);
        let shoulder = h * (1. + 0.19 * m.bite);
        let side = w * (0.83 + 0.17 * r - 0.12 * lift);
        path.move_to(0., 0.);
        path.cubic_to(w * 0.57, 0., w, right - tangent, w, right);
        path.cubic_to(
            side,
            right + 0.60 * (h - right),
            w * 0.56 + skew,
            shoulder,
            skew,
            chin,
        );
        path.cubic_to(
            -w * 0.56 + skew,
            shoulder,
            -side,
            left + 0.60 * (h - left),
            -w,
            left,
        );
        path.cubic_to(-w, left - tangent, -w * 0.57, 0., 0., 0.);
        path.close();
        let original = path.finish().unwrap();
        let edge = a.bend.path(&original);
        a.pix.fill_path(
            &edge,
            &paint(self.ink),
            FillRule::Winding,
            a.transform,
            None,
        );
        a.mask
            .fill_path(&edge, FillRule::Winding, true, a.transform);

        let tw = w * (0.93 - 0.18 * r - 0.14 * m.bite);
        let teeth = (h * m.upper).min(23.);
        if teeth > 1. {
            for (shade, color) in [(0., self.shadow), (teeth.min(6.) * 0.75, self.enamel)] {
                let mut p = PathBuilder::new();
                let corner = (0.7 * left).min(teeth * 0.4) - 2.;
                let other = (0.7 * right).min(teeth * 0.4) - 2.;
                p.move_to(-tw, corner);
                p.cubic_to(-tw * 0.5, shade * 1.35, tw * 0.5, shade * 1.35, tw, other);
                p.cubic_to(tw * 0.94, teeth + 0.12 * right, tw * 0.61, teeth, 0., teeth);
                p.cubic_to(
                    -tw * 0.61,
                    teeth,
                    -tw * 0.94,
                    teeth + 0.12 * left,
                    -tw,
                    corner,
                );
                p.close();
                a.inside(&p.finish().unwrap(), color);
            }
        }
        let lower = h * m.lower;
        if lower > 1. {
            let mut p = PathBuilder::new();
            let top = h - lower;
            p.move_to(-tw, 0.64 * top);
            p.cubic_to(
                -tw * 0.60,
                top * 1.12,
                tw * 0.6,
                top * 1.12,
                tw,
                0.64 * top - 8. * lift,
            );
            p.line_to(tw, h + 8.);
            p.line_to(-tw, h + 8.);
            p.close();
            a.inside(&p.finish().unwrap(), self.enamel);
        }
        if m.tongue * h > 1. {
            let width = w * (0.74 - 0.41 * m.tip);
            let peak = h * (1. - m.tongue - 0.07 * lift * m.mid) * (1. - 0.85 * m.tip);
            let base = h + 0.1 * h;
            let cap = width * (0.5 + 0.31 * m.tip);
            let shoulder = base - (base - peak) * (0.6 - 0.46 * m.tip);
            let lean = lift * (1. - m.tip);
            let bias = 0.07 * width * (1. - m.tip) + lean * 0.52 * w;
            let cap_right = cap + 0.38 * w * lean;
            let cap_left = -cap + 0.45 * w * lean;
            let slope = lean * h * 0.15;
            for (dy, color) in [
                (0., self.tongue),
                ((h - peak).min(25.) * 0.21, self.highlight),
            ] {
                let mut p = PathBuilder::new();
                p.move_to(-width + lean * w * 0.44, base);
                p.cubic_to(cap_left, shoulder, cap_left, peak + slope, bias, peak);
                p.cubic_to(
                    cap_right,
                    peak - slope * 0.5,
                    cap_right,
                    shoulder,
                    width + lean * 0.38 * w,
                    base,
                );
                if dy > 0. {
                    p.cubic_to(
                        cap_right,
                        shoulder + dy,
                        cap_right,
                        peak - slope * 0.5 + dy,
                        bias,
                        peak + dy,
                    );
                    p.cubic_to(
                        cap_left,
                        peak + slope + dy,
                        cap_left,
                        shoulder + dy,
                        -width + lean * w * 0.44,
                        base,
                    );
                }
                p.close();
                a.inside(&p.finish().unwrap(), color);
            }
        }
        a.line(&edge, self.outline, self.ink);
    }
}

#[test]
fn preview_crop_matches_export_geometry_for_all_landmarks() {
    for style in [Style::Toon, Style::Comic, Style::MouthPark, Style::Cutout] {
        for pose in crate::studio::project::POSES {
            let mouth = Mouth::landmark(pose);
            let preview = super::motion_preview(style, mouth, 0);
            let export = super::procedural_on(
                style,
                mouth,
                super::canvas(960, 540, None),
                Default::default(),
                false,
                0,
            );
            let x = (960 - preview.width() as usize) / 2;
            let y = 270 - super::MOTION_ANCHOR_Y as usize;
            let mut total = 0usize;
            let mut peak = 0;
            let mut changed = 0;
            let mut visible = 0;
            for (i, p) in export.as_chunks::<4>().0.iter().enumerate() {
                let col = i % 960;
                let row = i / 960;
                let inside = (x..x + preview.width() as usize).contains(&col)
                    && (y..y + preview.height() as usize).contains(&row);
                if !inside {
                    assert_eq!(p[3], 0, "clipped {pose:?}");
                    continue;
                }
                let start = 4 * ((row - y) * preview.width() as usize + col - x);
                let q = &preview.data()[start..start + 4];
                if p[3] == 0 && q[3] == 0 {
                    continue;
                }
                visible += 1;
                for (a, b) in p.iter().zip(q) {
                    let err = a.abs_diff(*b);
                    total += err as usize;
                    peak = peak.max(err);
                    changed += usize::from(err > 4);
                }
            }
            // Translating the raster origin can shift antialias coverage by one
            // subpixel. Bound both the peak difference and its extent on the shape.
            assert!(
                peak <= 17 && total * 20 < visible && changed * 1000 < visible,
                "{style:?} {pose:?} pixels {visible} errors {total} max {peak} changed {changed}"
            );
            assert!(visible > 500);
        }
    }
}

#[test]
fn procedural_rest_is_horizontal_until_bent() {
    for style in [Style::Toon, Style::Comic, Style::Cutout, Style::MouthPark] {
        let rest = Mouth::landmark(crate::Pose::Rest);
        let sample = |bend| {
            let pix = super::motion_preview(style, rest, bend);
            let w = pix.width() as usize;
            [-90i32, 0, 90].map(|x| {
                let mut sum = 0.;
                let mut mass = 0.;
                let column = (w as i32 / 2 + x) as usize;
                for (y, row) in pix.pixels().chunks_exact(w).enumerate() {
                    let a = f32::from(row[column].alpha());
                    sum += a * (y as f32 + 0.5);
                    mass += a;
                }
                assert!(mass > 0.);
                sum / mass
            })
        };
        let flat = sample(0);
        assert!(
            flat.iter()
                .all(|v| (*v - super::MOTION_ANCHOR_Y).abs() < 0.1)
        );
        for bend in [-80, 80] {
            let [l, c, r] = sample(bend);
            assert!((c - (l + r) * 0.5) * f32::from(bend) > 0.);
        }
    }
}
