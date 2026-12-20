//! Cutout uses the same refined speech cues as MouthPark, with its own artwork.
use crate::Pose;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

const INK: [u8; 3] = [37, 36, 37];
const WHITE: [u8; 3] = [255, 254, 250];
const RED: [u8; 3] = [244, 26, 38];

struct Canvas<'a> {
    pix: &'a mut Pixmap,
    transform: Transform,
    bend: crate::art::bend::Bend,
}
impl Canvas<'_> {
    fn fill(&mut self, mut path: PathBuilder, [r, g, b]: [u8; 3]) {
        path.close();
        let mut brush = Paint::default();
        brush.set_color_rgba8(r, g, b, 255);
        self.pix.fill_path(
            &self.bend.path(&path.finish().unwrap()),
            &brush,
            FillRule::Winding,
            self.transform,
            None,
        );
    }
    fn teeth(&mut self, panels: &[[i16; 8]]) {
        for panel in panels {
            let [ax, ay, bx, by, cx, cy, dx, dy] = panel.map(f32::from);
            let mut p = PathBuilder::new();
            p.move_to(ax, ay);
            p.line_to(bx, by);
            p.line_to(cx, cy);
            p.line_to(dx, dy);
            self.fill(p, WHITE);
        }
    }
    fn closed(&mut self, rest: bool) {
        let mut p = PathBuilder::new();
        if rest {
            p.move_to(-61., -5.);
            p.cubic_to(-12., 6., 14., 17., 63., -3.);
        } else {
            p.move_to(-51., 1.);
            p.quad_to(-28., -3., -4., 0.);
            p.line_to(49., -1.);
        }
        let mut brush = Paint::default();
        brush.set_color_rgba8(INK[0], INK[1], INK[2], 255);
        self.pix.stroke_path(
            &self.bend.path(&p.finish().unwrap()),
            &brush,
            &Stroke {
                width: if rest { 4.5 } else { 6. },
                line_cap: LineCap::Round,
                ..Default::default()
            },
            self.transform,
            None,
        );
    }
}

// Coordinates are anchored at the lip centre, in a 160-unit high field.
pub fn paint(target: &mut Pixmap, pose: Pose, transform: Transform, bend: i8) {
    let transform = transform.pre_scale(1.65, 1.65);
    let mut c = Canvas {
        pix: target,
        bend: crate::art::bend::Bend::new(bend),
        transform,
    };
    let mut p = PathBuilder::new();
    match pose {
        Pose::Rest | Pose::Closed => c.closed(pose == Pose::Rest),
        Pose::Other => {
            p.move_to(-61., 5.);
            p.quad_to(-51., -13., 7., -13.);
            p.quad_to(42., -14., 60., 4.);
            p.line_to(45., 10.);
            p.line_to(-52., 12.);
            c.fill(p, INK);
        }
        Pose::Medium => {
            p.move_to(-59., -9.);
            p.line_to(-35., -24.);
            p.quad_to(12., -25., 60., -18.);
            p.quad_to(54., 5., 38., 27.);
            p.line_to(-13., 22.);
            p.quad_to(-37., 11., -59., -9.);
            c.fill(p, INK);
            c.teeth(&[
                [-37, -12, -29, -17, -15, -16, -16, -7],
                [-11, -16, 4, -17, 13, -13, 9, -7],
                [17, -12, 38, -15, 47, -10, 38, -5],
            ]);
        }
        Pose::Open => {
            p.move_to(-65., -25.);
            p.quad_to(-46., -51., -6., -47.);
            p.quad_to(37., -44., 65., -21.);
            p.line_to(38., 50.);
            p.quad_to(-29., 44., -65., -25.);
            c.fill(p, INK);
            c.teeth(&[
                [-39, -31, -29, -39, -17, -36, -18, -20],
                [-12, -35, 7, -34, 11, -18, -11, -20],
                [14, -32, 45, -26, 49, -13, 17, -16],
            ]);
        }
        Pose::E => {
            p.move_to(-65., -16.);
            p.quad_to(-8., 1., 16., 1.);
            p.quad_to(32., 2., 65., -12.);
            p.quad_to(28., 21., -9., 16.);
            p.quad_to(-47., 12., -65., -16.);
            c.fill(p, INK);
            c.teeth(&[
                [-55, -9, -37, -4, -41, 3, -47, -1],
                [-33, -3, -12, 2, -14, 11, -38, 5],
                [-8, 2, 16, 5, 14, 12, -10, 11],
                [20, 5, 43, 0, 33, 7, 18, 11],
            ]);
        }
        Pose::Clenched => {
            p.move_to(-62., -6.);
            p.quad_to(-57., -25., -14., -22.);
            p.quad_to(45., -21., 63., 19.);
            p.line_to(52., 22.);
            p.quad_to(-6., 5., -60., 11.);
            c.fill(p, INK);
            c.teeth(&[
                [-54, -6, -45, -13, -32, -14, -34, -6],
                [-29, -15, -10, -17, -9, -7, -30, -7],
                [-6, -17, 13, -14, 14, -3, -6, -6],
                [17, -13, 33, -7, 34, 2, 18, -2],
                [37, -5, 50, 5, 51, 10, 38, 4],
                [-56, -2, -34, -2, -37, 5, -56, 6],
                [-30, -2, -10, -2, -11, 5, -31, 5],
                [-6, -1, 14, 1, 16, 8, -7, 5],
                [19, 3, 35, 7, 37, 12, 20, 9],
                [40, 9, 51, 13, 55, 17, 40, 13],
            ]);
        }
        Pose::Teeth => {
            p.move_to(-59., 8.);
            p.quad_to(-62., -24., 26., -14.);
            p.quad_to(65., -13., 55., 13.);
            p.line_to(36., 16.);
            p.quad_to(16., 5., 1., 16.);
            p.quad_to(-7., 6., -21., 13.);
            p.line_to(-33., 10.);
            c.fill(p, INK);
            c.teeth(&[
                [-54, 4, -47, -4, -32, -8, -32, 6],
                [-29, -8, -11, -11, -10, 7, -29, 6],
                [-7, -11, 13, -10, 12, 6, -6, 9],
                [17, -10, 33, -9, 32, 8, 16, 6],
                [37, -8, 51, -6, 51, 9, 36, 11],
            ]);
        }
        Pose::O => {
            p.move_to(-43., -25.);
            p.line_to(-24., -46.);
            p.quad_to(-5., -65., 12., -54.);
            p.cubic_to(44., -39., 50., -7., 41., 24.);
            p.cubic_to(31., 63., -24., 68., -39., 32.);
            p.quad_to(-50., 7., -43., -25.);
            c.fill(p, INK);
        }
        Pose::U | Pose::Pucker => {
            p.move_to(-26., -3.);
            p.cubic_to(-25., -40., 14., -43., 25., -10.);
            p.cubic_to(36., 26., -9., 53., -24., 13.);
            c.fill(p, INK);
        }
        Pose::Uh => {
            p.move_to(-52., -11.);
            p.quad_to(25., -39., 52., -4.);
            p.line_to(47., 15.);
            p.line_to(35., 21.);
            p.cubic_to(14., 8., -23., 27., -46., 10.);
            c.fill(p, INK);
        }
        Pose::L => {
            p.move_to(-60., -14.);
            p.quad_to(-33., -37., 28., -34.);
            p.quad_to(59., -30., 62., -6.);
            p.line_to(59., 32.);
            p.quad_to(35., 37., -32., 27.);
            p.line_to(-53., 30.);
            p.quad_to(-66., 11., -60., -14.);
            c.fill(p, INK);
            c.teeth(&[
                [-52, -11, -42, -17, -36, -6, -45, 1],
                [-35, -19, -13, -24, -10, -11, -29, -6],
                [-8, -24, 14, -26, 13, -12, -5, -9],
                [18, -25, 42, -30, 48, -15, 20, -13],
            ]);
            let mut t = PathBuilder::new();
            t.move_to(8., 27.);
            t.cubic_to(9., -3., 39., -11., 41., 27.);
            c.fill(t, RED);
        }
        Pose::Hush => {
            p.move_to(-43., -12.);
            p.quad_to(-10., -35., 37., -12.);
            p.quad_to(47., -1., 31., 16.);
            p.quad_to(-6., 27., -40., 11.);
            c.fill(p, INK);
            c.teeth(&[
                [-33, -9, -18, -14, -17, -6, -29, -4],
                [-14, -15, 4, -16, 4, -7, -13, -6],
                [8, -15, 27, -11, 26, -4, 8, -7],
            ]);
        }
        Pose::Rr => {
            p.move_to(-49., -16.);
            p.quad_to(4., -38., 39., -11.);
            p.quad_to(55., 6., 44., 29.);
            p.cubic_to(33., 30., 17., 8., -23., 13.);
            p.quad_to(-59., 20., -49., -16.);
            c.fill(p, INK);
            c.teeth(&[
                [-37, -12, -25, -17, -26, -7, -39, -6],
                [-22, -17, -7, -19, -6, -6, -23, -7],
                [-3, -18, 11, -16, 14, -5, -3, -6],
                [15, -15, 30, -10, 32, -3, 19, -5],
            ]);
            let mut t = PathBuilder::new();
            t.move_to(3., -1.);
            t.line_to(25., 1.);
            t.cubic_to(24., 21., 5., 18., 3., -1.);
            c.fill(t, RED);
        }
    }
}
#[test]
fn cutout_has_fourteen_shapes_with_clear_margins() {
    use crate::art::{Style, draw};
    let mut unique = std::collections::HashSet::new();
    for pose in crate::SHAPES.into_iter().chain([
        Pose::Uh,
        Pose::Rr,
        Pose::Hush,
        Pose::Medium,
        Pose::Clenched,
    ]) {
        let data = draw(pose, Style::Cutout, 320, 180, None);
        let pixels = data.as_chunks::<4>().0;
        assert!(
            pixels.iter().enumerate().all(|(i, p)| p[3] == 0
                || (i % 320 > 0 && i % 320 < 319 && i / 320 > 0 && i / 320 < 179))
        );
        assert!(pixels.iter().any(|p| p[3] == 255));
        let red = pixels
            .iter()
            .any(|p| p[3] == 255 && p[0] > 220 && p[1] < 60);
        assert_eq!(red, matches!(pose, Pose::Rr | Pose::L));
        if matches!(pose, Pose::Closed | Pose::Rest | Pose::Other) {
            assert!(pixels.iter().all(|p| p[3] < 128 || p[0] < 60));
        }
        assert!(unique.insert(data));
    }
    assert_eq!(unique.len(), 14);
}
