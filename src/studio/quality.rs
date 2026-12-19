//! Test-only access to the editor timeline, without starting the GUI or rendering.
use super::vad;
use super::*;
use std::time::Instant;

// Experimental preprocessing applies only to ONNX input. The original PCM
// still drives pause detection, enhancement and the editor's audio output.
fn denoised(path: &Path) -> Result<Clip> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-af",
            "highpass=f=120:p=2,afftdn=nr=12:nf=-35:tn=1",
        ]);
    let mono = decode_pcm(cmd, true, false)?;
    let a = neural::analyze(&mono)?;
    Ok(Clip {
        path: path.to_path_buf(),
        stereo: decode(path, false, false)?,
        poses: a.poses,
        mouthpark: a.mouthpark,
        transitions: a.transitions,
        filtered: true,
        vad: Default::default(),
    })
}

#[test]
#[ignore = "run via scripts/measure_sync.py with local fixtures"]
fn sample() -> Result<()> {
    let path = PathBuf::from(std::env::var_os("CLS_SAMPLE").context("missing sample")?);
    let reference = std::env::var_os("CLS_REFERENCE").filter(|p| !p.is_empty());
    let output = PathBuf::from(std::env::var_os("CLS_RESULT").context("missing output")?);
    let mut runs = Vec::new();
    let vad = if let Some(model) = std::env::var_os("CLS_VAD").filter(|p| !p.is_empty()) {
        let start = Instant::now();
        let model = Path::new(&model);
        let raw = vad::predict(model, &decode(&path, true, false)?)?;
        let filtered = vad::predict(model, &decode(&path, true, true)?)?;
        ensure!(raw.len() == filtered.len(), "VAD length mismatch");
        Some((raw, filtered, start.elapsed().as_secs_f64() * 1000.))
    } else {
        None
    };
    let preview_settings = Settings {
        width: 480,
        height: 270,
        color: [255, 225, 182],
        ..Default::default()
    };
    let mut expected = None;
    for profile in ["original", "hp", "denoise"] {
        let start = Instant::now();
        let clip = match profile {
            "denoise" => denoised(&path)?,
            _ => Clip::load(path.clone(), profile == "hp")?,
        };
        let load_ms = start.elapsed().as_secs_f64() * 1000.;
        let frames = clip.frames(24);
        if profile == "original"
            && let Some(pgo) = &reference
        {
            expected = Some(crate::pgo::parse(&fs::read(pgo)?, frames)?);
        }
        let mut tracks = serde_json::Map::new();
        if profile == "original" {
            tracks.insert(
                "raw".into(),
                serde_json::to_value(neural::at_24_fps(&clip.poses, frames))?,
            );
        }
        for (name, enhanced) in [("default", false), ("enhanced", true)] {
            let settings = Settings {
                enhanced,
                ..Default::default()
            };
            let poses = clip.timeline(settings);
            let visible: Vec<_> = poses
                .iter()
                .map(|p| p.map(|pose| output::moho_name(Some(pose))))
                .collect();
            tracks.insert(name.into(), serde_json::to_value(visible)?);
        }
        let mut demo = None;
        if let Some((raw, filtered, _)) = &vad
            && profile != "denoise"
        {
            let poses = clip.timeline(Settings::default());
            for (mode, strict) in [("strict", true), ("vad", false)] {
                let scores = if profile == "hp" { filtered } else { raw };
                let mask = vad::mask(scores, frames, strict);
                let visible: Vec<_> = poses
                    .iter()
                    .zip(&mask)
                    .map(|(p, &off)| {
                        if off {
                            None
                        } else {
                            p.map(|pose| output::moho_name(Some(pose)))
                        }
                    })
                    .collect();
                tracks.insert(mode.into(), serde_json::to_value(visible)?);
                if profile == "hp"
                    && !strict
                    && let Some(dir) = std::env::var_os("CLS_PREVIEW").filter(|p| !p.is_empty())
                {
                    clip.vad.set(vad::pauses(scores, false)).expect("new clip");
                    let s = Settings {
                        detect_speech: true,
                        ..preview_settings
                    };
                    clip.export(&Path::new(&dir).join("vad.mp4"), s, None, &Edits::default())?;
                    demo = Some(PathBuf::from(dir));
                }
            }
        }
        if let Some(dir) = std::env::var_os("CLS_PREVIEW").filter(|p| !p.is_empty())
            && (profile != "denoise" || vad.is_none())
        {
            let dir = PathBuf::from(dir);
            let settings = preview_settings;
            clip.export(
                &dir.join(format!("{profile}.mp4")),
                settings,
                None,
                &Edits::default(),
            )?;
            if profile == "original" {
                let mut edits = Edits::default();
                for (i, &pose) in expected
                    .as_ref()
                    .context("preview requires PGO")?
                    .iter()
                    .enumerate()
                {
                    edits.assign(i..i + 1, 24, clip.stereo.len() / 2, Some(Some(pose)));
                }
                clip.export(&dir.join("reference.mp4"), settings, None, &edits)?;
            }
        }
        runs.push(serde_json::json!({"profile":profile,"load_ms":load_ms,
            "seconds":clip.duration(),"tracks":tracks}));
        if let Some(dir) = demo {
            let path = dir.join("scared-vad.cls");
            let project = project::Project {
                position: clip.duration().min(2.5),
                filter: clip.filtered,
                clip: Some(std::sync::Arc::new(clip)),
                settings: Settings {
                    detect_speech: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            project.save(&path)?;
            let loaded = project::Project::open(&path)?;
            ensure!(
                loaded.edits.is_empty() && loaded.settings.detect_speech && loaded.filter,
                "VAD preview did not round-trip"
            );
        }
    }
    let vad =
        vad.map(|(raw, hp, elapsed)| serde_json::json!({"original":raw,"hp":hp,"load_ms":elapsed}));
    let file = fs::File::create_new(output)?;
    serde_json::to_writer(
        file,
        &serde_json::json!({"reference":expected,"runs":runs,"vad":vad}),
    )?;
    Ok(())
}
