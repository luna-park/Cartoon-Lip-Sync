use super::*;
use crate::studio::progress::{Progress, estimate};
use std::path::Path;

#[cfg(windows)]
fn available(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let mut name = folder.as_os_str().encode_wide().collect::<Vec<_>>();
    name.push(0);
    let mut bytes = 0;
    // The UTF-16 buffer is terminated and both optional outputs are unused.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(bytes)
}

#[cfg(not(windows))]
fn available(_: &Path) -> Option<u64> {
    None
}

pub(super) struct SpaceWarning {
    path: PathBuf,
    clip: Arc<Clip>,
    free: u64,
    needed: u64,
}

impl Studio {
    pub(super) fn check_space(&mut self, clip: Arc<Clip>, path: PathBuf) {
        let free = path.parent().and_then(available);
        self.export_with_space(clip, path, free)
    }

    pub(super) fn export_with_space(&mut self, clip: Arc<Clip>, path: PathBuf, free: Option<u64>) {
        let needed = estimate(self.settings, clip.stereo.len());
        if let Some(free) = free
            && free < needed
        {
            self.stop();
            self.space_warning = Some(SpaceWarning {
                path,
                clip,
                free,
                needed,
            });
        } else {
            self.export_selection(clip, path);
        }
    }

    pub(super) fn space_dialog(&mut self, ui: &mut Ui) {
        let Some(w) = &self.space_warning else { return };
        let response = egui::Modal::new("low-space".into()).show(ui.ctx(), |ui| {
            ui.set_width(420.);
            ui.heading("Low disk space");
            ui.label(w.path.display().to_string());
            let estimate = w.needed.div_ceil(1 << 20);
            let free = w.free >> 20;
            ui.label(format!("Estimated space including temporary files: {estimate} MiB. Available: {free} MiB. The actual size may vary."));
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() { Some(false) }
                else if ui.button("Export anyway").clicked() { Some(true) }
                else { None }
            }).inner
        });
        if response.should_close() || response.inner == Some(false) {
            self.space_warning = None;
        } else if response.inner == Some(true)
            && let Some(w) = self.space_warning.take()
        {
            self.export_selection(w.clip, w.path);
        }
        ui.disable();
    }

    pub(super) fn export_progress(&self, ui: &Ui, x: f32, y: f32, w: f32, progress: &Progress) {
        // The rest of the editor is disabled during a background operation.
        egui::Area::new("export-progress".into())
            .fixed_pos(pos2(x, y))
            .default_width(w)
            .constrain(false)
            .order(egui::Order::Foreground)
            .movable(false)
            .show(ui.ctx(), |ui| {
                let pct = progress.percent();
                ui.horizontal(|ui| {
                    let text = if progress.cancelled() {
                        "Cancelling...".into()
                    } else if pct >= 99 {
                        "Finishing...".into()
                    } else {
                        format!("Exporting {pct}%")
                    };
                    ui.add_sized(
                        [w - 92., 36.],
                        egui::ProgressBar::new(pct as f32 / 100.).text(text),
                    );
                    if ui
                        .add_enabled(
                            pct < 100,
                            egui::Button::new("Cancel").min_size(vec2(78., 36.)),
                        )
                        .clicked()
                    {
                        progress.cancel();
                    }
                });
            });
    }
}

#[cfg(all(test, windows))]
#[test]
fn destination_volume_is_queryable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    assert!(available(dir.path()).is_some_and(|free| free > 0));
    Ok(())
}
