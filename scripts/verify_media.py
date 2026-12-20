"""Generate and validate fresh media using only Python's standard library and FFmpeg."""
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import wave
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MODEL = ROOT / "models/offline.onnx"
RATE, FPS, WIDTH, HEIGHT = 48000, 24, 320, 180


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        h = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
        return h.hexdigest()


# Boundaries in milliseconds. Nonzero samples immediately outside each
# interval keep the 149/150 ms cases independent of waveform zero crossings.
PAUSES = [(0, 250), (500, 600), (800, 949), (1100, 1250), (1700, 2000)]


def fixture(path):
    samples = bytearray()
    for i in range(2 * RATE):
        ms = i // (RATE // 1000)
        phase = math.tau * (175 if ms < 1000 else 285) * i / RATE
        value = sum(math.sin(k * phase) / k for k in range(1, 7))
        sample = round(value * 11000)
        for start, end in PAUSES:
            if start <= ms < end:
                sample = 0
            elif i in (start * 48 - 1, end * 48):
                sample = 8000
        samples.extend(struct.pack("<h", sample))
    with wave.open(str(path), "wb") as stream:
        stream.setparams((1, 2, RATE, 0, "NONE", ""))
        stream.writeframes(samples)


def pause_ms(frame):
    centre = (frame + 0.5) * 1000 / FPS
    return next((end - start for start, end in PAUSES if start <= centre < end), 0)


def decode(path, *args):
    return subprocess.check_output(
        ["ffmpeg", "-v", "error", "-nostdin", "-xerror", "-i", path, *args, "-"]
    )


def audio(path):
    pcm = decode(path, "-map", "0:a:0", "-ar", str(RATE), "-ac", "1", "-f", "s16le")
    return [s for s, in struct.iter_unpack("<h", pcm)]


def streams(path, reference, width, height):
    mov = path.suffix == ".mov"
    streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_streams", "-of", "json", path]
    ))["streams"]
    require(len(streams) == 2, "expected two streams")
    video, sound = streams
    codecs = ("prores", "pcm_s16le") if mov else ("h264", "aac")
    require((video["codec_name"], sound["codec_name"]) == codecs, "unexpected codecs")
    require((video["width"], video["height"]) == (width, height), "wrong size")
    require(video["avg_frame_rate"] == f"{FPS}/1", "wrong FPS")
    require(all(abs(float(s["duration"]) - 2) <= 1 / FPS for s in streams), "duration mismatch")
    actual = audio(path)
    require(abs(len(actual) - len(reference)) <= 1024, "audio length mismatch")
    dot = sum(a * b for a, b in zip(actual, reference))
    norm = math.sqrt(sum(x*x for x in actual) * sum(y*y for y in reference))
    require(norm and dot / norm > 0.98, "audio changed or shifted")

    return dict(sha256=digest(path), codecs=codecs, frames=2*FPS, fps=FPS,
                audio_similarity=dot/norm, alpha_checked=mov)


def hidden_indices(exe, source, run):
    # Compare against the same analysis with automatic poses visible.
    dat = run / "automatic.dat"
    subprocess.run([exe, "generate", source, dat, "--cutout", "--enhance", f"--fps={FPS}"],
                   cwd=ROOT, check=True)
    keys = [line.split() for line in dat.read_text(encoding="ascii").splitlines()[1:]]
    hidden = {i for (start, name), (stop, _) in zip(keys, keys[1:])
              if name in ("rest", "MBP") for i in range(int(start)-1, int(stop)-1)}
    require(all(i in hidden for i in range(2*FPS) if pause_ms(i)), "unexpected pose in silence")
    return hidden


def verify(path, reference, hidden_frames):
    mov = path.suffix == ".mov"
    result = streams(path, reference, WIDTH, HEIGHT)
    opts = ["-vf", "alphaextract"] if mov else []
    raw = decode(path, *opts, "-pix_fmt", "gray", "-f", "rawvideo")
    size = WIDTH * HEIGHT
    require(len(raw) == 2 * FPS * size, "wrong decoded frame count")
    pauses = changes = hidden = 0
    rest = raw[12*size:13*size]  # centre of frame 12 is inside the 100 ms gap
    for i in range(2 * FPS):
        frame = raw[i*size:(i+1)*size]
        duration = pause_ms(i)
        invisible = i in hidden_frames
        if mov:
            require(frame[0] == 0 and max(frame) == (0 if invisible else 255),
                    f"invalid alpha or visibility at frame {i}")
        else:
            require((min(frame) > 125) == invisible, f"wrong visibility at frame {i}")
        if invisible:
            hidden += 1
        elif duration:
            delta = sum(abs(a-b) for a,b in zip(frame, rest)) / size
            require(delta < 0.7, f"mouth moves in silence at {i}")
            pauses += 1
        elif sum(abs(a-b) for a,b in zip(frame, rest)) / size > 1:
            changes += 1
    require(changes, "static output throughout all signals")
    return dict(result, closed_frames=pauses, hidden_frames=hidden, changed_frames=changes)


def scene_runner():
    output = subprocess.check_output(
        ["cargo", "test", "--locked", "--bin", "cartoon-lipsync",
         "--no-run", "--message-format=json"], cwd=ROOT, text=True, encoding="utf-8"
    )
    binaries = [m["executable"] for m in map(json.loads, output.splitlines())
                if m.get("executable") and m["profile"]["test"]]
    require(len(binaries) == 1, "expected one test executable")
    return Path(binaries[0])


def export_scene(runner, folder, recipe):
    folder.mkdir()
    (folder / "scene.json").write_text(json.dumps(recipe), encoding="utf-8")
    out = folder / ("scene.mov" if recipe["transparent"] else "scene.mp4")
    subprocess.run([runner, "--ignored", "--exact", "gui::qa::export_scene"],
                   cwd=ROOT, env=dict(os.environ, CARTOON_QA_DIR=str(folder)), check=True)
    require(out.is_file(), "scene driver produced no file")
    return out


def marker_image(path):
    # Opaque blue field with red, yellow and transparent fiducials.
    rgba = bytearray(bytes((40, 100, 220, 255)) * 120 * 80)
    for x, y, color in [(45, 55, (245, 20, 20, 255)), (75, 25, (250, 230, 15, 255)),
                        (60, 18, (0, 0, 0, 0))]:
        for row in range(y-5, y+5):
            pos = (row * 120 + x-5) * 4
            rgba[pos:pos+40] = bytes(color) * 10
    subprocess.run(["ffmpeg", "-v", "error", "-n", "-f", "rawvideo", "-s", "120x80",
                    "-pix_fmt", "rgba", "-i", "-", "-frames:v", "1", path],
                   input=rgba, check=True)


def verify_scene(path, reference, w, h, visible):
    result = streams(path, reference, w, h)
    data = decode(path, "-pix_fmt", "rgba", "-f", "rawvideo")
    size = w * h * 4
    require(len(data) == 2 * FPS * size, "wrong composition length")
    k = 0.9 * min(w, h) / 80
    cx, cy = 0.36 * w, h / 2

    def pixel(frame, x, y):
        pos = frame * size + (int(y) * w + int(x)) * 4
        return tuple(data[pos:pos+4])

    for i in range(2 * FPS):
        if not visible:
            r, g, b, _ = pixel(i, cx - 15*k, cy - 15*k)
            require(g > 230 and max(r, b) < 30, "hidden photo leaked into MP4")
            continue
        # A clockwise quarter turn maps (u, v) to (-v, u).
        red = pixel(i, cx - 15*k, cy - 15*k)
        yellow = pixel(i, cx + 15*k, cy + 15*k)
        require(red[0] > 200 and red[1] < 60 and red[2] < 60, "red marker misplaced")
        require(min(yellow[:2]) > 190 and yellow[2] < 60, "yellow marker misplaced")
        require(pixel(i, cx + 22*k, cy)[3] < 5, "transparent hole lost")
        require(pixel(i, w-2, cy)[3] < 5, "uncovered edge is opaque")
        require(pixel(i, 2, cy)[3] == (255 if w <= h else 0), "wrong clipping")
        if pause_ms(i) and i != 12:
            require(pixel(i, cx, cy)[2] > 180, "photo lost in automatic pause")

    # A manual Rest at frame index 12 crosses the blue centre vertically in the short pause.
    def dark(x, y):
        rgba = pixel(12, x, y)
        return rgba[3] > 240 and max(rgba[:3]) < 110

    points = [(x, y) for y in range(h) for x in range(w) if dark(x, y)]
    require(points, "mouth missing above background")
    xs, ys = zip(*points)
    expected = 1.65 * 124 * 0.42 * min(w/480, h/270)
    require(abs((max(xs)+min(xs))/2-cx) < 6 and abs((max(ys)+min(ys))/2-cy) < 4,
            "mouth centre misplaced")
    require(max(xs)-min(xs) < expected/2 and abs(max(ys)-min(ys)-expected) < 5,
            "mouth rotation or scale mismatch")
    return dict(result, visible_background=visible, mouth_bounds=[min(xs), min(ys), max(xs), max(ys)])


def scenes(run, source, reference, report, inputs):
    runner = scene_runner()
    picture = run / "markers.png"
    marker_image(picture)
    inputs.update(scene_runner=runner, picture=picture)
    report["sha256"].update(scene_runner=digest(runner), picture=digest(picture))
    for w, h, visible in [(320, 180, True), (240, 240, True), (180, 320, True), (320, 180, False)]:
        key = f"{w}x{h}-" + ("photo" if visible else "hidden")
        scale = 100 * 0.9 * min(w, h) / 80 / min(w/120, h/80)
        recipe = dict(audio=str(source), picture=str(picture), size=[w, h],
                      mouth=[36, 50, 42, 90], background=[36, 50, scale, 90],
                      cover=False, visible=visible, transparent=visible, hide_silence=True, rest_probe=True)
        item = report["outputs"][key] = {"recipe": recipe}
        out = export_scene(runner, run / key, recipe)
        item.update(verify_scene(out, reference, w, h, visible))
        print(key, "OK")

    # Manual poses override the opening silence, then hide the mouth during sound.
    for transparent in (False, True):
        key = "manual-" + ("mov" if transparent else "mp4")
        recipe = dict(audio=str(source), picture=str(picture), size=[WIDTH, HEIGHT],
                      mouth=[50, 50, 100, 0], background=[50, 50, 100, 0],
                      cover=False, visible=False, transparent=transparent,
                      hide_silence=True, manual=True)
        item = report["outputs"][key] = {"recipe": recipe}
        out = export_scene(runner, run / key, recipe)
        item.update(streams(out, reference, WIDTH, HEIGHT))
        opts = ["-vf", "alphaextract"] if transparent else []
        raw = decode(out, *opts, "-pix_fmt", "gray", "-f", "rawvideo")
        size = WIDTH * HEIGHT
        require(len(raw) == 2 * FPS * size, "wrong manual frame count")
        frames = [raw[i*size:(i+1)*size] for i in range(9)]
        pixels = [sum(v > 128 if transparent else v < 90 for v in f) for f in frames]
        require(min(pixels[:3]) > 1200, "missing manual open pose")
        require(all(50 < v < 1200 for v in pixels[3:6]), "missing manual closure")
        require(max(pixels[6:]) == 0, "manual hide failed")
        item["mouth_pixels"] = pixels
        print(key, "OK")


def compare_rgba(png, webm, count):
    size = 4 * WIDTH * HEIGHT
    require(len(png) == len(webm) == count * size, "bad RGBA frame count")
    worst = 0.0
    visible = 0
    for i in range(count):
        ref = png[i*size:(i+1)*size]
        actual = webm[i*size:(i+1)*size]
        alpha = ref[3::4]
        error = sum(abs(x-y) for x, y in zip(actual[3::4], alpha)) / len(alpha)
        require(error < 2, f"WebM alpha mismatch on frame {i+1}")
        # Ignore transparent RGB and antialiased edges. Use the reference mask
        # so a missing mouth cannot remove its own pixels from the comparison.
        pixels = [4*j for j, a in enumerate(alpha) if a >= 240]
        if not pixels:
            continue
        visible += 1
        for c, channel in enumerate("RGB"):
            mae = sum(abs(ref[j+c]-actual[j+c]) for j in pixels) / len(pixels)
            require(mae < 12, f"WebM {channel} mismatch on frame {i+1}: {mae:.2f}")
            worst = max(worst, mae)
    require(visible > 0, "no opaque mouth pixels to compare")
    return dict(alpha_checked=True, rgb_frames=visible, max_channel_mae=worst)


def dat_fixture(source, dest):
    # 16 three-frame intervals at 24 fps. Exercise all pose IDs and hiding
    # without depending on the model's automatic cues or the exporter mapping.
    poses = [3, 1, 15, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0]
    require(FPS == 24 and RATE == 48000, "update DAT fixture timing")
    with zipfile.ZipFile(source) as src, zipfile.ZipFile(dest, "x", zipfile.ZIP_DEFLATED) as dst:
        scene = json.loads(src.read("project.json"))
        scene["edits"] = [dict(start=i*6000, end=(i+1)*6000, pose=p)
                          for i, p in enumerate(poses)]
        dst.writestr("project.json", json.dumps(scene))
        for name in ("stereo.f32le", "photo.rgba"):
            dst.writestr(name, src.read(name))


def verify_dat(lines):
    expected = ["MohoSwitch1", "1 AI", "4 MBP", "7 rest", "9 rest", "10 etc",
                "13 E", "16 O", "19 U", "22 FV", "25 L", "28 WQ", "31 etc",
                "34 U", "37 E", "40 etc", "43 AI", "46 rest", "49 rest"]
    require(len(lines) == len(expected), "wrong DAT line count")
    for number, (line, wanted) in enumerate(zip(lines, expected), 1):
        require(line == wanted, f"DAT line {number}: expected {wanted!r}, got {line!r}")
    return len(expected) - 1


def additional_formats(run, reference, report, exe):
    source = run / "manual-mov" / "scene.cls"
    frames = run / "frames"
    webm = run / "manual.webm"
    dat = run / "manual.dat"
    dat_source = run / "all-poses.cls"
    dat_fixture(source, dat_source)
    for dest in (frames, webm, dat):
        args = [exe, "generate", dat_source if dest == dat else source, dest]
        if dest == frames:
            args.append("--png-sequence")
        subprocess.run(args, cwd=ROOT, check=True)

    paths = sorted(frames.iterdir())
    count = 2 * FPS
    require(paths == [frames / f"frame-{i:06}.png" for i in range(1, count+1)], "bad PNG numbering")
    png = decode(frames / "frame-%06d.png", "-pix_fmt", "rgba", "-f", "rawvideo")
    raw = png[3::4]
    size = WIDTH * HEIGHT
    require(len(raw) == count * size, "bad PNG frame count")
    alpha = [sum(v > 128 for v in raw[i*size:(i+1)*size]) for i in range(count)]
    require(min(alpha[:3]) > 1200 and min(alpha[3:6]) > 50 and max(alpha[3:6]) < 1200
            and not any(alpha[6:9]), "wrong PNG manual poses")
    report["outputs"]["png"] = dict(frames=count, sha256=[digest(p) for p in paths])
    print("PNG OK")

    # Use libvpx to read the auxiliary VP9 alpha plane. This WebM is already packetized.
    opts = ["-fflags", "+noparse+nofillin"]
    probe = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", *opts, "-show_streams", "-show_format", "-of", "json", webm]))
    video, sound = probe["streams"]
    require((video["codec_name"], sound["codec_name"]) == ("vp9", "opus"), "bad WebM codecs")
    require((video["width"], video["height"]) == (WIDTH, HEIGHT)
            and video["avg_frame_rate"] == f"{FPS}/1"
            and abs(float(probe["format"]["duration"]) - 2) <= 1/FPS, "wrong WebM timing or size")
    data = subprocess.check_output(["ffmpeg", "-v", "error", "-xerror", *opts, "-c:v", "libvpx-vp9",
                                    "-i", webm, "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
    comparison = compare_rgba(png, data, count)
    pcm = subprocess.check_output(["ffmpeg", "-v", "error", "-xerror", *opts, "-i", webm,
                                   "-map", "0:a:0", "-ar", str(RATE), "-ac", "1", "-f", "s16le", "-"])
    actual = [v for v, in struct.iter_unpack("<h", pcm)]
    require(len(actual) == len(reference), "WebM audio sample count mismatch")
    similarity = sum(x*y for x,y in zip(actual,reference)) / math.sqrt(
        sum(x*x for x in actual)*sum(x*x for x in reference))
    require(similarity > 0.98, "WebM audio changed or shifted")
    report["outputs"]["webm"] = dict(sha256=digest(webm), frames=count,
                                     audio_similarity=similarity, **comparison)
    print("WebM OK")

    lines = dat.read_text(encoding="ascii").splitlines()
    report["outputs"]["dat"] = dict(sha256=digest(dat), keys=verify_dat(lines),
                                    project_sha256=digest(dat_source))
    print("DAT OK")


def main():
    target = Path(os.environ.get("CARGO_TARGET_DIR") or "target")
    exe = (target / "debug" / ("cartoon-lipsync.exe" if os.name == "nt" else "cartoon-lipsync")).resolve()
    parent = ROOT / "tasks/verify-media/runs"
    parent.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(dir=parent, prefix="run-"))
    print(run, flush=True)
    report = dict(status="failed", executable=str(exe), pauses_ms=PAUSES, outputs={})
    try:
        source = run / "signal.wav"
        fixture(source)
        inputs = {"binary": exe, "model": MODEL, "input": source}
        report["sha256"] = {key: digest(p) for key,p in inputs.items()}
        reference = audio(source)
        hidden = hidden_indices(exe, source, run)
        for style, hide in [("mouthpark", False), ("cutout", False), ("cutout", True)]:
            for ext in ("mp4", "mov"):
                out = run / (style + ("-hide" if hide else "") + "." + ext)
                args = ["generate", str(source), str(out), "--"+style, "--enhance",
                        f"--fps={FPS}", f"--size={WIDTH}x{HEIGHT}"]
                if hide:
                    args.append("--hide-silence")
                item = report["outputs"][out.name] = {"args": args}
                require(not out.exists(), "occupied output path")
                subprocess.run([exe, *args], cwd=ROOT, check=True)
                item.update(verify(out, reference, hidden if hide else set()))
                print(out.name, "OK")
        scenes(run, source, reference, report, inputs)
        additional_formats(run, reference, report, exe)
        require(report["sha256"] == {key: digest(p) for key,p in inputs.items()},
                "binary, model or input changed during verification")
        report["status"] = "passed"
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        report["error"] = str(error)
        print(error, file=sys.stderr)
        return 1
    finally:
        (run / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
