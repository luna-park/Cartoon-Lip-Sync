"""Measure editor timing on local Papagayo examples and optionally render a comparison."""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from statistics import median

from verify_media import ROOT, MODEL, digest, require, scene_runner

DRIVER = "studio::quality::sample"
TUTORIALS = ("vista", "lame", "scared", "Spanish Samples/bano", "Spanish Samples/espanol")
VAD_SHA = "b8918bcf4e9e13870dd43a6eda22ab4faaa0afcb22b9c7cd6bc85900d30cffca"
VAD_MODES = ("strict", "vad", "hp-strict", "hp-vad")
FPS = 24
WINDOW = 2
MODES = ("raw", "default", "enhanced", "hp-default", "hp-enhanced", "denoise-default", "denoise-enhanced")


def starts(track):
    return [(i, pose) for i, pose in enumerate(track) if i and pose != track[i-1]]


def align(expected, actual):
    """Maximise one-to-one matches of like events, then minimise absolute frame error."""
    # Different pose classes are independent. Keep only the preceding DP row.
    hits = error = 0
    for name in sorted({p for _, p in expected}):
        times = [i for i, p in actual if p == name]
        prev = [(0, 0)] * (len(times) + 1)
        for t, pose in expected:
            if pose != name:
                continue
            row = [(0, 0)]
            for j, at in enumerate(times):
                best = max(row[-1], prev[j+1])
                gap = abs(t-at)
                if gap <= WINDOW:
                    count, cost = prev[j]
                    best = max(best, (count+1, cost-gap))
                row.append(best)
            prev = row
        hits += prev[-1][0]
        error -= prev[-1][1]
    return dict(matched=hits, missed=len(expected)-hits, extra=len(actual)-hits,
                absolute_frames=error, mae_ms=round(error*1000/(hits*FPS), 2) if hits else None)


def measure(poses, reference):
    track = [p or "rest" for p in poses]
    events = starts(track)
    result = dict(frames=len(track), changes=len(events), hidden=poses.count(None),
                  closed=track.count("MBP"), rest=track.count("rest"))
    if reference is None:
        return result
    require(len(reference) == len(track), "reference length differs")
    expected = starts(reference)
    result["boundaries"] = align(expected, events)
    # Include frame zero for an initial closure, but not as a fabricated change.
    def closures(seq):
        return [(i, p) for i, p in enumerate(seq) if p == "MBP" and (not i or seq[i-1] != p)]
    result["mbp"] = align(closures(reference), closures(track))
    result["reference_rest"] = reference.count("rest")
    result["open_on_rest"] = sum(a == "rest" and b not in ("rest", "MBP") for a, b in zip(reference, track))
    result["rest_on_speech"] = sum(a != "rest" and b == "rest" for a, b in zip(reference, track))
    return result


def perturb(audio, dest, noise):
    # Both signals are mono, -30 dBFS RMS. Float WAV avoids clipping the mixture.
    rms = 10 ** (-30 / 20)
    if noise == "hum":
        generator = f"aevalsrc={rms*math.sqrt(2)}*sin(2*PI*60*t):s=48000"
    else:
        generator = f"anoisesrc=r=48000:a={rms*math.sqrt(3)}:seed=73:color=white"
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-n", "-i", audio,
                    "-f", "lavfi", "-i", generator, "-filter_complex",
                    "[0:a:0]aresample=48000[a];[a][1:a]amix=inputs=2:duration=first:normalize=0",
                    "-c:a", "pcm_f32le", dest], check=True)


def check_cases():
    ref = ["rest", "MBP", "rest", "E", "rest"]
    same = measure(ref, ref)
    require(same["boundaries"]["matched"] == 4 and same["mbp"]["mae_ms"] == 0, "identity")
    require(align([(2, "E"), (4, "E")], [(4, "E")])["missed"] == 1, "duplicate match")
    require(align([(2, "E"), (4, "E")], [(4, "E")])["absolute_frames"] == 0, "nearest")
    require(align([(0, "E")], [(2, "E")])["mae_ms"] == 83.33, "tolerance")
    require(align([(0, "E")], [(3, "E")])["mae_ms"] is None, "outside window")
    wrong = measure(["AI", None, "rest", "O", "rest"], ref)
    require(wrong["mbp"]["missed"] == wrong["open_on_rest"] == wrong["rest_on_speech"] == 1,
            "rest or closure classification")
    require("mbp" not in measure(["E"], None), "unlabelled input")
    require(measure(["MBP"], ["rest"])["open_on_rest"] == 0, "closed mouth counted as open")


def summary(report):
    """Pool event counts, never average per-file percentages."""
    lines = ["# Синхронизация Cutout при 24 кадрах/с", "",
             "Меньше расхождений с PGO не гарантирует более естественную артикуляцию.",
             "Допуск для границ и начала MBP составляет два кадра в обе стороны.", "",
             "| Запись | Режим | Открыт на rest | rest в речи | MBP пропущено | MBP лишних | Границы совпали | Лишние границы | Ошибка, мс | Загрузка, мс |",
             "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for condition in ("original", "hum", "white"):
        for mode in MODES + (VAD_MODES if report.get("vad_model") else ()):
            rows = [c["variants"][condition][mode] for c in report["cases"].values() if c["pgo"]]
            def total(key):
                return sum(r[key] for r in rows)
            def events(category, key):
                return sum(r[category][key] for r in rows)
            rest = total("reference_rest")
            hit = events("boundaries", "matched")
            mae = round(events("boundaries", "absolute_frames") * 1000 / (FPS * hit), 1) if hit else "-"
            mbp = events("mbp", "missed")
            load = round(median(r["load_ms"] for r in rows), 1)
            lines.append(f"| {condition} | {mode} | {total('open_on_rest')}/{rest} | "
                         f"{total('rest_on_speech')}/{total('frames')-rest} | "
                         f"{mbp}/{mbp+events('mbp', 'matched')} | {events('mbp', 'extra')} | "
                         f"{hit}/{hit+events('boundaries', 'missed')} | {events('boundaries', 'extra')} | "
                         f"{mae} | {load} |")
    lines += ["", "## Отдельные записи", "",
              "Прочерк означает отсутствие PGO. Загрузка включает декодирование и ONNX.",
              "Усиление использует тот же результат анализа.", "",
              "| Запись | Режим | Кадры | Смены | Кадры MBP | Скрыто | Открыт на rest | rest в речи |",
              "|---|---|---:|---:|---:|---:|---:|---:|"]
    for name, case in report["cases"].items():
        for mode, r in case["variants"]["original"].items():
            lines.append(f"| {name} | {mode} | {r['frames']} | {r['changes']} | {r['closed']} | "
                         f"{r['hidden']} | {r.get('open_on_rest', '-')} | {r.get('rest_on_speech', '-')} |")
    if report.get("vad_model"):
        lines += ["", "## Дополнительное действие VAD на исходных записях", "",
                  "Сравнение с тем же трактом без VAD. Прочерк означает отсутствие PGO.",
                  "Время VAD включает один анализ с фильтром 120 Гц и декодирование, указано отдельно от загрузки выше.", "",
                  "| Запись | Режим | Убрано на rest | Потеряно в речи | Изменено всего | VAD, мс |",
                  "|---|---|---:|---:|---:|---:|"]
        for name, case in report["cases"].items():
            for mode in VAD_MODES:
                r = case["variants"]["original"][mode]
                lines.append(f"| {name} | {mode} | {r.get('removed_open', '-')} | "
                             f"{r.get('lost_speech', '-')} | {r['changed']} | {r['vad_ms']} |")
    return "\n".join(lines) + "\n"


def preview(run, audio, folder, vad):
    """Render a 2x2 comparison with one common soundtrack, without image warping."""
    args = ["ffmpeg", "-v", "error", "-nostdin", "-xerror", "-n"]
    filters = []
    font_path = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts" / "arial.ttf"
    font = "font=Arial"
    if os.name == "nt" and font_path.is_file():
        escaped = font_path.as_posix().replace(":", r"\:")
        font = f"fontfile='{escaped}'"
    for i, (name, label) in enumerate([("reference", "Papagayo   /   PGO"),
                                       ("original", "Cutout   /   Default"),
                                       ("hp", "High-pass   /   120 Hz"),
                                       ("vad", "120 Hz   +   Silero VAD") if vad else ("denoise", "120 Hz   +   FFT denoise")]):
        args += ["-i", folder / (name + ".mp4")]
        filters.append(f"[{i}:v]pad=488:320:4:46:color=0x171C26,"
                       f"drawtext={font}:text='{label}':fontsize=21:fontcolor=white:x=18:y=11[v{i}]")
    filters.append("[v0][v1][v2][v3]xstack=inputs=4:layout=0_0|w0_0|0_h0|w0_h0[out]")
    subprocess.run([*args, "-i", audio, "-filter_complex", ";".join(filters),
                    "-map", "[out]", "-map", "4:a:0", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                    "-crf", "15", "-c:a", "aac", "-b:a", "192k", run / "scared.mp4"], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tutorials", type=Path, help="Papagayo Tutorial Files directory")
    parser.add_argument("audio", nargs="*", type=Path, help="additional unlabelled recordings")
    parser.add_argument("--preview", action="store_true", help="render the scared comparison")
    parser.add_argument("--vad", type=Path, help="Silero VAD 6.3 16k sequence ONNX")
    args = parser.parse_args()
    if args.vad:
        require(args.vad.is_file() and digest(args.vad) == VAD_SHA, "missing or unexpected Silero model")
    check_cases()
    cases = []
    for stem in TUTORIALS:
        base = args.tutorials / stem
        cases.append((base.name, base.with_suffix(".wav"), base.with_suffix(".pgo")))
    cases.extend((f"extra-{i}", path, None) for i, path in enumerate(args.audio, 1))
    for _, audio, pgo in cases:
        for path in (audio, pgo, MODEL):
            if path is not None:
                require(path.is_file(), f"missing input: {path}")
    runner = scene_runner()
    tests = subprocess.check_output([runner, "--list"], text=True)
    require(f"{DRIVER}: test" in tests.splitlines(), "incompatible test binary")
    parent = ROOT / "tasks" / "speech-quality" / "runs"
    parent.mkdir(parents=True, exist_ok=True)
    version = subprocess.check_output(["ffmpeg", "-version"], text=True).splitlines()[0]
    run = Path(tempfile.mkdtemp(dir=parent, prefix="run-"))
    print(run, flush=True)
    report = dict(status="failed", vad_input="editor-pcm-hp120" if args.vad else None, vad_model=VAD_SHA if args.vad else None, fps=FPS, tolerance=WINDOW, model=digest(MODEL),
                  script=digest(Path(__file__)), ffmpeg=version,
                  runner=digest(runner), cases={})
    try:
        for name, audio, pgo in cases:
            entry = report["cases"][name] = dict(audio=digest(audio), pgo=digest(pgo) if pgo else None,
                                                variants={})
            for condition in (("original", "hum", "white") if pgo else ("original",)):
                path = audio
                if condition != "original":
                    path = run / f"{name}-{condition}.wav"
                    perturb(audio, path, condition)
                out = run / f"{name}-{condition}.json"
                env = dict(os.environ, CLS_VAD=str(args.vad.resolve()) if args.vad else "",
                           CLS_SAMPLE=str(path.resolve()), CLS_RESULT=str(out),
                           CLS_REFERENCE=str(pgo.resolve()) if pgo else "")
                with tempfile.TemporaryDirectory(dir=run) as folder:
                    render = args.preview and name == "scared" and condition == "original"
                    env["CLS_PREVIEW"] = folder if render else ""
                    with (run / "driver.log").open("a", encoding="utf-8") as log:
                        print(name, condition, file=log, flush=True)
                        subprocess.run([runner, "--ignored", "--exact", DRIVER], cwd=ROOT, env=env,
                                       check=True, stdout=log, stderr=subprocess.STDOUT)
                    if render:
                        preview(run, path, Path(folder), args.vad)
                        if args.vad:
                            (Path(folder) / "scared-vad.cls").rename(run / "scared-vad.cls")
                data = json.loads(out.read_text(encoding="utf-8"))
                require(bool(data["reference"]) == bool(pgo), "unexpected reference")
                rows = entry["variants"][condition] = {}
                for trial in data["runs"]:
                    for mode, poses in trial["tracks"].items():
                        key = (trial["profile"] + "-" if trial["profile"] != "original" else "") + mode
                        rows[key] = dict(measure(poses, data["reference"]),
                                         seconds=trial["seconds"], load_ms=round(trial["load_ms"], 2))
                        if mode in ("strict", "vad"):
                            base = trial["tracks"]["default"]
                            rows[key].update(changed=sum(a != b for a,b in zip(base, poses)),
                                             vad_ms=round(data["vad"]["load_ms"], 2))
                            if pgo:
                                base_row = measure(base, data["reference"])
                                rows[key].update(removed_open=base_row["open_on_rest"]-rows[key]["open_on_rest"],
                                                 lost_speech=rows[key]["rest_on_speech"]-base_row["rest_on_speech"])
                require(set(rows) == set(MODES + (VAD_MODES if args.vad else ())), "missing mode")
                require(len({r["frames"] for r in rows.values()}) == 1, "different track lengths")
                if condition != "original":
                    require(rows["default"]["frames"] == entry["variants"]["original"]["default"]["frames"],
                            "duration changed after adding noise")
            require(entry["audio"] == digest(audio) and (not pgo or entry["pgo"] == digest(pgo)),
                    "fixture changed during measurement")
            print(name, "OK", flush=True)
        if args.vad:
            require(digest(args.vad) == VAD_SHA, "Silero model changed")
        require(report["model"] == digest(MODEL) and report["runner"] == digest(runner),
                "binary or model changed")
        (run / "summary.md").write_text(summary(report), encoding="utf-8")
        report["status"] = "passed"
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        report["error"] = str(error)
        print(f"See {run} for diagnostics", file=sys.stderr)
        raise
    finally:
        (run / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(str(exc))
