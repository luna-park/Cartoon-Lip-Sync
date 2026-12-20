//! Procedural Toon artwork. All dimensions below are in the same 480 x 270
//! design space as the editor. The upper lip stays anchored at the origin.
use super::{Art, FillRule, PathBuilder, paint};
use crate::motion::Mouth;

pub(super) struct Design {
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

pub(super) const TOON: Design = Design {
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

impl Design {
    pub(super) fn draw(&self, a: &mut Art, m: Mouth) {
        let r = m.round;
        let h = self.depth * m.open;
        let w = self.half_width * (0.74 + 0.38 * m.spread) * (1. - 0.65 * r.powf(1.35));
        let smile = self.smile * (0.65 + m.spread) * (1. - r) * (1. - m.press);
        let y = 0.51 * r * h - smile;
        let mut path = PathBuilder::new();
        if h < 3. {
            path.move_to(-w, y);
            path.cubic_to(
                -0.45 * w,
                1. - 4. * m.press,
                0.44 * w,
                1. + 3. * m.press,
                w,
                y - 0.8,
            );
            let original = path.finish().unwrap();
            let edge = a.bend.path(&original);
            a.line(&edge, self.outline + 3. * m.press, self.ink);
            return;
        }

        // Two curved lip corners and a jaw that travels downward. The FV
        // contact lifts the middle of the lower lip without scaling the head.
        let tangent = (0.12 + 0.41 * r) * y.max(0.);
        let chin = h * (1. - 0.22 * m.bite);
        let shoulder = h * (1. + 0.19 * m.bite);
        let side = w * (0.83 + 0.17 * r);
        path.move_to(0., 0.);
        path.cubic_to(w * 0.57, 0., w, y - tangent, w, y);
        path.cubic_to(side, y + 0.60 * (h - y), w * 0.56, shoulder, 0., chin);
        path.cubic_to(-w * 0.56, shoulder, -side, y + 0.60 * (h - y), -w, y);
        path.cubic_to(-w, y - tangent, -w * 0.57, 0., 0., 0.);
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
                let corner = (0.7 * y).min(teeth * 0.4) - 2.;
                p.move_to(-tw, corner);
                p.cubic_to(-tw * 0.5, shade * 1.35, tw * 0.5, shade * 1.35, tw, corner);
                p.cubic_to(tw * 0.94, teeth + 0.12 * y, tw * 0.61, teeth, 0., teeth);
                p.cubic_to(-tw * 0.61, teeth, -tw * 0.94, teeth + 0.12 * y, -tw, corner);
                p.close();
                a.inside(&p.finish().unwrap(), color);
            }
        }
        let lower = h * m.lower;
        if lower > 1. {
            let mut p = PathBuilder::new();
            let top = h - lower;
            p.move_to(-tw, 0.64 * top);
            p.cubic_to(-tw * 0.60, top * 1.12, tw * 0.6, top * 1.12, tw, 0.64 * top);
            p.line_to(tw, h + 8.);
            p.line_to(-tw, h + 8.);
            p.close();
            a.inside(&p.finish().unwrap(), self.enamel);
        }
        if m.tongue * h > 1. {
            let width = w * (0.74 - 0.41 * m.tip);
            let peak = h * (1. - m.tongue) * (1. - 0.85 * m.tip);
            let base = h + 0.1 * h;
            let cap = width * (0.5 + 0.31 * m.tip);
            let shoulder = base - (base - peak) * (0.6 - 0.46 * m.tip);
            let bias = 0.07 * width * (1. - m.tip);
            for (dy, color) in [
                (0., self.tongue),
                ((h - peak).min(25.) * 0.21, self.highlight),
            ] {
                let mut p = PathBuilder::new();
                p.move_to(-width, base);
                p.cubic_to(-cap, shoulder, -cap, peak, bias, peak);
                p.cubic_to(cap, peak, cap, shoulder, width, base);
                if dy > 0. {
                    p.cubic_to(cap, shoulder + dy, cap, peak + dy, bias, peak + dy);
                    p.cubic_to(-cap, peak + dy, -cap, shoulder + dy, -width, base);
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
    for pose in crate::studio::project::POSES {
        let mouth = Mouth::landmark(pose);
        let preview = super::motion_preview(mouth, 0);
        let export = super::procedural_on(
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
            "{pose:?} pixels {visible} errors {total} max {peak} changed {changed}"
        );
        assert!(visible > 500);
    }
}
