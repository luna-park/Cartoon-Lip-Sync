use tiny_skia::Transform;

/// Percentages refer to the output frame. Positive angles turn clockwise in screen space.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub angle: f32,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            x: 50.,
            y: 50.,
            scale: 100.,
            angle: 0.,
        }
    }
}

impl Placement {
    pub const MIN: f32 = 5.;
    pub const MAX: f32 = 400.;
    pub fn transform(self, width: f32, height: f32) -> Transform {
        self.transform_at(width, height, (width / 480.).min(height / 270.))
    }
    pub fn transform_at(self, width: f32, height: f32, base: f32) -> Transform {
        let k = base * (self.scale / 100.);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        Transform::from_row(
            k * cos,
            k * sin,
            -k * sin,
            k * cos,
            width * (self.x / 100.),
            height * (self.y / 100.),
        )
    }
}

#[test]
fn positive_angle_rotates_about_the_mouth_in_any_aspect_ratio() {
    use tiny_skia::Point;
    let place = Placement {
        x: 25.,
        y: 75.,
        angle: 90.,
        scale: 50.,
    };
    for (w, h) in [(1280., 720.), (720., 1280.), (1080., 1080.)] {
        let t = place.transform(w, h);
        let mut points = [
            Point::from_xy(0., 0.),
            Point::from_xy(100., 0.),
            Point::from_xy(0., 100.),
        ];
        t.map_points(&mut points);
        let [c, x, y] = points;
        let delta = 50. * (w / 480.).min(h / 270.);
        assert_eq!((c.x, c.y), (w * 0.25, h * 0.75));
        assert!((x.x - c.x).abs() < 0.001 && (x.y - c.y - delta).abs() < 0.001);
        assert!((y.y - c.y).abs() < 0.001 && (c.x - y.x - delta).abs() < 0.001);
    }
}
