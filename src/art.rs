use crate::{Pose, placement::Placement};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

mod toon;

#[derive(
    serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Hash,
)]
pub enum Style {
    #[serde(alias = "Pop")]
    Toon,
    #[serde(alias = "Ink")]
    Comic,
    MouthPark,
    #[default]
    Cutout,
}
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
        Style::Toon => toon::draw(&mut art, pose, toon::Expression::Toon),
        Style::Comic => toon::draw(&mut art, pose, toon::Expression::Comic),
    }
    straight_pixels(art.pix, transparent)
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
    for s in [Style::Cutout, Style::MouthPark, Style::Comic, Style::Toon] {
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
