#![cfg_attr(
    all(windows, not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

mod art;
mod articulation;
mod cutout;
mod eyes;
mod gui;
mod motion;
mod mouthpark;
mod neural;
#[cfg(test)]
mod pgo;
mod picture;
mod placement;
mod studio;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
enum Pose {
    #[serde(rename = "rest")]
    Rest,
    #[serde(rename = "etc")]
    Other,
    #[serde(rename = "MBP")]
    Closed,
    #[serde(rename = "AI")]
    Open,
    E,
    O,
    U,
    #[serde(rename = "FV")]
    Teeth,
    L,
    #[serde(rename = "WQ")]
    Pucker,
    #[serde(skip)]
    Rr,
    #[serde(skip)]
    Uh,
    #[serde(skip)]
    Clenched,
    #[serde(skip)]
    Hush,
    #[serde(skip)]
    Medium,
}
#[cfg(test)]
impl Pose {
    fn from_name(name: &str) -> Result<Self> {
        Ok(serde_json::from_value(name.into())?)
    }
}
const SHAPES: [Pose; 9] = [
    Pose::Rest,
    Pose::Closed,
    Pose::Other,
    Pose::E,
    Pose::Open,
    Pose::O,
    Pose::U,
    Pose::Teeth,
    Pose::L,
];

#[cfg(feature = "portable")]
fn beside_exe(relative: &str) -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context("Could not locate the application folder")?
        .join(relative))
}

fn ffmpeg() -> Result<Command> {
    #[cfg(feature = "portable")]
    let program = beside_exe("ffmpeg.exe")?;
    #[cfg(not(feature = "portable"))]
    let program = "ffmpeg";
    Ok(Command::new(program))
}

fn execute(cmd: &mut Command) -> Result<Vec<u8>> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x08000000);
    let out = cmd
        .output()
        .with_context(|| format!("cannot start {:?}", cmd.get_program()))?;
    ensure!(
        out.status.success(),
        "{:?} failed: {}",
        cmd.get_program(),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(out.stdout)
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const APP_NAME: &str = "Cartoon Lip Sync";

fn app_title() -> String {
    format!("{APP_NAME} v{}", env!("CARGO_PKG_VERSION"))
}

const USAGE: &str = "\
Cartoon Lip Sync - animate a mouth from an audio file

Usage:
  cartoon-lipsync [gui [AUDIO|PROJECT.cls]]
  cartoon-lipsync generate AUDIO|PROJECT.cls OUTPUT.mp4|OUTPUT.mov|OUTPUT.webm|OUTPUT.dat [OPTIONS]
  cartoon-lipsync generate AUDIO|PROJECT.cls NEW_DIR --png-sequence [OPTIONS]
  cartoon-lipsync curves AUDIO OUTPUT.json [--filter]
  cartoon-lipsync [COMMAND] -h|--help
  cartoon-lipsync -V|--version

Generate options (PROJECT.cls uses saved settings, only --png-sequence is allowed):
  --png-sequence  Write numbered transparent PNGs to a new directory
  --cutout | --toon | --comic | --mouthpark   Mouth style (default: Cutout)
  --pop, --ink    Legacy aliases for --toon and --comic
  --procedural    Animate Toon from continuous mouth curves (experimental)
  --filter        High-pass at 120 Hz for analysis only
  --vad           Detect pauses with Silero VAD (requires the optional model)
  --enhance       Add short lip closures
  --hide-silence  Hide automatic Rest and MBP poses, including the first frame
  --bend=0        Mouth center bend (-100 up to +100 down)
  --fps=24        Frames per second (1..60)
  --size=1280x720 Even width and height (64..1920)
  --color=00FF00  RGB background for MP4 (MOV, WebM and PNG use transparency)

Choose a new output file or directory.";

#[cfg(all(windows, not(debug_assertions), not(test)))]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    // SAFETY: ATTACH_PARENT_PROCESS is a documented constant. No pointers
    // are passed. A launcher without a console (e.g. Explorer) is fine.
    unsafe {
        AttachConsole(u32::MAX);
    }
}

fn main() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let help = |arg: &PathBuf| arg == Path::new("--help") || arg == Path::new("-h");
    match args.as_slice() {
        [] => return gui::run(None),
        [mode] if mode == Path::new("gui") => return gui::run(None),
        [mode, input] if mode == Path::new("gui") && !help(input) => {
            return gui::run(Some(input.clone()));
        }
        _ => {}
    }
    #[cfg(all(windows, not(debug_assertions), not(test)))]
    attach_parent_console();
    if matches!(args.as_slice(), [flag] if matches!(flag.to_str(), Some("--version" | "-V"))) {
        println!("{}", app_title());
        return Ok(());
    }
    if matches!(args.as_slice(), [flag] if help(flag))
        || matches!(args.as_slice(), [mode, flag] if matches!(mode.to_str(), Some("gui" | "generate" | "curves")) && help(flag))
    {
        println!("{USAGE}");
        return Ok(());
    }
    if let [mode, audio, output, options @ ..] = args.as_slice()
        && mode == Path::new("curves")
        && (options.is_empty() || (options.len() == 1 && options[0] == Path::new("--filter")))
    {
        return studio::export_curves(audio, output, !options.is_empty());
    }
    if args.first().is_some_and(|x| x == Path::new("generate")) {
        return studio::generate(&args[1..]);
    }
    bail!("{USAGE}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_pauses_and_closures() {
        let s = "lipsync version 1\na.wav\n24\n61\n1\nvoice\nline\n1\nline\n2\n50\n2\na 2 4 1\n2 E\nbaby 37 50 4\n37 MBP\n41 E\n44 MBP\n48 E";
        let p = pgo::parse(s.as_bytes(), 61).unwrap();
        assert_eq!(
            [0, 2, 5, 37, 41, 44, 48, 51].map(|i| p[i]),
            [
                Pose::Rest,
                Pose::E,
                Pose::Rest,
                Pose::Closed,
                Pose::E,
                Pose::Closed,
                Pose::E,
                Pose::Rest
            ]
        );
        for bad in [
            s.replace("48 E", "48 Q"),
            s.replace("48 E", "52 E"),
            s.replace("48 E", ""),
        ] {
            assert!(pgo::parse(bad.as_bytes(), 61).is_err());
        }
    }
}
