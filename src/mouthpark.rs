use crate::Pose;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

pub const FIELD: f32 = 350.;

pub fn sprite(pose: Pose, bend: i8) -> Pixmap {
    let mut curve = crate::art::bend::Bend::new(bend);
    // All poses share a single 200 x 200 coordinate space.
    let mut image = Pixmap::new(200, 200).unwrap();
    let mut fill = |mut path: PathBuilder, [r, g, b]: [u8; 3]| {
        path.close();
        let mut brush = Paint::default();
        brush.set_color_rgba8(r, g, b, 255);
        image.fill_path(
            &curve.path(&path.finish().unwrap()),
            &brush,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    };
    let black = [21, 19, 30];
    let ivory = [255, 251, 238];
    let rose = [246, 80, 107];
    let mut p = PathBuilder::new();
    match pose {
        Pose::Other => {
            p.move_to(48., 101.);
            p.cubic_to(50., 88., 149., 88., 152., 101.);
            p.cubic_to(151., 115., 49., 115., 48., 101.);
            fill(p, black);
        }
        Pose::Medium => {
            p.move_to(46., 99.);
            p.cubic_to(46., 69., 154., 69., 154., 99.);
            p.cubic_to(154., 134., 46., 134., 46., 99.);
            fill(p, black);
        }
        Pose::Hush => {
            p.move_to(65., 101.);
            p.cubic_to(65., 76., 135., 76., 135., 101.);
            p.cubic_to(135., 124., 65., 124., 65., 101.);
            fill(p, black);
            // A narrow upper edge of teeth, with a round air gap below.
            let mut rim = PathBuilder::new();
            rim.move_to(76., 94.);
            rim.cubic_to(84., 86., 116., 86., 124., 94.);
            rim.quad_to(100., 98., 76., 94.);
            fill(rim, [238, 234, 228]);
        }
        Pose::Rr => {
            p.move_to(61., 100.);
            p.cubic_to(64., 80., 94., 77., 110., 80.);
            p.cubic_to(130., 81., 143., 95., 138., 108.);
            p.cubic_to(128., 130., 57., 127., 61., 100.);
            fill(p, black);
            let mut tip = PathBuilder::new();
            tip.move_to(78., 111.);
            tip.cubic_to(87., 108., 102., 110., 109., 99.);
            tip.cubic_to(118., 99., 124., 105., 122., 111.);
            tip.quad_to(100., 123., 78., 111.);
            fill(tip, [207, 104, 137]);
        }
        Pose::Rest | Pose::Closed => {
            p.move_to(41., 94.);
            p.cubic_to(76., 101., 121., 104., 157., 94.);
            p.cubic_to(166., 92., 164., 98., 158., 101.);
            p.cubic_to(125., 115., 70., 112., 39., 100.);
            p.quad_to(34., 95., 41., 94.);
            fill(p, black);
        }
        Pose::Open => {
            p.move_to(38., 80.);
            p.cubic_to(42., 52., 129., 47., 158., 70.);
            p.cubic_to(182., 91., 143., 148., 96., 146.);
            p.cubic_to(63., 145., 32., 112., 38., 80.);
            fill(p, black);
            let mut top = PathBuilder::new();
            top.move_to(51., 76.);
            top.cubic_to(71., 61., 125., 59., 148., 75.);
            top.quad_to(139., 89., 118., 86.);
            top.line_to(113., 81.);
            top.line_to(110., 87.);
            top.quad_to(58., 93., 51., 76.);
            fill(top, ivory);
            let mut tongue = PathBuilder::new();
            tongue.move_to(62., 123.);
            tongue.quad_to(81., 103., 100., 116.);
            tongue.quad_to(119., 105., 134., 123.);
            tongue.cubic_to(117., 143., 82., 145., 62., 123.);
            fill(tongue, rose);
        }
        Pose::E => {
            p.move_to(31., 91.);
            p.cubic_to(46., 69., 146., 68., 169., 86.);
            p.cubic_to(178., 103., 141., 128., 105., 128.);
            p.cubic_to(60., 128., 25., 107., 31., 91.);
            fill(p, black);
            let mut top = PathBuilder::new();
            top.move_to(44., 90.);
            top.quad_to(101., 73., 156., 88.);
            top.quad_to(151., 103., 117., 103.);
            top.line_to(112., 99.);
            top.line_to(110., 104.);
            top.quad_to(53., 108., 44., 90.);
            fill(top, ivory);
        }
        Pose::O => {
            p.move_to(63., 99.);
            p.cubic_to(65., 37., 143., 43., 139., 104.);
            p.cubic_to(135., 162., 59., 157., 63., 99.);
            fill(p, black);
            let mut lip = PathBuilder::new();
            lip.move_to(81., 128.);
            lip.quad_to(98., 117., 117., 127.);
            lip.quad_to(99., 146., 81., 128.);
            fill(lip, rose);
        }
        Pose::U | Pose::Pucker => {
            p.move_to(75., 101.);
            p.cubic_to(71., 61., 126., 60., 125., 98.);
            p.cubic_to(126., 133., 78., 136., 75., 101.);
            fill(p, black);
        }
        Pose::Teeth => {
            p.move_to(45., 95.);
            p.cubic_to(51., 73., 141., 70., 155., 89.);
            p.cubic_to(152., 110., 121., 111., 94., 114.);
            p.quad_to(55., 126., 45., 95.);
            fill(p, black);
            let mut bite = PathBuilder::new();
            bite.move_to(59., 91.);
            bite.quad_to(99., 79., 141., 89.);
            bite.line_to(132., 100.);
            bite.line_to(108., 102.);
            bite.line_to(104., 96.);
            bite.line_to(102., 103.);
            bite.line_to(70., 107.);
            fill(bite, ivory);
        }
        Pose::L => {
            p.move_to(51., 97.);
            p.cubic_to(53., 66., 151., 65., 149., 96.);
            p.cubic_to(150., 137., 56., 143., 51., 97.);
            fill(p, black);
            let mut tongue = PathBuilder::new();
            tongue.move_to(76., 118.);
            tongue.cubic_to(87., 105., 75., 83., 95., 82.);
            tongue.cubic_to(119., 80., 106., 111., 129., 113.);
            tongue.quad_to(110., 132., 76., 118.);
            fill(tongue, rose);
        }
        Pose::Uh => {
            p.move_to(49., 96.);
            p.cubic_to(51., 56., 147., 56., 152., 91.);
            p.cubic_to(157., 140., 53., 147., 49., 96.);
            fill(p, black);
            let mut tongue = PathBuilder::new();
            tongue.move_to(70., 115.);
            tongue.quad_to(93., 102., 129., 113.);
            tongue.quad_to(102., 134., 70., 115.);
            fill(tongue, rose);
        }
        Pose::Clenched => {
            p.move_to(38., 99.);
            p.cubic_to(34., 72., 163., 65., 162., 96.);
            p.cubic_to(166., 126., 40., 134., 38., 99.);
            fill(p, black);
            let mut grin = PathBuilder::new();
            grin.move_to(46., 98.);
            grin.cubic_to(48., 80., 148., 77., 154., 96.);
            grin.cubic_to(151., 116., 50., 124., 46., 98.);
            fill(grin, ivory);
            let mut seam = PathBuilder::new();
            seam.move_to(44., 99.);
            seam.quad_to(103., 95., 158., 95.);
            seam.line_to(157., 98.);
            seam.quad_to(101., 99., 45., 102.);
            fill(seam, black);
            for x in [67., 99., 130.] {
                let mut gap = PathBuilder::new();
                gap.move_to(x - 3., 81.);
                gap.line_to(x + 1., 81.);
                gap.line_to(x + 3., 116.);
                gap.line_to(x - 1., 116.);
                fill(gap, black);
            }
        }
    }
    image
}
pub fn paint(target: &mut Pixmap, pose: Pose, transform: Transform, bend: i8) {
    let sprite = sprite(pose, bend);
    // Keep the reference canvas aligned across poses. Never stretch a narrow vowel to fit.
    let factor = FIELD / 200.;
    target.draw_pixmap(
        0,
        0,
        sprite.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        },
        transform
            .pre_scale(factor, factor)
            .pre_translate(-100., -100.),
        None,
    );
}

#[test]
fn mouthpark_r_has_no_detached_white_halo() {
    let r = sprite(Pose::Rr, 0);
    assert!(
        r.pixels()
            .iter()
            .enumerate()
            .all(|(i, px)| (50..150).contains(&(i % 200)) || px.alpha() == 0)
    );
}
#[test]
fn thirteen_registered_sprites_with_clear_edges() {
    let mut images = std::collections::HashSet::new();
    for p in crate::SHAPES.into_iter().chain([
        Pose::Uh,
        Pose::Rr,
        Pose::Clenched,
        Pose::Medium,
        Pose::Hush,
    ]) {
        let sprite = sprite(p, 0);
        assert_eq!((sprite.width(), sprite.height()), (200, 200));
        let frame = crate::art::draw(p, crate::art::Style::MouthPark, 480, 270, None);
        assert!(
            frame
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .all(|(i, px)| px[3] == 0
                    || (i % 480 > 0 && i % 480 < 479 && i / 480 > 0 && i / 480 < 269))
        );
        assert!(frame.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
        images.insert(frame);
    }
    assert_eq!(images.len(), 13);
}
