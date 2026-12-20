//! Bend in local coordinates so every detail at a given x moves by the
//! same amount, before placement. The first path is the mouth silhouette.
use std::borrow::Cow;
use tiny_skia::{Path, PathBuilder, PathSegment, Point};

#[derive(Clone, Copy)]
struct Profile {
    center: f32,
    radius: f32,
    amount: f32,
}

pub(crate) struct Bend {
    value: i8,
    arc: Option<Profile>,
}

impl Bend {
    pub fn new(value: i8) -> Self {
        Self { value, arc: None }
    }

    pub fn path<'a>(&mut self, path: &'a Path) -> Cow<'a, Path> {
        if self.value == 0 {
            return Cow::Borrowed(path);
        }
        let arc = *self.arc.get_or_insert_with(|| {
            let bounds = path.compute_tight_bounds().unwrap_or_else(|| path.bounds());
            let radius = (bounds.width() / 2.).max(1.);
            // Deep openings and rounded vowels need less curvature than Rest.
            let strength = (1. - 0.9 * bounds.height() / bounds.width().max(1.)).max(0.08);
            Profile {
                center: bounds.left() + radius,
                radius,
                amount: self.value as f32 * 0.0034 * radius * strength,
            }
        });
        let mut out = PathBuilder::new();
        let mut start = Point::default();
        let mut current = start;
        for segment in path.segments() {
            current = match segment {
                PathSegment::MoveTo(p) => {
                    start = p;
                    out.move_to(p.x, arc.y(p));
                    p
                }
                PathSegment::LineTo(p) => {
                    arc.line(&mut out, current, p);
                    p
                }
                PathSegment::QuadTo(b, c) => {
                    let control =
                        |p: Point| Point::from_xy((p.x + 2. * b.x) / 3., (p.y + 2. * b.y) / 3.);
                    arc.cubic(&mut out, [current, control(current), control(c), c], 3);
                    c
                }
                PathSegment::CubicTo(b, c, d) => {
                    arc.cubic(&mut out, [current, b, c, d], 3);
                    d
                }
                PathSegment::Close => {
                    if current != start {
                        arc.line(&mut out, current, start);
                    }
                    out.close();
                    start
                }
            };
        }
        Cow::Owned(out.finish().expect("nonempty mouth contour"))
    }
}

impl Profile {
    fn y(self, p: Point) -> f32 {
        let u = (p.x - self.center) / self.radius;
        p.y + self.amount * (1. - u * u)
    }
    fn control_y(self, end: Point, control: Point) -> f32 {
        let slope = -2. * self.amount * (end.x - self.center) / (self.radius * self.radius);
        self.y(end) + (control.y - end.y) + slope * (control.x - end.x)
    }
    // A straight edge maps exactly to a quadratic, including implicit closing edges.
    fn line(self, out: &mut PathBuilder, a: Point, b: Point) {
        let mid = midpoint(a, b);
        out.quad_to(mid.x, self.control_y(a, mid), b.x, self.y(b));
    }
    // A bent cubic is degree six. Subdivide and match the transformed
    // endpoints and tangents of each piece to keep outlines smooth at zoom.
    fn cubic(self, out: &mut PathBuilder, [a, b, c, d]: [Point; 4], depth: u8) {
        if depth == 0 {
            out.cubic_to(
                b.x,
                self.control_y(a, b),
                c.x,
                self.control_y(d, c),
                d.x,
                self.y(d),
            );
            return;
        }
        let ab = midpoint(a, b);
        let bc = midpoint(b, c);
        let cd = midpoint(c, d);
        let left = midpoint(ab, bc);
        let right = midpoint(bc, cd);
        let middle = midpoint(left, right);
        self.cubic(out, [a, ab, left, middle], depth - 1);
        self.cubic(out, [middle, right, cd, d], depth - 1);
    }
}
fn midpoint(a: Point, b: Point) -> Point {
    Point::from_xy((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pose;
    use crate::art::Style;
    use crate::{art, motion::Mouth, placement::Placement, studio::project::POSES};

    #[test]
    fn bends_the_midpoint_without_moving_corners_or_changing_the_opening() {
        let mut builder = PathBuilder::new();
        builder.move_to(-70., 0.);
        builder.line_to(70., 0.);
        builder.line_to(70., 20.);
        builder.line_to(-70., 20.);
        builder.close();
        let outline = builder.finish().unwrap();
        assert!(matches!(Bend::new(0).path(&outline), Cow::Borrowed(_)));
        for amount in [-100, 100] {
            let mut bend = Bend::new(amount);
            let shape = bend.path(&outline);
            let arc = bend.arc.unwrap();
            for x in [-70., 0., 70.] {
                let top = arc.y(Point::from_xy(x, 0.));
                let bottom = arc.y(Point::from_xy(x, 20.));
                assert!((bottom - top - 20.).abs() < 0.001);
                if x == 0. {
                    assert!(top * amount as f32 > 0.);
                } else {
                    assert_eq!(top, 0.);
                }
            }
            assert!(shape.compute_tight_bounds().unwrap().height() > 30.);
        }
    }

    #[test]
    fn rest_bends_in_local_space_for_rotated_and_scaled_layers() {
        for style in [Style::Cutout, Style::Toon, Style::Comic, Style::MouthPark] {
            for angle in [0., 90.] {
                let center_line = |bend| {
                    let placement = Placement {
                        x: 40.,
                        y: 60.,
                        scale: 75.,
                        angle,
                    };
                    let image = art::draw_on(
                        Some(Pose::Rest),
                        style,
                        art::canvas(480, 270, None),
                        placement,
                        true,
                        bend,
                    );
                    let mut weighted = 0.;
                    let mut sum = 0.;
                    for (i, p) in image.as_chunks::<4>().0.iter().enumerate() {
                        let x = (i % 480) as f32 - 192.;
                        let y = (i / 480) as f32 - 162.;
                        let (u, v) = if angle == 0. { (x, y) } else { (y, -x) };
                        if u.abs() < 2. {
                            weighted += v * f32::from(p[3]);
                            sum += f32::from(p[3]);
                        }
                    }
                    weighted / sum
                };
                assert!(center_line(-80) < center_line(0) - 5.);
                assert!(center_line(80) > center_line(0) + 5.);
            }
        }
    }

    #[test]
    fn all_styles_bend_in_both_directions_and_leave_empty_frames_alone() {
        for style in [Style::Cutout, Style::Toon, Style::Comic, Style::MouthPark] {
            let render = |p, b| {
                art::draw_on(
                    p,
                    style,
                    art::canvas(320, 216, None),
                    Placement::default(),
                    true,
                    b,
                )
            };
            assert_eq!(render(None, -100), render(None, 100));
            for pose in POSES {
                let up = render(Some(pose), -100);
                let down = render(Some(pose), 100);
                assert!(up != down, "{style:?} {pose:?}");
                for rgba in [&up, &down] {
                    assert!(
                        rgba.as_chunks::<4>()
                            .0
                            .iter()
                            .enumerate()
                            .all(|(i, p)| p[3] == 0 || (i / 320 > 0 && i / 320 < 215))
                    );
                }
            }
        }
        for style in [Style::Toon, Style::Comic, Style::MouthPark, Style::Cutout] {
            for pose in POSES {
                for bend in [-100, 100] {
                    let image = art::motion_preview(style, Mouth::landmark(pose), bend);
                    let w = image.width() as usize;
                    assert!(
                        image
                            .pixels()
                            .iter()
                            .enumerate()
                            .all(|(i, p)| p.alpha() == 0
                                || (i / w > 0 && i / w + 1 < image.height() as usize)),
                        "{pose:?}"
                    );
                }
            }
        }
    }
}
