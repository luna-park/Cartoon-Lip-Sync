mod canvas;
mod export_name;
mod export_ui;
use crate::studio::progress::Progress;
mod eye_layer;
mod handles;
mod track;
use crate::studio::edits::Edits;
mod history;
mod layers;
mod projects;
mod recent;
mod recovery;
use crate::studio::project::{Project, is_project};
use projects::Action;
#[cfg(test)]
mod qa;
use crate::{
    APP_NAME, Pose,
    art::{self, Style},
    studio::{Clip, Format, Settings},
};
use anyhow::Result;
use eframe::egui::{self, Align2, Color32 as C, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use layers::{Layer, Photo};
use rodio::{OutputStream, OutputStreamBuilder, Sink, buffer::SamplesBuffer};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

const MINT: C = C::from_rgb(99, 234, 189);
const BG: C = C::from_rgb(19, 22, 30);
const PANEL: C = C::from_rgb(31, 35, 46);
const BUTTON: C = C::from_rgb(48, 54, 69);
const MUTED: C = C::from_rgb(166, 177, 197);
const WHITE: C = C::from_rgb(244, 247, 252);
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn label(ui: &Ui, x: f32, y: f32, size: f32, c: C, s: &str) {
    ui.painter().text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s,
        FontId::proportional(size),
        c,
    );
}
fn button(ui: &mut Ui, r: Rect, text: &str, active: bool, enabled: bool) -> bool {
    let (bg, fg) = if !enabled {
        (BUTTON, MUTED)
    } else if active {
        (MINT, BG)
    } else {
        (BUTTON, WHITE)
    };
    ui.place(
        r,
        egui::Button::new(egui::RichText::new(text).size(15.).color(fg))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(8)
            .min_size(r.size())
            .sense(if enabled {
                Sense::click()
            } else {
                Sense::hover()
            }),
    )
    .clicked()
        && enabled
}
// A smoothed wheel delta can spill into the other view when the pointer
// crosses between the canvas and the timeline. Route only fresh events.
fn wheel_delta(ui: &Ui) -> egui::Vec2 {
    ui.input(|i| {
        let mut total = egui::Vec2::ZERO;
        for event in &i.events {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                phase: egui::TouchPhase::Move,
            } = event
                && !modifiers.command
                && !modifiers.ctrl
            {
                let scale = match unit {
                    egui::MouseWheelUnit::Point => 1.,
                    egui::MouseWheelUnit::Line => 40.,
                    egui::MouseWheelUnit::Page => i.viewport_rect().height(),
                };
                total += scale
                    * match (modifiers.shift, modifiers.alt) {
                        (true, false) => vec2(delta.x + delta.y, 0.),
                        (false, true) => vec2(0., delta.x + delta.y),
                        _ => *delta,
                    };
            }
        }
        total
    })
}

fn clock(t: f64) -> String {
    format!("{:02}:{:05.2}", t as usize / 60, t % 60.)
}

enum Done {
    Opened(PathBuf, Box<Project>),
    Written(PathBuf, Box<Project>, Option<Action>),
    Loaded(Clip),
    Filtered(Clip),
    VadReady,
    CurvesReady,
    Saved(PathBuf, Format),
    Recovered(Box<Project>),
    Picture(crate::picture::Picture),
}
#[derive(Default)]
struct Studio {
    logo: Option<egui::TextureHandle>,
    recent: recent::Recent,
    track: track::Track,
    edits: Edits,
    history: history::History,
    saved: Project,
    project_path: Option<PathBuf>,
    last_export: Option<String>,
    pending: Option<Action>,
    closing: bool,
    settings: Settings,
    canvas: canvas::Canvas,
    editor: handles::Editor,
    photo: Option<Photo>,
    layer: Layer,
    eye_thumbnails: std::collections::HashMap<crate::eyes::Expression, egui::TextureHandle>,
    eye_preview: Option<(crate::eyes::Expression, u8, egui::TextureHandle)>,
    clip: Option<Arc<Clip>>,
    job: Option<mpsc::Receiver<Result<Done>>>,
    export_target: Option<(PathBuf, Arc<Progress>)>,
    space_warning: Option<export_ui::SpaceWarning>,
    about: bool,
    fitted_zoom: Option<f32>,
    recovery: recovery::Recovery,
    export_notice: Option<String>,
    status: String,
    error: bool,
    filter: bool,
    position: f64,
    stream: Option<OutputStream>,
    sink: Option<Sink>,
    peaks: Vec<f32>,
    automatic: Vec<Option<Pose>>,
    timeline: Vec<Option<Pose>>,
    texture_bend: i8,
    procedural_texture: Option<((Style, crate::motion::Mouth), egui::TextureHandle)>,
    textures: std::collections::HashMap<(Pose, Style), egui::TextureHandle>,
}
impl Studio {
    fn stop(&mut self) {
        self.sink = None;
    }
    fn start(&mut self, text: &str, f: impl FnOnce() -> Result<Done> + Send + 'static) {
        self.stop();
        self.status = text.into();
        self.error = false;
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    fn open(&mut self, path: PathBuf) {
        if is_project(&path) {
            self.start("Opening project…", move || {
                let p = Project::open(&path)?;
                Ok(Done::Opened(path, Box::new(p)))
            });
            return;
        }
        let filter = self.filter;
        let vad = self.settings.detect_speech;
        self.start("Analyzing speech…", move || {
            let clip = Clip::load(path, filter)?;
            if vad {
                clip.prepare_vad()?;
            }
            Ok(Done::Loaded(clip))
        });
    }
    fn export_snapshot(&self) -> (Settings, Option<crate::picture::Picture>) {
        (
            self.settings,
            self.visible_photo().map(|p| p.picture.clone()),
        )
    }
    fn export_video(&mut self) {
        let Some(clip) = self.clip.clone() else {
            return;
        };
        let s = self.settings;
        let ext = s.extension();
        let name = self.export_name(&clip);
        let dialog = rfd::FileDialog::new();
        let dialog = if s.format == Format::Png {
            dialog
                .set_title("Enter a new folder name for the PNG sequence")
                .set_file_name(name)
        } else {
            dialog
                .set_title(if s.format == Format::Dat {
                    "Export DAT file"
                } else {
                    "Export video"
                })
                .add_filter(ext, &[ext])
                .set_file_name(name)
        };
        if let Some(path) = dialog.save_file() {
            self.check_space(clip, path);
        }
    }
    fn export_selection(&mut self, clip: Arc<Clip>, path: PathBuf) {
        let (s, background) = self.export_snapshot();
        let edits = self.edits.clone();
        // A suffix added here changes the path approved in the dialog.
        let add_extension = s.format != Format::Png && path.extension().is_none();
        let path = if add_extension {
            path.with_extension(s.extension())
        } else {
            path
        };
        let progress = Arc::new(Progress::default());
        self.export_target = Some((path.clone(), progress.clone()));
        self.start("Exporting…", move || {
            anyhow::ensure!(
                !add_extension || !path.try_exists()?,
                "The destination already exists. Choose a different name."
            );
            clip.export_selected(&path, s, background.as_ref(), &edits, &progress)?;
            Ok(Done::Saved(path, s.format))
        });
    }
    fn export_dialog(&mut self, ui: &mut Ui) {
        let Some(message) = &self.export_notice else {
            return;
        };
        let response = egui::Modal::new(egui::Id::new("export-result")).show(ui.ctx(), |ui| {
            ui.set_width(440.);
            ui.heading(if self.error {
                "Export failed"
            } else {
                "Export complete"
            });
            egui::ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(message).wrap().selectable(true));
                });
            ui.horizontal(|ui| {
                if ui.button("Copy details").clicked() {
                    ui.ctx().copy_text(message.clone());
                }
                ui.button("OK").clicked()
            })
            .inner
        });
        if response.inner || response.should_close() {
            self.export_notice = None;
        }
        ui.disable();
    }
    fn play(&mut self) -> Result<()> {
        if self.sink.is_some() {
            self.stop();
            return Ok(());
        }
        let Some(clip) = &self.clip else {
            return Ok(());
        };
        if self.position >= clip.duration() {
            self.position = 0.;
        }
        if self.stream.is_none() {
            self.stream = Some(OutputStreamBuilder::open_default_stream()?);
        }
        self.track.clear_selection();
        let sink = Sink::connect_new(self.stream.as_ref().unwrap().mixer());
        sink.pause();
        sink.append(SamplesBuffer::new(2, 48000, clip.stereo.clone()));
        if self.position > 0. {
            sink.try_seek(Duration::from_secs_f64(self.position))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        sink.play();
        self.sink = Some(sink);
        Ok(())
    }
    fn tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.job {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(anyhow::anyhow!("Processing interrupted")),
                Ok(r) => r,
            };
            self.job = None;
            let target = self.export_target.take();
            if let Some((_, progress)) = &target
                && progress.cancelled()
            {
                self.status = "Export cancelled".into();
                return;
            }
            match result {
                Ok(Done::CurvesReady) => {
                    let before = self.snapshot();
                    self.settings.procedural = true;
                    self.history.record(before, &self.snapshot());
                    self.status = "Procedural animation enabled".into();
                }
                Ok(Done::VadReady) => {
                    let before = self.snapshot();
                    self.settings.detect_speech = true;
                    self.refresh_timeline(before.settings, false);
                    self.history.record(before, &self.snapshot());
                    self.status = "Speech detection enabled".into();
                }
                Ok(Done::Filtered(c)) => {
                    let before = self.snapshot();
                    let pos = self.position.min(c.duration());
                    self.install_clip(Some(Arc::new(c)), pos);
                    self.history.record(before, &self.snapshot());
                    self.status = "Ready to play".into();
                }
                Ok(Done::Loaded(c)) => {
                    let before = self.snapshot();
                    if self.project_path.is_none() {
                        self.last_export = None;
                    }
                    self.edits = Edits::default();
                    self.install_clip(Some(Arc::new(c)), 0.);
                    self.history.record(before, &self.snapshot());
                    self.status = "Ready to play".into();
                }
                Ok(Done::Recovered(p)) => {
                    self.restore(ctx, None, *p);
                    self.recovery.restored();
                    self.status =
                        "Recovered copy. Save as a new project to keep your changes.".into();
                }
                Ok(Done::Opened(path, p)) => {
                    self.restore(ctx, Some(path), *p);
                    self.remember_project();
                }
                Ok(Done::Written(path, p, next)) => {
                    self.saved = *p;
                    self.recovery.clear();
                    self.status = "Project saved".into();
                    self.saved_project_path(path);
                    self.remember_project();
                    if let Some(action) = next {
                        self.proceed(ctx, action);
                    }
                }
                Ok(Done::Picture(p)) => {
                    let before = self.snapshot();
                    self.set_picture(ctx, p);
                    self.history.record(before, &self.snapshot());
                }
                Ok(Done::Saved(p, format)) => {
                    self.status = format!("Saved to {}", p.display());
                    self.remember_export(&p, format);
                }
                Err(e) => {
                    self.error = true;
                    self.status = match &target {
                        Some((path, _)) => format!("Could not export to {}\n{e:#}", path.display()),
                        None => format!("{e:#}"),
                    };
                    if let Some(c) = &self.clip {
                        self.filter = c.filtered;
                    }
                }
            }
            if target.is_some() {
                self.export_notice = Some(self.status.clone());
            }
        }
        if let (Some(sink), Some(c)) = (&self.sink, &self.clip) {
            if sink.empty() {
                self.position = c.duration();
                self.stop();
            } else {
                self.position = sink.get_pos().as_secs_f64().min(c.duration());
                ctx.request_repaint_after(Duration::from_millis(12));
            }
        }
    }
    fn refresh_timeline(&mut self, previous: Settings, force: bool) {
        let timing = |s: Settings| (s.enhanced, s.hide_silence, s.detect_speech, s.fps, s.style);
        let rebuild = timing(previous) != timing(self.settings);
        if (force || rebuild)
            && let Some(c) = &self.clip
        {
            if rebuild || self.automatic.is_empty() {
                self.automatic = c.timeline(self.settings);
            }
            self.timeline.clone_from(&self.automatic);
            self.edits.apply(
                &mut self.timeline,
                self.settings.fps,
                c.stereo.len() / 2,
                self.settings.hide_silence,
            );
        }
    }
    fn controls(&mut self, ui: &mut Ui, x: f32, h: f32) {
        let ready = self.job.is_none();
        let w = 256.;
        ui.painter()
            .rect_filled(rect(x - 20., 80., w + 40., h - 104.), 14, PANEL);
        label(ui, x, 110., 18., WHITE, "Settings");
        label(ui, x, 152., 14., MUTED, "Mouth style");
        let previous = self.settings;
        for (name, style, left, width) in [
            ("Toon", Style::Toon, 0., 48.),
            ("Comic", Style::Comic, 52., 57.),
            ("MouthPark", Style::MouthPark, 113., 82.),
            ("Cutout", Style::Cutout, 199., 57.),
        ] {
            if button(
                ui,
                rect(x + left, 170., width, 36.),
                name,
                self.settings.style == style,
                true,
            ) {
                self.settings.style = style;
            }
        }

        {
            let mut enabled = self.settings.procedural;
            let toggle = egui::Checkbox::new(&mut enabled, "Procedural");
            let response = ui
                .place(rect(x + 134., 139., 122., 26.), toggle)
                .on_hover_text("Continuous mouth movement from audio. Manual poses stay fixed.");
            if ready && response.changed() {
                if enabled
                    && let Some(clip) = self.clip.clone()
                    && !clip.has_curves()
                {
                    self.start("Analyzing mouth movement…", move || {
                        clip.prepare_curves()?;
                        Ok(Done::CurvesReady)
                    });
                } else {
                    self.settings.procedural = enabled;
                }
            }
        }
        let mut checkbox = |y, checked: &mut bool, text: &str| {
            let row = egui::UiBuilder::new()
                .max_rect(rect(x, y, w, 24.))
                .layout(egui::Layout::left_to_right(egui::Align::Center));
            ui.scope_builder(row, |ui| {
                ui.checkbox(checked, egui::RichText::new(text).size(15.).color(WHITE))
            })
            .inner
        };
        checkbox(208., &mut self.settings.enhanced, "Enhanced articulation").on_hover_text(
            "Add brief lip closures when the sound changes or volume dips during a long etc pose",
        );
        let hide = checkbox(
            233.,
            &mut self.settings.hide_silence,
            "Hide mouth during pauses",
        );
        hide.on_hover_text(
            "Hide automatic Rest and MBP poses, including the first frame and pauses. Manually assigned poses stay visible.",
        );
        let mut detect = self.settings.detect_speech;
        let response = checkbox(258., &mut detect, "Speech detection");
        let hint = "Silero VAD detects pauses in noisy recordings. The mouth closes or disappears during pauses. Manual edits take priority.";
        if response.on_hover_text(hint).changed() && ready {
            if detect
                && let Some(clip) = self.clip.clone()
                && !clip.has_vad()
            {
                self.start("Detecting speech…", move || {
                    clip.prepare_vad()?;
                    Ok(Done::VadReady)
                });
            } else {
                self.settings.detect_speech = detect;
                self.error = false;
                self.status = if detect {
                    "Speech detection enabled"
                } else {
                    "Speech detection disabled"
                }
                .into();
            }
        }
        if button(
            ui,
            rect(x, 285., w, 29.),
            if self.filter {
                "120 Hz high-pass filter   •   On"
            } else {
                "120 Hz high-pass filter   •   Off"
            },
            self.filter,
            ready,
        ) {
            let filter = !self.filter;
            if let Some(c) = &self.clip {
                let clip = c.clone();
                self.start("Analyzing speech…", move || {
                    Ok(Done::Filtered(clip.reanalyze(filter)?))
                });
            } else {
                self.filter = filter;
            }
        }
        label(ui, x, 327., 14., MUTED, "Resolution");
        for (i, (width, height)) in [(1280, 720), (1920, 1080), (1080, 1080), (720, 1280)]
            .into_iter()
            .enumerate()
        {
            if button(
                ui,
                rect(
                    x + (i % 2) as f32 * 132.,
                    345. + (i / 2) as f32 * 39.,
                    124.,
                    33.,
                ),
                &format!("{width} × {height}"),
                self.settings.width == width,
                true,
            ) {
                self.settings.width = width;
                self.settings.height = height;
            }
        }
        label(ui, x, 449., 14., MUTED, "Frames per second");
        for (i, fps) in [24, 25, 30, 60].into_iter().enumerate() {
            if button(
                ui,
                rect(x + i as f32 * 66., 467., 58., 33.),
                &fps.to_string(),
                self.settings.fps == fps,
                true,
            ) {
                self.settings.fps = fps;
            }
        }
        if previous.fps != self.settings.fps {
            self.track.reset();
        }
        self.refresh_timeline(previous, false);
        label(ui, x, 533., 14., MUTED, "Export format");
        let [red, green, blue] = self.settings.color;
        if self.settings.format == Format::Mp4 {
            label(
                ui,
                x + 111.,
                533.,
                13.,
                MUTED,
                &format!("#{red:02X}{green:02X}{blue:02X}"),
            );
        }
        label(ui, x + 205., 533., 13., MUTED, "Ctrl+V");
        let mut left = x;
        for (format, name, width, hint) in [
            (
                Format::Mp4,
                "MP4",
                45.,
                "H.264 video with AAC audio and a solid background color",
            ),
            (
                Format::Mov,
                "MOV",
                46.,
                "ProRes 4444 video with transparency and audio",
            ),
            (
                Format::Webm,
                "WebM",
                59.,
                "VP9 video with transparency and Opus audio",
            ),
            (
                Format::Png,
                "PNG",
                46.,
                "Save RGBA frames in a new folder without audio",
            ),
            (
                Format::Dat,
                "DAT",
                44.,
                "MohoSwitch1 pose keys only. Hidden frames use the rest pose.",
            ),
        ] {
            let slot = rect(left, 550., width, 34.);
            if button(ui, slot, name, self.settings.format == format, true) {
                self.settings.format = format;
            }
            ui.interact(slot, ui.id().with(name), Sense::hover())
                .on_hover_text(hint);
            left += width + 4.;
        }
        self.picture_buttons(ui, x);
        if let Some((_, progress)) = &self.export_target {
            self.export_progress(ui, x, h - 90., w, progress);
            return;
        }
        if button(
            ui,
            rect(x, h - 90., w, 46.),
            match self.settings.format {
                Format::Png => "Export PNG sequence",
                Format::Dat => "Export DAT file",
                _ => "Export video",
            },
            true,
            self.clip.is_some() && self.job.is_none(),
        ) {
            self.export_video();
        }
    }
    fn preview(&mut self, ui: &mut Ui, area: Rect, eyes: &mut Option<crate::eyes::EyePose>) {
        let s = self.settings;
        let scale = (area.width() / s.width as f32).min(area.height() / s.height as f32);
        let fitted = vec2(s.width as f32, s.height as f32) * scale;
        let clip = ui.clip_rect();
        ui.shrink_clip_rect(area);
        let frame = self.canvas.navigate(ui, area, fitted);
        self.paint_preview(ui, area, frame, eyes);
        if self.layer == Layer::Eyes && self.edits.has_eyes() && self.sink.is_none() {
            let text = match self.eye_override(self.current_frame()) {
                Some(pose) => format!("Eye block · {:?}", pose.expression),
                None => "Base eyes".to_owned(),
            };
            let tag = rect(area.left() + 8., area.bottom() - 32., 164., 24.);
            ui.painter().rect_filled(tag, 6, PANEL);
            label(ui, tag.left() + 8., tag.center().y, 13., MINT, &text);
        }
        self.canvas.controls(ui, area);
        ui.set_clip_rect(clip);
    }

    fn paint_preview(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        r: Rect,
        eyes: &mut Option<crate::eyes::EyePose>,
    ) {
        let s = self.settings;
        let selection = if self.layer == Layer::Eyes
            && let Some(eyes) = eyes.as_mut()
        {
            self.editor.interact(
                ui,
                r,
                &mut eyes.placement,
                handles::Bounds::Eyes(eyes.spacing),
            )
        } else if self.layer == Layer::Background
            && let Some(photo) = self.photo.as_mut()
        {
            let size = photo.fitted_size(r);
            self.editor.interact(
                ui,
                r,
                &mut photo.picture.placement,
                handles::Bounds::Picture(size),
            )
        } else {
            self.editor
                .interact(ui, r, &mut self.settings.placement, handles::Bounds::Mouth)
        };
        let geometry = handles::Geometry::new(self.settings.placement, r, handles::Bounds::Mouth);
        let p = ui.painter();
        p.rect_filled(area, 12, C::from_rgb(12, 14, 20));
        if let Some([a, b, c]) = s.background() {
            p.rect_filled(r, 0, C::from_rgb(a, b, c));
        } else {
            let r = area.intersect(r);
            let tiles = p.with_clip_rect(r);
            for y in 0..=(r.height() / 18.) as usize {
                for x in 0..=(r.width() / 18.) as usize {
                    tiles.rect_filled(
                        Rect::from_min_size(r.min + vec2(x as f32, y as f32) * 18., vec2(18., 18.)),
                        0,
                        C::from_gray(if (x + y) % 2 == 0 { 216 } else { 248 }),
                    );
                }
            }
        }
        if let Some(photo) = self.visible_photo() {
            photo.paint(ui, r);
        }
        if let Some(pose) = *eyes {
            self.paint_eyes(ui, r, pose);
        }
        let frame = self.current_frame();
        let Some(pose) = self
            .timeline
            .get(frame.min(self.timeline.len().saturating_sub(1)))
            .copied()
            .unwrap_or(Some(Pose::Rest))
        else {
            self.editor.overlay(ui, r, &selection);
            return;
        };
        // Keep only the current curvature, even during long slider drags.
        if self.texture_bend != s.bend {
            self.textures.clear();
            self.procedural_texture = None;
            self.texture_bend = s.bend;
        }
        let texture = if s.procedural {
            let mouth = if let Some(clip) = &self.clip {
                clip.motion(frame, s.fps, pose, &self.edits)
            } else {
                crate::motion::Mouth::landmark(pose)
            };
            let pixels = || {
                egui::ColorImage::from_rgba_premultiplied(
                    art::MOTION_SIZE,
                    art::motion_preview(s.style, mouth, s.bend).data(),
                )
            };
            let key = (s.style, mouth);
            let (cached, tex) = self.procedural_texture.get_or_insert_with(|| {
                (
                    key,
                    ui.ctx().load_texture(
                        "procedural-mouth",
                        pixels(),
                        egui::TextureOptions::LINEAR,
                    ),
                )
            });
            if *cached != key {
                tex.set(pixels(), egui::TextureOptions::LINEAR);
                *cached = key;
            }
            tex
        } else {
            self.textures.entry((pose, s.style)).or_insert_with(|| {
                let image = if s.style == Style::MouthPark {
                    let sprite = crate::mouthpark::sprite(pose, s.bend);
                    egui::ColorImage::from_rgba_premultiplied([200, 200], sprite.data())
                } else {
                    egui::ColorImage::from_rgba_unmultiplied(
                        [960, 640],
                        &art::draw_on(
                            Some(pose),
                            s.style,
                            art::canvas(960, 640, None),
                            Default::default(),
                            true,
                            s.bend,
                        ),
                    )
                };
                ui.ctx()
                    .load_texture(format!("{pose:?}"), image, egui::TextureOptions::LINEAR)
            })
        };
        let (field, center) = if s.procedural {
            let [w, h] = art::MOTION_SIZE.map(|n| n as f32 / 2.);
            (
                vec2(w, h),
                geometry.center + vec2(0., (h - art::MOTION_ANCHOR_Y) * 0.5 * geometry.scale),
            )
        } else if s.style == Style::MouthPark {
            (egui::Vec2::splat(crate::mouthpark::FIELD), geometry.center)
        } else {
            (vec2(480., 320.), geometry.center)
        };
        let mut mesh = egui::Mesh::with_texture(texture.id());
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, field * geometry.scale),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            C::WHITE,
        );
        mesh.rotate(geometry.rotation, geometry.center);
        p.with_clip_rect(r).add(egui::Shape::mesh(mesh));
        self.editor.overlay(ui, r, &selection);
    }

    fn transport(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let duration = self.clip.as_ref().map_or(0., |c| c.duration());
        let active = duration > 0. && self.job.is_none();
        let y = h - 184.;
        self.draw_track(ui, w, y, active, duration);
        let toggle =
            button(
                ui,
                rect(42., y + 72., 108., 34.),
                if self.sink.is_some() { "Pause" } else { "Play" },
                true,
                active,
            ) || (active && ui.is_enabled() && ui.input(|i| i.key_pressed(egui::Key::Space)));
        if toggle && let Err(e) = self.play() {
            self.status = format!("Audio error: {e}");
            self.error = true;
        }
        if button(
            ui,
            rect(160., y + 72., 106., 34.),
            "Go to start",
            false,
            active,
        ) {
            self.stop();
            self.position = 0.;
            self.track.reset();
        }
        if self.settings.eyes.is_some() && w < 590. {
            label(ui, 446., y + 80., 13., WHITE, &clock(self.position));
            label(ui, 446., y + 97., 13., MUTED, &clock(duration));
            return;
        }
        label(
            ui,
            w - 150.,
            y + 89.,
            16.,
            WHITE,
            &format!("{}   /   {}", clock(self.position), clock(duration)),
        );
    }
}
impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.tick(ui.ctx());
        let size = ui.available_size();
        // Keep the fixed controls within the client area on high-DPI displays.
        // Derive the available logical size before our own zoom to avoid feedback.
        let zoom = ui.ctx().zoom_factor();
        let logical = size * zoom;
        let fit = (logical.x / 900.).min(logical.y / 740.);
        if fit > 0. && (fit < zoom - 0.001 || self.fitted_zoom.is_some()) {
            let preferred = *self.fitted_zoom.get_or_insert(zoom);
            let target = preferred.min(fit);
            if fit >= preferred {
                self.fitted_zoom = None;
            }
            if (zoom - target).abs() > 0.001 {
                ui.ctx().set_zoom_factor(target);
                ui.ctx()
                    .request_discard("fit editor controls to the client area");
            }
        }
        let (w, h) = (size.x.max(900.), size.y.max(740.));
        ui.painter().rect_filled(ui.max_rect(), 0, BG);
        let logo = self.logo.get_or_insert_with(|| {
            let icon = app_icon();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            ui.ctx()
                .load_texture("smile", image, egui::TextureOptions::LINEAR)
        });
        ui.painter().image(
            logo.id(),
            rect(18., 19., 40., 40.),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            C::WHITE,
        );
        label(ui, 66., 28., 23., WHITE, APP_NAME);
        label(ui, 67., 54., 14., MINT, "luna-park discoteque");
        self.recovery_ui(ui);
        self.about_dialog(ui);
        self.space_dialog(ui);
        self.export_dialog(ui);
        self.history_bar(ui, h);
        self.project_bar(ui, w);
        if button(
            ui,
            rect(w - 199., 19., 175., 40.),
            "Open audio",
            false,
            self.job.is_none(),
        ) && let Some(p) = rfd::FileDialog::new()
            .set_title("Open audio")
            .add_filter("Audio", &["wav", "ogg", "mp3", "flac", "m4a"])
            .pick_file()
        {
            if is_project(&p) {
                self.request(ui.ctx(), Action::Open(p));
            } else {
                self.open(p);
            }
        }
        if ui.is_enabled()
            && self.job.is_none()
            && let Some(path) =
                ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()))
        {
            if is_project(&path) {
                self.request(ui.ctx(), Action::Open(path));
            } else if path.extension().is_some_and(|ext| {
                ["jpg", "jpeg", "png"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            }) {
                self.load_picture(Some(path));
            } else {
                self.open(path);
            }
        }
        let left = w - 364.;
        let source = self
            .clip
            .as_ref()
            .map(|c| {
                c.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_else(|| "Drop media or a .cls file".into());
        ui.painter()
            .with_clip_rect(rect(264., 12., w - 454., 52.))
            .text(
                pos2(264., 51.),
                Align2::LEFT_CENTER,
                source,
                FontId::proportional(15.),
                MUTED,
            );
        let before = self.snapshot();
        self.controls(ui, w - 300., h);
        if self.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        self.transport(ui, left, h);
        self.layer_bar(ui, rect(24., 80., left, 38.));
        let offset = 44.;
        let bar = rect(24., 80. + offset, left, 44.);
        let original = self.current_eyes();
        let mut eyes = original;
        if self.layer == Layer::Eyes
            && let Some(eyes) = eyes.as_mut()
        {
            handles::toolbar(
                ui,
                bar,
                &mut eyes.placement,
                handles::Detail::Spacing(&mut eyes.spacing),
            );
        } else if self.layer == Layer::Mouth {
            handles::toolbar(
                ui,
                bar,
                &mut self.settings.placement,
                handles::Detail::Bend(&mut self.settings.bend),
            );
        } else {
            handles::toolbar(ui, bar, self.active_placement(), handles::Detail::None);
        }
        let extra = if self.track.open && !self.timeline.is_empty() {
            track::EXTRA
        } else {
            0.
        };
        self.preview(
            ui,
            rect(24., 134. + offset, left, h - 334. - offset - extra),
            &mut eyes,
        );
        if let Some(pose) = eyes
            && eyes != original
        {
            self.stop();
            self.store_eye_transform(pose);
        }
        let holding = ui.input(|i| i.pointer.primary_down()) || ui.ctx().text_edit_focused();
        self.history.frame(before, &self.snapshot(), holding);
        let status = if self.status.is_empty() {
            "WAV   /   MP3   /   OGG   /   FLAC   /   M4A"
        } else {
            &self.status
        };
        ui.place(
            rect(252., h - 54., left - 228., 32.),
            egui::Label::new(egui::RichText::new(status).size(14.).color(if self.error {
                C::LIGHT_RED
            } else {
                MUTED
            }))
            .truncate(),
        )
        .on_hover_text(status);
    }
}

fn app_icon() -> egui::IconData {
    let pixels = image::load_from_memory(include_bytes!("../assets/brand/smile.png"))
        .expect("embedded app icon")
        .into_rgba8();
    egui::IconData {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_raw(),
    }
}

pub fn run(path: Option<PathBuf>) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("CartoonLipSync")
            .with_icon(app_icon())
            .with_title(crate::app_title())
            .with_inner_size([1130., 760.])
            .with_min_inner_size([600., 420.])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let mut app = Studio {
                recent: recent::Recent::load(),
                ..Default::default()
            };
            app.init_recovery(path);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
#[test]
fn switches_and_waveform_accept_pointer_input() {
    let mut app = Studio::default();
    assert!(app.settings.style == Style::Cutout);
    let ctx = egui::Context::default();
    let click = |app: &mut Studio, pos: Pos2| {
        for state in [None, Some(true), Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = state {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let input = egui::RawInput {
                screen_rect: Some(rect(0., 0., 1130., 760.)),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.controls(ui, 830., 760.);
                app.transport(ui, 766., 760.);
            });
            output.textures_delta.clear();
        }
    };
    click(&mut app, pos2(962., 188.));
    assert!(app.settings.style == Style::MouthPark);
    click(&mut app, pos2(897., 188.));
    assert!(app.settings.style == Style::Comic);
    click(&mut app, pos2(900., 564.));
    assert_eq!(app.settings.format, Format::Mov);
    for (x, format) in [
        (950., Format::Webm),
        (1008., Format::Png),
        (1062., Format::Dat),
        (850., Format::Mp4),
    ] {
        click(&mut app, pos2(x, 564.));
        assert_eq!(app.settings.format, format);
    }
    click(&mut app, pos2(932., 298.));
    assert!(app.filter);
    click(&mut app, pos2(1000., 483.));
    assert_eq!(app.settings.fps, 30);
    app.clip = Some(Arc::new(Clip::test_clip()));
    click(&mut app, pos2(838., 220.));
    assert!(app.settings.enhanced);
    assert_eq!(app.timeline.len(), 30);
    click(&mut app, pos2(962., 188.));
    assert!(app.settings.style == Style::MouthPark);
    assert!(app.timeline.iter().all(Option::is_none));
    click(&mut app, pos2(1050., 188.));
    assert!(app.settings.style == Style::Cutout);
    assert!(app.timeline.iter().all(Option::is_none));
    click(&mut app, pos2(838., 220.));
    assert!(!app.settings.enhanced);
    assert!(app.settings.hide_silence);
    click(&mut app, pos2(838., 245.));
    assert!(!app.settings.hide_silence && app.timeline.iter().all(Option::is_some));
    click(&mut app, pos2(838., 245.));
    assert!(app.timeline.iter().all(Option::is_none));
    click(&mut app, pos2(407., 610.));
    assert!((app.position - 0.5).abs() < 0.01);
    click(&mut app, pos2(220., 665.));
    assert_eq!(app.position, 0.);
}
