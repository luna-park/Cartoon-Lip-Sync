//! Paired eyes and eyebrows. The origin is midway between the two eye centres.
use crate::placement::Placement;
use serde::{Deserialize, Serialize};
use tiny_skia::{FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Expression {
    Friendly,
    Curious,
    Suspicious,
    Angry,
    Surprised,
    Worried,
    Happy,
    Hearts,
    Anxious,
    Unimpressed,
    Puzzled,
    Sideways,
}
impl Expression {
    pub const ALL: [Self; 12] = [
        Self::Friendly,
        Self::Curious,
        Self::Suspicious,
        Self::Angry,
        Self::Surprised,
        Self::Worried,
        Self::Happy,
        Self::Hearts,
        Self::Anxious,
        Self::Unimpressed,
        Self::Puzzled,
        Self::Sideways,
    ];
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Eyes {
    pub expression: Expression,
    /// Centre-to-centre distance as a percentage of the original pair.
    #[serde(default = "default_spacing")]
    pub spacing: u8,
    pub placement: Placement,
    pub visible: bool,
}
/// A timed override inherits visibility from the layer, but owns its transform.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct EyePose {
    pub expression: Expression,
    pub spacing: u8,
    pub placement: Placement,
}

impl From<Eyes> for EyePose {
    fn from(eyes: Eyes) -> Self {
        Self {
            expression: eyes.expression,
            spacing: eyes.spacing,
            placement: eyes.placement,
        }
    }
}
pub const MIN_SPACING: u8 = 65;
pub const MAX_SPACING: u8 = 160;
pub const DEFAULT_SPACING: u8 = 100;
const fn default_spacing() -> u8 {
    DEFAULT_SPACING
}

pub fn half_distance(spacing: u8) -> f32 {
    65. * f32::from(spacing) / f32::from(DEFAULT_SPACING)
}

impl Default for Eyes {
    fn default() -> Self {
        Self {
            expression: Expression::Friendly,
            spacing: DEFAULT_SPACING,
            placement: Placement {
                y: 17.,
                scale: 85.,
                ..Default::default()
            },
            visible: true,
        }
    }
}

pub const WIDTH: u32 = 280;
pub const HEIGHT: u32 = 108;

type Rgb = [u8; 3];
const INK: Rgb = [48, 47, 51];
const WHITE: Rgb = [255, 255, 255];

fn paint([r, g, b]: Rgb) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, 255);
    p
}

fn shape(x: f32, y: f32, segments: &[[f32; 6]]) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(x, y);
    for &[a, b, c, d, e, f] in segments {
        path.cubic_to(a, b, c, d, e, f);
    }
    path.close();
    path.finish().unwrap()
}

fn disk(x: f32, y: f32, r: f32) -> Path {
    PathBuilder::from_circle(x, y, r).unwrap()
}

impl Expression {
    pub fn draw(self, target: &mut Pixmap, t: Transform, spacing: u8) {
        // Draw both eyes in local coordinates, positive X pointing towards the nose.
        for side in [-1., 1.] {
            let tx = t
                .pre_translate(half_distance(spacing) * side, 0.)
                .pre_scale(-side, 1.);
            self.eye(target, tx, side > 0., half_distance(spacing));
        }
    }

    fn eye(self, target: &mut Pixmap, tx: Transform, right: bool, distance: f32) {
        use Expression::*;
        let brow = match self {
            Anxious => shape(
                -34.,
                -12.,
                &[
                    [-43., -38., 12., -35., 25., -52.],
                    [40., -21., -23., -33., -34., -12.],
                ],
            ),
            Unimpressed if !right => shape(
                -46.,
                -4.,
                &[
                    [-31., -37., 25., -15., 40., -29.],
                    [45., 4., -25., -26., -46., -4.],
                ],
            ),
            Unimpressed => shape(
                -44.,
                -12.,
                &[
                    [-35., -46., 15., -32., 38., -48.],
                    [40., -13., -24., -40., -44., -12.],
                ],
            ),
            Puzzled if !right => shape(
                -43.,
                -25.,
                &[
                    [-40., -47., 12., -27., 39., -42.],
                    [42., -15., -13., -42., -43., -25.],
                ],
            ),
            Puzzled => shape(
                -42.,
                -24.,
                &[
                    [-39., -45., 19., -38., 33., -53.],
                    [30., -24., -14., -47., -42., -24.],
                ],
            ),
            Sideways => shape(
                -43.,
                -12.,
                &[
                    [-24., -48., 19., -28., 34., -51.],
                    [36., -17., -1., -40., -43., -12.],
                ],
            ),
            Angry => shape(
                -47.,
                -38.,
                &[
                    [-13., -53., 20., -4., 48., -9.],
                    [45., 17., -18., -38., -47., -38.],
                ],
            ),
            Suspicious => {
                // Shorten only the inward tip when the brows approach the midline.
                let tip = (distance - 5.).min(44.);
                shape(
                    -47.,
                    -18.,
                    &[
                        [-25., -37., 16., -15., tip, -24.],
                        [tip + 3., -2., -17., -21., -47., -18.],
                    ],
                )
            }
            Worried | Curious if self == Worried || right => shape(
                -42.,
                -21.,
                &[
                    [-33., -43., 12., -34., 34., -51.],
                    [43., -27., -18., -39., -42., -21.],
                ],
            ),
            Curious => shape(
                -43.,
                -18.,
                &[
                    [-19., -38., 9., -21., 42., -24.],
                    [27., -4., -10., -26., -43., -18.],
                ],
            ),
            Surprised => shape(
                -34.,
                -32.,
                &[
                    [-32., -51., -4., -43., 14., -53.],
                    [23., -40., -23., -44., -34., -32.],
                ],
            ),
            _ => shape(
                -43.,
                -26.,
                &[
                    [-24., -48., 7., -50., 31., -37.],
                    [16., -38., -21., -35., -43., -26.],
                ],
            ),
        };
        let outline = match self {
            Anxious => shape(
                -29.,
                12.,
                &[
                    [-27., -33., 30., -29., 27., 11.],
                    [25., 56., -34., 61., -29., 12.],
                ],
            ),
            Unimpressed if !right => shape(
                -34.,
                -14.,
                &[
                    [-20., -22., 20., -17., 34., -14.],
                    [42., 41., -36., 42., -34., -14.],
                ],
            ),
            Unimpressed => shape(
                -34.,
                -13.,
                &[
                    [-13., -13., 14., -19., 33., -21.],
                    [48., 37., -34., 48., -34., -13.],
                ],
            ),
            Puzzled if !right => shape(
                -33.,
                6.,
                &[
                    [-33., -32., 23., -31., 31., 1.],
                    [42., 44., -32., 51., -33., 6.],
                ],
            ),
            Puzzled => shape(
                -35.,
                2.,
                &[
                    [-34., -36., 29., -40., 34., 0.],
                    [38., 43., -35., 48., -35., 2.],
                ],
            ),
            Sideways => shape(
                -35.,
                23.,
                &[
                    [-26., -10., -18., -25., 5., -23.],
                    [26., -21., 34., 1., 34., 25.],
                    [12., 18., -11., 17., -35., 23.],
                ],
            ),
            Angry => shape(
                -39.,
                -34.,
                &[
                    [-11., -30., 16., -5., 40., -4.],
                    [37., 25., -40., 47., -39., -34.],
                ],
            ),
            Suspicious => shape(
                -39.,
                -10.,
                &[
                    [-15., -9., 23., -4., 38., -5.],
                    [32., 31., -26., 31., -39., -10.],
                ],
            ),
            Curious if !right => shape(
                -38.,
                -13.,
                &[
                    [-16., -16., 17., -9., 38., -12.],
                    [34., 31., -36., 37., -38., -13.],
                ],
            ),
            Happy => shape(
                -40.,
                13.,
                &[
                    [-35., -33., 21., -37., 40., 9.],
                    [16., -12., -20., -10., -40., 13.],
                ],
            ),
            Surprised => shape(
                -35.,
                2.,
                &[
                    [-35., -46., 29., -50., 35., -1.],
                    [40., 49., -35., 50., -35., 2.],
                ],
            ),
            Worried => shape(
                -35.,
                2.,
                &[
                    [-33., -19., 12., -25., 28., -31.],
                    [59., 28., -34., 56., -35., 2.],
                ],
            ),
            _ => shape(
                -37.,
                3.,
                &[
                    [-36., -36., 24., -47., 36., -2.],
                    [49., 39., -39., 44., -37., 3.],
                ],
            ),
        };
        if self == Happy {
            target.fill_path(&outline, &paint(INK), FillRule::Winding, tx, None);
        } else {
            let mut mask = Mask::new(target.width(), target.height()).unwrap();
            mask.fill_path(&outline, FillRule::Winding, true, tx);
            let mut fill = |path: &Path, color| {
                target.fill_path(path, &paint(color), FillRule::Winding, tx, Some(&mask))
            };
            fill(&outline, [228, 226, 231]);
            let shade = match self {
                Anxious | Puzzled => Transform::from_translate(4., -3.),
                Unimpressed | Sideways => Transform::from_row(0.94, 0., 0., 0.8, 1., 1.),
                _ => Transform::from_translate(3., 5.),
            };
            let white = outline.clone().transform(shade).unwrap();
            fill(&white, WHITE);
            if self == Hearts {
                fill(
                    &shape(
                        6.,
                        22.,
                        &[
                            [-28., -1., -7., -28., 6., -10.],
                            [20., -28., 39., -3., 6., 22.],
                        ],
                    ),
                    [238, 50, 66],
                );
                fill(
                    &shape(
                        -8.,
                        1.,
                        &[
                            [-12., -8., -6., -16., 1., -12.],
                            [-5., -12., -6., -4., -8., 1.],
                        ],
                    ),
                    [255, 123, 128],
                );
            } else {
                let (x, y, r) = match self {
                    Anxious => (7., 13., 10.),
                    Unimpressed => (9., -10., 13.),
                    Puzzled => (
                        if right { 14. } else { 10. },
                        if right { 2. } else { 5. },
                        14.,
                    ),
                    Sideways => (if right { -34. } else { 29. }, 12., 22.),
                    Suspicious => (if right { -14. } else { 14. }, -3., 14.),
                    Curious => (if right { 11. } else { -11. }, 1., 15.),
                    Angry => (16., 0., 13.),
                    Surprised => (4., 2., 6.),
                    Worried => (9., 7., 15.),
                    _ => (9., 4., 17.),
                };
                fill(&disk(x, y, r), INK);
                if matches!(self, Anxious | Unimpressed | Puzzled | Sideways) {
                    // A horizontal notch with a rounded tip on the screen-left edge.
                    let sign = if right { 1. } else { -1. };
                    let size: f32 = (r * 0.32).min(4.5);
                    let tip = x + sign * (r - size * 1.15);
                    let outer = x + sign * r;
                    let mut notch = PathBuilder::new();
                    notch.move_to(outer, y - size);
                    notch.line_to(tip, y - size);
                    notch.cubic_to(
                        tip - sign * size * 1.35,
                        y - size,
                        tip - sign * size * 1.35,
                        y + size,
                        tip,
                        y + size,
                    );
                    notch.line_to(outer, y + size);
                    notch.close();
                    fill(&notch.finish().unwrap(), WHITE);
                } else if r > 7. {
                    fill(
                        &disk(
                            x + if right { 0.64 * r } else { -0.64 * r },
                            y - r * 0.36,
                            r * 0.29,
                        ),
                        WHITE,
                    );
                }
            }
            target.stroke_path(
                &outline,
                &paint(INK),
                &Stroke {
                    width: 3.6,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                },
                tx,
                None,
            );
        }
        target.fill_path(&brow, &paint(INK), FillRule::Winding, tx, None);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        art,
        picture::Picture,
        studio::{Clip, Format, project::Project},
    };
    use std::{fs, path::PathBuf, sync::Arc};

    #[test]
    fn expressions_are_distinct_with_transparent_margins() {
        let mut images = std::collections::HashSet::new();
        for expression in Expression::ALL {
            let mut pix = art::canvas(WIDTH, HEIGHT, None);
            expression.draw(
                &mut pix,
                Transform::from_translate(WIDTH as f32 / 2., HEIGHT as f32 / 2.),
                DEFAULT_SPACING,
            );
            for (i, p) in pix.pixels().iter().enumerate() {
                if p.alpha() != 0 {
                    assert!(
                        (1..WIDTH - 1).contains(&(i as u32 % WIDTH))
                            && (1..HEIGHT - 1).contains(&(i as u32 / WIDTH))
                    );
                }
            }
            assert!(pix.pixels().iter().filter(|p| p.alpha() == 255).count() > 500);
            assert!(images.insert(pix.take()));
        }
    }

    #[test]
    fn suspicious_brows_keep_a_clear_gap() {
        for spacing in MIN_SPACING..=DEFAULT_SPACING {
            let mut image = art::canvas(WIDTH, HEIGHT, None);
            Expression::Suspicious.draw(&mut image, Transform::from_translate(140., 54.), spacing);
            for y in 20..44 {
                let mid = y * WIDTH as usize + WIDTH as usize / 2;
                assert!(
                    image.pixels()[mid - 3..mid + 3]
                        .iter()
                        .all(|p| p.alpha() == 0),
                    "joined at {spacing}%"
                );
            }
        }
    }

    #[test]
    fn spacing_moves_each_eye_on_the_rotated_axis_without_resizing() {
        for angle in [0., 90.] {
            let bounds = |spacing| {
                let mut pix = art::canvas(360, 360, None);
                let tx = Placement {
                    angle,
                    ..Default::default()
                }
                .transform_at(360., 360., 1.);
                Expression::Friendly.draw(&mut pix, tx, spacing);
                let mut spans = [(360, 0); 2];
                for (i, p) in pix.pixels().iter().enumerate() {
                    if p.alpha() < 128 {
                        continue;
                    }
                    let coord = if angle == 0. { i % 360 } else { i / 360 };
                    let span = &mut spans[usize::from(coord >= 180)];
                    span.0 = span.0.min(coord as i32);
                    span.1 = span.1.max(coord as i32);
                }
                spans
            };
            let original = bounds(DEFAULT_SPACING);
            for spacing in [MIN_SPACING, MAX_SPACING] {
                let moved = bounds(spacing);
                let shift =
                    (half_distance(spacing) - half_distance(DEFAULT_SPACING)).round() as i32;
                for (i, d) in [-shift, shift].into_iter().enumerate() {
                    assert!((moved[i].0 - original[i].0 - d).abs() <= 1);
                    assert!((moved[i].1 - original[i].1 - d).abs() <= 1);
                }
            }
        }
    }

    #[test]
    fn transparent_pause_keeps_eyes_and_mouth_is_on_top() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let clip = Clip::test_clip();
        let mut settings = crate::studio::Settings {
            width: 480,
            height: 270,
            format: Format::Png,
            eyes: Some(Eyes {
                placement: Placement {
                    angle: 12.,
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut edits = crate::studio::edits::Edits::default();
        edits.assign(1..2, 24, 48000, Some(Some(crate::Pose::Open)));
        let png = dir.path().join("frames");
        clip.export(&png, settings, None, &edits)?;
        let frame = |n| image::open(png.join(format!("frame-{n:06}.png"))).map(|p| p.to_rgba8());
        let pause = frame(1)?;
        let open = frame(2)?;
        assert_eq!(frame(3)?, pause);
        assert!(pause.pixels().any(|p| p[3] == 255));
        assert_eq!(pause.get_pixel(0, 0)[3], 0);
        let mouth = art::draw(crate::Pose::Open, settings.style, 480, 270, None);
        let mut overlap = 0;
        for ((fg, a), b) in mouth
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pause.pixels())
            .zip(open.pixels())
        {
            if fg[3] == 255 && a[3] == 255 {
                assert_eq!(fg, &b.0);
                overlap += 1;
            }
        }
        assert!(overlap > 100);
        settings.eyes.as_mut().unwrap().visible = false;
        let hidden = dir.path().join("hidden");
        clip.export(&hidden, settings, None, &edits)?;
        assert!(
            image::open(hidden.join("frame-000001.png"))?
                .to_rgba8()
                .pixels()
                .all(|p| p[3] == 0)
        );
        Ok(())
    }

    #[test]
    #[ignore = "set CLS_EYE_DIR to a fresh directory, CLS_EYE_AUDIO to speech and CLS_EYE_PHOTOS to the cat fixtures"]
    fn preview() -> anyhow::Result<()> {
        let out = PathBuf::from(std::env::var("CLS_EYE_DIR")?);
        fs::create_dir(&out)?;
        let photos = PathBuf::from(std::env::var("CLS_EYE_PHOTOS")?);
        let clip = Arc::new(Clip::load(std::env::var("CLS_EYE_AUDIO")?.into(), true)?);
        for (i, expression) in Expression::ALL.into_iter().enumerate() {
            for (prefix, spacing) in [
                ("eyes", DEFAULT_SPACING),
                ("close", MIN_SPACING),
                ("wide", MAX_SPACING),
            ] {
                let w = if spacing > DEFAULT_SPACING {
                    340
                } else {
                    WIDTH
                };
                let mut pix = art::canvas(w * 2, HEIGHT * 2, None);
                expression.draw(
                    &mut pix,
                    Transform::from_row(2., 0., 0., 2., w as f32, HEIGHT as f32),
                    spacing,
                );
                pix.save_png(out.join(format!("{prefix}-{i}.png")))?;
            }
        }
        for (name, width, height, expression, eyes, mouth) in [
            (
                "landscape",
                736,
                414,
                Expression::Friendly,
                [45.4, 42.5, 85., 2.],
                [42., 64.5, 29., 5.],
            ),
            (
                "square",
                660,
                660,
                Expression::Surprised,
                [46.4, 56.3, 84., 7.],
                [42.7, 78.5, 36., 8.],
            ),
            (
                "portrait",
                450,
                800,
                Expression::Angry,
                [42.2, 48.8, 102., 5.],
                [42., 57.2, 39., -4.],
            ),
        ] {
            let place = |[x, y, scale, angle]: [f32; 4]| Placement { x, y, scale, angle };
            let photo = Picture::open(&photos.join(format!("cat-{name}.jpg")))?;
            let settings = crate::studio::Settings {
                width,
                height,
                style: art::Style::Toon,
                placement: place(mouth),
                eyes: Some(Eyes {
                    expression,
                    placement: place(eyes),
                    spacing: DEFAULT_SPACING,
                    visible: true,
                }),
                ..Default::default()
            };
            let scene = Project {
                settings,
                photo: Some(photo),
                visible: true,
                clip: Some(clip.clone()),
                filter: true,
                ..Default::default()
            };
            let path = out.join(format!("{name}.cls"));
            scene.save(&path)?;
            let loaded = Project::open(&path)?;
            assert_eq!(loaded.settings, settings);
        }
        Ok(())
    }
}
