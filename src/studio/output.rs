#[cfg(test)]
use super::art;
use super::{Pose, Settings};
use anyhow::{Result, bail, ensure};
use image::ImageEncoder;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io::Write, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Fields", into = "Fields")]
pub enum Format {
    Mp4,
    Mov,
    Webm,
    Png,
    Dat,
}

// Keep the original .cls field for 0.2/0.3 readers. The optional key only
// chooses an additional destination; it does not change the stored scene.
#[derive(Serialize, Deserialize)]
struct Fields {
    transparent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    export_format: Option<String>,
}
impl From<Format> for Fields {
    fn from(format: Format) -> Self {
        Self {
            transparent: format.alpha(),
            export_format: match format {
                Format::Mov | Format::Mp4 => None,
                _ => Some(format.extension().into()),
            },
        }
    }
}
impl TryFrom<Fields> for Format {
    type Error = &'static str;
    fn try_from(f: Fields) -> std::result::Result<Self, Self::Error> {
        match (f.export_format.as_deref(), f.transparent) {
            (None, false) => Ok(Self::Mp4),
            (None, true) => Ok(Self::Mov),
            (Some("webm"), true) => Ok(Self::Webm),
            (Some("png"), true) => Ok(Self::Png),
            (Some("dat"), false) => Ok(Self::Dat),
            _ => Err("Invalid export format"),
        }
    }
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Webm => "webm",
            Self::Png => "png",
            Self::Dat => "dat",
        }
    }
    pub fn alpha(self) -> bool {
        matches!(self, Self::Mov | Self::Webm | Self::Png)
    }
    pub fn from_output(path: &Path, sequence: bool) -> Result<Self> {
        if sequence {
            return Ok(Self::Png);
        }
        for format in [Self::Mp4, Self::Mov, Self::Webm, Self::Dat] {
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(format.extension()))
            {
                return Ok(format);
            }
        }
        bail!(
            "Choose a .mp4, .mov, .webm or .dat file, or specify a new folder with --png-sequence"
        )
    }
}

pub(super) fn moho_name(pose: Option<Pose>) -> &'static str {
    use Pose::*;
    match pose.unwrap_or(Rest) {
        Rest => "rest",
        Closed => "MBP",
        Other | Rr | Hush => "etc",
        Open | Medium => "AI",
        E | Clenched => "E",
        O => "O",
        U | Uh => "U",
        Teeth => "FV",
        L => "L",
        Pucker => "WQ",
    }
}

pub(super) fn write_dat(mut out: impl Write, frames: &[Option<Pose>]) -> Result<()> {
    ensure!(!frames.is_empty(), "The viseme track is empty");
    writeln!(out, "MohoSwitch1")?;
    let mut previous = "";
    let mut last = 0;
    for (index, &pose) in frames.iter().enumerate() {
        let name = moho_name(pose);
        if name != previous {
            // Papagayo keys both ends of a rest interval.
            if previous == "rest" && index > last {
                writeln!(out, "{index} rest")?;
            }
            last = index + 1;
            writeln!(out, "{last} {name}")?;
            previous = name;
        }
    }
    writeln!(out, "{} rest", frames.len() + 1)?;
    out.flush()?;
    Ok(())
}

pub(super) fn write_sequence(
    dir: &Path,
    s: Settings,
    frames: &[Option<Pose>],
    eye_pose: impl Fn(usize) -> Option<crate::eyes::EyePose>,
    render: impl Fn(usize, Option<Pose>) -> Vec<u8>,
    progress: &super::Progress,
) -> Result<()> {
    fs::create_dir(dir)?;
    let mut cache = HashMap::new();
    let mut previous = None;
    for (i, &pose) in frames.iter().enumerate() {
        progress.frame(i, frames.len())?;
        let current = eye_pose(i);
        // A repeated viseme can have different geometry on every frame.
        if current != previous || (s.procedural && pose.is_some()) {
            previous = current;
            cache.clear();
        }
        let bytes = match cache.entry(pose) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let rgba = render(i, pose);
                let mut bytes = Vec::new();
                image::codecs::png::PngEncoder::new(&mut bytes).write_image(
                    &rgba,
                    s.width,
                    s.height,
                    image::ExtendedColorType::Rgba8,
                )?;
                e.insert(bytes)
            }
        };
        fs::write(dir.join(format!("frame-{:06}.png", i + 1)), bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::{Clip, Edits, project::Project};
    #[test]
    fn export_preferences_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("export.cls");
        for format in [
            Format::Mp4,
            Format::Mov,
            Format::Webm,
            Format::Png,
            Format::Dat,
        ] {
            let mut p = Project::default();
            p.settings.format = format;
            p.save(&path)?;
            assert_eq!(Project::open(&path)?.settings, p.settings);
            let fields = serde_json::to_value(p.settings)?;
            assert_eq!(fields["transparent"], format.alpha());
            assert_eq!(
                fields.get("export_format").is_none(),
                matches!(format, Format::Mp4 | Format::Mov)
            );
        }
        Ok(())
    }
    #[test]
    fn moho_keys_use_one_based_frames_and_papagayo_names() -> Result<()> {
        use Pose::*;
        let poses = [
            None,
            None,
            Some(Closed),
            Some(Closed),
            Some(Medium),
            Some(Open),
            Some(Clenched),
            Some(Teeth),
            Some(Hush),
            Some(Rr),
            Some(Uh),
            Some(L),
            Some(Pucker),
            Some(O),
        ];
        let mut text = Vec::new();
        write_dat(&mut text, &poses)?;
        assert_eq!(
            String::from_utf8(text)?,
            "MohoSwitch1\n1 rest\n2 rest\n3 MBP\n5 AI\n7 E\n8 FV\n9 etc\n11 U\n12 L\n13 WQ\n14 O\n15 rest\n"
        );
        Ok(())
    }
    #[test]
    fn sequence_uses_exact_pixels_and_refuses_existing_destination() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("кадры");
        let s = Settings {
            format: Format::Png,
            width: 160,
            height: 90,
            fps: 3,
            ..Default::default()
        };
        let c = Clip::test_clip();
        let mut edits = Edits::default();
        edits.assign(1..2, 3, 48000, Some(Some(Pose::Open)));
        c.export(&dir, s, None, &edits)?;
        assert_eq!(fs::read_dir(&dir)?.count(), 3);
        let load = |i| {
            image::open(dir.join(format!("frame-{i:06}.png")))
                .unwrap()
                .to_rgba8()
        };
        assert!(load(1).pixels().all(|p| p[3] == 0));
        assert_eq!(
            load(2).into_raw(),
            art::draw(Pose::Open, s.style, s.width, s.height, None)
        );
        assert_eq!(load(1), load(3));
        assert!(c.export(&dir, s, None, &edits).is_err());
        let dat = tmp.path().join("out.dat");
        fs::write(&dat, b"original")?;
        assert!(
            c.export(
                &dat,
                Settings {
                    format: Format::Dat,
                    ..s
                },
                None,
                &edits
            )
            .is_err()
        );
        assert_eq!(fs::read(&dat)?, b"original");
        Ok(())
    }
}
