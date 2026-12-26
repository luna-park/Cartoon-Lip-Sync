use super::*;
use anyhow::Context as _;
use std::{
    fs::{self, File},
    path::Path,
    thread::JoinHandle,
    time::Instant,
};

const INTERVAL: Duration = Duration::from_secs(15);

struct Slot {
    path: PathBuf,
    _lock: File,
}

impl Slot {
    fn claim(dir: &Path, skip_existing: bool) -> Result<Self> {
        fs::create_dir_all(dir)?;
        // Look for interrupted sessions before reusing a vacant lower slot.
        let mut existing = Vec::new();
        if !skip_existing {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if let Some(number) = name
                    .to_str()
                    .and_then(|n| n.strip_prefix("session-"))
                    .and_then(|n| n.strip_suffix(".cls"))
                    .and_then(|n| n.parse::<u32>().ok())
                {
                    existing.push((entry.metadata()?.modified()?, number));
                }
            }
            existing.sort_unstable_by(|a, b| b.cmp(a));
        }
        for n in existing.into_iter().map(|(_, n)| n).chain(1..=1024) {
            let path = dir.join(format!("session-{n}.cls"));
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(path.with_extension("lock"))?;
            match lock.try_lock() {
                Ok(()) => (),
                Err(std::fs::TryLockError::WouldBlock) => continue,
                Err(e) => return Err(e.into()),
            }
            if skip_existing && path.try_exists()? {
                continue;
            }
            return Ok(Self { path, _lock: lock });
        }
        anyhow::bail!("No free recovery slot")
    }
}

#[derive(Default)]
pub(super) struct Recovery {
    slot: Option<Slot>,
    offered: bool,
    startup: Option<PathBuf>,
    recovered: bool,
    worker: Option<JoinHandle<Result<()>>>,
    last: Option<Project>,
    next: Option<Instant>,
    warning: Option<String>,
    failed: bool,
}

impl Recovery {
    fn open(&mut self, dir: &Path, skip: bool) -> Result<()> {
        let slot = Slot::claim(dir, skip)?;
        self.offered = slot.path.try_exists()?;
        self.slot = Some(slot);
        Ok(())
    }

    pub(super) fn restored(&mut self) {
        self.offered = false;
        self.recovered = true;
        self.startup = None;
    }

    fn finish(&mut self) {
        if let Some(job) = self.worker.take() {
            match job
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Recovery worker stopped")))
            {
                Ok(()) => {
                    self.warning = None;
                    self.failed = false;
                }
                Err(e) => {
                    if !self.failed {
                        self.warning = Some(format!("Recovery copy failed: {e:#}"));
                    }
                    self.failed = true;
                    self.last = None;
                }
            }
        }
    }

    pub(super) fn clear(&mut self) {
        if self.offered {
            return;
        }
        self.finish();
        self.recovered = false;
        self.failed = false;
        self.last = None;
        self.next = None;
        if let Some(slot) = &self.slot {
            match fs::remove_file(&slot.path) {
                Ok(()) => self.warning = None,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => self.warning = Some(format!("Could not remove recovery copy: {e}")),
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, scene: Project, dirty: bool) {
        if self.slot.is_none() || self.offered {
            return;
        }
        if self.worker.as_ref().is_some_and(|job| job.is_finished()) {
            self.finish();
        }
        if !dirty {
            if self.last.is_some() || self.failed {
                self.clear();
            }
            return;
        }
        let now = Instant::now();
        let due = *self.next.get_or_insert(now + INTERVAL);
        if now >= due && self.worker.is_none() {
            self.next = Some(now + INTERVAL);
            if self
                .last
                .as_ref()
                .is_none_or(|last| !last.same_content(&scene))
            {
                let path = self.slot.as_ref().unwrap().path.clone();
                let wake = ctx.clone();
                self.last = Some(scene.clone());
                self.worker = Some(std::thread::spawn(move || {
                    let result = scene.save(&path);
                    wake.request_repaint();
                    result
                }));
            }
        }
        ctx.request_repaint_after(if self.worker.is_some() {
            Duration::from_millis(250)
        } else {
            self.next.unwrap().saturating_duration_since(now)
        });
    }
}

impl Studio {
    pub(super) fn dirty(&self) -> bool {
        self.recovery.recovered || !self.saved.same_content(&self.snapshot())
    }

    pub(super) fn init_recovery(&mut self, path: Option<PathBuf>) {
        self.recovery.startup = path;
        let result = self
            .recent
            .recovery_dir()
            .context("No local data directory")
            .and_then(|dir| self.recovery.open(&dir, false));
        if let Err(e) = result {
            self.recovery.warning = Some(format!("Recovery unavailable: {e:#}"));
        }
        self.open_startup();
    }

    fn open_startup(&mut self) {
        if !self.recovery.offered
            && let Some(path) = self.recovery.startup.take()
        {
            self.open(path);
        }
    }

    pub(super) fn recovery_ui(&mut self, ui: &mut Ui) {
        if self.recovery.failed {
            ui.painter().text(
                pos2(264., 68.),
                Align2::LEFT_CENTER,
                "Recovery failed - save manually",
                FontId::proportional(12.),
                C::LIGHT_RED,
            );
        }
        if self.recovery.offered {
            let path = self.recovery.slot.as_ref().unwrap().path.clone();
            enum Choice {
                Recover,
                Later,
                Discard,
            }
            let mut action = None;
            egui::Modal::new("recover".into()).show(ui.ctx(), |ui| {
                ui.set_width(440.);
                ui.heading("Recover unsaved work?");
                ui.label("Open a copy from a previous session. The original project will stay unchanged.");
                ui.label(path.display().to_string());
                if self.recovery.startup.is_some() {
                    ui.label("Choose Later to open the requested file instead.");
                }
                if self.error { ui.colored_label(C::LIGHT_RED, &self.status); }
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Recover copy").clicked() { action = Some(Choice::Recover); }
                        if ui.button("Later").clicked() { action = Some(Choice::Later); }
                        if ui.button("Discard copy").clicked() { action = Some(Choice::Discard); }
                    });
                });
            });
            match action {
                Some(Choice::Recover) => self.start("Recovering...", move || {
                    Ok(Done::Recovered(Box::new(Project::open(&path)?)))
                }),
                Some(Choice::Later) => {
                    if let Err(e) = self.recovery.open(path.parent().unwrap(), true) {
                        self.error = true;
                        self.status = format!("{e:#}");
                    }
                }
                Some(Choice::Discard) => {
                    self.recovery.offered = false;
                    self.recovery.clear();
                }
                None => (),
            }
            self.open_startup();
            ui.disable();
        } else if self.recovery.slot.is_some() && !self.closing {
            let scene = self.snapshot();
            let dirty = self.recovery.recovered || !self.saved.same_content(&scene);
            self.recovery.update(ui.ctx(), scene, dirty);
        }
        if let Some(message) = &self.recovery.warning {
            let response = egui::Modal::new("recovery-warning".into()).show(ui.ctx(), |ui| {
                ui.set_width(420.);
                ui.heading("Save your project manually");
                ui.label(message.clone());
                ui.button("OK").clicked()
            });
            if response.inner || response.should_close() {
                self.recovery.warning = None;
            }
            ui.disable();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::qa::click_label;
    use super::*;
    #[test]
    fn interrupted_session_restores_unsaved_copy_and_preserves_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source.cls");
        let ctx = egui::Context::default();
        let launch = || {
            let mut app = Studio {
                recent: recent::Recent::read(dir.path().join("recent.json")),
                ..Default::default()
            };
            app.init_recovery(None);
            app
        };
        let mut first = launch();
        let mut clip = Clip::test_clip();
        clip.path = dir.path().join("source.wav");
        first.install_clip(Some(Arc::new(clip)), 0.);
        first.snapshot().save(&source)?;
        let original = fs::read(&source)?;
        first.restore(&ctx, Some(source.clone()), Project::open(&source)?);
        first.settings.color = [42, 43, 44];
        let path = first.recovery.slot.as_ref().unwrap().path.clone();
        first.recovery.next = Some(Instant::now());
        first.recovery.update(&ctx, first.snapshot(), first.dirty());
        first.recovery.finish();
        assert!(path.exists());
        let other = launch();
        assert!(!other.recovery.offered);
        drop(other);
        drop(first);
        let mut later = launch();
        assert!(later.recovery.offered);
        click_label(&ctx, &mut later, "Later");
        assert!(!later.recovery.offered && path.exists());
        drop(later);
        let mut app = launch();
        click_label(&ctx, &mut app, "Recover copy");
        let end = Instant::now() + Duration::from_secs(5);
        while app.job.is_some() {
            assert!(Instant::now() < end);
            app.tick(&ctx);
        }
        assert!(app.dirty() && app.project_path.is_none() && app.clip.is_some());
        assert_eq!(app.settings.color, [42, 43, 44]);
        assert_eq!(fs::read(&source)?, original);
        app.request(&ctx, Action::New);
        click_label(&ctx, &mut app, "Don't save");
        assert!(!path.exists());
        assert!(!launch().recovery.offered);
        Ok(())
    }

    #[test]
    fn failed_recovery_does_not_replace_the_last_good_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut r = Recovery::default();
        r.open(dir.path(), false)?;
        let path = r.slot.as_ref().unwrap().path.clone();
        let mut scene = Project::default();
        scene.settings.color = [42, 43, 44];
        scene.save(&path)?;
        let good = fs::read(&path)?;
        scene.clip = Some(Arc::new(Clip::test_clip())); // empty audio name
        r.next = Some(Instant::now());
        r.update(&ctx, scene, true);
        r.finish();
        assert!(r.warning.is_some());
        assert_eq!(fs::read(path)?, good);
        Ok(())
    }

    #[test]
    fn saving_during_autosave_does_not_leave_a_stale_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut app = Studio {
            recent: recent::Recent::read(dir.path().join("recent.json")),
            ..Default::default()
        };
        app.init_recovery(None);
        app.settings.color = [1, 2, 3];
        let path = app.recovery.slot.as_ref().unwrap().path.clone();
        app.recovery.next = Some(Instant::now());
        app.recovery.update(&ctx, app.snapshot(), true);
        let project = dir.path().join("saved.cls");
        app.snapshot().save(&project)?;
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Done::Written(
            project.clone(),
            Box::new(app.snapshot()),
            None,
        )))
        .ok();
        app.job = Some(rx);
        app.tick(&ctx);
        assert!(project.is_file() && !path.exists() && !app.dirty());
        Ok(())
    }
}
