use super::{BUTTON, MUTED, PANEL, WHITE, button, label, rect};
use crate::placement::Placement;
use eframe::egui::{
    self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, Vec2, emath::Rot2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Move,
    Scale,
    Rotate,
}

#[derive(Clone, Copy)]
struct Drag {
    action: Action,
    origin: Pos2,
    initial: Placement,
}

#[derive(Default)]
pub(super) struct Editor {
    drag: Option<Drag>,
}

// The frame stays still while the pose animates. Its bounds include the
// tallest and widest drawings, with a minimum target size for small mouths.
#[derive(Clone, Copy)]
pub(super) enum Bounds {
    Mouth,
    Eyes(u8),
    Picture(Vec2),
}

pub(super) struct Geometry {
    pub center: Pos2,
    pub rotation: Rot2,
    pub scale: f32,
    half: Vec2,
    inside: bool,
    turn_below: bool,
}
impl Geometry {
    pub(super) fn new(place: Placement, frame: Rect, bounds: Bounds) -> Self {
        let t = place.transform(frame.width(), frame.height());
        let scale = t.get_scale().0;
        Self {
            center: frame.min + vec2(t.tx, t.ty),
            rotation: Rot2::from_angle(place.angle.to_radians()),
            scale,
            half: match bounds {
                Bounds::Mouth => vec2(144., 105.) * scale,
                Bounds::Eyes(spacing) => {
                    vec2(67. + crate::eyes::half_distance(spacing), 52.) * scale
                }
                Bounds::Picture(size) => {
                    (size * (place.scale / 200.)).min(frame.size() * 0.5) - Vec2::splat(9.)
                }
            }
            .max(vec2(21., 15.)),
            inside: matches!(bounds, Bounds::Picture(_)),
            turn_below: matches!(bounds, Bounds::Eyes(_))
                && !frame.shrink(9.).contains(
                    frame.min
                        + vec2(t.tx, t.ty)
                        + Rot2::from_angle(place.angle.to_radians())
                            * vec2(0., -(52. * scale).max(15.) - 24.),
                ),
        }
    }
    fn corners(&self) -> [Pos2; 4] {
        let Vec2 { x, y } = self.half;
        [vec2(-x, -y), vec2(x, -y), vec2(x, y), vec2(-x, y)]
            .map(|v| self.center + self.rotation * v)
    }
    fn rotation_handle(&self) -> Pos2 {
        let offset = if self.turn_below {
            self.half.y + 24.
        } else if self.inside && self.half.y > 50. {
            -self.half.y + 24.
        } else {
            -self.half.y - 24.
        };
        self.center + self.rotation * vec2(0., offset)
    }
    fn hit(&self, p: Pos2) -> Option<Action> {
        if p.distance(self.rotation_handle()) <= 11. {
            return Some(Action::Rotate);
        }
        if self.corners().iter().any(|q| q.distance(p) <= 11.) {
            return Some(Action::Scale);
        }
        let local = self.rotation.inverse() * (p - self.center);
        (local.x.abs() <= self.half.x && local.y.abs() <= self.half.y).then_some(Action::Move)
    }
    fn outline(&self, ui: &Ui, frame: Rect, action: Option<Action>) {
        let painter = ui.painter().with_clip_rect(frame);
        let corners = self.corners();
        let turn = self.rotation_handle();
        let accent = Color32::from_rgb(50, 97, 245);
        for stroke in [Stroke::new(3., WHITE), Stroke::new(1.5, accent)] {
            painter.add(egui::Shape::closed_line(corners.to_vec(), stroke));
            let edge = if self.turn_below { 2 } else { 0 };
            painter.line_segment([corners[edge].lerp(corners[edge + 1], 0.5), turn], stroke);
        }
        for p in corners {
            let r = Rect::from_center_size(p, Vec2::splat(11.));
            painter.rect_filled(
                r,
                2,
                if action == Some(Action::Scale) {
                    accent
                } else {
                    WHITE
                },
            );
            painter.rect_stroke(r, 2, Stroke::new(1.5, accent), egui::StrokeKind::Outside);
        }
        painter.circle_filled(turn, 8., WHITE);
        painter.circle_filled(
            turn,
            if action == Some(Action::Rotate) {
                6.
            } else {
                5.
            },
            accent,
        );
    }
}

impl Drag {
    fn update(self, p: Pos2, frame: Rect) -> Placement {
        let mut place = self.initial;
        let center = frame.min + frame.size() * vec2(place.x, place.y) / 100.;
        let start = self.origin - center;
        let now = p - center;
        match self.action {
            Action::Move => {
                let delta = (p - self.origin) / frame.size();
                place.x = (place.x + delta.x * 100.).clamp(0., 100.);
                place.y = (place.y + delta.y * 100.).clamp(0., 100.);
            }
            Action::Scale => {
                let ratio = now.dot(start) / start.length_sq().max(1.);
                place.scale = (place.scale * ratio).clamp(Placement::MIN, Placement::MAX);
            }
            Action::Rotate => {
                if now.length() > 1. {
                    let angle = place.angle + (now.angle() - start.angle()).to_degrees();
                    place.angle = (angle + 180.).rem_euclid(360.) - 180.;
                }
            }
        }
        place
    }
}

impl Editor {
    pub fn interact(
        &mut self,
        ui: &mut Ui,
        frame: Rect,
        place: &mut Placement,
        bounds: Bounds,
    ) -> Geometry {
        let response = ui.interact(frame, ui.id().with("mouth-placement"), Sense::drag());
        let before = Geometry::new(*place, frame, bounds);
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && frame.contains(origin)
        {
            self.drag = before.hit(origin).map(|action| Drag {
                action,
                origin,
                initial: *place,
            });
        }
        if let Some(drag) = self.drag
            && let Some(pos) = response.interact_pointer_pos()
        {
            *place = drag.update(pos, frame);
            ui.ctx().request_repaint();
        }
        if !response.dragged() {
            self.drag = None;
        }
        let geometry = Geometry::new(*place, frame, bounds);
        let hover = response.hover_pos().and_then(|p| geometry.hit(p));
        if let Some(action) = self.drag.map(|d| d.action).or(hover) {
            ui.ctx().set_cursor_icon(match action {
                Action::Move => CursorIcon::Move,
                Action::Scale => CursorIcon::ResizeNwSe,
                Action::Rotate => CursorIcon::Grab,
            });
        }
        geometry
    }

    pub fn overlay(&self, ui: &Ui, frame: Rect, geometry: &Geometry) {
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if self.drag.is_some() || pointer.is_some_and(|p| frame.contains(p)) {
            let action = self
                .drag
                .map(|d| d.action)
                .or_else(|| pointer.and_then(|p| geometry.hit(p)));
            geometry.outline(ui, frame, action);
        }
    }
}

pub(super) enum Detail<'a> {
    Bend(&'a mut i8),
    Spacing(&'a mut u8),
    None,
}
pub(super) fn toolbar(ui: &mut Ui, area: Rect, p: &mut Placement, mut detail: Detail<'_>) {
    ui.painter().rect_filled(area, 10, PANEL);
    let y = area.center().y;
    let extra = !matches!(detail, Detail::None);
    let compact = extra && area.width() < 665.;
    let (field, reset_width) = if compact { (55., 55.) } else { (68., 74.) };
    let label_widths = if compact {
        [14., 14., 39., 41.]
    } else {
        [18., 18., 59., 40.]
    };
    let detail_width = if extra { 57. + field } else { 0. };
    let free = area.width()
        - 20.
        - reset_width
        - label_widths.iter().sum::<f32>()
        - 4. * field
        - detail_width;
    let gap = free / if extra { 5. } else { 4. };
    let mut x = area.left() + 10.;
    for (name, width, number, range, suffix, hint) in [
        (
            "X",
            label_widths[0],
            &mut p.x,
            0.0..=100.0,
            "%",
            "Horizontal position of the center, measured from the left edge",
        ),
        (
            "Y",
            label_widths[1],
            &mut p.y,
            0.0..=100.0,
            "%",
            "Vertical position of the center, measured from the top edge",
        ),
        (
            "Scale",
            label_widths[2],
            &mut p.scale,
            Placement::MIN..=Placement::MAX,
            "%",
            "Drag a corner handle to resize the layer",
        ),
        (
            "Angle",
            label_widths[3],
            &mut p.angle,
            -180.0..=180.0,
            "°",
            "Drag the round handle above the layer to rotate it",
        ),
    ] {
        label(ui, x, y, 14., MUTED, name);
        x += width;
        let slot = rect(x, y - 14., field, 28.);
        ui.painter().rect_filled(slot, 6, BUTTON);
        ui.place(
            slot,
            egui::DragValue::new(number)
                .speed(0.25)
                .range(range)
                .suffix(suffix)
                .fixed_decimals(1),
        )
        .on_hover_text(hint);
        x += field + gap;
    }
    if let Some((name, widget, hint)) = match &mut detail {
        Detail::Spacing(value) => Some((
            "Spacing",
            egui::DragValue::new(*value).range(crate::eyes::MIN_SPACING..=crate::eyes::MAX_SPACING),
            "Drag to move the eyes closer together or farther apart. 100% is the original spacing.",
        )),
        Detail::Bend(value) => Some((
            "Bend",
            egui::DragValue::new(*value).range(-100..=100),
            "Negative lifts the middle of the mouth. Positive lowers it. Set 0 for the original shape.",
        )),
        Detail::None => None,
    } {
        label(ui, x, y, 14., MUTED, name);
        let slot = rect(x + 57., y - 14., field, 28.);
        ui.painter().rect_filled(slot, 6, BUTTON);
        ui.place(slot, widget.speed(0.5).suffix("%"))
            .on_hover_text(hint);
    }
    if button(
        ui,
        rect(area.right() - 10. - reset_width, y - 14., reset_width, 28.),
        "Reset",
        false,
        true,
    ) {
        if let Detail::Spacing(value) = detail {
            let defaults = crate::eyes::Eyes::default();
            *p = defaults.placement;
            *value = defaults.spacing;
        } else {
            *p = Placement::default();
            if let Detail::Bend(value) = detail {
                *value = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput, pos2};

    fn drag(ctx: &Context, editor: &mut Editor, place: &mut Placement, from: Pos2, to: Pos2) {
        for (pos, button) in [
            (from, None),
            (from, Some(true)),
            (to, None),
            (to, Some(false)),
        ] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = button {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(rect(0., 0., 800., 600.)),
                    events,
                    ..Default::default()
                },
                |ui| {
                    toolbar(ui, rect(10., 10., 600., 44.), place, Detail::None);
                    editor.interact(ui, rect(100., 100., 480., 270.), place, Bounds::Mouth);
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn edit_then_reset_in_preview() {
        let ctx = Context::default();
        let mut editor = Editor::default();
        let mut place = Placement::default();
        let center = pos2(340., 235.);
        let corner = vec2(144., 105.);
        drag(
            &ctx,
            &mut editor,
            &mut place,
            center + corner,
            center + corner * 0.5,
        );
        assert!((place.scale - 50.).abs() < 0.01);
        let handle = vec2(0., -76.5);
        drag(
            &ctx,
            &mut editor,
            &mut place,
            center + handle,
            center + vec2(76.5, 0.),
        );
        assert!((place.angle - 90.).abs() < 0.01);
        let offset = vec2(8., 6.);
        drag(
            &ctx,
            &mut editor,
            &mut place,
            center + offset,
            center + offset + vec2(96., -27.),
        );
        assert_eq!((place.x, place.y), (70., 40.));
        assert!((place.scale - 50.).abs() < 0.01 && (place.angle - 90.).abs() < 0.01);
        drag(
            &ctx,
            &mut editor,
            &mut place,
            pos2(550., 32.),
            pos2(550., 32.),
        );
        assert_eq!(place, Placement::default());
    }
    #[test]
    fn hit_testing_and_limits() {
        let ctx = Context::default();
        let mut editor = Editor::default();
        let mut place = Placement::default();
        let center = pos2(340., 235.);
        drag(&ctx, &mut editor, &mut place, pos2(50., 210.), center);
        assert_eq!(place, Placement::default());
        drag(
            &ctx,
            &mut editor,
            &mut place,
            center + vec2(-144., 105.),
            center,
        );
        assert_eq!(place.scale, Placement::MIN);
        drag(&ctx, &mut editor, &mut place, center, pos2(630., 415.));
        assert_eq!((place.x, place.y), (100., 100.));
        let drag = Drag {
            origin: center + vec2(144., 105.),
            initial: Placement::default(),
            action: Action::Scale,
        };
        assert_eq!(
            drag.update(center + vec2(1440., 1050.), rect(100., 100., 480., 270.))
                .scale,
            Placement::MAX
        );
    }
}
