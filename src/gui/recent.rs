use super::{Studio, Ui, egui, is_project};
use anyhow::Result;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const LIMIT: usize = 10;

#[derive(Default)]
pub(super) struct Recent {
    file: Option<PathBuf>,
    entries: Vec<PathBuf>,
}

pub(super) fn same(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}

fn project_key(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    Ok(if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path
    })
}

fn read_names(path: &Path) -> Result<BTreeMap<PathBuf, String>> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.into()),
    }
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(tmp.as_file_mut(), value)?;
        tmp.persist(path).map_err(|e| e.error)?;
    }
    Ok(())
}

impl Recent {
    pub fn load() -> Self {
        #[cfg(feature = "portable")]
        {
            crate::beside_exe("data/recent.json").map_or_else(|_| Self::default(), Self::read)
        }
        #[cfg(not(feature = "portable"))]
        {
            let dir = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("XDG_STATE_HOME"))
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".local/state"))
                });
            dir.filter(|d| d.is_absolute())
                .map_or_else(Self::default, |dir| {
                    Self::read(dir.join("CartoonLipSync/recent.json"))
                })
        }
    }
    pub(super) fn read(file: PathBuf) -> Self {
        // Never probe removable or network drives while opening the menu.
        let paths = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
            .unwrap_or_default();
        let mut entries: Vec<PathBuf> = Vec::new();
        for path in paths {
            if path.is_absolute() && is_project(&path) && !entries.iter().any(|p| same(p, &path)) {
                entries.push(path);
                if entries.len() == LIMIT {
                    break;
                }
            }
        }
        Self {
            file: Some(file),
            entries,
        }
    }
    fn persist(&self) -> Result<()> {
        if let Some(path) = &self.file {
            write_json(path, &self.entries)?;
        }
        Ok(())
    }

    pub(super) fn recovery_dir(&self) -> Option<PathBuf> {
        self.file.as_ref().map(|p| p.with_file_name("recovery"))
    }

    fn export_file(&self) -> Option<PathBuf> {
        self.file
            .as_ref()
            .map(|p| p.with_file_name("export-names.json"))
    }

    pub(super) fn export_name(&self, project: &Path) -> Option<String> {
        let file = self.export_file()?;
        let key = project_key(project).ok()?;
        let mut names = read_names(&file).ok()?;
        names
            .remove(&key)
            .filter(|name| Path::new(name).file_name() == Some(name.as_ref()))
    }

    pub(super) fn store_export_name(&self, project: &Path, name: Option<&str>) -> Result<()> {
        let Some(file) = self.export_file() else {
            return Ok(());
        };
        let key = project_key(project)?;
        let mut names = read_names(&file)?;
        if let Some(name) = name {
            names.insert(key, name.to_owned());
        } else if names.remove(&key).is_none() {
            return Ok(());
        }
        write_json(&file, &names)
    }

    fn remember(&mut self, path: &Path) -> Result<()> {
        let path = std::path::absolute(path)?;
        if !is_project(&path) {
            return Ok(());
        }
        self.entries.retain(|p| !same(p, &path));
        self.entries.insert(0, path);
        self.entries.truncate(LIMIT);
        self.persist()
    }
    fn clear(&mut self) -> Result<()> {
        self.entries.clear();
        self.persist()
    }
}

impl Studio {
    pub(super) fn remember_project(&mut self) {
        if let Some(path) = &self.project_path
            && let Err(e) = self.recent.remember(path)
        {
            self.status
                .push_str(&format!(". Could not save recent projects: {e}"));
        }
    }

    pub(super) fn recent_menu(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let mut selected = None;
        ui.menu_button("Recent projects", |ui| {
            if self.recent.entries.is_empty() {
                ui.weak("No recent projects");
                return;
            }
            ui.set_max_width(320.);
            for (i, path) in self.recent.entries.iter().enumerate() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let folder = path
                    .parent()
                    .and_then(Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy();
                let caption = if folder.is_empty() {
                    format!("{}  {name}", i + 1)
                } else {
                    format!("{}  {name}   ·   {folder}", i + 1)
                };
                if ui
                    .add(egui::Button::new(caption).truncate())
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    selected = Some(path.clone());
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button("Clear list")
                .on_hover_text("Keep all project files on disk")
                .clicked()
            {
                if let Err(e) = self.recent.clear() {
                    self.status = format!("Could not save recent projects: {e}");
                    self.error = true;
                }
                ui.close();
            }
        });
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_item_asks_before_replacing_a_dirty_scene() -> Result<()> {
        use super::super::{Action, Project, qa::drag, rect};
        use eframe::App;
        use egui::{Context, Pos2, RawInput, pos2};
        let temp = tempfile::tempdir()?;
        let item = temp.path().join("example.cls");
        Project::default().save(&item)?;
        let mut app = Studio::default();
        let ctx = Context::default();
        app.open(item.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            app.tick(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(app.recent.entries.as_slice(), std::slice::from_ref(&item));
        app.settings.enhanced = true;
        let find = |app: &mut Studio, needle: &str| {
            let mut frame = eframe::Frame::_new_kittest();
            let mut point: Option<Pos2> = None;
            for _ in 0..5 {
                let input = RawInput {
                    screen_rect: Some(rect(0., 0., 1130., 760.)),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
                for s in &out.shapes {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.text().contains(needle)
                    {
                        point = Some(t.pos + t.galley.size() * 0.5);
                    }
                }
            }
            point.unwrap_or_else(|| panic!("missing {needle}"))
        };
        let menu = pos2(735., 38.);
        drag(&ctx, &mut app, menu, menu);
        let at = find(&mut app, "Recent projects");
        drag(&ctx, &mut app, at, at);
        let at = find(&mut app, "1  example.cls");
        drag(&ctx, &mut app, at, at);
        assert!(matches!(app.pending,Some(Action::Open(ref path)) if path==&item));
        assert!(app.job.is_none() && app.settings.enhanced);
        Ok(())
    }
    #[test]
    fn ten_unique_files_survive_restart_and_clear() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("prefs/recent.json");
        let mut r = Recent::read(file.clone());
        for i in 0..12 {
            r.remember(&dir.path().join(format!("Сцена {i}.cls")))?;
        }
        let item = dir.path().join("Сцена 6.cls");
        fs::write(&item, b"untouched")?;
        r.remember(&item)?;
        r.remember(&dir.path().join("sound.ogg"))?;
        let mut loaded = Recent::read(file.clone());
        assert_eq!(loaded.entries.len(), 10);
        assert_eq!(loaded.entries[0], item);
        assert!(loaded.entries[1].ends_with("Сцена 11.cls"));
        assert!(loaded.entries[9].ends_with("Сцена 2.cls"));
        loaded.clear()?;
        assert!(Recent::read(file.clone()).entries.is_empty());
        assert_eq!(fs::read(item)?, b"untouched");
        fs::write(&file, b"{")?;
        assert!(Recent::read(file).entries.is_empty());
        Ok(())
    }
}
