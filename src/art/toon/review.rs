use super::Pose;
use crate::{
    art::{Style, canvas, draw_on, straight_pixels},
    picture::Picture,
    placement::Placement,
    studio::{Clip, Settings},
};
use std::{fs, path::PathBuf};
use tiny_skia::Pixmap;

const POSES: [Pose; 15] = {
    use Pose::*;
    [
        Rest, Closed, Other, Medium, Open, E, Clenched, Teeth, L, Rr, Hush, Uh, O, U, Pucker,
    ]
};

fn render(pix: Pixmap, pose: Pose, set: Style, placement: Placement) -> Vec<u8> {
    draw_on(Some(pose), set, pix, placement, true, 0)
}

#[test]
fn unique_poses_clear_margins_and_closed_lips() {
    let mut seen = std::collections::HashSet::new();
    for set in [Style::Toon, Style::Comic] {
        for pose in POSES {
            let rgba = render(
                canvas(480, 270, None),
                pose,
                set,
                Placement {
                    y: 34.,
                    ..Default::default()
                },
            );
            if set == Style::Comic && pose == Pose::Rest {
                // The right corner ends at x=87 with a round cap, no secondary crease.
                assert!(
                    rgba.as_chunks::<4>()
                        .0
                        .iter()
                        .enumerate()
                        .all(|(i, p)| i % 480 < 330 || p[3] == 0)
                );
            }
            let mut opaque = 0;
            for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
                if p[3] == 0 {
                    continue;
                }
                assert!((1..479).contains(&(i % 480)) && (1..269).contains(&(i / 480)));
                if p[3] == 255 {
                    opaque += 1;
                    if matches!(pose, Pose::Rest | Pose::Closed) {
                        assert_eq!(&p[..3], super::CHARCOAL);
                    }
                }
            }
            assert!(opaque > 300);
            assert!(seen.insert(rgba), "{set:?} {pose:?}");
        }
    }
}

#[test]
#[ignore = "set CLS_ART_DIR to a fresh folder and CLS_ART_AUDIO to a recording"]
fn preview() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::var("CLS_ART_DIR")?);
    fs::create_dir(&out)?;
    let track = Clip::load(std::env::var("CLS_ART_AUDIO")?.into(), true)?;
    let frames = track.timeline(Settings::default());
    let mut order = String::new();
    for pose in frames {
        let i = pose.map_or(15, |p| POSES.iter().position(|k| *k == p).expect("pose"));
        order.push_str(&format!("{i:02}\n"));
    }
    fs::write(out.join("frames.txt"), order)?;
    let save = |name: String, w, h, data: Vec<u8>| {
        image::save_buffer(out.join(name), &data, w, h, image::ColorType::Rgba8)
    };
    for (i, pose) in POSES.into_iter().map(Some).chain([None]).enumerate() {
        save(
            format!("Cutout-{i:02}.png"),
            640,
            360,
            draw_on(
                pose,
                Style::Cutout,
                canvas(640, 360, None),
                Placement::default(),
                true,
                0,
            ),
        )?;
    }
    for set in [Style::Toon, Style::Comic] {
        for (scene, w, h, x, y, scale, angle) in [
            ("sheet", 640, 360, 50., 32., 100., 0.),
            ("landscape", 736, 414, 42., 64.5, 29., 5.),
            ("square", 660, 660, 42.7, 78.5, 36., 8.),
            ("portrait", 450, 800, 42., 57.2, 39., -4.),
        ] {
            let pix = if scene == "sheet" {
                canvas(w, h, None)
            } else {
                Picture::open(&PathBuf::from(format!("fixtures/local/cat-{scene}.jpg")))?
                    .render(w, h, None)
            };
            for (i, pose) in POSES.into_iter().map(Some).chain([None]).enumerate() {
                let data = match pose {
                    Some(p) => render(pix.clone(), p, set, Placement { x, y, scale, angle }),
                    None => straight_pixels(pix.clone(), true),
                };
                save(format!("{set:?}-{scene}-{i:02}.png"), w, h, data)?;
            }
        }
    }
    Ok(())
}
