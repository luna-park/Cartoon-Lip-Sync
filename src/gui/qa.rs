//! In-process editor QA. No native file picker, system clipboard or desktop input.
use super::*;
use crate::{
    picture::{Fit, Picture},
    placement::Placement,
};
use anyhow::Context as _;
use eframe::App;
use egui::{Context, Event, PointerButton, RawInput};
use std::fs;

pub(super) fn drag(ctx: &Context, app: &mut Studio, a: Pos2, b: Pos2) {
    drag_path(ctx, app, a, &[b]);
}

pub(super) fn drag_path(ctx: &Context, app: &mut Studio, a: Pos2, path: &[Pos2]) {
    let mut frame = eframe::Frame::_new_kittest();
    let end = *path.last().unwrap();
    let steps = [(a, None), (a, Some(true))]
        .into_iter()
        .chain(path.iter().map(|&pt| (pt, None)))
        .chain([(end, Some(false))]);
    for (pt, state) in steps {
        let mut events = vec![Event::PointerMoved(pt)];
        if let Some(pressed) = state {
            events.push(Event::PointerButton {
                pos: pt,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 1130., 760.)),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        output.textures_delta.clear();
    }
}

fn click(ctx: &Context, app: &mut Studio, x: f32, y: f32) {
    let point = pos2(x, y);
    drag(ctx, app, point, point);
}

#[test]
fn hiding_automatic_rest_preserves_manual_closures_after_reopening() -> Result<()> {
    let ctx = Context::default();
    let mut app = Studio::default();
    let mut clip = Clip::test_clip();
    clip.path = "voice.wav".into();
    clip.stereo.fill(0.25);
    app.install_clip(Some(Arc::new(clip)), 0.);
    app.edits.assign(1..2, 24, 48000, Some(Some(Pose::Rest)));
    app.edits.assign(2..3, 24, 48000, Some(Some(Pose::Closed)));
    app.refresh_timeline(app.settings, true);
    let expected = [None, Some(Pose::Rest), Some(Pose::Closed), None];
    assert_eq!(app.timeline[..4], expected);
    click(&ctx, &mut app, 838., 245.);
    assert_eq!(app.timeline[0], Some(Pose::Rest));
    assert_eq!(app.timeline[2], Some(Pose::Closed));
    click(&ctx, &mut app, 838., 245.);
    assert_eq!(app.timeline[..4], expected);
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("manual.cls");
    app.snapshot().save(&path)?;
    let mut loaded = Studio::default();
    loaded.restore(&ctx, Some(path.clone()), Project::open(&path)?);
    let clip = loaded.clip.as_ref().unwrap();
    assert_eq!(
        loaded.timeline,
        clip.edited_timeline(loaded.settings, &loaded.edits)
    );
    assert_eq!(loaded.timeline[..4], expected);
    Ok(())
}

#[test]
fn gestures_preserve_inactive_layer_and_export_snapshot() {
    let ctx = Context::default();
    let mut app = Studio::default();
    app.set_picture(
        &ctx,
        Picture::from_rgba(image::RgbaImage::new(100, 100)).unwrap(),
    );
    let center = pos2(407., 369.);
    drag(&ctx, &mut app, center, pos2(475., 369.));
    let bg = app.visible_photo().unwrap().picture.placement;
    assert!((bg.x - 60.).abs() < 0.1);
    click(&ctx, &mut app, 100., 99.);
    assert!(app.layer == Layer::Mouth);

    // Bottom-right corner at 100%, then the rotation handle at 50%.
    let corner = vec2(144., 105.) * (382. / 270.);
    drag(&ctx, &mut app, center + corner, center + corner * 0.5);
    let radius = corner.y * 0.5 + 24.;
    drag(
        &ctx,
        &mut app,
        center - vec2(0., radius),
        center + vec2(radius, 0.),
    );
    drag(&ctx, &mut app, center, center + vec2(0., 38.2));
    let (settings, photo) = app.export_snapshot();
    let mouth = settings.placement;
    assert!((mouth.angle - 90.).abs() < 0.01 && (mouth.scale - 50.).abs() < 0.01);
    assert!((mouth.x - 50.).abs() < 0.01 && (mouth.y - 60.).abs() < 0.01);
    assert_eq!(photo.as_ref().unwrap().placement, bg);

    click(&ctx, &mut app, 160., 99.);
    click(&ctx, &mut app, 740., 146.);
    let (after, reset) = app.export_snapshot();
    assert_eq!(after.placement, mouth);
    assert_eq!(reset.unwrap().placement, Placement::default());
    assert_eq!(photo.unwrap().placement, bg);
    click(&ctx, &mut app, 700., 99.);
    assert!(app.export_snapshot().1.is_none());
    click(&ctx, &mut app, 740., 146.);
    assert_eq!(app.settings.placement, Placement::default());
}

// Only the test executable accepts a scene recipe. The normal CLI remains unchanged.
#[derive(serde::Deserialize)]
struct Scene {
    audio: PathBuf,
    picture: PathBuf,
    size: [u32; 2],
    mouth: [f32; 4],
    background: [f32; 4],
    cover: bool,
    visible: bool,
    transparent: bool,
    hide_silence: bool,
    #[serde(default)]
    manual: bool,
    #[serde(default)]
    rest_probe: bool,
}
fn placement([x, y, scale, angle]: [f32; 4]) -> Placement {
    assert!((0.0..=100.0).contains(&x) && (0.0..=100.0).contains(&y));
    assert!((Placement::MIN..=Placement::MAX).contains(&scale) && angle.is_finite());
    Placement { x, y, scale, angle }
}

#[test]
#[ignore = "run with make verify-media and a fresh QA directory"]
fn export_scene() -> Result<()> {
    let dir = PathBuf::from(std::env::var_os("CARTOON_QA_DIR").context("missing CARTOON_QA_DIR")?);
    let scene: Scene = serde_json::from_slice(&fs::read(dir.join("scene.json"))?)?;
    assert!(
        scene
            .size
            .iter()
            .all(|n| (64..=1920).contains(n) && n % 2 == 0)
    );
    let clip = Clip::load(scene.audio, false)?;
    let mut app = Studio::default();
    let mut bg = Picture::open(&scene.picture)?;
    bg.placement = placement(scene.background);
    bg.fit = if scene.cover {
        Fit::Cover
    } else {
        Fit::Contain
    };
    let ctx = Context::default();
    app.set_picture(&ctx, bg);
    app.settings = Settings {
        width: scene.size[0],
        height: scene.size[1],
        placement: placement(scene.mouth),
        format: if scene.transparent {
            Format::Mov
        } else {
            Format::Mp4
        },
        hide_silence: scene.hide_silence,
        ..Default::default()
    };
    if !scene.visible {
        click(&ctx, &mut app, 700., 99.);
    }
    app.install_clip(Some(Arc::new(clip)), 0.);
    if scene.rest_probe {
        let samples = app.clip.as_ref().unwrap().stereo.len() / 2;
        app.edits
            .assign(12..13, app.settings.fps, samples, Some(Some(Pose::Rest)));
        app.refresh_timeline(app.settings, true);
    }
    if scene.manual {
        let samples = app.clip.as_ref().unwrap().stereo.len() / 2;
        for (start, pose) in [(0, Some(Pose::Open)), (3, Some(Pose::Closed)), (6, None)] {
            app.edits
                .assign(start..start + 3, app.settings.fps, samples, Some(pose));
        }
        app.refresh_timeline(app.settings, true);
    }
    let project = dir.join("scene.cls");
    app.snapshot().save(&project)?;
    let loaded = Project::open(&project)?;
    assert_eq!(loaded.settings, app.settings);
    assert_eq!(
        loaded.photo.as_ref().unwrap().pixels.data(),
        app.photo.as_ref().unwrap().picture.pixels.data()
    );
    let saved_clip = loaded.clip.as_ref().unwrap();
    assert_eq!(saved_clip.stereo, app.clip.as_ref().unwrap().stereo);
    assert_eq!(loaded.edits, app.edits);
    assert_eq!(
        saved_clip.edited_timeline(loaded.settings, &loaded.edits),
        app.timeline
    );
    if scene.hide_silence {
        let filtered = saved_clip.reanalyze(true)?;
        assert!(filtered.filtered);
        assert_eq!(filtered.stereo, saved_clip.stereo);
    }
    let mut restored = Studio::default();
    restored.restore(&ctx, Some(project), loaded);
    assert_eq!(restored.timeline, app.timeline);
    let clip = restored.clip.as_ref().unwrap();
    let (settings, photo) = restored.export_snapshot();
    assert_eq!(photo.is_some(), scene.visible);
    let out = dir.join(format!("scene.{}", settings.extension()));
    clip.export(&out, settings, photo.as_ref(), &restored.edits)
}

#[test]
#[ignore = "set CLS_VAD_INPUT and a fresh CLS_VAD_DIR for end-to-end testing"]
fn toggle_speech_detection() -> Result<()> {
    let source = PathBuf::from(std::env::var_os("CLS_VAD_INPUT").context("missing input")?);
    let dir = PathBuf::from(std::env::var_os("CLS_VAD_DIR").context("missing output folder")?);
    fs::create_dir(&dir)?;
    for filtered in [false, true] {
        check_speech_toggle(
            source.clone(),
            dir.join(if filtered { "hp" } else { "original" }),
            filtered,
        )?;
    }
    Ok(())
}

fn check_speech_toggle(source: PathBuf, dir: PathBuf, filtered: bool) -> Result<()> {
    fs::create_dir(&dir)?;
    let ctx = Context::default();
    let mut app = Studio::default();
    let wait = |app: &mut Studio| -> Result<()> {
        let start = std::time::Instant::now();
        while app.job.is_some() {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(90), "timeout");
            app.tick(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        anyhow::ensure!(!app.error, "{}", app.status);
        Ok(())
    };
    app.filter = filtered;
    app.open(source);
    wait(&mut app)?;
    assert_eq!(app.clip.as_ref().unwrap().filtered, filtered);
    assert!(!app.settings.detect_speech && !app.clip.as_ref().unwrap().has_vad());
    let before = app.snapshot();
    let old = app.timeline.clone();
    click(&ctx, &mut app, 838., 270.);
    wait(&mut app)?;
    assert!(app.settings.detect_speech && app.clip.as_ref().unwrap().has_vad());
    assert_eq!(before.position, app.position);
    assert_eq!(before.edits, app.edits);
    let new = app.timeline.clone();
    click(&ctx, &mut app, 76., 722.);
    assert!(!app.settings.detect_speech && app.timeline == old);
    click(&ctx, &mut app, 188., 722.);
    assert!(app.settings.detect_speech && app.timeline == new);
    let path = dir.join("on.cls");
    app.snapshot().save(&path)?;
    let mut reopened = Studio::default();
    reopened.open(path);
    wait(&mut reopened)?;
    assert!(reopened.settings.detect_speech && reopened.timeline == new);
    assert_eq!(
        reopened.clip.as_ref().unwrap().stereo,
        app.clip.as_ref().unwrap().stereo
    );
    click(&ctx, &mut reopened, 838., 270.);
    assert!(!reopened.settings.detect_speech && reopened.timeline == old);
    click(&ctx, &mut reopened, 838., 270.);
    assert!(reopened.job.is_none() && reopened.timeline == new);
    let names = |v: &[Option<Pose>]| v.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>();
    fs::write(
        dir.join("frames.json"),
        serde_json::to_vec(&serde_json::json!({"off":names(&old),"on":names(&new)}))?,
    )?;
    println!(
        "frames {} changed {}",
        old.len(),
        old.iter().zip(&new).filter(|(l, r)| l != r).count()
    );
    Ok(())
}

#[test]
fn english_controls_fit_the_minimum_window() {
    let ctx = Context::default();
    let mut app = Studio::default();
    let mut frame = eframe::Frame::_new_kittest();
    let mut check = |app: &mut Studio, expected: &[&str]| {
        let mut labels = std::collections::HashSet::new();
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 900., 740.)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    let text = t.galley.text();
                    if expected.contains(&text) {
                        assert_eq!(t.galley.rows.len(), 1, "wrapped: {text}");
                        assert!(
                            s.clip_rect
                                .expand(1.)
                                .contains_rect(Rect::from_min_size(t.pos, t.galley.size())),
                            "clipped: {text}"
                        );
                        labels.insert(text.to_string());
                    }
                }
            }
        }
        for &label in expected {
            assert!(labels.contains(label), "missing: {label}");
        }
    };
    check(
        &mut app,
        &[
            "Untitled",
            "Bend",
            "Project ⏷",
            "Save",
            "Open audio",
            "Settings",
            "Mouth style",
            "Procedural",
            "Procedural",
            "Toon",
            "Comic",
            "MouthPark",
            "Cutout",
            "Enhanced articulation",
            "Speech detection",
            "Hide mouth during pauses",
            "Export format",
            "Drop media or a .cls file",
            "Export video",
            "Undo",
            "Redo",
        ],
    );
    app.install_clip(Some(Arc::new(Clip::test_clip())), 0.);
    app.set_picture(
        &ctx,
        Picture::from_rgba(image::RgbaImage::new(8, 8)).unwrap(),
    );
    app.track.open = true;
    app.settings.format = Format::Png;
    check(
        &mut app,
        &[
            "Layer",
            "Image",
            "Mouth",
            "Hide image",
            "Fit",
            "Fill",
            "Angle",
            "Scale",
            "Reset",
            "Play",
            "Go to start",
            "Visemes",
            "Close lips",
            "Hide",
            "Revert",
            "Revert all",
            "Delete",
            "Fit all",
            "Export PNG sequence",
        ],
    );
    app.select_layer(Layer::Eyes);
    app.settings.eyes.as_mut().unwrap().expression = crate::eyes::Expression::Suspicious;
    check(
        &mut app,
        &[
            "Suspicious  ⏷",
            "Spacing",
            "Eyes",
            "Hide eyes",
            "Reset",
            "Image",
            "Mouth",
        ],
    );
    app.request(&ctx, Action::New);
    check(
        &mut app,
        &["Save changes to this project?", "Don't save", "Cancel"],
    );
}

#[test]
fn eyes_layer_gestures_visibility_and_history() {
    use crate::eyes::{Expression, Eyes};
    let ctx = Context::default();
    let mut app = Studio::default();
    let initial = app.snapshot();
    assert!(app.settings.eyes.is_none());
    click(&ctx, &mut app, 236., 99.);
    assert!(app.layer == Layer::Eyes);
    assert_eq!(app.settings.eyes, Some(Eyes::default()));
    click(&ctx, &mut app, 76., 722.);
    assert!(app.snapshot().same_content(&initial));
    click(&ctx, &mut app, 188., 722.);
    assert!(app.layer == Layer::Eyes);
    app.set_picture(
        &ctx,
        Picture::from_rgba(image::RgbaImage::new(100, 100)).unwrap(),
    );
    click(&ctx, &mut app, 236., 99.);
    let center = pos2(407., 369.);
    drag(&ctx, &mut app, pos2(407., 178. + 382. * 0.17), center);
    let place = app.settings.eyes.unwrap().placement;
    assert!((place.y - 50.).abs() < 0.1);
    let corner = vec2(132., 52.) * (382. / 270. * 0.85);
    drag(&ctx, &mut app, center + corner, center + corner * 0.5);
    assert!((app.settings.eyes.unwrap().placement.scale - 42.5).abs() < 0.1);
    let radius = corner.y * 0.5 + 24.;
    drag(
        &ctx,
        &mut app,
        center - vec2(0., radius),
        center + vec2(radius, 0.),
    );
    let moved = app.settings.eyes.unwrap().placement;
    assert!((moved.angle - 90.).abs() < 0.1);
    assert_eq!(app.settings.placement, Placement::default());
    assert_eq!(
        app.visible_photo().unwrap().picture.placement,
        Placement::default()
    );
    drag(&ctx, &mut app, pos2(640., 146.), pos2(590., 146.));
    assert_eq!(app.settings.eyes.unwrap().spacing, 75);
    assert_eq!(app.settings.eyes.unwrap().placement, moved);
    click(&ctx, &mut app, 76., 722.);
    assert_eq!(app.settings.eyes.unwrap().spacing, 100);
    click(&ctx, &mut app, 188., 722.);
    assert_eq!(app.settings.eyes.unwrap().spacing, 75);
    click(&ctx, &mut app, 575., 99.);
    assert!(
        Expression::ALL
            .into_iter()
            .all(|e| app.eye_thumbnails.contains_key(&e))
    );
    click(&ctx, &mut app, 690., 242.);
    let chosen = app.settings.eyes.unwrap();
    assert_eq!(chosen.expression, Expression::Unimpressed);
    assert_eq!(chosen.placement, moved);
    assert_eq!(chosen.spacing, 75);
    click(&ctx, &mut app, 76., 722.);
    assert_eq!(app.settings.eyes.unwrap().expression, Expression::Friendly);
    click(&ctx, &mut app, 188., 722.);
    assert_eq!(app.settings.eyes.unwrap(), chosen);
    click(&ctx, &mut app, 700., 99.);
    assert!(!app.export_snapshot().0.eyes.unwrap().visible && app.layer == Layer::Mouth);
    click(&ctx, &mut app, 239., 99.);
    assert_eq!(app.settings.eyes.unwrap(), chosen);
    click(&ctx, &mut app, 740., 146.);
    assert_eq!(
        app.settings.eyes.unwrap().placement,
        Eyes::default().placement
    );
    assert_eq!(app.settings.eyes.unwrap().expression, chosen.expression);
    assert_eq!(app.settings.eyes.unwrap().spacing, 100);
    click(&ctx, &mut app, 760., 99.);
    assert!(app.settings.eyes.is_none() && app.layer == Layer::Mouth);
    assert!(app.visible_photo().is_some());
}

#[test]
fn procedural_toggle_undo_and_switch_style() {
    let ctx = Context::default();
    let mut app = Studio::default();
    click(&ctx, &mut app, 850., 188.);
    assert_eq!(app.settings.style, Style::Toon);
    assert!(!app.settings.procedural);
    click(&ctx, &mut app, 1018., 151.);
    assert!(app.settings.procedural && app.procedural_texture.is_some());
    click(&ctx, &mut app, 76., 722.);
    assert!(!app.settings.procedural);
    click(&ctx, &mut app, 188., 722.);
    assert!(app.settings.procedural);
    click(&ctx, &mut app, 902., 188.);
    assert_eq!(app.settings.style, Style::Comic);
    for (x, style) in [
        (902., Style::Comic),
        (980., Style::MouthPark),
        (1050., Style::Cutout),
        (850., Style::Toon),
    ] {
        click(&ctx, &mut app, x, 188.);
        assert!(app.settings.procedural);
        assert_eq!(app.settings.style, style);
        let ((rendered, _), _) = app.procedural_texture.as_ref().unwrap();
        assert_eq!(*rendered, style);
    }
    click(&ctx, &mut app, 1018., 151.);
    assert!(!app.settings.procedural);
}

#[test]
#[ignore = "set CLS_TOON_INPUT to an existing Toon project and CLS_TOON_DIR to a fresh directory"]
fn switch_legacy_toon_to_procedural() -> Result<()> {
    let input = PathBuf::from(std::env::var("CLS_TOON_INPUT")?);
    let dir = PathBuf::from(std::env::var("CLS_TOON_DIR")?);
    fs::create_dir(&dir)?;
    let ctx = Context::default();
    let mut app = Studio::default();
    let old = Project::open(&input)?;
    assert!(!old.settings.procedural && old.settings.style == Style::Toon);
    assert!(!old.clip.as_ref().unwrap().has_curves());
    app.restore(&ctx, Some(input), old);
    let samples = app.clip.as_ref().unwrap().stereo.len() / 2;
    app.edits
        .assign(3..5, app.settings.fps, samples, Some(Some(Pose::L)));
    app.refresh_timeline(app.settings, true);
    let before = app.timeline.clone();
    click(&ctx, &mut app, 1018., 151.);
    let start = std::time::Instant::now();
    while app.job.is_some() {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(60),
            "analysis timeout"
        );
        app.tick(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    anyhow::ensure!(!app.error, "{}", app.status);
    assert!(app.settings.procedural);
    assert_eq!(before, app.timeline);
    let path = dir.join("toon.cls");
    app.snapshot().save(&path)?;
    let project = Project::open(&path)?;
    assert_eq!(project.settings, app.settings);
    assert_eq!(project.edits, app.edits);
    assert!(project.clip.as_ref().unwrap().has_curves());
    click(&ctx, &mut app, 76., 722.);
    assert!(!app.settings.procedural);
    click(&ctx, &mut app, 188., 722.);
    assert!(app.settings.procedural);
    click(&ctx, &mut app, 1018., 151.);
    click(&ctx, &mut app, 1018., 151.);
    assert!(app.job.is_none() && app.settings.procedural);
    Ok(())
}

#[test]
fn mouth_bend_follows_history_and_project_without_moving_the_eyes() -> Result<()> {
    let ctx = Context::default();
    let mut app = Studio::default();
    app.settings.eyes = Some(Default::default());
    let original = app.settings;
    drag(&ctx, &mut app, pos2(640., 146.), pos2(520., 146.));
    assert_eq!(app.settings.bend, -60);
    assert_eq!(app.settings.eyes, original.eyes);
    assert_eq!(app.settings.placement, original.placement);
    assert_eq!(app.texture_bend, -60);
    click(&ctx, &mut app, 76., 722.);
    assert_eq!(app.settings, original);
    click(&ctx, &mut app, 188., 722.);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bend.cls");
    app.snapshot().save(&path)?;
    assert_eq!(Project::open(&path)?.settings.bend, -60);
    click(&ctx, &mut app, 236., 99.);
    click(&ctx, &mut app, 740., 146.);
    assert_eq!(app.settings.bend, -60);
    click(&ctx, &mut app, 100., 99.);
    click(&ctx, &mut app, 740., 146.);
    assert_eq!(app.settings.bend, 0);
    app.settings.bend = 101;
    assert!(app.snapshot().save(&path).is_err());
    assert_eq!(Project::open(&path)?.settings.bend, -60);
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg"]
fn replace_selected_video() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ролик.mp4");
    let mut app = Studio::default();
    app.settings.format = Format::Mp4;
    app.settings.width = 160;
    app.settings.height = 90;
    app.settings.fps = 10;
    let clip = Arc::new(Clip::test_clip());
    clip.export(&path, app.settings, None, &Edits::default())?;
    let previous = fs::read(&path)?;
    // A previous interrupted export may have left its staging directory behind.
    let stale = dir
        .path()
        .join(format!(".cartoon-export-{}", std::process::id()));
    fs::create_dir(&stale)?;
    app.settings.color = [239, 0, 20];
    app.export_selection(clip.clone(), path.clone());
    let done = app.job.take().unwrap().recv()??;
    assert!(matches!(done, Done::Saved(out, _) if out == path));
    let video = fs::read(&path)?;
    assert!(stale.is_dir());
    assert_ne!(previous, video);
    let rgb = crate::execute(
        crate::ffmpeg()?
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args([
                "-frames:v",
                "1",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ]),
    )?;
    assert_eq!(rgb.len(), 160 * 90 * 3);
    for (decoded, expected) in rgb[..3].iter().zip(app.settings.color) {
        assert!(
            decoded.abs_diff(expected) < 8,
            "wrong replacement color: {:?}",
            &rgb[..3]
        );
    }
    assert_eq!(&video[4..8], b"ftyp");
    app.settings.procedural = true;
    app.export_selection(clip, path.clone());
    assert!(app.job.take().unwrap().recv()?.is_err());
    assert_eq!(fs::read(path)?, video);
    Ok(())
}

#[test]
fn replace_only_the_file_selected_in_the_dialog() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mouth.dat");
    fs::write(&path, b"previous")?;
    let mut app = Studio::default();
    let clip = Arc::new(Clip::test_clip());
    app.settings.format = Format::Dat;
    app.export_selection(clip.clone(), dir.path().join("mouth"));
    assert!(app.job.take().unwrap().recv()?.is_err());
    assert_eq!(fs::read(&path)?, b"previous");
    app.export_selection(clip.clone(), path.clone());
    let done = app.job.take().unwrap().recv()??;
    assert!(matches!(done, Done::Saved(out, _) if out == path));
    let dat = fs::read(&path)?;
    assert!(dat.starts_with(b"MohoSwitch1"));
    app.settings.format = Format::Png;
    app.export_selection(clip, dir.path().to_owned());
    assert!(app.job.take().unwrap().recv()?.is_err());
    assert_eq!(fs::read(path)?, dat);
    Ok(())
}

#[cfg(windows)]
#[test]
fn locked_export_reports_the_destination_and_preserves_original() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("locked.dat");
    fs::write(&path, b"previous")?;
    let _lock = fs::File::options().read(true).share_mode(1).open(&path)?;
    let mut app = Studio::default();
    app.settings.format = Format::Dat;
    app.export_selection(Arc::new(Clip::test_clip()), path.clone());
    let ctx = Context::default();
    let start = std::time::Instant::now();
    while app.job.is_some() {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(10), "export timeout");
        app.tick(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error);
    assert_eq!(fs::read(&path)?, b"previous");
    assert_eq!(app.export_notice.as_ref(), Some(&app.status));
    assert!(app.status.contains("locked.dat"), "{}", app.status);
    let mut frame = eframe::Frame::_new_kittest();
    let mut output = ctx.run_ui(RawInput::default(), |ui| app.ui(ui, &mut frame));
    output.textures_delta.clear();
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    Ok(())
}

#[cfg(windows)]
#[test]
fn export_retries_a_brief_windows_lock() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("brief.dat");
    fs::write(&path, b"previous")?;
    let lock = fs::File::options().read(true).share_mode(1).open(&path)?;
    let mut app = Studio::default();
    app.settings.format = Format::Dat;
    app.export_selection(Arc::new(Clip::test_clip()), path.clone());
    std::thread::sleep(Duration::from_millis(200));
    drop(lock);
    app.job
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(5))??;
    assert!(fs::read(path)?.starts_with(b"MohoSwitch1"));
    Ok(())
}

pub(super) fn click_label(ctx: &Context, app: &mut Studio, name: &str) {
    let mut frame = eframe::Frame::_new_kittest();
    let mut target = None;
    for _ in 0..4 {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 1130., 760.)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text() == name
            {
                target = Some(t.pos + t.galley.size() * 0.5);
            }
        }
    }
    let pos = target.unwrap_or_else(|| panic!("Missing control {name}"));
    if name == "Cancel" && app.export_target.is_some() {
        assert!(
            rect(830., 670., 256., 46.).contains(pos),
            "Cancel outside export area: {pos:?}"
        );
    }
    click(ctx, app, pos.x, pos.y);
}

#[test]
fn about_and_low_space_dialogs() -> Result<()> {
    let ctx = Context::default();
    let mut app = Studio::default();
    click(&ctx, &mut app, 748., 38.);
    click_label(&ctx, &mut app, "About");
    assert!(app.about);
    click_label(&ctx, &mut app, "Close");
    assert!(!app.about);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("output.dat");
    let clip = Arc::new(Clip::test_clip());
    app.settings.format = Format::Dat;
    app.export_with_space(clip.clone(), path.clone(), Some(0));
    assert!(app.job.is_none());
    click_label(&ctx, &mut app, "Cancel");
    assert!(app.space_warning.is_none() && !path.exists());
    app.export_with_space(clip, path.clone(), Some(0));
    click_label(&ctx, &mut app, "Export anyway");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.job.is_some() {
        assert!(std::time::Instant::now() < deadline);
        app.tick(&ctx);
    }
    assert!(fs::read(path)?.starts_with(b"MohoSwitch1"));
    Ok(())
}

#[test]
fn cancel_button_works_during_disabled_editor() {
    let ctx = Context::default();
    let mut app = Studio::default();
    let progress = Arc::new(Progress::default());
    let (tx, rx) = mpsc::channel();
    app.job = Some(rx);
    app.export_target = Some((PathBuf::from("out.mp4"), progress.clone()));
    click_label(&ctx, &mut app, "Cancel");
    assert!(progress.cancelled());
    tx.send(Err(anyhow::anyhow!("cancelled"))).ok();
    app.tick(&ctx);
    assert_eq!(app.status, "Export cancelled");
    assert!(!app.error && app.export_notice.is_none());
}

#[test]
#[ignore = "requires FFmpeg"]
fn cancel_active_video_keeps_original() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("existing.mp4");
    fs::write(&path, b"previous")?;
    let mut app = Studio::default();
    app.settings.format = Format::Mp4;
    app.settings.width = 1280;
    app.settings.height = 720;
    app.settings.fps = 60;
    app.export_selection(Arc::new(Clip::test_clip()), path.clone());
    let p = &app.export_target.as_ref().unwrap().1;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while p.percent() == 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    p.cancel();
    assert!(p.cancelled());
    assert!(
        app.job
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))?
            .is_err()
    );
    assert_eq!(fs::read(path)?, b"previous");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn cancel_active_png_leaves_no_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sequence");
    let mut app = Studio::default();
    app.settings.format = Format::Png;
    app.settings.fps = 60;
    app.settings.width = 160;
    app.settings.height = 90;
    let mut clip = Clip::test_clip();
    clip.stereo.resize(96000 * 10, 0.);
    app.export_selection(Arc::new(clip), path.clone());
    let p = &app.export_target.as_ref().unwrap().1;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while p.percent() == 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    p.cancel();
    assert!(p.cancelled());
    assert!(
        app.job
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))?
            .is_err()
    );
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
fn full_hd_controls_fit_at_windows_scales() {
    for dpi in [1., 1.25, 1.5, 2.] {
        let ctx = Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut app = Studio::default();
        app.install_clip(Some(Arc::new(Clip::test_clip())), 0.);
        app.track.open = true;
        let mut last = std::collections::HashMap::new();
        // Full HD minus taskbar and title bar, followed by a larger viewport.
        for pixels in [
            vec2(1920., 1080. - 80. * dpi),
            vec2(600., 420.) * dpi,
            vec2(2560., 1700.),
        ] {
            for _ in 0..5 {
                let mut input = RawInput::default();
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                input.screen_rect = Some(Rect::from_min_size(
                    Pos2::ZERO,
                    pixels / (dpi * ctx.zoom_factor()),
                ));
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
                last.clear();
                for s in &out.shapes {
                    if let egui::Shape::Text(t) = &s.shape {
                        last.insert(
                            t.galley.text().to_string(),
                            Rect::from_min_size(t.pos, t.galley.size()),
                        );
                    }
                }
            }
            let bounds = Rect::from_min_size(Pos2::ZERO, pixels / ctx.pixels_per_point());
            for label in [
                "Open audio",
                "Play",
                "Visemes",
                "Export video",
                "Paste",
                "Save",
            ] {
                let control = last
                    .get(label)
                    .unwrap_or_else(|| panic!("missing {label} at {dpi}"));
                assert!(
                    bounds.contains_rect(*control),
                    "{label} at {dpi}: {control:?} outside {bounds:?}"
                );
            }
            assert!(
                last["Paste"].bottom() < last["Export video"].top(),
                "scale {dpi}: {:?} vs {:?}",
                last["Paste"],
                last["Export video"]
            );
            let button = if app.settings.format == Format::Mp4 {
                "MOV"
            } else {
                "MP4"
            };
            let pos = last[button].center();
            let previous = app.settings.format;
            for pressed in [false, true, false] {
                let mut input = RawInput {
                    screen_rect: Some(bounds),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                input.events = vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ];
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
            }
            assert_ne!(previous, app.settings.format);
        }
        assert!((ctx.pixels_per_point() - dpi).abs() < 0.001);
    }
}
