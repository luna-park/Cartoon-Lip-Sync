"""Exercise an already checked Windows ZIP against the 1.0 acceptance cases."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

from build_release import APP, digest, fixture, require, sample_project, scene_frames


def write_case(source, dest, version):
    with zipfile.ZipFile(source) as z:
        scene = json.loads(z.read("project.json"))
        scene["format"] = version
        if version < 3:
            scene["settings"].pop("detect_speech")
            scene["audio"].pop("vad_pauses")
        if version == 1:
            scene.pop("edits")
        if version == 5:
            scene["eye_edits"] = [dict(start=6000, end=16000, pose=dict(
                expression="Angry", spacing=120,
                placement=dict(x=36, y=30, scale=65, angle=-15)))]
        with zipfile.ZipFile(dest, "x", zipfile.ZIP_DEFLATED) as out:
            out.writestr("project.json", json.dumps(scene))
            for name in ("stereo.f32le", "photo.rgba"):
                out.writestr(name, z.read(name))


def check_projects(work, folder, env, cli):
    sample_project(work / "plain.cls")
    sample_project(work / "eyes.cls", eyes=True)
    results = {}
    tracks = {}
    for version in range(1, 6):
        name = f"v{version}"
        src = work / ("eyes.cls" if version >= 4 else "plain.cls")
        write_case(src, work / (name + ".cls"), version)
        results[version] = scene_frames(work, folder, env, cli, name)
        cli("generate", name + ".cls", name + ".dat")
        tracks[version] = (work / (name + ".dat")).read_bytes()
        require(tracks[version].startswith(b"MohoSwitch1"), name)
    require(tracks[1] != tracks[2] != tracks[3], "missing manual edit or VAD")
    require(tracks[3] == tracks[4] == tracks[5], "eye layer changed DAT")
    for a, b, expected in [(1, 2, {5, 6}), (4, 5, set(range(3, 8)))]:
        changed = {i for i, (x, y) in enumerate(zip(results[a], results[b])) if x != y}
        require(changed == expected, f"v{a} to v{b}: changed frames {changed}")
    print("CLS 1-5: DAT, 60 decoded frames, manual mouth and eye timing OK")


def check_styles(work, cli):
    fixture(work / "input.wav")
    seen = set()
    for style in ("cutout", "mouthpark", "toon", "comic"):
        for mode in ("classic", "procedural"):
            name = f"{style}-{mode}"
            options = ["--procedural"] if mode == "procedural" else []
            cli("generate", "input.wav", name, "--png-sequence", "--size=320x180",
                "--" + style, *options)
            frames = sorted((work / name).glob("*.png"))
            hashes = tuple(map(digest, frames))
            require(len(frames) == 48 and len(set(hashes)) > 1, f"missing animation: {name}")
            require(hashes not in seen, f"duplicate animation: {name}")
            seen.add(hashes)
            print(name, len(frames), "frames OK")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    archive = parser.parse_args().archive.resolve(strict=True)
    expected = Path(str(archive) + ".sha256").read_text(encoding="ascii").split()[0]
    require(digest(archive) == expected, "ZIP checksum mismatch")
    with tempfile.TemporaryDirectory(prefix="cls-accept-") as tmp:
        folder = Path(tmp) / "Проверка 1.0"
        work = Path(tmp) / "work"
        work.mkdir()
        with zipfile.ZipFile(archive) as z:
            manifest = json.loads(z.read("manifest.json"))
            files = manifest["files"]
            require(set(z.namelist()) == set(files) | {"manifest.json"}, "unexpected files")
            require(not any(p.lower().startswith("data/") or p.lower().endswith(".cls")
                            for p in files), "personal data in ZIP")
            coverage = json.loads(z.read("licenses/license-coverage.json"))
            require(not coverage["missing"], "missing license notices")
            z.extractall(folder)
        for name, sha in files.items():
            require(digest(folder / name) == sha, name)
        print(manifest["version"], manifest["git"], len(coverage["packages"]), "license entries")
        env = dict(os.environ, PATH="", APPDATA=tmp, LOCALAPPDATA=tmp, CARGO_HOME=tmp)
        for key in ("CARGO_TARGET_DIR", "ORT_DYLIB_PATH"):
            env.pop(key, None)

        def cli(*args):
            return subprocess.check_output([folder / APP, *args], env=env, cwd=work, timeout=120)

        check_projects(work, folder, env, cli)
        check_styles(work, cli)


if __name__ == "__main__":
    main()
