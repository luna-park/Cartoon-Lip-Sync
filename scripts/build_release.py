"""Build the standalone Windows x64 distribution. Only packaging requires Python."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

from verify_media import ROOT, digest, require, fixture

TARGET = "x86_64-pc-windows-msvc"
APP = "CartoonLipSync.exe"
MODELS = {
    "offline.onnx": "68d62f6a738ec41ce09b5caeed7fe947ef01bc45d328641f696266c22a38952f",
    "silero-vad-6.3-sequence.onnx": "b8918bcf4e9e13870dd43a6eda22ab4faaa0afcb22b9c7cd6bc85900d30cffca",
}
CRT_FILES = ("msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll")


def private_paths():
    home = Path.home()
    roots = {"home": home, "cargo": Path(os.getenv("CARGO_HOME", home / ".cargo")),
             "rustup": Path(os.getenv("RUSTUP_HOME", home / ".rustup")),
             "tmp": Path(tempfile.gettempdir()), "source": ROOT,
             "target": Path(os.getenv("CARGO_TARGET_DIR", ROOT / "target"))}
    return {name: path.absolute() for name, path in roots.items()}


def build_env():
    env = os.environ.copy()
    extra = env.get("CARGO_ENCODED_RUSTFLAGS")
    flags = extra.split("\x1f") if extra else env.get("RUSTFLAGS", "").split()
    for name, path in private_paths().items():
        for prefix in (str(path), path.as_posix()):
            flags.append(f"--remap-path-prefix={prefix}=/build/{name}")
    flags.append("-Clink-arg=/PDBALTPATH:%_PDB%")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return env


def check_paths(data):
    # Compare both common separator and encoding forms. Do not log local paths.
    lower = data.lower()
    for name, path in private_paths().items():
        for prefix in (str(path), path.as_posix()):
            for encoding in ("utf-8", "utf-16le"):
                require(prefix.encode(encoding).lower() not in lower,
                        f"Local {name} path in {APP} ({encoding})")


def find_crt():
    if os.environ.get("CLS_CRT_DIR"):
        return Path(os.environ["CLS_CRT_DIR"])
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    vs = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
                                  "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                  "-property", "installationPath", "-utf8"], encoding="utf-8").strip()
    require(vs, "Install the MSVC x64 build tools or specify CLS_CRT_DIR")
    base = Path(vs) / "VC/Redist/MSVC"
    for path in sorted(base.glob("*/x64/Microsoft.VC*.CRT"), reverse=True):
        if all((path / name).is_file() for name in CRT_FILES):
            return path
    raise ValueError("Set CLS_CRT_DIR to the x64 Microsoft.VC*.CRT redistributable directory")


def find_ffmpeg():
    # A Chocolatey shim is a launcher, not a standalone encoder.
    if os.environ.get("CLS_FFMPEG"):
        return Path(os.environ["CLS_FFMPEG"]).resolve(strict=True)
    choco = Path(os.environ.get("ChocolateyInstall", "C:/ProgramData/chocolatey"))
    bundled = choco / "lib/ffmpeg-full/tools/ffmpeg/bin/ffmpeg.exe"
    if bundled.is_file():
        return bundled
    exe = shutil.which("ffmpeg.exe")
    require(exe, "Set CLS_FFMPEG to the static Gyan ffmpeg.exe")
    return Path(exe).resolve(strict=True)


def package_notices(folder, packages, put):
    shared = ROOT / "licenses/rust"
    catalog = json.loads((shared / "workspaces.json").read_text(encoding="utf-8"))
    report = {}
    missing = []
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if not package["source"]:
            continue
        key = package["name"] + "-" + package["version"]
        base = Path(package["manifest_path"]).parent
        origin = f"https://crates.io/crates/{package['name']}/{package['version']}"
        sources = {}
        for path in sorted(base.iterdir()):
            if path.is_file() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")):
                sources[path] = origin
        if not sources:
            vcs = base / ".cargo_vcs_info.json"
            rev = json.loads(vcs.read_bytes())["git"]["sha1"] if vcs.is_file() else ""
            workspace = catalog.get(rev, {})
            if key in workspace.get("packages", []):
                for record in workspace["files"]:
                    path = shared / record["name"]
                    require(digest(path) == record["sha256"], f"changed license: {key}")
                    sources[path] = f"https://github.com/{workspace['repo']}/blob/{rev}/{path.name}"
        if not sources:
            missing.append(key)
        if package["name"] == "epaint_default_fonts":
            for name in ("Hack-Regular.txt", "UFL.txt", "OFL.txt", "emoji-icon-font-mit-license.txt"):
                sources[base / "fonts" / name] = origin + " (fonts/)"
        for path in sources:
            put(path, f"licenses/rust/{key}/{path.name}")
        report[key] = dict(license=package["license"], crate=origin,
                           sources={path.name: url for path, url in sources.items()})
    coverage = dict(packages=report, missing=missing)
    log = output_directory() / "license-coverage.json"
    log.write_text(json.dumps(coverage, indent=2), encoding="utf-8")
    require(not missing, f"Missing license sources: {missing}. See {log.name}")
    put(log, "licenses/license-coverage.json")
    notices = [f"{key}  {item['license']}  {item['crate']}" for key, item in report.items()]
    (folder / "licenses/Rust.txt").write_text("\n".join(notices) + "\n", encoding="utf-8")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True, encoding="utf-8").strip()


def git_state():
    return dict(commit=git("rev-parse", "HEAD"), dirty=bool(git("status", "--porcelain", "-uall")))


def versions(folder, packages):
    def version(*args):
        text = subprocess.check_output(args, cwd=ROOT, stderr=subprocess.STDOUT,
                                       timeout=20, encoding="utf-8").strip()
        require(text, f"Empty version for {Path(args[0]).name}")
        return text.splitlines()[0]
    dlls = subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
         "Get-ChildItem -File -Filter *.dll | ForEach-Object {"
         "[pscustomobject]@{name=$_.Name; version=$_.VersionInfo.FileVersion}} | ConvertTo-Json"],
        cwd=folder, encoding="utf-8")
    native = {item["name"]: item["version"] for item in json.loads(dlls)}
    require(len(native) == len(CRT_FILES) + 1 and all(native.values()), "missing DLL versions")
    return dict(rustc=version("rustc", "--version"), cargo=version("cargo", "--version"),
                ffmpeg=version(folder / "ffmpeg.exe", "-version"),
                ort=next(p["version"] for p in packages if p["name"] == "ort"),
                dlls=native)


def assemble(folder, release, packages, version, revision):
    def put(src, name):
        dest = folder / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        require(not dest.exists(), f"duplicate entry {name}")
        # Follow Cargo's DirectML link, never archive the link itself.
        shutil.copyfile(src, dest)

    put(release / "cartoon-lipsync.exe", APP)
    check_paths((folder / APP).read_bytes())
    dll = release / "DirectML.dll"
    require(digest(dll) == "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1",
            "DirectML changed; verify runtime licenses before packaging")
    put(dll, dll.name)
    crt = find_crt()
    for name in CRT_FILES:
        put(crt / name, name)
    ff = find_ffmpeg()
    require(ff.stat().st_size > 10_000_000, "Expected a real static ffmpeg.exe, not a shim")
    put(ff, "ffmpeg.exe")
    put(ff.parent.parent / "LICENSE", "licenses/FFmpeg.txt")
    put(ff.parent.parent / "README.txt", "licenses/FFmpeg-build.txt")


    put(ROOT / "LICENSE", "licenses/CartoonLipSync.txt")
    put(ROOT / "models/LICENSE.silero-vad.txt", "licenses/Silero-VAD.txt")
    for name in ("Apache-2.0.txt", "ONNX-Runtime.txt", "ONNX-ThirdPartyNotices.txt",
                 "DirectML-LICENSE.txt", "DirectML-ThirdPartyNotices.txt", "Components.txt"):
        put(ROOT / "licenses" / name, "licenses/" + name)

    package_notices(folder, packages, put)
    heading = f"Cartoon Lip Sync {version} | Windows x64 | luna-park discoteque\n\n"
    (folder / "README.txt").write_text(
        heading + "For Russian instructions, see README.ru.txt.\n\n"
        "Extract the entire archive to a writable folder and run CartoonLipSync.exe.\n"
        "No installation or internet connection is required. Both models are built into the EXE.\n"
        "Keep ffmpeg.exe, the DLLs and the licenses folder next to the application.\n"
        "Drop an audio file into the window. For noisy recordings, try Speech detection.\n"
        "Enable Procedural for smooth motion in any style. Select Mouth and adjust Bend for a smile or frown.\n"
        "Click + Eyes to add an expression. Adjust Spacing to change the distance between the eyes.\n"
        "Projects with eyes require version 0.7.0 or later, even when the eyes are hidden.\n"
        "In Visemes, drag an edge across blocks or press Delete to clear the selection.\n"
        "Save your work as a .cls project. Recent paths are stored in data/recent.json.\n"
        "Export names and project paths are in data/export-names.json. Share the original ZIP to keep paths private.\n"
        "For command-line help, run CartoonLipSync.exe --help.\n", encoding="utf-8-sig")
    (folder / "README.ru.txt").write_text(
        heading + "Инструкция на английском языке находится в README.txt.\n\n"
        "Распакуй весь архив в папку с правом записи и запусти CartoonLipSync.exe.\n"
        "Обе модели встроены в EXE. Установка и подключение к интернету не нужны.\n"
        "Оставь ffmpeg.exe, библиотеки DLL и папку licenses рядом с приложением.\n"
        "Перетащи запись в окно или нажми Open audio. Для шумной записи попробуй Speech detection.\n"
        "Нажми Play для просмотра, Visemes для правки поз и Save для сохранения проекта .cls.\n"
        "Включи Procedural для плавного движения в любом стиле. Выбери Mouth и настрой изгиб рта через Bend.\n"
        "Нажми + Eyes и выбери выражение. Поле Spacing меняет расстояние между глазами.\n"
        "Для проектов с глазами, даже скрытыми, нужна версия 0.7.0 или новее.\n"
        "В Visemes потяни границу поверх соседних блоков или нажми Delete для очистки выделения.\n"
        "Пути проектов и имена экспорта находятся в data/recent.json и data/export-names.json.\n"
        "Чтобы не передать личные пути, отправляй исходный ZIP.\n"
        "Справка командной строки доступна по команде CartoonLipSync.exe --help.\n", encoding="utf-8-sig")
    files = {f.relative_to(folder).as_posix(): digest(f)
             for f in sorted(folder.rglob("*")) if f.is_file()}
    manifest = dict(version=version, platform=TARGET, embedded_models=MODELS, files=files,
                    git=revision, versions=versions(folder, packages))
    (folder / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    return files


def sample_project(path, *, eyes=False):
    # Twelve frames. VAD silences frames 4-9. A manual MBP wins on 6-7.
    placement = dict(x=50, y=50, scale=100, angle=0)
    settings = dict(style="Cutout", placement=placement, width=160, height=90, fps=24,
                    color=[0, 255, 0], transparent=True, enhanced=False, hide_silence=True,
                    detect_speech=True)
    audio = dict(name="absent.wav", poses=[3]*25, refined=[3]*25, transitions=[],
                 vad_pauses=[False]*4 + [True]*8 + [False]*4)
    photo = dict(width=16, height=9, fit="Cover", placement=placement, visible=True, editing=False)
    scene = dict(format=3, audio=audio, settings=settings, photo=photo, position=0, filter=False,
                 edits=[dict(start=10000, end=14000, pose=1)])
    if eyes:
        scene["format"] = 4
        settings["eyes"] = dict(expression="Surprised", spacing=75, visible=True,
                                placement=dict(placement, angle=90))
    with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as z:
        z.writestr("project.json", json.dumps(scene))
        z.writestr("stereo.f32le", struct.pack("<ff", 0.125, 0.125)*24000)
        # Premultiplied RGBA. A translucent photo reveals compositing order and alpha loss.
        pixel = (26, 79, 110, 128) if eyes else (52, 158, 220, 255)
        z.writestr("photo.rgba", bytes(pixel)*16*9)


def scene_frames(cwd, folder, env, cli, name):
    frames = name + "-frames"
    cli("generate", name + ".cls", frames, "--png-sequence")
    raw = subprocess.check_output(
        [folder / "ffmpeg.exe", "-nostdin", "-v", "error", "-xerror", "-i",
         frames + "/frame-%06d.png", "-pix_fmt", "rgba", "-f", "rawvideo", "-"],
        cwd=cwd, env=env, timeout=60)
    size = 160*90*4
    require(len(raw) == 12*size, f"wrong frame count for {name}")
    return [raw[i:i+size] for i in range(0, len(raw), size)]


def check_eye_frame(frame, pose, number):
    def pixel(x, y):
        start = 4*(160*y+x)
        return tuple(frame[start:start+4])

    # The photo is stored premultiplied and exported as straight RGBA.
    bg = pixel(20, 10)
    require(bg[3] == 128 and all(abs(a-b) <= 1 for a, b in zip(bg, (52, 158, 220))),
            f"wrong photo or alpha on frame {number}")
    # At 90 degrees and 75% spacing the pupils lie on a vertical axis.
    # An open Cutout mouth covers both pupils. Hidden frames and manual MBP leave them visible.
    if pose == "A":
        require(pixel(79, 30) == (255, 254, 250, 255) and pixel(79, 60) == (37, 36, 37, 255),
                f"mouth must cover eyes on frame {number}")
    else:
        require(all(pixel(79, y) == (48, 47, 51, 255) for y in (30, 60))
                and all(pixel(79, y) == (255, 255, 255, 255) for y in (24, 66)),
                f"wrong eye position or visibility on frame {number}")
    if pose == "-":
        require(pixel(80, 45) == bg, f"mouth visible in pause on frame {number}")


def check_scene(cwd, folder, env, cli):
    sample_project(cwd / "project.cls")
    cli("generate", "project.cls", "scene.dat")
    expected = ["MohoSwitch1", "1 rest", "2 AI", "4 rest", "5 rest",
                "6 MBP", "8 rest", "9 rest", "10 AI", "13 rest"]
    require((cwd / "scene.dat").read_text(encoding="ascii").splitlines() == expected,
            "project timing, VAD or manual overrides changed")
    poses = "-AA--rr--AAA"
    frames = scene_frames(cwd, folder, env, cli, "project")
    bg = bytes((52, 158, 220, 255))
    for i, (frame, pose) in enumerate(zip(frames, poses, strict=True)):
        require(frame[4*(10*160+20):4*(10*160+21)] == bg, f"wrong photo on frame {i+1}")
        changed = sum(frame[j:j+4] != bg for j in range(0, len(frame), 4))
        ok = {"-": changed == 0, "A": changed > 350, "r": 0 < changed < 350}
        require(ok[pose], f"wrong project pose on frame {i+1} ({changed} pixels)")

    sample_project(cwd / "eyes.cls", eyes=True)
    cli("generate", "eyes.cls", "eyes.dat")
    require((cwd / "eyes.dat").read_bytes() == (cwd / "scene.dat").read_bytes(),
            "eyes changed DAT keys")
    eyes = scene_frames(cwd, folder, env, cli, "eyes")
    for number, (frame, pose) in enumerate(zip(eyes, poses, strict=True), 1):
        check_eye_frame(frame, pose, number)


def check_windowed(exe):
    pe = struct.unpack_from("<I", exe, 0x3c)[0]
    require(exe[pe:pe+4] == b"PE\0\0", "invalid Windows executable")
    # PE signature + COFF header, then Subsystem in the optional header.
    subsystem = struct.unpack_from("<H", exe, pe + 24 + 68)[0]
    require(subsystem == 2, f"expected Windows GUI subsystem, got {subsystem}")


def verify(archive, files, version, root):
    cwd = root / "work"
    cwd.mkdir()
    folder = root / "Проверка релиза"
    with zipfile.ZipFile(archive) as z:
        names = z.namelist()
        require(len(names) == len(set(n.casefold() for n in names))
                and set(names) == set(files) | {"manifest.json"}, "unexpected ZIP contents")
        manifest = json.loads(z.read("manifest.json"))
        require(manifest["files"] == files and manifest["git"] == git_state()
                and manifest["version"] == version, "manifest mismatch")
        exe = z.read(APP)
        check_paths(exe)
        check_windowed(exe)
        ico = (ROOT / "assets/brand/smile.ico").read_bytes()
        require(struct.unpack_from("<HHH", ico) == (0, 1, 10), "invalid icon directory")
        for i in range(10):
            length, offset = struct.unpack_from("<II", ico, 6 + 16*i + 8)
            require(length > 0 and offset + length <= len(ico)
                    and ico[offset:offset+length] in exe, f"missing icon resource {i}")
        for name in MODELS:
            require((ROOT / "models" / name).read_bytes() in exe, f"model not embedded: {name}")
        z.extractall(folder)
    for name, expected in files.items():
        require(digest(folder / name) == expected, f"invalid archive entry {name}")
    env = dict(os.environ, PATH="", LOCALAPPDATA=str(cwd), APPDATA=str(cwd), CARGO_HOME=str(cwd))
    for key in ("CARGO_TARGET_DIR", "ORT_DYLIB_PATH"):
        env.pop(key, None)

    def cli(*args):
        return subprocess.check_output([folder / APP, *args], cwd=cwd, env=env, timeout=120)

    require(cli("--version").decode().strip() == f"Cartoon Lip Sync v{version}", "wrong EXE")
    require(b"generate" in cli("--help"), "missing CLI help")
    invalid = subprocess.run([folder / APP, "generate"], cwd=cwd, env=env,
                             capture_output=True, timeout=30)
    require(invalid.returncode != 0 and b"Usage:" in invalid.stderr, "missing CLI error")
    fixture(cwd / "test.wav")
    check_scene(cwd, folder, env, cli)
    for ext in ("mp4", "mov", "webm", "dat"):
        cli("generate", "test.wav", "test." + ext, "--size=320x180", "--vad", "--hide-silence")
        output = cwd / ("test." + ext)
        if ext == "dat":
            require(output.read_bytes().startswith(b"MohoSwitch1"), "invalid DAT")
        else:
            subprocess.run([folder / "ffmpeg.exe", "-nostdin", "-v", "error", "-xerror",
                            "-fflags", "+noparse+nofillin", "-i", output, "-f", "null", "-"],
                           cwd=cwd, env=env, timeout=120, check=True)
    cli("generate", "test.wav", "frames", "--png-sequence", "--size=320x180")
    require(len(list((cwd / "frames").glob("*.png"))) == 48, "wrong PNG count")
    require(not any(name.lower().startswith("tools/") or "rhubarb" in name.lower()
                    or "/sphinx/" in name.lower() for name in names), "obsolete comparison assets")
    print("Extracted ZIP verified with empty PATH: CLS v3 and v4 with eyes, background, edits, VAD, MP4, MOV, WebM, DAT, PNG")


def output_directory():
    return Path(os.environ.get("CLS_RELEASE_DIR", ROOT / "outputs/releases"))


def check_candidate(archive, version, revision, branch):
    require(branch == "main" and not revision["dirty"], "Publication requires a clean main branch")
    require(archive.name == f"CartoonLipSync-{version}-win64.zip", "wrong release filename")
    checksum = archive.with_suffix(".zip.sha256")
    sha = digest(archive)
    require(checksum.read_text(encoding="ascii").splitlines() == [f"{sha}  {archive.name}"],
            "invalid release checksum or filename")
    with zipfile.ZipFile(archive) as z:
        manifest = json.loads(z.read("manifest.json"))
        require(manifest["version"] == version and manifest["git"] == revision
                and manifest["platform"] == TARGET and manifest["embedded_models"] == MODELS,
                "release metadata mismatch")
        files = manifest["files"]
        names = z.namelist()
        require(len(names) == len(set(n.casefold() for n in names))
                and set(names) == set(files) | {"manifest.json"}
                and "manifest.json" not in files
                and {APP, "ffmpeg.exe", *CRT_FILES, "DirectML.dll", "README.txt", "README.ru.txt",
                     "licenses/license-coverage.json"} <= set(files),
                "unexpected release contents")
        for name, expected in files.items():
            data = z.read(name)
            require(hashlib.sha256(data).hexdigest() == expected, f"invalid archive entry {name}")
            if name == APP:
                check_paths(data)
                check_windowed(data)
                for model, fingerprint in MODELS.items():
                    weights = (ROOT / "models" / model).read_bytes()
                    require(hashlib.sha256(weights).hexdigest() == fingerprint and weights in data,
                            f"unexpected embedded model: {model}")
    return sha, digest(checksum)


def preflight(archive):
    revision = git_state()
    branch = git("branch", "--show-current")
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--locked", "--offline", "--format-version", "1"], cwd=ROOT))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "cartoon-lipsync")
    tag = f"v{version}"
    if git("tag", "--list", tag):
        require(git("rev-parse", f"refs/tags/{tag}^{{commit}}") == revision["commit"], "tag mismatch")
    sha, sidecar = check_candidate(archive, version, revision, branch)
    require(git_state() == revision and git("branch", "--show-current") == branch,
            "checkout changed during verification")
    print(f"{tag} {revision['commit']}\nZIP SHA-256 {sha}\nChecksum file SHA-256 {sidecar}")


def main():
    require(os.name == "nt", "Windows x64 MSVC is required")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-release", type=Path, metavar="ZIP",
                        help="verify an existing local release before manual publication")
    args = parser.parse_args()
    if args.check_release:
        return preflight(args.check_release)
    os.chdir(ROOT)
    require(f"host: {TARGET}" in subprocess.check_output(["rustc", "-vV"], text=True), "wrong host")
    for name, expected in MODELS.items():
        path = ROOT / "models" / name
        require(path.is_file() and digest(path) == expected, f"Check models/{name} (see README.md)")
    revision = git_state()
    subprocess.run(["cargo", "build", "--release", "--features", "portable", "--locked"], check=True, env=build_env())
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--offline",
                                              "--format-version", "1", "--filter-platform", TARGET]))
    version = next(p["version"] for p in meta["packages"] if p["id"] == meta["resolve"]["root"])
    release = Path(meta["target_directory"]) / "release"
    dest = output_directory()
    dest.mkdir(parents=True, exist_ok=True)
    out = dest / f"CartoonLipSync-{version}-win64.zip"
    with tempfile.TemporaryDirectory(prefix="cls-pack-") as tmp, tempfile.TemporaryDirectory(dir=dest) as stage:
        root = Path(tmp)
        folder = root / "package"
        files = assemble(folder, release, meta["packages"], version, revision)
        archive = Path(stage) / out.name
        with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED, compresslevel=5) as z:
            for name in sorted([*files, "manifest.json"]):
                z.write(folder / name, name)
        verify(archive, files, version, root)
        sha = digest(archive)
        checksum = Path(stage) / (out.name + ".sha256")
        checksum.write_text(f"{sha}  {out.name}\n", encoding="ascii")
        require(git_state() == revision, "Git revision or working tree status changed")
        archive.replace(out)
        checksum.replace(dest / checksum.name)
        print(f"{out} ({out.stat().st_size:,} bytes)\nSHA-256 {sha}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, struct.error, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        sys.exit(f"Release failed: {error}")
