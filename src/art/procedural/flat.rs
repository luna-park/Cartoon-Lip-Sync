//! Cutout and MouthPark share a centred jaw, but have different silhouettes,
//! teeth and tongue shapes. All paths use the same local coordinates and bend.
use super::{Art, FillRule, Mouth, PathBuilder, paint};
use tiny_skia::{Path, Transform};

type Color = [u8; 3];

struct Layers<'a> {
    art: &'a mut Art,
    size: Transform,
}
impl<'a> Layers<'a> {
    fn new(art: &'a mut Art, w: f32, h: f32, outline: PathBuilder, ink: Color) -> Self {
        let mut layers = Self {
            art,
            size: Transform::from_scale(w, h),
        };
        let edge = layers.path(outline);
        let edge = layers.art.bend.path(&edge);
        let a = &mut layers.art;
        a.pix
            .fill_path(&edge, &paint(ink), FillRule::Winding, a.transform, None);
        a.mask
            .fill_path(&edge, FillRule::Winding, true, a.transform);
        layers
    }
    fn path(&self, mut path: PathBuilder) -> Path {
        path.close();
        path.finish().unwrap().transform(self.size).unwrap()
    }
    fn fill(&mut self, path: PathBuilder, color: Color) {
        let path = self.path(path);
        self.art.inside(&path, color);
    }
    fn polygon(&mut self, pts: &[(f32, f32)], color: Color) {
        let mut p = PathBuilder::new();
        p.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            p.line_to(x, y);
        }
        self.fill(p, color);
    }
}

pub(super) fn park(a: &mut Art, m: Mouth) {
    let ink = [21, 19, 30];
    let ivory = [255, 251, 238];
    let pink = [246, 80, 107];
    let r = m.round;
    let w = (86. + 36. * m.spread) * (1. - 0.58 * r.powf(1.3));
    let h = 71. * m.open + 7. * m.grin + 10. * m.clench;
    if h < 2. {
        super::closed(a, 95. - 6. * m.press, 11. + 3. * m.press, ink);
        return;
    }
    let y = -0.16 * (1. - r);
    let mut p = PathBuilder::new();
    p.move_to(-1., y);
    p.cubic_to(-1., -1.18, 0.87, -1.34, 1., y);
    p.cubic_to(1.06, 0.37, 0.42, 1.04, 0., 1.02);
    p.cubic_to(-0.49, 1., -1.01, 0.47, -1., y);
    let mut layers = Layers::new(a, w, h, p, ink);

    // One warm ivory panel with a single notch. The lower row and seams
    // develop continuously as the articulation tightens.
    let top =
        (m.upper * 2.7 + 0.12 * m.ah - 0.8 * m.mid - 0.5 * m.soft - 0.55 * m.trill - 0.62 * m.tip)
            .clamp(0., 1.15);
    if top > 0.04 {
        let bottom = -0.76 + 0.69 * top + 0.17 * m.grin - 0.14 * m.clench;
        let width = (top * 2.).min(1.);
        let corner = -0.74 + 0.26 * width + 0.33 * m.clench;
        let mut t = PathBuilder::new();
        t.move_to(-0.80 * width, corner);
        t.cubic_to(
            -0.49 * width,
            -0.87,
            0.48 * width,
            -0.90,
            0.8 * width,
            corner,
        );
        t.quad_to(0.65 * width, bottom, 0.19 * width, bottom);
        t.line_to(0.12 * width, bottom - 0.16 * (1. - m.clench) * width);
        t.line_to(0.08 * width, bottom);
        t.quad_to(-0.59 * width, bottom + 0.06, -0.8 * width, corner);
        layers.fill(t, ivory);
    }
    if m.clench > 0.04 {
        let mut t = PathBuilder::new();
        let lower = 0.65 - 0.52 * m.clench;
        t.move_to(-0.83, lower);
        t.quad_to(0., lower - 0.09, 0.83, lower);
        t.cubic_to(0.59, 0.9, -0.59, 0.99, -0.83, lower);
        layers.fill(t, ivory);
        for x in [-0.46, 0., 0.46] {
            let d = 0.026 * m.clench;
            layers.polygon(
                &[
                    (x - d, -0.9),
                    (x + d, -0.9),
                    (x + d + 0.02, 0.8),
                    (x - d + 0.02, 0.8),
                ],
                ink,
            );
        }
    }
    let lift = 2. * m.tongue + 0.83 * m.tip - 0.48 * m.mid;
    if lift > 0.08 {
        let top = 0.93 - lift;
        let notch = 0.12 * m.ah;
        let side = 0.18 * m.trill;
        let width = (lift * 1.6).min(1.);
        let mut tongue = PathBuilder::new();
        tongue.move_to(-0.58 * width + side, 0.71);
        tongue.cubic_to(
            -0.27 * width + side,
            0.71 - 0.26 * width,
            -0.41 * width + side,
            top - 0.06,
            side,
            top + notch,
        );
        tongue.cubic_to(
            0.46 * width + side,
            top - 0.06,
            0.25 * width + side,
            0.71 - 0.30 * width,
            0.57 * width + side,
            0.65,
        );
        tongue.quad_to(side, 1.06, -0.58 * width + side, 0.71);
        layers.fill(tongue, pink);
    }
}

pub(super) fn cutout(a: &mut Art, m: Mouth) {
    let ink = [37, 36, 37];
    let white = [255, 254, 250];
    let red = [244, 26, 38];
    let r = m.round;
    let w = (98. + 10. * m.spread) * (1. - 0.58 * r * r);
    let h = 77. * m.open + 10. * m.clench;
    if h < 2. {
        super::closed(a, 100. - 16. * m.press, 7.5 + 2. * m.press, ink);
        return;
    }
    // A broad flat top and a right-heavy jaw. The corners round off for vowels.
    let skew = (m.ah + 0.62 * m.mid + 0.28 * m.trill) * (1. - r);
    let g = m.grin;
    let left = -0.31 * (1. - r) - 0.58 * g;
    let right = -0.2 * (1. - r) - 0.70 * g;
    let mut p = PathBuilder::new();
    p.move_to(-1., left);
    p.quad_to(-0.82, -0.88 + 0.20 * g, -0.5, -0.96 + 0.66 * g);
    p.cubic_to(
        -0.2,
        -1.06 + 1.04 * g,
        0.43,
        -1.05 + 1.04 * g,
        0.76,
        -0.76 + 0.24 * skew + 0.29 * g,
    );
    p.quad_to(1., -0.5 - 0.36 * g, 1., right);
    p.quad_to(
        0.97,
        0.31 - 1.10 * g,
        0.9 - 0.31 * skew - 0.22 * r - 0.21 * g,
        0.72 + 0.28 * skew - 0.65 * g,
    );
    p.quad_to(
        0.33,
        0.96 + 0.22 * r - 0.09 * skew,
        -0.10,
        0.90 - 0.29 * skew - 0.28 * m.bite + 0.14 * r,
    );
    p.quad_to(
        -0.55,
        0.98 - 0.66 * skew - 0.16 * g,
        -0.85 + 0.24 * skew + 0.16 * r + 0.16 * g,
        0.64 - 0.41 * skew - 0.59 * g,
    );
    p.quad_to(-0.98, 0.41 - 0.64 * skew - 1.12 * g, -1., left);
    let mut layers = Layers::new(a, w, h, p, ink);

    let size = (m.upper * 2.15 + 0.23 * m.grin - 0.42 * m.soft).clamp(0., 1.17);
    if size > 0.05 {
        // Slightly irregular panels, with a different bite on either side.
        let top = |x: f32| -0.74 + 0.35 * x * x + 0.15 * x * skew + g * (0.78 - 1.00 * x * x);
        for (l, r, drop) in [
            (-0.84, -0.48, 0.80),
            (-0.43, -0.06, 1.),
            (0., 0.42, 0.92),
            (0.48, 0.83, 0.72),
        ] {
            let depth = size * drop * (1. - 0.37 * g - 0.14 * m.clench);
            let slant = 0.045 * skew;
            let inset = 0.17 * skew + 0.14 * g;
            let (l, r) = (l * (1. - inset), r * (1. - inset));
            layers.polygon(
                &[
                    (l, top(l)),
                    (r, top(r)),
                    (r + slant, top(r) + depth * 0.83),
                    (l + slant, top(l) + depth * 0.73),
                ],
                white,
            );
        }
    }
    if m.clench > 0.05 {
        for (l, r) in [(-0.86, -0.49), (-0.43, -0.07), (0., 0.43), (0.49, 0.85)] {
            let top = 0.61 - 0.47 * m.clench;
            layers.polygon(
                &[
                    (l, top + 0.17 * l * l),
                    (r, top + 0.17 * r * r),
                    (r - 0.03, 0.68),
                    (l - 0.03, 0.61),
                ],
                white,
            );
        }
    }
    let rise = m.tip + 0.69 * m.trill;
    if rise > 0.06 {
        let mut tongue = PathBuilder::new();
        tongue.move_to(0.03, 0.78);
        tongue.cubic_to(0.09, 0.78 - rise, 0.56, 0.65 - rise, 0.63, 0.73);
        tongue.line_to(0.13, 0.78);
        layers.fill(tongue, red);
    }
}
