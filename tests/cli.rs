use std::{fs, process::Command};
#[test]
fn rejects_empty_audio_without_publishing() {
    let dir = std::env::temp_dir().join(format!("проверка cli {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("нет данных.ogg");
    fs::write(&input, []).unwrap();
    let out = dir.join("out.mp4");
    let r = Command::new(env!("CARGO_BIN_EXE_cartoon-lipsync"))
        .arg("generate")
        .arg(input)
        .arg(&out)
        .output()
        .unwrap();
    assert!(!r.status.success());
    assert!(!out.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn help_and_invalid_commands_share_usage() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cartoon-lipsync"))
            .args(args)
            .output()
            .unwrap()
    };
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert_eq!(help.status.code(), Some(0));
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.starts_with("Cartoon Lip Sync - "));
    for word in [
        "gui",
        "generate",
        "--filter",
        "--vad",
        "--enhance",
        "--hide-silence",
        "--toon",
        "--procedural",
        "curves",
        "--comic",
        "--pop",
        "--ink",
        "--mouthpark",
        "--cutout",
        "--bend",
        "--fps",
        "--size",
        "--color",
    ] {
        assert!(text.contains(word), "missing {word}");
    }
    for retired in ["compare", "render"] {
        assert!(!text.split_whitespace().any(|token| token == retired));
        let result = run(&[retired, "--help"]);
        assert!(!result.status.success());
        assert_eq!(
            String::from_utf8_lossy(&result.stderr).trim_end(),
            format!("Error: {}", text.trim_end())
        );
    }
    for args in [&["-h"][..], &["generate", "--help"], &["gui", "-h"]] {
        let r = run(args);
        assert!(r.status.success());
        assert_eq!(r.stdout, text.as_bytes());
    }
    for args in [&["unknown"][..], &["generate"], &["gui", "one", "two"]] {
        let r = run(args);
        assert!(!r.status.success());
        assert!(String::from_utf8_lossy(&r.stderr).contains(text.trim()));
    }
}

#[test]
fn version_uses_package_metadata_without_assets() {
    let dir = std::env::temp_dir().join(format!("cartoon-version-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let results = ["--version", "-V"].map(|flag| {
        Command::new(env!("CARGO_BIN_EXE_cartoon-lipsync"))
            .current_dir(&dir)
            .env("PATH", "")
            .arg(flag)
            .output()
    });
    fs::remove_dir(dir).unwrap();
    for result in results {
        let result = result.unwrap();
        assert_eq!(result.status.code(), Some(0));
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().trim(),
            format!("Cartoon Lip Sync v{}", env!("CARGO_PKG_VERSION"))
        );
        assert!(result.stderr.is_empty());
    }
}

#[cfg(windows)]
#[test]
fn windows_subsystem_matches_profile() {
    use std::io::{Read, Seek, SeekFrom};
    let mut exe = fs::File::open(env!("CARGO_BIN_EXE_cartoon-lipsync")).unwrap();
    let mut offset = [0u8; 4];
    exe.seek(SeekFrom::Start(0x3c)).unwrap();
    exe.read_exact(&mut offset).unwrap();
    // PE signature, COFF header, then Subsystem in the optional header.
    exe.seek(SeekFrom::Start(u32::from_le_bytes(offset) as u64 + 24 + 68))
        .unwrap();
    let mut subsystem = [0u8; 2];
    exe.read_exact(&mut subsystem).unwrap();
    let expected = if cfg!(debug_assertions) { 3 } else { 2 };
    assert_eq!(u16::from_le_bytes(subsystem), expected);
}
