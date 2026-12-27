//! Portable .cls projects. Read only the named entries, never extract paths to disk.
use super::{
    Clip, Settings,
    edits::{Edits, Span},
};
use crate::{
    Pose,
    picture::{Fit, Picture},
    placement::Placement,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use tempfile::NamedTempFile;
use tiny_skia::{IntSize, Pixmap};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const VERSION: u32 = 5;
const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
const MAX_PCM: u64 = 512 * 1024 * 1024;

// Stable IDs independent of Rust discriminants and the separate PGO/JSON vocabulary.
pub(crate) const POSES: [Pose; 15] = [
    Pose::Rest,
    Pose::Closed,
    Pose::Other,
    Pose::Open,
    Pose::E,
    Pose::O,
    Pose::U,
    Pose::Teeth,
    Pose::L,
    Pose::Pucker,
    Pose::Rr,
    Pose::Uh,
    Pose::Clenched,
    Pose::Hush,
    Pose::Medium,
];

#[derive(Default, Clone)]
pub struct Project {
    pub edits: Edits,
    pub settings: Settings,
    pub clip: Option<Arc<Clip>>,
    pub photo: Option<Picture>,
    pub visible: bool,
    pub editing_photo: bool,
    pub editing_eyes: bool,
    pub filter: bool,
    pub position: f64,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    editing_eyes: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    edits: Vec<Span>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    eye_edits: Vec<Span<crate::eyes::EyePose>>,
    format: u32,
    settings: Settings,
    audio: Option<Audio>,
    photo: Option<Photo>,
    filter: bool,
    position: f64,
}
#[derive(Serialize, Deserialize)]
struct Audio {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mouth_curves: Option<Vec<[f32; 3]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vad_pauses: Option<Vec<bool>>,
    name: String,
    poses: Vec<u8>,
    refined: Vec<u8>,
    transitions: Vec<usize>,
}
#[derive(Serialize, Deserialize)]
struct Photo {
    width: u32,
    height: u32,
    fit: Fit,
    placement: Placement,
    visible: bool,
    editing: bool,
}

impl Audio {
    fn validate_tracks(&self, samples: usize) -> Result<()> {
        ensure!(
            self.vad_pauses
                .as_ref()
                .is_none_or(|v| v.len() == samples.div_ceil(1536)),
            "The VAD mask length does not match the audio"
        );
        if let Some(curves) = &self.mouth_curves {
            ensure!(
                !curves.is_empty()
                    && curves.len().abs_diff(self.refined.len()) <= 1
                    && curves.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
                "Invalid mouth curves"
            );
        }
        let frames = samples.div_ceil(960);
        ensure!(
            !self.poses.is_empty()
                && self.poses.len().abs_diff(frames) <= 1
                && self.refined.len() == self.poses.len(),
            "The analysis length does not match the audio"
        );
        ensure!(
            self.transitions.windows(2).all(|s| s[0] < s[1])
                && self
                    .transitions
                    .iter()
                    .all(|&hop| hop < 2 * self.poses.len()),
            "Invalid sound boundaries"
        );
        Ok(())
    }
}

fn encode(track: &[Pose]) -> Vec<u8> {
    track
        .iter()
        .map(|p| POSES.iter().position(|v| v == p).expect("registered pose") as u8)
        .collect()
}
fn decode(ids: Vec<u8>) -> Result<Vec<Pose>> {
    ids.into_iter()
        .map(|i| {
            POSES
                .get(i as usize)
                .copied()
                .context("Unknown mouth pose in the project")
        })
        .collect()
}

pub(super) fn validate_placement(p: Placement) -> Result<()> {
    ensure!(
        (0.0..=100.0).contains(&p.x)
            && (0.0..=100.0).contains(&p.y)
            && (Placement::MIN..=Placement::MAX).contains(&p.scale)
            && (-180.0..=180.0).contains(&p.angle),
        "Invalid layer transform"
    );
    Ok(())
}

fn file_version(settings: Settings, edits: &[Span], animated: bool) -> u32 {
    if animated {
        VERSION
    } else if settings.eyes.is_some() {
        4
    } else if settings.detect_speech {
        3
    } else if edits.is_empty() {
        1
    } else {
        2
    }
}

impl Manifest {
    fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.format, 1..=VERSION),
            "Project format version {} is not supported",
            self.format
        );
        ensure!(
            (self.edits.is_empty() || self.audio.is_some())
                && (self.eye_edits.is_empty()
                    || (self.settings.eyes.is_some() && self.audio.is_some()))
                && self.format
                    == file_version(self.settings, &self.edits, !self.eye_edits.is_empty())
                && self
                    .audio
                    .as_ref()
                    .is_none_or(|a| a.vad_pauses.is_some() == self.settings.detect_speech),
            "The timeline data does not match the project format"
        );
        let s = self.settings;
        ensure!(
            self.audio
                .as_ref()
                .is_none_or(|a| a.mouth_curves.is_some() == s.procedural),
            "Procedural animation requires a matching curve track"
        );
        ensure!(
            (1..=60).contains(&s.fps)
                && [s.width, s.height]
                    .iter()
                    .all(|n| (64..=1920).contains(n) && n % 2 == 0),
            "Invalid video settings"
        );
        validate_placement(s.placement)?;
        ensure!((-100..=100).contains(&s.bend), "Invalid mouth bend");
        ensure!(
            !self.editing_eyes
                || (s.eyes.is_some_and(|e| e.visible)
                    && !self.photo.as_ref().is_some_and(|p| p.editing)),
            "Invalid active eyes layer"
        );
        if let Some(eyes) = s.eyes {
            validate_placement(eyes.placement)?;
            ensure!(
                (crate::eyes::MIN_SPACING..=crate::eyes::MAX_SPACING).contains(&eyes.spacing),
                "Invalid eye spacing"
            );
        }
        ensure!(
            self.position.is_finite() && self.position >= 0.,
            "Invalid playback position"
        );
        if let Some(photo) = &self.photo {
            validate_placement(photo.placement)?;
            ensure!(
                (1..=4096).contains(&photo.width) && (1..=4096).contains(&photo.height),
                "Invalid background dimensions"
            );
            ensure!(
                !photo.editing || photo.visible,
                "Show the background image before editing it"
            );
        }
        if let Some(audio) = &self.audio {
            ensure!(
                !audio.name.is_empty()
                    && audio.name.len() <= 1024
                    && !audio.name.contains(['/', '\\', ':', '\0'])
                    && !matches!(audio.name.as_str(), "." | ".."),
                "Invalid audio filename"
            );
        }
        Ok(())
    }
}

fn read_entry(archive: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let file = archive
        .by_name(name)
        .with_context(|| format!("The project is missing {name}"))?;
    let size = file.size();
    ensure!(size <= limit, "Project entry {name} is too large");
    let mut data = Vec::new();
    file.take(size + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 == size,
        "Invalid size for project entry {name}"
    );
    Ok(data)
}

impl Project {
    pub fn same_clip(&self, other: &Self) -> bool {
        match (&self.clip, &other.clip) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    pub fn same_content(&self, other: &Self) -> bool {
        // Seeking and layer selection alone should not trigger a discard prompt.
        self.edits == other.edits
            && self.settings == other.settings
            && self.filter == other.filter
            && self.same_clip(other)
            && match (&self.photo, &other.photo) {
                (Some(a), Some(b)) => {
                    Arc::ptr_eq(&a.pixels, &b.pixels)
                        && a.placement == b.placement
                        && a.fit == b.fit
                        && self.visible == other.visible
                }
                (None, None) => true,
                _ => false,
            }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(is_project(path), "Use the .cls file extension");
        let manifest = Manifest {
            editing_eyes: self.editing_eyes,
            format: file_version(self.settings, &self.edits.mouth, self.edits.has_eyes()),
            eye_edits: self.edits.eyes.as_ref().clone(),
            edits: self.edits.for_project(self.settings.hide_silence),
            settings: self.settings,
            filter: self.filter,
            position: self.position,
            audio: self.clip.as_ref().map(|c| Audio {
                mouth_curves: if self.settings.procedural {
                    c.curves.get().cloned()
                } else {
                    None
                },
                vad_pauses: if self.settings.detect_speech {
                    c.vad.get().cloned()
                } else {
                    None
                },
                name: c
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                poses: encode(&c.poses),
                refined: encode(&c.mouthpark),
                transitions: c.transitions.clone(),
            }),
            photo: self.photo.as_ref().map(|p| Photo {
                width: p.pixels.width(),
                height: p.pixels.height(),
                fit: p.fit,
                placement: p.placement,
                visible: self.visible,
                editing: self.editing_photo,
            }),
        };
        manifest.validate()?;
        if let (Some(a), Some(c)) = (&manifest.audio, &self.clip) {
            ensure!(
                !c.stereo.is_empty()
                    && c.stereo.len().is_multiple_of(2)
                    && c.stereo.iter().all(|s| s.is_finite()),
                "Invalid audio data"
            );
            a.validate_tracks(c.stereo.len() / 2)?;
        }
        self.edits
            .validate(self.clip.as_ref().map_or(0, |c| c.stereo.len() / 2))?;
        let json = serde_json::to_vec(&manifest)?;
        ensure!(
            json.len() as u64 <= MAX_MANIFEST,
            "The project contains too much analysis data"
        );
        let mut tmp = NamedTempFile::new_in(
            path.parent()
                .context("Could not determine the project folder")?,
        )?;
        let mut zip = ZipWriter::new(tmp.as_file_mut());
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        zip.start_file("project.json", opts)?;
        zip.write_all(&json)?;
        if let Some(c) = &self.clip {
            ensure!(
                c.stereo.len() as u64 * 4 <= MAX_PCM,
                "The recording is too long to save in a project"
            );
            zip.start_file("stereo.f32le", opts)?;
            c.write_pcm(&mut zip)?;
        }
        if let Some(p) = &self.photo {
            zip.start_file("photo.rgba", opts)?;
            zip.write_all(p.pixels.data())?;
        }
        zip.finish()?.sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        ensure!(
            file.metadata()?.len() <= 640 * 1024 * 1024,
            "The project file is too large"
        );
        let mut zip = ZipArchive::new(file).context("Invalid or damaged .cls file")?;
        let manifest: Manifest =
            serde_json::from_slice(&read_entry(&mut zip, "project.json", MAX_MANIFEST)?)
                .context("Could not read the project description")?;
        manifest.validate()?;
        ensure!(
            zip.len()
                == 1 + usize::from(manifest.audio.is_some())
                    + usize::from(manifest.photo.is_some()),
            "Unexpected project contents"
        );
        let mut result = Self {
            edits: Edits {
                eyes: Arc::new(manifest.eye_edits),
                ..Edits::from_project(manifest.edits)?
            },
            settings: manifest.settings,
            editing_eyes: manifest.editing_eyes,
            filter: manifest.filter,
            ..Default::default()
        };
        if let Some(a) = manifest.audio {
            let raw = read_entry(&mut zip, "stereo.f32le", MAX_PCM)?;
            ensure!(!raw.is_empty() && raw.len() % 8 == 0, "Invalid audio track");
            a.validate_tracks(raw.len() / 8)?;
            let stereo: Vec<_> = raw
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            ensure!(
                stereo.iter().all(|x| x.is_finite()),
                "The audio data is damaged"
            );
            let clip = Clip {
                curves: a
                    .mouth_curves
                    .map(std::sync::OnceLock::from)
                    .unwrap_or_default(),
                path: a.name.into(),
                stereo,
                poses: decode(a.poses)?,
                mouthpark: decode(a.refined)?,
                transitions: a.transitions,
                filtered: result.filter,
                vad: a
                    .vad_pauses
                    .map(std::sync::OnceLock::from)
                    .unwrap_or_default(),
            };
            result.edits.validate(clip.stereo.len() / 2)?;
            result.position = manifest.position.min(clip.duration());
            result.clip = Some(Arc::new(clip));
        }
        if let Some(p) = manifest.photo {
            let size =
                IntSize::from_wh(p.width, p.height).context("The background image is empty")?;
            let data = read_entry(
                &mut zip,
                "photo.rgba",
                u64::from(p.width) * u64::from(p.height) * 4,
            )?;
            ensure!(
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|[r, g, b, a]| r <= a && g <= a && b <= a),
                "Invalid background transparency"
            );
            let pixels =
                Pixmap::from_vec(data, size).context("The background image data is damaged")?;
            result.photo = Some(Picture {
                pixels: Arc::new(pixels),
                placement: p.placement,
                fit: p.fit,
            });
            result.visible = p.visible;
            result.editing_photo = p.editing;
        }
        Ok(result)
    }
}

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cls"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn eye_intervals_round_trip_and_change_png_with_a_static_mouth() -> Result<()> {
        use crate::eyes::{Expression, Eyes};
        use crate::studio::Format;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("eyes.cls");
        let mut clip = Clip::test_clip();
        clip.path = "speech.wav".into();
        let mut p = Project {
            clip: Some(Arc::new(clip)),
            ..Default::default()
        };
        p.settings.width = 160;
        p.settings.height = 90;
        p.settings.fps = 10;
        p.settings.format = Format::Png;
        p.settings.hide_silence = true;
        let mut pose = crate::eyes::EyePose::from(Eyes::default());
        pose.expression = Expression::Angry;
        pose.placement.x = 30.;
        pose.placement.y = 45.;
        pose.placement.angle = 12.;
        pose.placement.scale = 60.;
        pose.spacing = 71;
        p.edits.set_eye(2..5, 10, 48000, Some(pose));
        assert!(p.save(&path).is_err());
        p.settings.eyes = Some(Eyes::default());
        p.save(&path)?;
        let q = Project::open(&path)?;
        assert_eq!(q.edits, p.edits);
        let mut zip = ZipArchive::new(File::open(&path)?)?;
        let mut manifest: Manifest =
            serde_json::from_slice(&read_entry(&mut zip, "project.json", MAX_MANIFEST)?)?;
        assert_eq!(manifest.format, 5);
        manifest.format = 4;
        assert!(manifest.validate().is_err());
        assert_eq!(q.edits.eye_at(11, 60, 48000), None);
        assert_eq!(q.edits.eye_at(12, 60, 48000), Some(pose));
        assert_eq!(q.edits.eye_at(29, 60, 48000), Some(pose));
        assert_eq!(q.edits.eye_at(30, 60, 48000), None);
        let clip = q.clip.as_ref().unwrap();
        for visible in [true, false] {
            let mut settings = q.settings;
            settings.eyes.as_mut().unwrap().visible = visible;
            let out = dir.path().join(format!("frames-{visible}"));
            clip.export(&out, settings, None, &q.edits)?;
            let frame = |n| fs::read(out.join(format!("frame-{n:06}.png"))).unwrap();
            assert_eq!(frame(2), frame(6));
            assert_eq!(frame(3), frame(5));
            assert_eq!(frame(2) != frame(3), visible);
        }
        Ok(())
    }

    #[test]
    fn version_three_carries_vad_only_when_enabled() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("vad.cls");
        let mut clip = Clip::test_clip();
        clip.path = "speech.wav".into();
        let mut p = Project {
            clip: Some(Arc::new(clip)),
            ..Default::default()
        };
        p.settings.detect_speech = true;
        assert!(p.save(&path).is_err());
        let mut mask = vec![false; 32];
        mask[8..16].fill(true);
        p.clip.as_ref().unwrap().vad.set(mask.clone()).unwrap();
        p.edits.assign(9..14, 24, 48000, Some(Some(Pose::Open)));
        p.save(&path)?;
        let loaded = Project::open(&path)?;
        assert_eq!(loaded.edits, p.edits);
        assert!(loaded.settings.detect_speech);
        assert_eq!(loaded.clip.unwrap().vad.get(), Some(&mask));
        let mut archive = ZipArchive::new(File::open(&path)?)?;
        let mut manifest: Manifest =
            serde_json::from_slice(&read_entry(&mut archive, "project.json", MAX_MANIFEST)?)?;
        drop(archive);
        assert_eq!(manifest.format, 3);
        p.settings.eyes = Some(Default::default());
        let v4 = dir.path().join("eyes-with-vad.cls");
        p.save(&v4)?;
        let with_eyes = Project::open(&v4)?;
        assert_eq!(with_eyes.settings, p.settings);
        assert_eq!(with_eyes.edits, p.edits);
        assert_eq!(with_eyes.clip.unwrap().vad.get(), Some(&mask));
        p.settings.eyes = None;
        manifest.audio.as_mut().unwrap().vad_pauses = Some(vec![true; 31]);
        assert!(
            manifest
                .audio
                .as_ref()
                .unwrap()
                .validate_tracks(48000)
                .is_err()
        );
        manifest.audio.as_mut().unwrap().vad_pauses = None;
        assert!(manifest.validate().is_err());
        p.settings.detect_speech = false;
        p.save(&path)?;
        let mut archive = ZipArchive::new(File::open(&path)?)?;
        let m: serde_json::Value =
            serde_json::from_slice(&read_entry(&mut archive, "project.json", MAX_MANIFEST)?)?;
        assert_eq!(m["format"], 2);
        assert!(m["audio"].get("vad_pauses").is_none());
        assert!(m["settings"].get("detect_speech").is_none());
        Ok(())
    }
    #[test]
    fn portable_media_and_all_poses() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("пример.CLS");
        let mut c = Clip::test_clip();
        c.path = "missing/audio.ogg".into();
        c.poses[..15].copy_from_slice(&POSES);
        c.mouthpark[..15].copy_from_slice(&POSES);
        c.transitions = vec![5, 18];
        c.stereo[12] = -0.375;
        c.filtered = true;
        let mut pix = Pixmap::new(1, 1).unwrap();
        pix.data_mut().copy_from_slice(&[42, 20, 0, 80]);
        let mut p = Project {
            clip: Some(Arc::new(c)),
            filter: true,
            position: 0.625,
            photo: Some(Picture {
                pixels: Arc::new(pix),
                fit: Fit::Cover,
                placement: Placement {
                    angle: -12.,
                    ..Default::default()
                },
            }),
            ..Default::default()
        };
        p.settings.hide_silence = true;
        p.settings.enhanced = true;
        p.settings.format = crate::studio::Format::Mov;
        p.settings.placement.scale = 33.;
        p.settings.bend = -72;
        p.save(&file)?;
        let moved = dir.path().join("moved.cls");
        fs::rename(file, &moved)?;
        let q = Project::open(&moved)?;
        assert_eq!(q.settings, p.settings);
        assert_eq!(q.position, p.position);
        assert!(q.filter && !q.visible);
        let bg = q.photo.unwrap();
        assert_eq!(bg.pixels.data(), [42, 20, 0, 80]);
        assert_eq!(bg.placement.angle, -12.);
        assert_eq!(bg.fit, Fit::Cover);
        let clip = q.clip.unwrap();
        assert_eq!(clip.path, Path::new("audio.ogg"));
        assert_eq!(clip.stereo, p.clip.unwrap().stereo);
        assert_eq!(&clip.poses[..15], &POSES);
        assert_eq!(&clip.mouthpark[..15], &POSES);
        assert_eq!(clip.transitions, [5, 18]);
        Ok(())
    }

    #[test]
    fn replace_and_reject_invalid_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("blank.cls");
        let mut p = Project::default();
        p.save(&path)?;
        p.settings.color = [10, 20, 30];
        p.save(&path)?;
        p.settings.fps = 0;
        assert!(p.save(&path).is_err());
        assert_eq!(Project::open(&path)?.settings.color, [10, 20, 30]);
        assert!(decode(vec![15]).is_err());
        let mut archive = ZipArchive::new(File::open(&path)?)?;
        assert!(read_entry(&mut archive, "project.json", 1).is_err());
        let mut m: Manifest =
            serde_json::from_slice(&read_entry(&mut archive, "project.json", MAX_MANIFEST)?)?;
        drop(archive);
        m.format = VERSION + 1;
        let mut zip = ZipWriter::new(File::create(&path)?);
        zip.start_file("project.json", SimpleFileOptions::default())?;
        zip.write_all(&serde_json::to_vec(&m)?)?;
        zip.finish()?;
        assert!(
            Project::open(&path)
                .err()
                .unwrap()
                .to_string()
                .contains("format version")
        );
        fs::write(&path, b"PK")?;
        assert!(Project::open(&path).is_err());
        Ok(())
    }
    #[test]
    fn documented_example_opens() -> Result<()> {
        let example = include_str!("../../docs/spec/0003-project-files.md")
            .split_once("```json")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        use crate::art::Style;
        for (stored, expected) in [
            ("Cutout", Style::Cutout),
            ("Pop", Style::Toon),
            ("Ink", Style::Comic),
            ("Toon", Style::Toon),
            ("Comic", Style::Comic),
        ] {
            let example = example.replace("Cutout", stored);
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("example.cls");
            let mut zip = ZipWriter::new(File::create(&path)?);
            let opts = SimpleFileOptions::default();
            zip.start_file("project.json", opts)?;
            zip.write_all(example.as_bytes())?;
            zip.start_file("stereo.f32le", opts)?;
            zip.write_all(&[0; 15360])?;
            zip.start_file("photo.rgba", opts)?;
            zip.write_all(&[128, 0, 0, 128])?;
            zip.finish()?;
            let p = Project::open(&path)?;
            assert_eq!(p.clip.as_ref().unwrap().duration(), 0.04);
            assert_eq!(
                p.clip.as_ref().unwrap().mouthpark,
                [Pose::Rest, Pose::Medium]
            );
            assert!(p.visible && !p.editing_photo);
            assert_eq!(p.settings.style, expected);
            let saved = dir.path().join("saved.cls");
            p.save(&saved)?;
            assert_eq!(Project::open(&saved)?.settings.style, expected);
        }
        Ok(())
    }
    #[test]
    fn separate_media_and_bad_track() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("test.cls");
        let mut c = Clip::test_clip();
        c.path = "sound.wav".into();
        let mut p = Project {
            clip: Some(Arc::new(c)),
            ..Default::default()
        };
        p.save(&file)?;
        assert!(Project::open(&file)?.photo.is_none());
        Arc::get_mut(p.clip.as_mut().unwrap())
            .unwrap()
            .poses
            .clear();
        assert!(p.save(&file).is_err());
        assert!(Project::open(&file)?.clip.is_some());
        p.clip = None;
        p.photo = Some(Picture {
            pixels: Arc::new(Pixmap::new(1, 1).unwrap()),
            fit: Fit::Contain,
            placement: Placement::default(),
        });
        p.visible = true;
        p.editing_photo = true;
        p.save(&file)?;
        let loaded = Project::open(&file)?;
        assert!(loaded.clip.is_none() && loaded.editing_photo && loaded.photo.is_some());
        Ok(())
    }

    #[test]
    fn version_four_preserves_hidden_eyes_and_validates_geometry() -> Result<()> {
        use crate::eyes::{Expression, Eyes};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("eyes.cls");
        let mut project = Project::default();
        for visible in [true, false] {
            project.editing_eyes = visible;
            project.settings.eyes = Some(Eyes {
                expression: Expression::Angry,
                spacing: 75,
                visible,
                placement: Placement {
                    x: 12.,
                    y: 19.,
                    scale: 140.,
                    angle: -34.,
                },
            });
            project.save(&path)?;
            let loaded = Project::open(&path)?;
            assert_eq!(loaded.settings, project.settings);
            assert_eq!(loaded.editing_eyes, visible);
            let mut zip = ZipArchive::new(File::open(&path)?)?;
            let mut manifest: Manifest =
                serde_json::from_slice(&read_entry(&mut zip, "project.json", MAX_MANIFEST)?)?;
            assert_eq!(manifest.format, 4);
            manifest.format = 1;
            assert!(manifest.validate().is_err());
        }
        let eyes = project.settings.eyes.unwrap();
        let mut old = serde_json::to_value(eyes)?;
        old.as_object_mut().unwrap().remove("spacing");
        assert_eq!(serde_json::from_value::<Eyes>(old)?.spacing, 100);
        for invalid in [64, 161] {
            project.settings.eyes.as_mut().unwrap().spacing = invalid;
            assert!(project.save(&path).is_err());
        }
        project.settings.eyes = Some(eyes);
        project.settings.eyes.as_mut().unwrap().placement.scale = 0.;
        assert!(project.save(&path).is_err());
        project.settings.eyes = None;
        project.save(&path)?;
        let mut zip = ZipArchive::new(File::open(&path)?)?;
        let json: serde_json::Value =
            serde_json::from_slice(&read_entry(&mut zip, "project.json", MAX_MANIFEST)?)?;
        assert_eq!(json["format"], 1);
        assert!(json["settings"].get("eyes").is_none());
        Ok(())
    }

    #[test]
    fn all_project_formats_survive_transfer_and_save_as() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut clip = Clip::test_clip();
        clip.path = "absent.wav".into();
        clip.stereo[12] = 0.25;
        clip.vad.set(vec![false; 32]).unwrap();
        let mut scene = Project {
            clip: Some(Arc::new(clip)),
            photo: Some(Picture::from_rgba(image::RgbaImage::from_pixel(
                5,
                3,
                image::Rgba([1, 2, 3, 255]),
            ))?),
            visible: true,
            ..Default::default()
        };
        scene.settings.placement.x = 38.;
        for version in 1..=VERSION {
            match version {
                1 => (),
                2 => {
                    scene.edits.assign(3..8, 24, 48000, Some(Some(Pose::Open)));
                }
                3 => scene.settings.detect_speech = true,
                4 => scene.settings.eyes = Some(Default::default()),
                5 => {
                    scene
                        .edits
                        .set_eye(5..9, 24, 48000, Some(crate::eyes::Eyes::default().into()));
                }
                _ => panic!("missing format fixture"),
            }
            let src = dir.path().join(format!("v{version}.cls"));
            let copy = dir.path().join(format!("copy-{version}.cls"));
            scene.save(&src)?;
            let bytes = fs::read(&src)?;
            Project::open(&src)?.save(&copy)?;
            assert_eq!(fs::read(&src)?, bytes);
            let restored = Project::open(&copy)?;
            let mut z = ZipArchive::new(File::open(copy)?)?;
            let manifest: Manifest =
                serde_json::from_slice(&read_entry(&mut z, "project.json", MAX_MANIFEST)?)?;
            assert_eq!(manifest.format, version);
            assert_eq!(restored.settings, scene.settings);
            assert_eq!(restored.edits, scene.edits);
            assert_eq!(
                restored.clip.unwrap().stereo,
                scene.clip.as_ref().unwrap().stereo
            );
            assert_eq!(
                restored.photo.unwrap().pixels.data(),
                scene.photo.as_ref().unwrap().pixels.data()
            );
        }
        Ok(())
    }
}
