use super::*;
use egui::{Key, Modifiers, ViewportCommand};

pub(super) enum Action {
    New,
    Open(PathBuf),
    Close,
}

fn dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("Cartoon Lip Sync project", &["cls"])
}

impl Studio {
    pub(super) fn snapshot(&self) -> Project {
        Project {
            settings: self.settings,
            edits: self.edits.clone(),
            clip: self.clip.clone(),
            filter: self.filter,
            position: self.position,
            photo: self.photo.as_ref().map(|p| p.picture.clone()),
            visible: self.photo.as_ref().is_some_and(|p| p.visible),
            editing_photo: self.layer == Layer::Background,
            editing_eyes: self.layer == Layer::Eyes,
        }
    }

    pub(super) fn install_clip(&mut self, clip: Option<Arc<Clip>>, position: f64) {
        self.stop();
        self.position = position;
        self.track.reset();
        self.peaks.clear();
        self.timeline.clear();
        self.automatic.clear();
        if let Some(c) = &clip {
            self.peaks = c
                .stereo
                .chunks(c.stereo.len().div_ceil(480))
                .map(|s| s.iter().map(|x| x.abs()).fold(0., f32::max))
                .collect();

            self.filter = c.filtered;
        }
        self.clip = clip;
        self.refresh_timeline(self.settings, true);
    }

    pub(super) fn apply_scene(&mut self, ctx: &egui::Context, p: &Project) {
        let previous = self.settings;
        if self.settings.fps != p.settings.fps {
            self.track.reset();
        } else {
            self.track.clear_selection();
        }
        let changed = self.edits != p.edits;
        self.edits = p.edits.clone();
        self.settings = p.settings;
        self.filter = p.filter;
        if self.snapshot().same_clip(p) {
            self.stop();
            self.position = p.position;
            self.refresh_timeline(previous, changed);
        } else {
            self.install_clip(p.clip.clone(), p.position);
        }
        if let Some(photo) = &p.photo {
            if let Some(layer) = &mut self.photo
                && Arc::ptr_eq(&layer.picture.pixels, &photo.pixels)
            {
                layer.picture = photo.clone();
            } else {
                self.set_picture(ctx, photo.clone());
            }
            if let Some(layer) = &mut self.photo {
                layer.visible = p.visible;
            }
        } else {
            self.photo = None;
        }
        self.layer = if p.editing_eyes && p.settings.eyes.is_some_and(|e| e.visible) {
            Layer::Eyes
        } else if p.editing_photo {
            Layer::Background
        } else {
            Layer::Mouth
        };
        self.editor = Default::default();
    }
    pub(super) fn restore(&mut self, ctx: &egui::Context, path: Option<PathBuf>, p: Project) {
        if path.is_some() {
            self.recovery.clear();
        }
        self.canvas = Default::default();
        self.history = Default::default();
        self.apply_scene(ctx, &p);
        self.status = if path.is_some() {
            "Project opened"
        } else {
            "New project"
        }
        .into();
        self.error = false;
        self.saved = p;
        self.last_export = path.as_deref().and_then(|p| self.recent.export_name(p));
        self.project_path = path;
    }

    fn save_project(&mut self, as_copy: bool, next: Option<Action>) {
        self.stop();
        let mut path = self.project_path.clone();
        if as_copy || path.is_none() {
            let name = path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .or_else(|| {
                    self.clip
                        .as_ref()?
                        .path
                        .file_stem()
                        .map(|s| format!("{}.cls", s.to_string_lossy()))
                })
                .unwrap_or_else(|| "Untitled.cls".into());
            path = dialog()
                .set_title("Save project")
                .set_file_name(name)
                .save_file();
        }
        let Some(mut path) = path else { return };
        if path.extension().is_none() {
            path.set_extension("cls");
        }
        if let Some(dir) = self.recent.recovery_dir()
            && let Some(parent) = path.parent()
            && (recent::same(&dir, parent)
                || matches!((dir.canonicalize(), parent.canonicalize()), (Ok(a), Ok(b)) if recent::same(&a,&b)))
        {
            self.error = true;
            self.status = "Choose a location outside the automatic recovery folder.".into();
            return;
        }
        let p = self.snapshot();
        self.start("Saving project…", move || {
            p.save(&path)?;
            Ok(Done::Written(path, Box::new(p), next))
        });
    }

    pub(super) fn proceed(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::New => {
                self.recovery.clear();
                self.restore(ctx, None, Project::default());
            }
            Action::Open(path) => self.open(path),
            Action::Close => {
                self.recovery.clear();
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    pub(super) fn request(&mut self, ctx: &egui::Context, action: Action) {
        self.stop();
        if !self.dirty() {
            self.proceed(ctx, action);
        } else {
            self.pending = Some(action);
            ctx.request_repaint();
        }
    }

    pub(super) fn about_dialog(&mut self, ui: &mut Ui) {
        if !self.about {
            return;
        }
        let response = egui::Modal::new("about".into()).show(ui.ctx(), |ui| {
            ui.heading(crate::app_title());
            ui.label("luna-park discoteque");
            ui.label("MIT License");
            ui.horizontal(|ui| {
                for (title, url) in [
                    ("GitHub", "https://github.com/luna-park/Cartoon-Lip-Sync"),
                    (
                        "Report an issue",
                        "https://github.com/luna-park/Cartoon-Lip-Sync/issues",
                    ),
                    (
                        "Licenses",
                        "https://github.com/luna-park/Cartoon-Lip-Sync/tree/main/licenses",
                    ),
                ] {
                    if ui.link(title).on_hover_text(url).clicked() {
                        // This build of egui-winit has no webbrowser feature.
                        #[cfg(windows)]
                        let mut open = std::process::Command::new("explorer.exe");
                        #[cfg(target_os = "macos")]
                        let mut open = std::process::Command::new("open");
                        #[cfg(not(any(windows, target_os = "macos")))]
                        let mut open = std::process::Command::new("xdg-open");
                        if let Err(e) = open.arg(url).spawn() {
                            self.error = true;
                            self.status = format!("Could not open {url}: {e}");
                        }
                    }
                }
            });
            ui.label("Third-party notices are in the licenses folder of the portable edition.");
            ui.collapsing("MIT license text", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        ui.label(include_str!("../../LICENSE"));
                    });
            });
            ui.button("Close").clicked()
        });
        if response.inner || response.should_close() {
            self.about = false;
        }
        ui.disable();
    }

    pub(super) fn project_bar(&mut self, ui: &mut Ui, w: f32) {
        let ctx = ui.ctx().clone();
        let dirty = self.dirty();
        let busy = self.job.is_some();
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && (busy || dirty) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !busy && self.pending.is_none() {
                self.request(&ctx, Action::Close);
            }
        }
        if self.pending.is_some() {
            let mut choice = None;
            let response = egui::Modal::new(egui::Id::new("discard-project")).show(&ctx, |ui| {
                ui.heading("Save changes to this project?");
                ui.label("If you continue without saving, your changes will be lost.");
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some(false);
                    }
                    if ui.button("Cancel").clicked() {
                        self.pending = None;
                    }
                });
            });
            if response.should_close() {
                self.pending = None;
            }
            if let Some(save) = choice
                && let Some(action) = self.pending.take()
            {
                if save {
                    self.save_project(false, Some(action));
                } else {
                    self.proceed(&ctx, action);
                }
            }
            ui.disable();
        }
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy())
            .unwrap_or("Untitled".into());
        ui.painter()
            .with_clip_rect(rect(264., 12., w - 454., 28.))
            .text(
                pos2(264., 27.),
                Align2::LEFT_CENTER,
                format!("{}{name}", if dirty { "* " } else { "" }),
                FontId::proportional(16.),
                WHITE,
            );
        if busy {
            ui.disable();
        }
        let menu = ui.place(
            rect(w - 435., 19., 105., 40.),
            egui::Button::new(egui::RichText::new("Project ⏷").size(15.).color(WHITE))
                .fill(BUTTON)
                .corner_radius(8)
                .min_size(vec2(105., 40.)),
        );
        let mut save = button(ui, rect(w - 320., 19., 111., 40.), "Save", false, !busy);
        if !ui.is_enabled() {
            return;
        }
        let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let mut copy =
            ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S));
        let mut new = key(Key::N);
        let mut open = key(Key::O);
        save |= key(Key::S);
        let mut recent = None;
        egui::Popup::menu(&menu).show(|ui| {
            for (name, shortcut, flag) in [
                ("New", "Ctrl+N", &mut new),
                ("Open…", "Ctrl+O", &mut open),
                ("Save", "Ctrl+S", &mut save),
                ("Save as…", "Ctrl+Shift+S", &mut copy),
            ] {
                if ui
                    .add(egui::Button::new(name).shortcut_text(shortcut))
                    .clicked()
                {
                    *flag = true;
                    ui.close();
                }
                if shortcut == "Ctrl+O" {
                    recent = self.recent_menu(ui);
                    ui.separator();
                }
            }
            ui.separator();
            if ui.button("About").clicked() {
                self.about = true;
                ui.close();
            }
        });
        if let Some(path) = recent {
            egui::Popup::close_all(&ctx);
            self.request(&ctx, Action::Open(path));
        } else if new {
            self.request(&ctx, Action::New);
        } else if open {
            if let Some(p) = dialog().set_title("Open project").pick_file() {
                self.request(&ctx, Action::Open(p));
            }
        } else if copy || save {
            self.save_project(copy, None);
        }
        if self.job.is_some() || self.pending.is_some() {
            ui.disable();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    fn finish(app: &mut Studio, ctx: &egui::Context) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while app.job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            app.tick(ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn export_names_follow_successful_exports_and_project_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let ctx = egui::Context::default();
        let launch = || Studio {
            recent: recent::Recent::read(root.join("data/recent.json")),
            ..Default::default()
        };
        let mut app = launch();
        let mut source = Clip::test_clip();
        source.path = root.join("Голос.1.wav");
        let clip = Arc::new(source);
        app.install_clip(Some(clip.clone()), 0.);
        app.settings.format = Format::Dat;
        assert_eq!(app.export_name(&clip), "Голос.1.dat");
        app.export_selection(clip.clone(), root.join(app.export_name(&clip)));
        finish(&mut app, &ctx);
        assert!(root.join("Голос.1.dat").is_file());
        let path = root.join("Мой проект.2.cls");
        app.snapshot().save(&path)?;
        app.saved_project_path(path.clone());
        assert_eq!(app.export_name(&clip), "Мой проект.2.dat");
        let original = std::fs::read(&path)?;
        let before = app.snapshot();
        app.export_selection(clip.clone(), root.join("Финал.3.dat"));
        finish(&mut app, &ctx);
        assert_eq!(app.export_name(&clip), "Финал.3.dat");
        assert!(app.snapshot().same_content(&before));
        assert_eq!(std::fs::read(&path)?, original);
        app.export_selection(clip.clone(), root.join("wrong.wav"));
        finish(&mut app, &ctx);
        assert!(app.error);
        assert_eq!(app.export_name(&clip), "Финал.3.dat");
        let copy = root.join("copy/Мой проект.2.cls");
        std::fs::create_dir(copy.parent().unwrap())?;
        app.snapshot().save(&copy)?;
        app.saved_project_path(copy.clone());
        assert_eq!(app.export_name(&clip), "Мой проект.2.dat");
        app.remember_export(&root.join("Кадры.4"), Format::Png);
        let mut app = launch();
        app.open(path);
        finish(&mut app, &ctx);
        assert!(!app.error);
        app.settings.format = Format::Webm;
        assert_eq!(app.export_name(app.clip.as_ref().unwrap()), "Финал.3.webm");
        app.open(copy);
        finish(&mut app, &ctx);
        assert!(!app.error);
        app.settings.format = Format::Png;
        assert_eq!(app.export_name(&clip), "Кадры.4");
        app.settings.format = Format::Mov;
        assert_eq!(app.export_name(&clip), "Кадры.4.mov");
        app.proceed(&ctx, Action::New);
        app.settings.format = Format::Mp4;
        assert_eq!(app.export_name(&clip), "Голос.1.mp4");
        Ok(())
    }

    #[test]
    fn first_save_keeps_a_custom_export_name() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut app = Studio::default();
        let mut clip = Clip::test_clip();
        clip.path = "audio.wav".into();
        app.install_clip(Some(Arc::new(clip)), 0.);
        app.remember_export(PathBuf::from("chosen.mp4").as_path(), Format::Mp4);
        app.saved_project_path(dir.path().join("project.cls"));
        app.settings.format = Format::Webm;
        assert_eq!(app.export_name(app.clip.as_ref().unwrap()), "chosen.webm");
        Ok(())
    }

    #[test]
    fn save_shortcut_new_and_failed_open() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("edit.cls");
        let mut app = Studio {
            project_path: Some(path.clone()),
            ..Default::default()
        };
        assert!(app.settings.hide_silence);
        app.settings.hide_silence = false;
        app.settings.enhanced = true;
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut press = |app: &mut Studio, key| {
            let input = egui::RawInput {
                screen_rect: Some(rect(0., 0., 1130., 760.)),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                }],
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                .textures_delta
                .clear();
        };

        press(&mut app, Key::S);
        finish(&mut app, &ctx);
        let saved = Project::open(&path)?;
        assert!(saved.settings.enhanced && !saved.settings.hide_silence);
        app.restore(&ctx, Some(path.clone()), saved);
        assert!(!app.settings.hide_silence);
        assert!(app.saved.same_content(&app.snapshot()));
        app.settings.color = [1, 2, 3];
        press(&mut app, Key::N);
        assert!(matches!(app.pending.take(), Some(Action::New)));
        let before = app.snapshot();
        app.proceed(&ctx, Action::Open(dir.path().join("missing.cls")));
        finish(&mut app, &ctx);
        assert!(app.error && app.snapshot().same_content(&before));
        app.save_project(false, Some(Action::New));
        finish(&mut app, &ctx);
        assert!(app.settings.hide_silence);
        assert!(app.project_path.is_none() && app.settings == Settings::default());
        assert_eq!(Project::open(&path)?.settings.color, [1, 2, 3]);
        Ok(())
    }
}
