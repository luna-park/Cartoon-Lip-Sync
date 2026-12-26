use super::*;
use egui::{Key, Modifiers};
use std::collections::VecDeque;

const MAX_STEPS: usize = 50;
// Budget for previous audio buffers and pixmaps. Keep at least the last edit.
const MEDIA_BUDGET: usize = 256 * 1024 * 1024;

#[derive(Default)]
pub(super) struct History {
    past: VecDeque<Project>,
    future: Vec<Project>,
    gesture: Option<Project>,
}

impl History {
    pub(super) fn record(&mut self, before: Project, after: &Project) {
        if before.same_content(after) {
            return;
        }
        self.future.clear();
        self.past.push_back(before);
        // Consecutive snapshots share their media even when layer settings change.
        let mut newer = after;
        let mut bytes = 0;
        let mut keep = 0;
        for old in self.past.iter().rev().take(MAX_STEPS) {
            if !old.same_clip(newer)
                && let Some(c) = &old.clip
            {
                bytes += c.stereo.len() * size_of::<f32>();
            }
            if let Some(p) = &old.photo
                && !newer
                    .photo
                    .as_ref()
                    .is_some_and(|n| Arc::ptr_eq(&n.pixels, &p.pixels))
            {
                bytes += p.pixels.data().len();
            }
            if keep > 0 && bytes > MEDIA_BUDGET {
                break;
            }
            keep += 1;
            newer = old;
        }
        self.past.drain(..self.past.len() - keep);
    }

    pub(super) fn frame(&mut self, before: Project, after: &Project, holding: bool) {
        if holding {
            if self.gesture.is_none() && !before.same_content(after) {
                self.gesture = Some(before);
            }
        } else {
            let start = self.gesture.take().unwrap_or(before);
            self.record(start, after);
        }
    }
}

impl Studio {
    fn step(&mut self, ctx: &egui::Context, redo: bool) {
        let current = self.snapshot();
        let mut target = if redo {
            let Some(p) = self.history.future.pop() else {
                return;
            };
            self.history.past.push_back(current.clone());
            p
        } else {
            let Some(p) = self.history.past.pop_back() else {
                return;
            };
            self.history.future.push(current.clone());
            p
        };
        if current.same_clip(&target) {
            target.position = current.position;
        }
        self.apply_scene(ctx, &target);
        self.status = if redo {
            "Change redone"
        } else {
            "Change undone"
        }
        .into();
        self.error = false;
        ctx.request_repaint();
    }

    pub(super) fn history_bar(&mut self, ui: &mut Ui, h: f32) {
        let ready = ui.is_enabled()
            && self.job.is_none()
            && self.pending.is_none()
            && !self.closing
            && self.history.gesture.is_none();
        let mut undo = false;
        let mut redo = false;
        if ready && !ui.ctx().text_edit_focused() && !ui.input(|i| i.pointer.any_down()) {
            ui.input_mut(|i| {
                redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y);
                undo = i.consume_key(Modifiers::COMMAND, Key::Z);
            });
        }
        for (x, name, key, enabled, clicked) in [
            (
                24.,
                "Undo",
                "Ctrl+Z",
                !self.history.past.is_empty(),
                &mut undo,
            ),
            (
                136.,
                "Redo",
                "Ctrl+Y / Ctrl+Shift+Z",
                !self.history.future.is_empty(),
                &mut redo,
            ),
        ] {
            let enabled = ready && enabled;
            let response = ui
                .place(
                    rect(x, h - 55., 104., 32.),
                    egui::Button::new(egui::RichText::new(name).size(14.).color(if enabled {
                        WHITE
                    } else {
                        MUTED
                    }))
                    .fill(if enabled { BUTTON } else { PANEL })
                    .stroke(Stroke::NONE)
                    .corner_radius(8)
                    .min_size(vec2(104., 32.))
                    .sense(if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    }),
                )
                .on_hover_text(key);
            *clicked = enabled && (*clicked || response.clicked());
        }
        if undo || redo {
            self.step(ui.ctx(), redo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::qa::drag;
    use super::*;
    use crate::picture::Picture;
    use eframe::App;

    fn key(app: &mut Studio, ctx: &egui::Context, key: Key, shift: bool) {
        let modifiers = Modifiers {
            ctrl: true,
            command: true,
            shift,
            ..Default::default()
        };
        let input = egui::RawInput {
            screen_rect: Some(rect(0., 0., 1130., 760.)),
            events: vec![egui::Event::Key {
                key,
                modifiers,
                physical_key: None,
                pressed: true,
                repeat: false,
            }],
            ..Default::default()
        };
        let mut frame = eframe::Frame::_new_kittest();
        ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
            .textures_delta
            .clear();
    }

    fn click(app: &mut Studio, ctx: &egui::Context, x: f32, y: f32) {
        drag(ctx, app, pos2(x, y), pos2(x, y));
    }

    fn complete(app: &mut Studio, ctx: &egui::Context, done: Result<Done>) {
        let (tx, rx) = mpsc::channel();
        app.job = Some(rx);
        assert!(tx.send(done).is_ok());
        app.tick(ctx);
    }

    #[test]
    fn shortcuts_buttons_save_and_new_branch() {
        let ctx = egui::Context::default();
        let mut app = Studio::default();
        app.install_clip(Some(Arc::new(Clip::test_clip())), 0.);
        let original = app.snapshot();
        click(&mut app, &ctx, 940., 250.);
        assert!(!app.settings.hide_silence);
        let saved = app.snapshot();
        let path = PathBuf::from("first.cls");
        complete(
            &mut app,
            &ctx,
            Ok(Done::Written(path.clone(), Box::new(saved), None)),
        );
        click(&mut app, &ctx, 407., 610.);
        let position = app.position;
        assert!(position > 0.);
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.snapshot().same_content(&original));
        assert!(!app.saved.same_content(&app.snapshot()));
        assert_eq!(app.position, position);
        assert!(app.timeline.iter().all(Option::is_none));
        key(&mut app, &ctx, Key::Z, true);
        assert!(app.saved.same_content(&app.snapshot()));
        assert_eq!(app.project_path, Some(path));
        click(&mut app, &ctx, 76., 722.);
        assert!(app.settings.hide_silence);
        click(&mut app, &ctx, 188., 722.);
        assert!(!app.settings.hide_silence);
        key(&mut app, &ctx, Key::Z, false);
        click(&mut app, &ctx, 897., 188.);
        key(&mut app, &ctx, Key::Y, false);
        assert!(app.settings.hide_silence && app.settings.style == Style::Comic);
        assert!(app.history.future.is_empty());
    }

    #[test]
    fn independent_layers_and_media() {
        let ctx = egui::Context::default();
        let mut app = Studio::default();
        let pic = Picture::from_rgba(image::RgbaImage::new(100, 100)).unwrap();
        complete(&mut app, &ctx, Ok(Done::Picture(pic)));
        let start = app.snapshot();
        drag(&ctx, &mut app, pos2(407., 369.), pos2(475., 369.));
        let moved = app.snapshot();
        assert!(!moved.same_content(&start));
        click(&mut app, &ctx, 100., 99.);
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.snapshot().same_content(&start));
        key(&mut app, &ctx, Key::Y, false);
        assert!(app.snapshot().same_content(&moved));
        click(&mut app, &ctx, 700., 99.);
        assert!(app.visible_photo().is_none());
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.visible_photo().is_some());
        click(&mut app, &ctx, 764., 99.);
        assert!(app.photo.is_none());
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.snapshot().same_content(&moved));
        complete(&mut app, &ctx, Ok(Done::Loaded(Clip::test_clip())));
        app.position = 0.4;
        let first = app.snapshot();
        let mut second = Clip::test_clip();
        second.filtered = true;
        second.stereo.fill(0.5);
        complete(&mut app, &ctx, Ok(Done::Loaded(second)));
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.snapshot().same_content(&first));
        assert_eq!(app.position, 0.4);
        assert!(!app.filter && app.peaks[0] == 0.);
        complete(&mut app, &ctx, Err(anyhow::anyhow!("cancelled")));
        key(&mut app, &ctx, Key::Y, false);
        assert!(app.filter && app.peaks[0] == 0.5);
        app.restore(&ctx, Some("demo.cls".into()), first);
        key(&mut app, &ctx, Key::Z, false);
        assert!(app.saved.same_content(&app.snapshot()));
        assert!(app.history.past.is_empty() && app.history.future.is_empty());
    }

    #[test]
    fn continuous_drag_no_op_and_limit() {
        let mut h = History::default();
        let mut p = Project::default();
        for x in 1..=60 {
            let before = p.clone();
            p.settings.placement.x = x as f32;
            h.frame(before, &p, true);
        }
        h.frame(p.clone(), &p, false);
        assert_eq!(h.past.len(), 1);
        assert_eq!(h.past[0].settings.placement.x, 50.);
        let saved = p.clone();
        p.settings.placement.x = 90.;
        h.frame(saved.clone(), &p, true);
        h.frame(p, &saved, false);
        assert_eq!(h.past.len(), 1);
        let mut p = saved;
        for i in 1..=55 {
            let before = p.clone();
            p.settings.color[0] = i;
            h.record(before, &p);
        }
        assert_eq!(h.past.len(), MAX_STEPS);
        assert_eq!(h.past[0].settings.color[0], 5);
    }
}
