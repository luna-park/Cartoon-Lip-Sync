pub mod edits;
mod output;
pub mod progress;
use progress::Progress;
#[cfg(test)]
mod quality;
mod vad;
pub use output::Format;
pub mod project;
use crate::{
    Pose,
    art::{self, Style},
    execute, neural,
    picture::Picture,
    placement::Placement,
};
use anyhow::{Context, Result, bail, ensure};
use edits::Edits;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Clone, Copy)]
pub struct Settings {
    pub style: Style,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub procedural: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eyes: Option<crate::eyes::Eyes>,
    pub placement: Placement,
    #[serde(default, skip_serializing_if = "zero_bend")]
    pub bend: i8,
    pub width: u32,
    pub height: u32,
    pub fps: usize,
    pub color: [u8; 3],
    #[serde(flatten)]
    pub format: Format,
    pub enhanced: bool,
    pub hide_silence: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detect_speech: bool,
}
fn zero_bend(value: &i8) -> bool {
    *value == 0
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            style: Style::default(),
            procedural: false,
            eyes: None,
            placement: Placement::default(),
            bend: 0,
            width: 1280,
            height: 720,
            fps: 24,
            color: [0, 255, 0],
            format: Format::Mp4,
            enhanced: false,
            hide_silence: true,
            detect_speech: false,
        }
    }
}
impl Settings {
    pub fn extension(self) -> &'static str {
        self.format.extension()
    }
    pub fn background(self) -> Option<[u8; 3]> {
        (!self.format.alpha()).then_some(self.color)
    }
}

pub struct Clip {
    pub path: PathBuf,
    pub stereo: Vec<f32>,
    curves: std::sync::OnceLock<Vec<[f32; 3]>>,
    poses: Vec<Pose>,
    mouthpark: Vec<Pose>,
    transitions: Vec<usize>,
    pub filtered: bool,
    vad: std::sync::OnceLock<Vec<bool>>,
}
fn decode(path: &Path, analysis: bool, filtered: bool) -> Result<Vec<f32>> {
    let mut cmd = crate::ffmpeg()?;
    cmd.args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-map", "0:a:0"]);
    decode_pcm(cmd, analysis, filtered)
}
fn decode_pcm(mut cmd: Command, analysis: bool, filtered: bool) -> Result<Vec<f32>> {
    if filtered {
        cmd.args(["-af", "highpass=f=120:p=2"]);
    }
    let (rate, ch) = if analysis {
        ("16000", "1")
    } else {
        ("48000", "2")
    };
    let pcm = execute(cmd.args(["-ar", rate, "-ac", ch, "-f", "f32le", "-"]))?;
    ensure!(!pcm.is_empty(), "The file contains no audio");
    Ok(pcm
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

impl Clip {
    #[cfg(test)]
    pub fn test_clip() -> Self {
        Self {
            path: PathBuf::new(),
            stereo: vec![0.; 96000],
            curves: Default::default(),
            poses: vec![Pose::Rest; 50],
            mouthpark: vec![Pose::Rest; 50],
            transitions: vec![],
            filtered: false,
            vad: Default::default(),
        }
    }
    pub fn load(path: PathBuf, filtered: bool) -> Result<Self> {
        ensure!(path.is_file(), "Audio file not found");
        let mono = decode(&path, true, filtered)?;
        let neural::Analysis {
            curves,
            poses,
            mouthpark,
            transitions,
        } = neural::analyze(&mono).context("ONNX analysis failed")?;
        let stereo = decode(&path, false, false)?;
        Ok(Self {
            path,
            stereo,
            curves: std::sync::OnceLock::from(curves),
            poses,
            mouthpark,
            transitions,
            filtered,
            vad: Default::default(),
        })
    }
    fn write_pcm(&self, out: &mut impl Write) -> Result<()> {
        self.write_pcm_checked(out, &Progress::default())
    }
    fn write_pcm_checked(&self, out: &mut impl Write, progress: &Progress) -> Result<()> {
        for chunk in self.stereo.chunks(65536) {
            progress.check()?;
            let bytes: Vec<_> = chunk.iter().flat_map(|x| x.to_le_bytes()).collect();
            out.write_all(&bytes)?;
        }
        Ok(())
    }

    fn analysis_pcm(&self, filtered: bool) -> Result<Vec<f32>> {
        // A portable project can outlive the source file. Never reopen an embedded name.
        let mut pcm = tempfile::NamedTempFile::new()?;
        self.write_pcm(&mut pcm)?;
        let mut cmd = crate::ffmpeg()?;
        cmd.args([
            "-nostdin", "-v", "error", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i",
        ])
        .arg(pcm.path());
        decode_pcm(cmd, true, filtered)
    }

    pub fn has_curves(&self) -> bool {
        self.curves.get().is_some()
    }

    // Older projects retain the PCM but have no curves. Do not replace their poses.
    pub fn prepare_curves(&self) -> Result<()> {
        if !self.has_curves() {
            let samples = self.analysis_pcm(self.filtered)?;
            let curves = neural::analyze(&samples)?.curves;
            ensure!(
                !curves.is_empty() && curves.len().abs_diff(self.mouthpark.len()) <= 1,
                "The curve track does not match the project"
            );
            let _ = self.curves.set(curves);
        }
        Ok(())
    }

    pub fn motion(
        &self,
        frame: usize,
        fps: usize,
        pose: Pose,
        edits: &Edits,
    ) -> crate::motion::Mouth {
        let manual = edits.at(frame, fps, self.stereo.len() / 2).is_some();
        crate::motion::Mouth::sample(
            self.curves.get().expect("prepared motion"),
            &self.mouthpark,
            (frame as f64 + 0.5) / fps as f64,
            pose,
            manual,
        )
    }

    pub fn has_vad(&self) -> bool {
        self.vad.get().is_some()
    }

    pub fn prepare_vad(&self) -> Result<()> {
        if self.has_vad() {
            return Ok(());
        }
        #[cfg(not(feature = "portable"))]
        let model = neural::model_path("silero-vad-6.3-sequence.onnx")?;
        #[cfg(not(feature = "portable"))]
        ensure!(
            model.is_file(),
            "Speech detection requires models/silero-vad-6.3-sequence.onnx"
        );
        let samples = self.analysis_pcm(true)?;
        #[cfg(feature = "portable")]
        let analysis = vad::predict_bytes(
            include_bytes!("../models/silero-vad-6.3-sequence.onnx"),
            &samples,
        );
        #[cfg(not(feature = "portable"))]
        let analysis = vad::predict(&model, &samples);
        let scores = analysis.context("Silero VAD could not detect speech")?;
        self.store_vad(&scores)
    }

    fn store_vad(&self, scores: &[f32]) -> Result<()> {
        let mut pauses = vad::pauses(scores, false);
        let expected = (self.stereo.len() / 2).div_ceil(1536);
        ensure!(
            pauses.len().abs_diff(expected) <= 1,
            "The speech analysis length does not match the recording"
        );
        pauses.resize(expected, false);
        let _ = self.vad.set(pauses);
        Ok(())
    }

    pub fn reanalyze(&self, filtered: bool) -> Result<Self> {
        let mono = self.analysis_pcm(filtered)?;
        let neural::Analysis {
            curves,
            poses,
            mouthpark,
            transitions,
        } = neural::analyze(&mono)?;
        Ok(Self {
            path: self.path.clone(),
            stereo: self.stereo.clone(),
            vad: self.vad.clone(),
            curves: std::sync::OnceLock::from(curves),
            poses,
            mouthpark,
            transitions,
            filtered,
        })
    }

    pub fn duration(&self) -> f64 {
        self.stereo.len() as f64 / 96000.
    }
    pub fn frames(&self, fps: usize) -> usize {
        (self.stereo.len() * fps).div_ceil(96000)
    }
    fn pose(poses: &[Pose], frame: usize, fps: usize) -> Pose {
        if frame == 0 {
            return Pose::Rest;
        }
        poses[((2 * frame + 1) * 50 / (2 * fps)).min(poses.len() - 1)]
    }
    pub fn timeline(&self, settings: Settings) -> Vec<Option<Pose>> {
        let fps = settings.fps;
        let mut frames: Vec<_> = (0..self.frames(fps))
            .map(|i| Self::pose(&self.mouthpark, i, fps))
            .collect();
        if settings.enhanced {
            // Detect runs before splitting B into consonant-specific drawings.

            let mut base: Vec<_> = (0..frames.len())
                .map(|i| Self::pose(&self.poses, i, fps))
                .collect();
            crate::articulation::enhance(&mut base, &self.stereo, fps, &self.transitions);
            for (pose, enhanced) in frames.iter_mut().zip(base) {
                if enhanced == Pose::Closed {
                    *pose = Pose::Closed;
                }
            }
        }
        crate::articulation::apply_silence(&mut frames, &self.stereo, fps);
        if settings.detect_speech
            && let Some(silent) = self.vad.get()
        {
            for (i, p) in frames.iter_mut().enumerate() {
                if vad::in_pause(silent, i, fps) {
                    *p = Pose::Rest;
                }
            }
        }
        // Only automatic closures disappear. The editor and exporter apply manual edits next.
        frames
            .into_iter()
            .map(|pose| {
                let hidden = settings.hide_silence && matches!(pose, Pose::Rest | Pose::Closed);
                (!hidden).then_some(pose)
            })
            .collect()
    }

    pub fn edited_timeline(&self, s: Settings, edits: &Edits) -> Vec<Option<Pose>> {
        let mut frames = self.timeline(s);
        edits.apply(&mut frames, s.fps, self.stereo.len() / 2, s.hide_silence);
        frames
    }

    pub fn export(
        &self,
        out: &Path,
        s: Settings,
        picture: Option<&Picture>,
        edits: &Edits,
    ) -> Result<()> {
        ensure!(
            !out.try_exists()?,
            "The destination already exists. Choose a different name."
        );
        self.export_selected(out, s, picture, edits, &Progress::default())
    }

    /// The native save dialog has approved this exact destination. Files are
    /// replaced only by the final rename from the sibling staging directory.
    pub fn export_selected(
        &self,
        out: &Path,
        s: Settings,
        picture: Option<&Picture>,
        edits: &Edits,
        progress: &Progress,
    ) -> Result<()> {
        progress.check()?;
        ensure!(
            !s.detect_speech || self.has_vad(),
            "Run speech detection before exporting"
        );
        if out.try_exists()? {
            ensure!(
                s.format != Format::Png,
                "Choose a new folder for the PNG sequence."
            );
            ensure!(out.is_file(), "Choose a file as the export destination.");
        }
        ensure!(
            s.format == Format::Png
                || out
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(s.extension())),
            "Expected the .{} file extension",
            s.extension()
        );
        let parent = out.parent().context("Choose an output file")?;
        fs::create_dir_all(parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".cartoon-export-")
            .tempdir_in(parent)?;
        let temp = stage.path().join(format!("clip.{}", s.extension()));
        let frames = self.edited_timeline(s, edits);
        if s.format == Format::Dat {
            output::write_dat(std::io::BufWriter::new(fs::File::create(&temp)?), &frames)?;
            progress.commit()?;
            finish_file(&temp, out)?;
            return Ok(());
        }
        // Static eyes can be baked into the background once.
        let mut base = if let Some(picture) = picture {
            picture.render(s.width, s.height, s.background())
        } else {
            art::canvas(s.width, s.height, s.background())
        };
        let visible = s.eyes.filter(|e| e.visible);
        let dynamic = visible.is_some() && edits.has_eyes();
        let eye_pose = |i| {
            if dynamic {
                edits.eye_at(i, s.fps, self.stereo.len() / 2)
            } else {
                None
            }
        };
        if let Some(eyes) = visible.filter(|_| !dynamic) {
            eyes.expression.draw(
                &mut base,
                eyes.placement.transform(s.width as f32, s.height as f32),
                eyes.spacing,
            );
        }
        ensure!(
            !s.procedural || self.has_curves(),
            "Procedural animation requires mouth curves"
        );
        let render = |i: usize, pose: Option<Pose>| {
            let mut canvas = base.clone();
            if let Some(eyes) = visible.filter(|_| dynamic) {
                let eyes = eye_pose(i).unwrap_or_else(|| eyes.into());
                eyes.expression.draw(
                    &mut canvas,
                    eyes.placement.transform(s.width as f32, s.height as f32),
                    eyes.spacing,
                );
            }
            if s.procedural
                && let Some(p) = pose
            {
                art::procedural_on(
                    s.style,
                    self.motion(i, s.fps, p, edits),
                    canvas,
                    s.placement,
                    s.format.alpha(),
                    s.bend,
                )
            } else {
                art::draw_on(pose, s.style, canvas, s.placement, s.format.alpha(), s.bend)
            }
        };
        if s.format == Format::Png {
            output::write_sequence(&temp, s, &frames, eye_pose, render, progress)?;
            progress.commit()?;
            fs::rename(temp, out)?;
            return Ok(());
        }
        let sound = stage.path().join("preview.f32");
        self.write_pcm_checked(&mut fs::File::create(&sound)?, progress)?;
        let log = stage.path().join("encoder.log");
        let mut cmd = crate::ffmpeg()?;
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{}x{}", s.width, s.height),
            "-framerate",
            &s.fps.to_string(),
            "-i",
            "pipe:0",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-i",
        ])
        .arg(sound);
        if s.format == Format::Webm {
            cmd.args([
                "-c:v",
                "libvpx-vp9",
                "-pix_fmt",
                "yuva420p",
                "-auto-alt-ref",
                "0",
                "-row-mt",
                "1",
                "-cpu-used",
                "4",
                "-crf",
                "20",
                "-b:v",
                "0",
                "-c:a",
                "libopus",
                "-b:a",
                "160k",
            ]);
        } else if s.format == Format::Mov {
            cmd.args([
                "-c:v",
                "prores_ks",
                "-profile:v",
                "4",
                "-pix_fmt",
                "yuva444p10le",
                "-alpha_bits",
                "16",
                "-c:a",
                "pcm_s16le",
            ]);
        } else {
            cmd.args([
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-preset",
                "veryfast",
                "-crf",
                "16",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
            ]);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
        let mut ff = cmd
            .arg(&temp)
            .stdin(Stdio::piped())
            .stderr(fs::File::create(&log)?)
            .spawn()?;
        let mut pipe = ff.stdin.take().unwrap();
        let mut cache = std::collections::HashMap::new();
        let mut previous = None;
        let total = frames.len();
        let written = frames
            .into_iter()
            .enumerate()
            .try_for_each(|(i, p)| -> Result<()> {
                progress.frame(i, total)?;
                let current = eye_pose(i);
                if previous != current {
                    cache.clear();
                    previous = current;
                }
                if s.procedural && p.is_some() {
                    pipe.write_all(&render(i, p))?;
                } else {
                    pipe.write_all(cache.entry(p).or_insert_with(|| render(i, p)))?;
                }
                Ok(())
            });
        // EOF lets FFmpeg close its output even when invoked via a Windows shim.
        drop(pipe);
        if written.is_ok() {
            let _ = progress.frame(total, total);
        }
        let status = ff.wait()?;
        progress.check()?;
        ensure!(status.success(), "FFmpeg: {}", fs::read_to_string(log)?);
        written?;
        progress.commit()?;
        finish_file(&temp, out)?;
        Ok(())
    }
}

// Windows thumbnail readers can briefly deny deletion during replacement.
// Retry only the final rename, keeping both files intact until it succeeds.
fn finish_file(temp: &Path, out: &Path) -> Result<()> {
    let mut retries = 10;
    loop {
        match fs::rename(temp, out) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                if retries == 0 {
                    return Err(e)
                        .context("Close any app using the file and check write permissions.");
                }
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

pub fn export_curves(audio: &Path, out: &Path, filter: bool) -> Result<()> {
    ensure!(audio.is_file(), "Audio file not found");
    ensure!(
        out.extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json")),
        "Choose a .json file"
    );
    ensure!(!out.try_exists()?, "Output already exists");
    let samples = decode(audio, true, filter)?;
    let analysis = neural::analyze(&samples)?;
    #[derive(serde::Serialize)]
    struct Track {
        version: u8,
        rate_hz: u8,
        samples_16khz: usize,
        highpass_120hz: bool,
        channels: [&'static str; 3],
        curves: Vec<[f32; 3]>,
        poses: Vec<String>,
    }
    let data = Track {
        version: 1,
        rate_hz: 50,
        samples_16khz: samples.len(),
        highpass_120hz: filter,
        channels: ["jawOpen", "lipRound", "lipClose"],
        curves: analysis.curves,
        poses: analysis
            .mouthpark
            .iter()
            .map(|p| format!("{p:?}"))
            .collect(),
    };
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut tmp, &data)?;
    tmp.persist_noclobber(out)?;
    Ok(())
}

pub fn generate(args: &[PathBuf]) -> Result<()> {
    let [audio, out, options @ ..] = args else {
        bail!("{}", crate::USAGE)
    };
    let sequence = options.iter().any(|o| o == Path::new("--png-sequence"));
    let format = Format::from_output(out, sequence)?;
    ensure!(
        !out.try_exists()?,
        "A file or folder with this name already exists"
    );
    if project::is_project(audio) {
        ensure!(
            options.iter().all(|o| o == Path::new("--png-sequence")),
            "A .cls file uses the saved project settings. Only --png-sequence is allowed."
        );
        let p = project::Project::open(audio)?;
        let clip = p.clip.context("This project contains no audio")?;
        return clip.export(
            out,
            Settings {
                format,
                ..p.settings
            },
            p.photo.as_ref().filter(|_| p.visible),
            &p.edits,
        );
    }
    let mut s = Settings {
        hide_silence: false, // CLI keeps --hide-silence opt-in.
        format,
        ..Default::default()
    };
    let mut filter = false;
    let mut style = None;
    for opt in options {
        let flag = opt.to_str().context("invalid option")?;
        match flag {
            "--png-sequence" => {}
            "--toon" | "--pop" => style = Some(Style::Toon),
            "--comic" | "--ink" => style = Some(Style::Comic),
            "--mouthpark" => style = Some(Style::MouthPark),
            "--cutout" => style = Some(Style::Cutout),
            "--procedural" => s.procedural = true,
            "--filter" => filter = true,
            "--vad" => s.detect_speech = true,
            "--enhance" => s.enhanced = true,
            "--hide-silence" => s.hide_silence = true,
            _ if flag.starts_with("--bend=") => {
                s.bend = flag[7..]
                    .parse()
                    .context("bend must be an integer from -100 to 100")?;
                ensure!(
                    (-100..=100).contains(&s.bend),
                    "bend must be between -100 and 100"
                );
            }
            _ if flag.starts_with("--fps=") => {
                s.fps = flag[6..].parse()?;
                ensure!((1..=60).contains(&s.fps), "fps 1..60");
            }
            _ if flag.starts_with("--size=") => {
                let (w, h) = flag[7..].split_once('x').context("size WIDTHxHEIGHT")?;
                s.width = w.parse()?;
                s.height = h.parse()?;
                ensure!(
                    [s.width, s.height]
                        .into_iter()
                        .all(|v| (64..=1920).contains(&v) && v % 2 == 0),
                    "even size 64..1920"
                );
            }
            _ if flag.starts_with("--color=") => {
                let hex = &flag[8..];
                ensure!(
                    hex.len() == 6 && hex.bytes().all(|x| x.is_ascii_hexdigit()),
                    "color RRGGBB"
                );
                s.color = [
                    u8::from_str_radix(&hex[..2], 16)?,
                    u8::from_str_radix(&hex[2..4], 16)?,
                    u8::from_str_radix(&hex[4..], 16)?,
                ];
            }
            _ => bail!("unknown option {flag}\n{}", crate::USAGE),
        }
    }
    // Keep --procedural alone compatible with the original Toon experiment.
    s.style = style.unwrap_or(if s.procedural {
        Style::Toon
    } else {
        Style::default()
    });
    let clip = Clip::load(audio.clone(), filter)?;
    if s.detect_speech {
        clip.prepare_vad()?;
    }
    clip.export(out, s, None, &Edits::default())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires FFmpeg"]
    fn eye_video_changes_during_silence() -> Result<()> {
        let clip = Clip::test_clip();
        let mut edits = Edits::default();
        edits.set_eye(
            2..5,
            10,
            48000,
            Some(crate::eyes::EyePose {
                expression: crate::eyes::Expression::Angry,
                ..crate::eyes::Eyes::default().into()
            }),
        );
        let mut moved = edits.eye_at(2, 10, 48000).unwrap();
        moved.placement.y = 65.;
        edits.set_eye(5..7, 10, 48000, Some(moved));
        let settings = Settings {
            format: Format::Mp4,
            width: 320,
            height: 180,
            fps: 10,
            eyes: Some(Default::default()),
            hide_silence: true,
            ..Default::default()
        };
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("eyes.mp4");
        clip.export(&path, settings, None, &edits)?;
        let frames = crate::execute(
            crate::ffmpeg()?
                .args(["-v", "error", "-i"])
                .arg(path)
                .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]),
        )?;
        let bytes = (settings.width * settings.height * 3) as usize;
        assert_eq!(frames.len(), 10 * bytes);
        let diff = |first: usize, n: usize| {
            frames[first * bytes..(first + 1) * bytes]
                .iter()
                .zip(&frames[n * bytes..(n + 1) * bytes])
                .filter(|(a, b)| a.abs_diff(**b) > 50)
                .count()
        };
        for n in 0..10 {
            assert_eq!(
                diff(0, n) > 150,
                (2..7).contains(&n),
                "frame {n}, changed channels {}",
                diff(0, n)
            );
            if (2..7).contains(&n) {
                assert_eq!(diff(2, n) > 150, n >= 5);
            }
        }
        Ok(())
    }

    #[test]
    fn speech_mask_respects_manual_frames_fps_and_hide() {
        let mut clip = Clip::test_clip();
        clip.stereo.fill(0.25);
        clip.mouthpark.fill(Pose::Open);
        let mut windows = vec![false; 32];
        windows[8..16].fill(true);
        clip.vad.set(windows).unwrap();
        let mut edits = Edits::default();
        edits.assign(8..10, 24, 48000, Some(Some(Pose::O)));
        for fps in [24, 25, 30, 60] {
            let mut settings = Settings {
                fps,
                ..Default::default()
            };
            let base = clip.timeline(settings);
            settings.detect_speech = true;
            let masked = clip.timeline(settings);
            settings.hide_silence = false;
            let closed = clip.timeline(settings);
            let manual = clip.edited_timeline(settings, &edits);
            for i in 0..fps {
                let time = (i as f64 + 0.5) / fps as f64;
                let pause = (0.256..0.512).contains(&time);
                assert_eq!(masked[i], if pause { None } else { base[i] });
                assert_eq!(
                    closed[i],
                    if pause || i == 0 {
                        Some(Pose::Rest)
                    } else {
                        base[i]
                    }
                );
                assert_eq!(
                    manual[i],
                    if (8. / 24.0..10. / 24.0).contains(&time) {
                        Some(Pose::O)
                    } else {
                        closed[i]
                    }
                );
            }
        }
    }
    #[test]
    fn frame_centres_and_last_partial_frame() {
        let clip = Clip {
            curves: Default::default(),
            path: PathBuf::new(),
            stereo: vec![0.; 96002],
            transitions: vec![],
            mouthpark: vec![Pose::Rest; 51],
            poses: (0..51).map(|i| crate::SHAPES[i % 9]).collect(),
            filtered: false,
            vad: Default::default(),
        };
        for fps in [24, 25, 30, 60] {
            assert_eq!(clip.frames(fps), fps + 1);
            assert_eq!(Clip::pose(&clip.poses, fps, fps), crate::SHAPES[50 % 9]);
        }
        assert_eq!(Clip::pose(&clip.poses, 1, 24), Pose::E);
        assert_eq!(Clip::pose(&clip.poses, 1, 60), Pose::Closed);
    }

    #[test]
    fn neutral_start_preserves_the_next_pose() {
        let mut clip = Clip::test_clip();
        clip.poses.fill(Pose::Open);
        for fps in [24, 25, 30, 60] {
            assert_eq!(Clip::pose(&clip.poses, 0, fps), Pose::Rest);
            assert_eq!(Clip::pose(&clip.poses, 1, fps), Pose::Open);
        }
    }
    #[test]
    fn enhancement_can_be_switched_without_changing_original() {
        let mut clip = Clip::test_clip();
        clip.poses.fill(Pose::Other);
        clip.mouthpark.fill(Pose::Other);
        clip.stereo.fill(0.5);
        clip.stereo[12000..16000].fill(0.01);
        let base = clip.timeline(Settings::default());
        let enhanced = clip.timeline(Settings {
            enhanced: true,
            ..Default::default()
        });
        assert_eq!(enhanced[0], None);
        assert_eq!(base[3], Some(Pose::Other));
        assert_eq!(enhanced[3], None);
        assert_eq!(base, clip.timeline(Settings::default()));
        assert_eq!(enhanced.len(), base.len());
    }
    #[test]
    fn silence_overrides_every_style_and_articulation_mode() {
        let mut clip = Clip::test_clip();
        clip.poses.fill(Pose::Open);
        clip.mouthpark.fill(Pose::Other);
        clip.stereo.fill(0.35);
        // 45 ms inside speech, followed by a quiet tail.
        clip.stereo[48000..52320].fill(0.01);
        clip.stereo[86400..].fill(0.);
        clip.transitions = vec![52];
        for style in [Style::Toon, Style::Comic, Style::MouthPark, Style::Cutout] {
            for fps in [24, 25, 30, 60] {
                for enhanced in [true, false] {
                    let settings = Settings {
                        style,
                        fps,
                        enhanced,
                        hide_silence: false,
                        ..Default::default()
                    };
                    let frames = clip.timeline(settings);
                    assert_eq!(frames.len(), fps);
                    for (i, &pose) in frames.iter().enumerate() {
                        let t = (i as f64 + 0.5) / fps as f64;
                        if i == 0 || (0.5..0.545).contains(&t) || t >= 0.9 {
                            assert_eq!(pose, Some(Pose::Rest), "fps={fps} frame={i}");
                        } else {
                            assert_ne!(pose, Some(Pose::Rest));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn silence_requires_both_channels_and_full_duration() {
        let mut clip = Clip::test_clip();
        clip.poses.fill(Pose::Open);
        clip.mouthpark.fill(Pose::Open);
        clip.stereo.fill(0.1);
        clip.stereo[12000..16318].fill(0.);
        for pair in clip.stereo[24000..48000].as_chunks_mut::<2>().0 {
            *pair = [0., 0.02];
        }
        let frames = clip.timeline(Settings::default());
        assert!(frames[1..].iter().all(|&p| p == Some(Pose::Open)));
        clip.stereo.fill(0.);
        assert!(
            clip.timeline(Settings {
                hide_silence: false,
                ..Default::default()
            })
            .iter()
            .all(|&p| p == Some(Pose::Rest))
        );
    }
    #[test]
    fn cutout_preserves_mouthpark_timing() {
        let mut clip = Clip::test_clip();
        clip.poses.fill(Pose::Other);
        clip.mouthpark.fill(Pose::Hush);
        clip.stereo.fill(0.25);
        clip.transitions = vec![50];
        for enhanced in [false, true] {
            let settings = Settings {
                style: Style::Cutout,
                hide_silence: false,
                enhanced,
                ..Default::default()
            };
            let frames = clip.timeline(settings);
            assert_eq!(
                frames,
                clip.timeline(Settings {
                    style: Style::MouthPark,
                    ..settings
                })
            );
            assert_eq!(frames[0], Some(Pose::Rest));
            assert_eq!(
                frames[12],
                Some(if enhanced { Pose::Closed } else { Pose::Hush })
            );
        }
    }
    #[test]
    fn green_screen_default_preserves_overrides_and_alpha() {
        let mut settings = Settings::default();
        for style in [Style::Toon, Style::Comic, Style::MouthPark, Style::Cutout] {
            settings.style = style;
            let rgba = crate::art::draw(Pose::Rest, style, 320, 180, settings.background());
            assert_eq!(&rgba[..4], &[0, 255, 0, 255]);
        }
        settings.color = [255, 216, 169];
        assert_eq!(settings.background(), Some([255, 216, 169]));
        settings.format = Format::Mov;
        assert_eq!(settings.background(), None);
        settings.format = Format::Mp4;
        assert_eq!(settings.background(), Some([255, 216, 169]));
    }

    #[test]
    fn hide_all_automatic_closures_without_changing_timing() {
        let mut clip = Clip::test_clip();
        clip.stereo.fill(0.2);
        clip.mouthpark.fill(Pose::Open);
        clip.mouthpark[8..14].fill(Pose::Rest);
        clip.mouthpark[14..20].fill(Pose::Closed);
        clip.mouthpark[20..24].fill(Pose::Clenched);
        // Exactly 45 ms inside speech, followed later by a long quiet tail.
        clip.stereo[48000..52320].fill(0.);
        clip.stereo[81600..].fill(0.);
        clip.stereo.extend([0., 0.]);
        for style in [Style::Cutout, Style::MouthPark, Style::Comic, Style::Toon] {
            for fps in [24, 25, 30, 60] {
                for enhanced in [false, true] {
                    let settings = Settings {
                        style,
                        fps,
                        enhanced,
                        ..Default::default()
                    };
                    let base = clip.timeline(Settings {
                        hide_silence: false,
                        ..settings
                    });
                    let hidden = clip.timeline(settings);
                    assert_eq!(base.len(), fps + 1);
                    assert_eq!(hidden.len(), base.len());
                    assert!(base.contains(&Some(Pose::Closed)));
                    assert!(hidden.contains(&Some(Pose::Clenched)));
                    for (i, (&visible, &original)) in hidden.iter().zip(&base).enumerate() {
                        let time = (i as f64 + 0.5) / fps as f64;
                        if i == 0 || (0.5..0.545).contains(&time) || time >= 0.85 {
                            assert_eq!(original, Some(Pose::Rest));
                        }
                        let expected = match original.unwrap() {
                            Pose::Closed | Pose::Rest => None,
                            _ => original,
                        };
                        assert_eq!(visible, expected, "{style:?} fps={fps} frame={i}");
                    }
                }
            }
        }
    }

    #[test]
    fn manual_rest_and_mbp_override_automatic_hiding() {
        let clip = Clip::test_clip();
        let mut edits = Edits::default();
        edits.assign(0..1, 24, 48000, Some(Some(Pose::Rest)));
        edits.assign(1..2, 24, 48000, Some(Some(Pose::Closed)));
        let frames = clip.edited_timeline(Settings::default(), &edits);
        assert_eq!(&frames[..3], &[Some(Pose::Rest), Some(Pose::Closed), None]);
    }

    #[test]
    fn procedural_project_keeps_motion_during_one_pose_and_honours_edits() -> Result<()> {
        use crate::studio::project::Project;
        let mut clip = Clip::test_clip();
        clip.stereo.fill(0.2);
        clip.path = "missing.wav".into();
        clip.mouthpark.fill(Pose::Open);
        let curves: Vec<_> = (0..50).map(|i| [i as f32 / 50., 0., 0.]).collect();
        clip.curves.set(curves).unwrap();
        let mut p = Project {
            settings: Settings {
                style: Style::Toon,
                procedural: true,
                format: Format::Png,
                width: 160,
                height: 90,
                fps: 10,
                ..Default::default()
            },
            clip: Some(std::sync::Arc::new(clip)),
            ..Default::default()
        };
        p.edits.assign(5..7, 10, 48000, Some(Some(Pose::L)));
        p.edits.assign(7..8, 10, 48000, Some(None));
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.cls");
        for style in [Style::Toon, Style::Comic, Style::Cutout, Style::MouthPark] {
            p.settings.style = style;
            p.settings.bend = -30;
            p.save(&path)?;
            let q = Project::open(&path)?;
            assert_eq!(q.settings, p.settings);
            let restored = q.clip.as_ref().unwrap();
            assert_eq!(restored.curves.get(), p.clip.as_ref().unwrap().curves.get());
            let seq = tmp.path().join(format!("{style:?}"));
            restored.export(&seq, q.settings, None, &q.edits)?;
            let frame = |n| fs::read(seq.join(format!("frame-{n:06}.png"))).unwrap();
            assert_ne!(frame(2), frame(3));
            assert_eq!(frame(6), frame(7));
            assert_eq!(frame(1), frame(8));
            assert_ne!(frame(1), frame(6));
        }
        p.settings.procedural = false;
        p.save(&path)?;
        let mut old = Project::open(&path)?;
        assert!(!old.clip.as_ref().unwrap().has_curves());
        old.settings.procedural = true;
        assert!(old.save(&path).is_err());
        let mut bad = old.clip.take().unwrap();
        let clip = std::sync::Arc::get_mut(&mut bad).unwrap();
        clip.curves.set(vec![[1., 0.5, 0.2]; 2]).unwrap();
        old.clip = Some(bad);
        assert!(old.save(&path).is_err());
        Ok(())
    }

    #[test]
    fn invalid_settings_rejected_before_decode() {
        for arg in [
            "--bend=-101",
            "--bend=101",
            "--fps=0",
            "--size=13x20",
            "--color=FF11GG",
        ] {
            let args = ["no.wav", "test.mp4", arg].map(PathBuf::from);
            assert!(
                !generate(&args)
                    .unwrap_err()
                    .to_string()
                    .contains("Audio file")
            );
        }
    }
}
