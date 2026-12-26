<p align="center">
  <img src="assets/brand/smile.png" width="100" height="100" alt="Cartoon Lip Sync logo">
</p>

<h1 align="center">Cartoon Lip Sync</h1>

<p align="center">
  Turn a voice recording into a talking character on Windows.<br>
  <a href="https://github.com/luna-park/Cartoon-Lip-Sync/releases/tag/v0.10.2">Download v0.10.2 for Windows x64</a> · <a href="README.ru.md">Русский</a> · <a href="#build-from-source">Build from source</a> · <a href="#export">Export</a> · <a href="LICENSE">MIT license</a>
</p>

<p align="center">
  <img src="docs/images/kitten.gif" width="640" alt="A cartoon kitten demonstrating a manually timed sequence of mouth poses">
  <br><sub>A silent loop rendered from a hand-edited Cutout timeline.</sub>
</p>

Cartoon Lip Sync picks mouth shapes from audio and lets you adjust the timing frame by frame. Choose one of four mouth styles and time changes in expression on a separate [eye track](#eyes-and-eyebrows). Zoom in to position the eyes and mouth on a photo, then preview the animation with sound. Processing runs locally. No account, transcript or language selection is required.

Download the [portable ZIP](https://github.com/luna-park/Cartoon-Lip-Sync/releases/download/v0.10.2/CartoonLipSync-0.10.2-win64.zip), extract the whole folder, then run `CartoonLipSync.exe`. No installation or first-run download is required. The interface is in English. A [Russian guide](README.ru.md) is also available.

**New in 0.10.2** · [The editor retries briefly locked files on Windows and shows the export result.](#export)

## Reliability in the 0.13.0 development build

The download above is 0.10.2. Build from source to try these changes. Open **Project > About** for the version, author, license and support links.

- The export button shows frame progress. Choose **Cancel** before final replacement to keep the previous file. The encoder may take a moment to finish closing its files.
- On Windows, **Low disk space** compares estimated output and temporary audio with space on the destination drive. Choose **Cancel** to change the destination or **Export anyway** to proceed. Compressed sizes vary.
- Every 15 seconds the editor checks for unsaved changes and writes a recovery copy in the background. After a crash choose **Recover copy** and save it under a new name. **Later** keeps it for another launch. **Discard copy** deletes it. Changes after the last completed copy can be lost.
- Recovery files can contain audio, photos and edits. The recovery folder is next to `recent.json`, under `data/recovery` in portable builds or `%LOCALAPPDATA%/CartoonLipSync/recovery` in Windows development builds. Share the original ZIP, never your working folder.

## Make your first clip

1. Open a recording with **Open audio** or drop a WAV, MP3, OGG, FLAC or M4A file onto the window. Press **Space** to play or pause.
2. Add a background with **+ Image**, or paste a picture with **Ctrl+V**. Select **Mouth** or **Image**. Drag the layer to move it, a corner to scale it, or the round handle to rotate it.
3. Choose Cutout (default), Toon, Comic or MouthPark. Older projects using Pop or Ink now open with Toon or Comic respectively. Open **Visemes** to edit the mouth shapes. Select a block and pick a replacement, or drag a boundary to adjust timing. Use the arrow keys to step through frames and **Ctrl+Z** to undo.
4. Save the editable scene with **Ctrl+S**. Choose an output format and click the export button to render it.

## Preview navigation

Scroll over the preview to zoom in up to 8x around the pointer. Drag with the middle mouse button to pan. Click "Fit" to see the whole frame again. Left-drag still edits the selected layer. The view does not affect the saved project or export.

## Viseme editing

In **Visemes**, drag a boundary across as many neighboring blocks as needed. Drag back before releasing to restore the part you no longer cover. For backing vocals or a phone tone, select the interval and press **Delete**. With no selection, Delete clears the block at the playhead. The gap follows **Hide mouth during pauses** and switches between Hidden and Rest without shifting the audio. **Hide** always hides the mouth. **Revert** restores automatic timing.

Save your project in 0.8.0 or later to keep gaps linked to the pause setting. If you resave it in 0.7.0, each gap becomes a fixed Hidden or Rest pose.

## Mouth bend

Select **Mouth** and drag **Bend** next to **Angle**, or type a value from -100% to +100%. Negative values lift the middle of the mouth for a frown. Positive values lower it for a smile. Set it to 0% to restore the original drawing without changing placement. The effect follows the layer rotation and works with all four styles in both modes.

## Procedural animation

Choose **Toon**, **Comic**, **MouthPark** or **Cutout** and enable **Procedural**. You can switch styles without losing the setting. Turn it off to return to the original drawings. New projects start with it off.

Try a speech clip at 60 fps. The procedural renderer uses continuous jaw and lip curves together with viseme cues. Manual poses stay fixed. For a neutral horizontal Rest, set **Bend** to 0% and turn off **Hide mouth during pauses**.

The [CLI](docs/cli.md#процедурная-анимация-и-экспорт-кривых) can also export the unedited 50 Hz curves to JSON for another application. Keep a separate copy before editing in 0.8.0. Saving there discards the curves and bend setting.

![Classic and procedural frames in all four styles](docs/images/procedural.png)

## Eyes and eyebrows

Click **+ Eyes** above the preview and open the **Friendly** menu to pick one of 12 expressions. The eyes and eyebrows move, rotate and scale together. This menu sets the base expression.

With audio loaded, click **Eyes** next to **Visemes**. Select a range and click a thumbnail, or drag one onto the track. Drag a block to move it and its edges to resize it. Shift-drag to select across blocks. Delete restores the base eyes.

Select the eye layer and pause on a block to edit its position, scale, angle and spacing. Each new block copies the base transform. The preview shows **Eye block** while editing an insert and **Base eyes** outside inserts. Switching tracks keeps the same playhead and zoom.

![All twelve eye and eyebrow presets at the default spacing](docs/images/eyes.png)

- Drag **Spacing** or click the percentage to enter a value from 65% to 160%. Try 75% for a closer cartoon look or start at 100% to match a photo. **Reset** restores the original placement and spacing.
- **Hide eyes** keeps the layer settings. Select **Show eyes** to bring it back. To export the mouth alone, hide both the eyes and the background image.
- Timed eyes require `.cls` format 5. For release 0.9.0, use **Eyes → Revert all** on a copy to keep only the base layer in format 4. To make a copy for 0.6.0, remove the eyes with **×** and choose **Project → Save as…**.

![Cartoon Lip Sync editor with the kitten project open](docs/images/editor.png)

A `.cls` project contains the audio, picture, analysis, layer settings and manual edits. **Hidden pictures and the entire recording are still in the file.** Share an exported clip if you only want to share the result.

The optional **Speech detection** switch uses Silero VAD to suppress mouth movement during pauses. **Hide mouth during pauses** hides automatic Rest and MBP poses, including the first frame and lip closures during speech. Manually assigned poses remain visible. Music, tones and very quiet speech can affect the result. Manual edits take priority.

## Export

The editor suggests the project name or, before the first save, the audio filename. After a successful export it remembers the chosen name for that project and adjusts the extension when you switch formats. PNG uses the name for its output folder. **Save as…** starts a copy with its own name. The editor stores these preferences locally by project path in `export-names.json` next to `recent.json`.

To replace a video or DAT file in the editor, select the existing file with its extension and confirm in the save dialog. The original stays in place until the new export succeeds. Check the path in "Export complete". If you see "Export failed", use "Copy details" to copy the path and error message. PNG sequences require a new folder. CLI exports require a new destination.

| Format | Output |
| --- | --- |
| MP4 | H.264 and AAC, solid background or a picture |
| MOV | ProRes 4444 with alpha and PCM audio |
| WebM | VP9 with alpha and Opus audio |
| PNG | Numbered RGBA frames in a new directory, without audio |
| DAT | MohoSwitch1 pose keys, without artwork or audio |

Hide the picture layer to export just the mouth with transparency. For a PNG sequence or DAT file, set the same frame rate in the destination editor.

## Build from source

Use Windows x64, stable Rust with Cargo, MSVC Build Tools, the Windows SDK and FFmpeg on PATH. The SDK provides `rc.exe` for the application icon. If it is installed in a custom location, set the `RC` environment variable to its full path.

Run these commands in PowerShell from the repository root. The [download script](scripts/get-models.ps1) uses curl.exe to fetch the pinned [LipSync 2D](https://huggingface.co/Lumonopolis/lipsync-2d) and [Silero VAD](https://github.com/snakers4/silero-vad) weights from their publishers. It checks SHA-256 and leaves existing files intact. Model weights are excluded from this source distribution.

```powershell
.\scripts\get-models.ps1
cargo run --locked
```

For automated export, run the CLI with a new output path.

```powershell
cargo run --locked -- generate voice.wav outputs/voice.webm --vad --hide-silence
cargo run --locked -- generate scene.cls outputs/frames --png-sequence
```

## Testing and packaging

- `make check` runs formatting checks, Clippy, tests and a debug build.
- `make verify-media` checks exported media with FFmpeg and ffprobe. It requires the model above and Python 3.10+.
- `make release` builds and verifies a portable Windows ZIP locally. Both ONNX models are embedded in the EXE. Extract the entire archive and launch `CartoonLipSync.exe`. No first-run download is needed.

Releases are built and published manually. See the [roadmap to 1.0.0](ROADMAP.md), [Makefile reference](makefile.md), [portable build guide](docs/portable.md), [CLI reference](docs/cli.md) and [project format](docs/spec/0003-project-files.md) in Russian.

## License

Cartoon Lip Sync is developed by **luna-park discoteque**. The original source code and artwork are available under the [MIT License](LICENSE). Third-party software, models and assets retain their own licenses. See [component notices](licenses/Components.txt) and the [MouthPark notes](assets/mouthpark/README.md).
