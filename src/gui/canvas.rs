use super::*;
use egui::{PointerButton, Vec2};

pub(super) struct Canvas {
    zoom: f32,
    offset: Vec2,
    pan: Option<(Pos2, Vec2)>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            zoom: 1.,
            offset: Vec2::ZERO,
            pan: None,
        }
    }
}

impl Canvas {
    pub fn navigate(&mut self, ui: &Ui, area: Rect, fitted: Vec2) -> Rect {
        let middle = PointerButton::Middle;
        if !ui.is_enabled() || ui.input(|i| i.pointer.primary_down()) {
            self.pan = None;
        } else if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
            if ui.rect_contains_pointer(area) && self.pan.is_none() {
                let scroll = wheel_delta(ui).y;
                if scroll != 0. {
                    let frame =
                        Rect::from_center_size(area.center() + self.offset, fitted * self.zoom);
                    let next = (self.zoom * (scroll * 0.005).exp()).clamp(1., 8.);
                    // Keep the same point in the picture under the pointer.
                    self.offset += (frame.center() - frame.clamp(pos)) * (next / self.zoom - 1.);
                    self.zoom = next;
                }
                if self.zoom > 1. && ui.input(|i| i.pointer.button_pressed(middle)) {
                    self.pan = Some((pos, self.offset));
                }
            }
            if let Some((origin, start)) = self.pan {
                self.offset = start + (pos - origin);
                if ui.input(|i| i.pointer.button_down(middle)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else {
                    self.pan = None;
                }
            }
        } else {
            self.pan = None;
        }
        let size = fitted * self.zoom;
        let limit = fitted * ((self.zoom - 1.) * 0.5);
        self.offset = self.offset.clamp(-limit, limit);
        Rect::from_center_size(area.center() + self.offset, size)
    }

    pub fn controls(&mut self, ui: &mut Ui, area: Rect) {
        if self.zoom > 1. {
            let r = rect(area.left() + 8., area.top() + 8., 110., 28.);
            if button(
                ui,
                r,
                &format!("Fit  ({:.0}%)", self.zoom * 100.),
                false,
                true,
            ) {
                *self = Self::default();
                ui.ctx().request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use egui::{Context, Event, RawInput};

    fn input(ctx: &Context, app: &mut Studio, pos: Pos2, event: Option<Event>) {
        let mut frame = eframe::Frame::_new_kittest();
        let raw = RawInput {
            screen_rect: Some(rect(0., 0., 1130., 760.)),
            events: std::iter::once(Event::PointerMoved(pos))
                .chain(event)
                .collect(),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.ui(ui, &mut frame));
        output.textures_delta.clear();
    }

    fn wheel(factor: f32) -> Event {
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., factor.ln() / 0.005),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn wheel_respects_canvas_limits_and_open_track() {
        let ctx = Context::default();
        let mut app = Studio::default();
        app.install_clip(Some(Arc::new(Clip::test_clip())), 0.);
        app.track.open = true;
        let pointer = pos2(310., 276.);
        input(&ctx, &mut app, pointer, None);
        input(&ctx, &mut app, pointer, Some(wheel(16.)));
        assert_eq!(app.canvas.zoom, 8.);
        input(&ctx, &mut app, pointer, Some(wheel(0.05)));
        assert_eq!(app.canvas.zoom, 1.);
        assert_eq!(app.canvas.offset, Vec2::ZERO);
        // Scroll around the centre of the waveform and seek near its left edge.
        let wave = pos2(407., 475.);
        input(&ctx, &mut app, wave, Some(wheel(2.)));
        for _ in 0..8 {
            input(&ctx, &mut app, wave, None);
        }
        let left = pos2(60., 475.);
        qa::drag(&ctx, &mut app, left, left);
        assert!(app.current_frame() > 1);
        assert_eq!(app.canvas.zoom, 1.);
    }

    #[test]
    fn zoom_pan_edit_and_fit() {
        let ctx = Context::default();
        let mut app = Studio::default();
        let center = pos2(407., 369.);
        let pointer = center + vec2(100., 50.);
        input(&ctx, &mut app, pointer, None);
        let scene = app.snapshot();
        input(&ctx, &mut app, pos2(407., 620.), Some(wheel(2.)));
        assert_eq!(app.canvas.zoom, 1.);
        input(&ctx, &mut app, pointer, Some(wheel(2.)));
        assert!((app.canvas.zoom - 2.).abs() < 0.001);
        assert!((app.canvas.offset + (pointer - center)).length() < 0.01);
        let delta = vec2(40., 25.);
        for (pos, pressed) in [(center, true), (center + delta, false)] {
            input(
                &ctx,
                &mut app,
                pos,
                Some(Event::PointerButton {
                    pos,
                    button: PointerButton::Middle,
                    pressed,
                    modifiers: Default::default(),
                }),
            );
        }
        let offset = delta - (pointer - center);
        assert!((app.canvas.offset - offset).length() < 0.01);
        assert!(app.snapshot().same_content(&scene));
        assert_eq!(app.export_snapshot().0.placement, scene.settings.placement);
        let start = center + offset;
        qa::drag(&ctx, &mut app, start, start + vec2(0., 76.4));
        let edited = app.export_snapshot().0.placement;
        assert!((edited.y - 60.).abs() < 0.1);
        let fit = pos2(75., 200.);
        qa::drag(&ctx, &mut app, fit, fit);
        assert_eq!(app.canvas.zoom, 1.);
        assert_eq!(app.canvas.offset, Vec2::ZERO);
        assert_eq!(app.export_snapshot().0.placement, edited);
        let undo = pos2(65., 722.);
        qa::drag(&ctx, &mut app, undo, undo);
        assert!(app.snapshot().same_content(&scene));
    }
}
