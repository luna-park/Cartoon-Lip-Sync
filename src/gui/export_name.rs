use super::{Clip, Format, Studio, recent};
use std::path::{Path, PathBuf};

impl Studio {
    pub(super) fn export_name(&self, clip: &Clip) -> String {
        let stem = self
            .last_export
            .as_deref()
            .or_else(|| self.project_path.as_deref()?.file_stem()?.to_str())
            .or_else(|| clip.path.file_stem()?.to_str())
            .unwrap_or("Untitled");
        if self.settings.format == Format::Png {
            stem.to_owned()
        } else {
            format!("{stem}.{}", self.settings.extension())
        }
    }

    pub(super) fn remember_export(&mut self, path: &Path, format: Format) {
        let stem = if format == Format::Png {
            path.file_name()
        } else {
            path.file_stem()
        };
        self.last_export = stem.map(|s| s.to_string_lossy().into_owned());
        self.persist_export_name();
    }

    pub(super) fn saved_project_path(&mut self, path: PathBuf) {
        let old = self.project_path.replace(path.clone());
        if old.as_deref().is_some_and(|p| recent::same(p, &path)) {
            return;
        }
        // A copy starts with its own name. On first save keep an explicit
        // choice, but let the project name supersede the default audio stem.
        let audio = self
            .clip
            .as_ref()
            .and_then(|c| c.path.file_stem()?.to_str());
        if old.is_some() || self.last_export.as_deref() == audio {
            self.last_export = None;
        }
        self.persist_export_name();
    }

    fn persist_export_name(&mut self) {
        if let Some(path) = &self.project_path
            && let Err(e) = self
                .recent
                .store_export_name(path, self.last_export.as_deref())
        {
            self.status
                .push_str(&format!(". Could not remember export name: {e}"));
        }
    }
}
