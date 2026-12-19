use crate::{Pose, placement::Placement};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

#[derive(
    serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Hash,
)]
pub enum Style {
    Pop,
    Ink,
    MouthPark,
    #[default]
    Cutout,
}
impl Style {
    pub fn uses_refined_poses(self) -> bool {
        matches!(self, Self::MouthPark | Self::Cutout)
    }
}

const DARK: [u8; 3] = [35, 21, 36];
fn paint([r, g, b]: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, 255);
    p
}

struct Art {
    pix: Pixmap,
    transform: Transform,
    mask: Mask,
}
impl Art {
    fn line(&mut self, path: &Path, width: f32, color: [u8; 3]) {
        self.pix.stroke_path(
            path,
            &paint(color),
            &Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            },
            self.transform,
            None,
        );
    }
    fn inside(&mut self, path: &Path, color: [u8; 3]) {
        self.pix.fill_path(
            path,
            &paint(color),
            FillRule::Winding,
            self.transform,
            Some(&self.mask),
        );
    }
}

// Design in a fixed 480 x 270 field. All poses share a lip centre.
pub fn draw(pose: Pose, style: Style, w: u32, h: u32, bg: Option<[u8; 3]>) -> Vec<u8> {
    draw_placed(pose, style, w, h, bg, Placement::default())
}

pub fn draw_placed(
    pose: Pose,
    style: Style,
    w: u32,
    h: u32,
    bg: Option<[u8; 3]>,
    placement: Placement,
) -> Vec<u8> {
    draw_on(Some(pose), style, canvas(w, h, bg), placement, bg.is_none())
}

pub fn canvas(w: u32, h: u32, bg: Option<[u8; 3]>) -> Pixmap {
    let mut pix = Pixmap::new(w, h).unwrap();
    if let Some([r, g, b]) = bg {
        pix.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
    }
    pix
}

pub fn draw_on(
    pose: Option<Pose>,
    style: Style,
    pix: Pixmap,
    placement: Placement,
    transparent: bool,
) -> Vec<u8> {
    let Some(pose) = pose else {
        return straight_pixels(pix, transparent);
    };
    let (w, h) = (pix.width(), pix.height());
    let transform = placement.transform(w as f32, h as f32);
    let mut art = Art {
        pix,
        mask: Mask::new(w, h).unwrap(),
        transform,
    };
    match style {
        Style::MouthPark => crate::mouthpark::paint(&mut art.pix, pose, transform),
        Style::Cutout => crate::cutout::paint(&mut art.pix, pose, transform),
        Style::Pop | Style::Ink => draw_vector(&mut art, pose, style),
    }
    straight_pixels(art.pix, transparent)
}
fn draw_vector(art: &mut Art, pose: Pose, style: Style) {
    let pop = style == Style::Pop;
    let ink = if pop { 8. } else { 5. };
    let mut b = PathBuilder::new();
    if matches!(pose, Pose::Rest | Pose::Closed) {
        if pose == Pose::Rest {
            b.move_to(-78., -10.);
            b.cubic_to(-43., 20., 37., 23., 78., -14.);
        } else {
            b.move_to(-85., 2.);
            b.cubic_to(-35., -7., 32., 10., 85., -1.);
        }
        let line = b.finish().unwrap();
        if pop {
            art.line(&line, ink + 11., [191, 65, 68]);
        }
        art.line(&line, ink, DARK);
    } else {
        let (width, height, smile) = match pose {
            Pose::Other => (106., 20., 12.),
            Pose::E => (124., 36., 25.),
            Pose::Open => (108., 76., 16.),
            Pose::Teeth => (88., 25., 4.),
            Pose::O => (58., 72., 0.),
            Pose::U => (37., 46., 0.),
            Pose::Pucker => (27., 26., 0.),
            Pose::L => (96., 51., 15.),
            _ => unreachable!(),
        };
        let round = matches!(pose, Pose::O | Pose::U | Pose::Pucker);
        let edge = if round { 0. } else { -smile };
        let slope = if round { 1. } else { 0.72 };
        b.move_to(-width, edge);
        b.cubic_to(
            -width * slope,
            -height * 1.35,
            width * slope,
            -height * 1.35,
            width,
            edge,
        );
        b.cubic_to(
            width * slope,
            height * 1.35,
            -width * slope,
            height * 1.35,
            -width,
            edge,
        );
        b.close();
        let outline = b.finish().unwrap();
        if pop {
            art.line(&outline, 32., DARK);
            art.line(&outline, 23., [246, 85, 84]);
        }
        art.mask
            .fill_path(&outline, FillRule::Winding, true, art.transform);
        art.pix.fill_path(
            &outline,
            &paint(if pop { [65, 19, 43] } else { DARK }),
            FillRule::Winding,
            art.transform,
            None,
        );
        if !round {
            let y = if pose == Pose::Teeth {
                12.
            } else if pose == Pose::Other {
                2.
            } else {
                -height * 0.43
            };
            let mut teeth = PathBuilder::new();
            teeth.move_to(-width, -120.);
            teeth.line_to(width, -120.);
            teeth.line_to(width, y - 14.);
            teeth.quad_to(width * 0.6, y + 2., 12., y);
            teeth.line_to(6., y - 7.);
            teeth.line_to(3., y);
            teeth.quad_to(-width * 0.6, y + 3., -width, y - 14.);
            teeth.close();
            art.inside(&teeth.finish().unwrap(), [255, 250, 231]);
        }
        if !matches!(pose, Pose::Teeth | Pose::Other | Pose::Pucker) {
            let top = if pose == Pose::L {
                -height * 0.62
            } else {
                height * 0.38
            };
            let mut tongue = PathBuilder::new();
            tongue.move_to(-width * 0.84, height + 10.);
            tongue.quad_to(-width * 0.63, top - height * 0.25, 4., top + 3.);
            tongue.quad_to(
                width * 0.61,
                top - height * 0.25,
                width * 0.79,
                height + 10.,
            );
            tongue.close();
            art.inside(&tongue.finish().unwrap(), [255, 105, 130]);
            let mut crease = PathBuilder::new();
            crease.move_to(-4., top + 2.);
            crease.line_to(2., top + height * 0.30);
            crease.line_to(9., top + 2.);
            crease.close();
            art.inside(&crease.finish().unwrap(), [180, 47, 83]);
        }
        art.line(&outline, ink, DARK);
    }
}

fn straight_pixels(mut pix: Pixmap, transparent: bool) -> Vec<u8> {
    if transparent {
        // tiny-skia stores premultiplied pixels. FFmpeg and egui expect straight RGBA.
        for px in pix.data_mut().as_chunks_mut::<4>().0 {
            let a = px[3] as u16;
            if a > 0 && a < 255 {
                for c in &mut px[..3] {
                    *c = (*c as u16 * 255 / a) as u8;
                }
            }
        }
    }
    pix.take()
}

#[test]
fn artwork_has_transparent_edges_and_distinct_poses() {
    for style in [Style::Pop, Style::Ink] {
        let mut images = std::collections::HashSet::new();
        for p in crate::SHAPES {
            let data = draw(p, style, 320, 180, None);
            assert_eq!(data[3], 0);
            assert_eq!(
                data[(90 * 320 + 160) * 4 + 3],
                if p == Pose::Rest { 0 } else { 255 }
            );
            assert!(images.insert(data));
        }
    }
}

#[test]
fn placement_rotates_and_scales_all_styles_without_background() {
    fn bounds(frame: &[u8]) -> [i32; 4] {
        let mut b = [480, 270, 0, 0];
        for (i, p) in frame.as_chunks::<4>().0.iter().enumerate() {
            if p[3] < 128 {
                continue;
            }
            let (x, y) = (i as i32 % 480, i as i32 / 480);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        assert!(b[2] > b[0] && b[3] > b[1]);
        b
    }
    for s in [Style::Cutout, Style::MouthPark, Style::Ink, Style::Pop] {
        let [l, t, r, b] = bounds(&draw(Pose::Open, s, 480, 270, None));
        let p = Placement {
            x: 25.,
            y: 50.,
            scale: 50.,
            angle: 90.,
        };
        let moved = draw_placed(Pose::Open, s, 480, 270, None, p);
        let got = bounds(&moved);
        let expected = [
            120 - (b - 135) / 2,
            135 + (l - 240) / 2,
            120 - (t - 135) / 2,
            135 + (r - 240) / 2,
        ];
        for (a, e) in got.into_iter().zip(expected) {
            assert!((a - e).abs() <= 2, "{got:?} expected {expected:?}");
        }
        let cropped = draw_placed(
            Pose::Open,
            s,
            480,
            270,
            None,
            Placement {
                x: 0.,
                y: 50.,
                scale: 120.,
                angle: 30.,
            },
        );
        assert_eq!(bounds(&cropped)[0], 0);
    }
}
