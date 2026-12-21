use super::*;
use crate::eyes::{Expression, EyePose};
use crate::studio::edits::Edit;
use crate::{placement::Placement, studio::project::POSES};
use egui::{Key, StrokeKind};
use std::ops::Range;

pub(super) const EXTRA: f32 = 128.;
const NAMES: [&str; 15] = [
    "Rest", "MBP", "etc", "AI", "E", "O", "U", "FV", "L", "WQ", "Rr", "Uh", "Teeth", "Sh", "Mid",
];
const TILE: C = C::from_rgb(241, 222, 193);
const GOLD: C = C::from_rgb(255, 199, 92);

#[derive(Default)]
pub(super) struct Track {
    pub open: bool,
    eyes: bool,
    start: f64,
    span: f64,
    selected: Option<Range<usize>>,
    anchor: Option<usize>,
    drag: Option<Drag>,
    icons: std::collections::HashMap<(Pose, Style, bool), egui::TextureHandle>,
}
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Mouth(Option<Pose>),
    Eyes(Option<usize>),
}

#[derive(Clone, Copy)]
enum Change {
    Mouth(Edit),
    Eyes(Option<(EyePose, usize)>),
}
enum Tool {
    Eyes(Expression),
    Pose(Pose),
    Hide,
    Delete,
    Auto,
}
enum Drag {
    Select(usize),
    Move {
        range: Range<usize>,
        grab: usize,
        expression: EyePose,
        base: Edits,
    },
    Edge {
        boundary: usize,
        left: Change,
        right: Change,
        base: Edits,
    },
}
impl Track {
    pub(super) fn close_eyes(&mut self) {
        if self.eyes {
            self.eyes = false;
            self.open = false;
            self.reset();
        }
    }
    pub fn reset(&mut self) {
        self.start = 0.;
        self.span = 0.;
        self.clear_selection();
    }
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.anchor = None;
        self.drag = None;
    }
    fn reveal(&mut self, frame: usize, n: usize) {
        let t = frame as f64;
        if t < self.start || t + 1. > self.start + self.span {
            self.start = (t - self.span * 0.25).clamp(0., (n as f64 - self.span).max(0.));
        }
    }
    fn zoom(&mut self, n: usize, ratio: f64, factor: f64) {
        let total = n as f64;
        let old = self.span;
        self.span = (old * factor).clamp(total.min(5.), total);
        self.start = (self.start + ratio * (old - self.span)).clamp(0., total - self.span);
    }
    fn icon(
        &mut self,
        ctx: &egui::Context,
        style: Style,
        pose: Pose,
        procedural: bool,
    ) -> egui::TextureId {
        self.icons
            .entry((pose, style, procedural))
            .or_insert_with(|| {
                let rgba = if procedural {
                    let top = matches!(style, Style::Toon | Style::Comic);
                    let place = Placement {
                        y: if top { 30. } else { 50. },
                        scale: if top { 135. } else { 145. },
                        ..Default::default()
                    };
                    art::procedural_on(
                        style,
                        crate::motion::Mouth::landmark(pose),
                        art::canvas(144, 82, None),
                        place,
                        true,
                        0,
                    )
                } else {
                    art::draw_placed(
                        pose,
                        style,
                        144,
                        82,
                        None,
                        Placement {
                            scale: 145.,
                            ..Default::default()
                        },
                    )
                };
                ctx.load_texture(
                    format!("tile-{pose:?}-{style:?}"),
                    egui::ColorImage::from_rgba_unmultiplied([144, 82], &rgba),
                    egui::TextureOptions::LINEAR,
                )
            })
            .id()
    }
}
const EYE_TILE: C = C::from_rgb(212, 204, 251);
fn tile_image(p: &egui::Painter, id: egui::TextureId, r: Rect, aspect: f32) {
    let w = r.width().min(r.height() * aspect);
    p.image(
        id,
        Rect::from_center_size(r.center(), vec2(w, w / aspect)),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        C::WHITE,
    );
}
fn eye_image(p: &egui::Painter, id: egui::TextureId, r: Rect) {
    tile_image(p, id, r, 90. / 35.);
}
fn draw_icon(p: &egui::Painter, id: egui::TextureId, r: Rect) {
    tile_image(p, id, r, 1.76);
}

impl Studio {
    pub(super) fn current_frame(&self) -> usize {
        ((self.position * self.settings.fps as f64 + 1e-8).floor() as usize)
            .min(self.timeline.len().saturating_sub(1))
    }
    fn seek_frame(&mut self, frame: usize) {
        self.stop();
        self.position = frame as f64 / self.settings.fps as f64;
    }
    fn step_frame(&mut self, ui: &Ui) {
        if ui.ctx().text_edit_focused() || ui.ctx().any_popup_open() || self.track.drag.is_some() {
            return;
        }
        let Some((left, shift)) = ui.input_mut(|i| {
            for mods in [egui::Modifiers::SHIFT, egui::Modifiers::NONE] {
                for key in [Key::ArrowLeft, Key::ArrowRight] {
                    if i.consume_key(mods, key) {
                        return Some((key == Key::ArrowLeft, mods.shift));
                    }
                }
            }
            None
        }) else {
            return;
        };
        let prev = self.current_frame();
        let n = self.timeline.len();
        let next = if left {
            prev.saturating_sub(1)
        } else {
            (prev + 1).min(n - 1)
        };
        self.seek_frame(next);
        let anchor = if shift {
            self.track.anchor.unwrap_or(prev)
        } else {
            next
        };
        self.track.anchor = Some(anchor);
        self.track.selected = Some(anchor.min(next)..anchor.max(next) + 1);
        self.track.reveal(next, n);
        ui.ctx().request_repaint();
    }
    pub(super) fn samples(&self) -> usize {
        self.clip.as_ref().map_or(0, |c| c.stereo.len() / 2)
    }
    fn cell(&self, i: usize) -> Cell {
        if self.track.eyes {
            Cell::Eyes(self.edits.eye_index(i, self.settings.fps, self.samples()))
        } else {
            Cell::Mouth(self.timeline[i])
        }
    }
    fn has_changes(&self) -> bool {
        if self.track.eyes {
            self.edits.has_eyes()
        } else {
            self.edits.has_mouth_edits()
        }
    }
    fn manual(&self, i: usize) -> bool {
        if self.track.eyes {
            return self.eye_override(i).is_some();
        }
        self.edits
            .at(i, self.settings.fps, self.samples())
            .is_some()
    }
    fn segment(&self, frame: usize) -> Range<usize> {
        let pose = self.cell(frame);
        if pose == Cell::Eyes(None) {
            return frame..frame + 1;
        }
        let same = |i: usize| self.cell(i) == pose;
        let mut lo = frame;
        let mut hi = frame + 1;
        while lo > 0 && same(lo - 1) {
            lo -= 1;
        }
        while hi < self.timeline.len() && same(hi) {
            hi += 1;
        }
        lo..hi
    }
    fn edge_value(&self, frame: usize) -> Change {
        if self.track.eyes {
            return Change::Eyes(self.eye_override(frame).map(|pose| (pose, frame)));
        }
        // Preserve the difference between a gap and an explicitly hidden or closed pose.
        Change::Mouth(
            self.edits
                .at(frame, self.settings.fps, self.samples())
                .unwrap_or_else(|| match self.timeline[frame] {
                    None | Some(Pose::Rest) => Edit::Gap,
                    pose => Edit::Fixed(pose),
                }),
        )
    }
    fn edit_frames(&mut self, range: Range<usize>, pose: Option<Edit>) {
        self.stop();
        let samples = self.samples();
        self.edits.set(range, self.settings.fps, samples, pose);
        self.refresh_timeline(self.settings, true);
    }
    fn set_eyes(&mut self, range: Range<usize>, value: Option<EyePose>) {
        self.stop();
        self.edits
            .set_eye(range, self.settings.fps, self.samples(), value);
    }
    fn lane_input(&mut self, ui: &mut Ui, lane: Rect, scale: f32) {
        let n = self.timeline.len();
        let start = self.track.start as f32;
        let offset = |x: f32| start + (x - lane.left()) / scale;
        let frame = |x: f32| (offset(x).floor() as usize).min(n - 1);
        let edge = |x: f32| {
            let t = offset(x);
            let k = t.round() as usize;
            (k <= n && (t - k as f32).abs() * scale <= 4.0_f32.min(scale * 0.32)).then_some(k)
        };
        let response = ui.interact(lane, ui.id().with("pose-lane"), Sense::click_and_drag());
        let boundary = |x: f32| {
            edge(x).filter(|&k| {
                if k == 0 || k == n {
                    self.track.eyes && self.manual(k.min(n - 1))
                } else {
                    self.cell(k - 1) != self.cell(k)
                }
            })
        };
        if response
            .hover_pos()
            .and_then(|pos| boundary(pos.x))
            .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else if self.track.eyes
            && response
                .hover_pos()
                .is_some_and(|p| self.manual(frame(p.x)))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let origin = ui.input(|i| i.pointer.press_origin());
        let handle = origin.and_then(|pos| boundary(pos.x));
        if response.clicked()
            && let Some(pt) = response.interact_pointer_pos()
        {
            let i = frame(pt.x);
            self.track.selected = Some(self.segment(i));
            self.track.anchor = Some(i);
            self.seek_frame(i);
        }
        if response.drag_started()
            && let Some(pt) = origin
        {
            self.stop();
            self.track.drag = Some(
                if let Some(k) = handle
                    && !ui.input(|i| i.modifiers.shift)
                {
                    Drag::Edge {
                        boundary: k,
                        left: if k == 0 {
                            Change::Eyes(None)
                        } else {
                            self.edge_value(k - 1)
                        },
                        right: if k == n {
                            Change::Eyes(None)
                        } else {
                            self.edge_value(k)
                        },
                        base: self.edits.clone(),
                    }
                } else if self.track.eyes
                    && let Some(expression) = self.eye_override(frame(pt.x))
                    && !ui.input(|i| i.modifiers.shift)
                {
                    let grab = frame(pt.x);
                    Drag::Move {
                        range: self.segment(grab),
                        grab,
                        expression,
                        base: self.edits.clone(),
                    }
                } else {
                    Drag::Select(frame(pt.x))
                },
            );
        }
        if let Some(drag) = self.track.drag.take() {
            if let Some(pt) = response.interact_pointer_pos() {
                let at = frame(pt.x);
                match &drag {
                    Drag::Move {
                        range,
                        grab,
                        expression,
                        base,
                    } => {
                        let start = at.saturating_sub(grab - range.start).min(n - range.len());
                        let target = start..start + range.len();
                        self.edits = base.clone();
                        if target != *range {
                            self.set_eyes(range.clone(), None);
                            self.set_eyes(target.clone(), Some(*expression));
                        }
                        self.track.selected = Some(target);
                        self.track.anchor = Some(start);
                        self.seek_frame(start);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                    Drag::Select(a) => {
                        self.track.anchor = Some(*a);
                        self.track.selected = Some((*a).min(at)..(*a).max(at) + 1);
                        self.seek_frame(at);
                    }
                    Drag::Edge {
                        boundary,
                        left,
                        right,
                        base,
                    } => {
                        let k = *boundary;
                        let x = pt.x.clamp(lane.left(), lane.right());
                        let target = (offset(x).round() as usize).min(n);
                        // Repaint from the original seam on every move, even after
                        // crossing whole blocks. Dragging back restores their contents.
                        self.edits = base.clone();
                        let range = k.min(target)..k.max(target);
                        match if target > k { *left } else { *right } {
                            Change::Mouth(edit) => self.edit_frames(range, Some(edit)),
                            Change::Eyes(None) => self.set_eyes(range, None),
                            Change::Eyes(Some((pose, source))) if !range.is_empty() => {
                                // Grow the source block without merging adjacent identical inserts.
                                let original = self.segment(source);
                                self.set_eyes(
                                    original.start.min(range.start)..original.end.max(range.end),
                                    Some(pose),
                                );
                            }
                            Change::Eyes(_) => {}
                        }
                        self.track.selected = None;
                        self.track.anchor = None;
                        self.seek_frame(if target > k { target - 1 } else { target });
                    }
                }
            }
            if response.dragged() {
                self.track.drag = Some(drag);
            }
            ui.ctx().request_repaint();
        }
    }

    fn draw_lane(&mut self, ui: &Ui, lane: Rect, scale: f32) {
        let style = self.settings.style;
        let start = self.track.start as f32;
        let x = |i: usize| lane.left() + (i as f32 - start) * scale;
        let p = ui.painter().with_clip_rect(lane);
        let end = ((self.track.start + self.track.span).ceil() as usize).min(self.timeline.len());
        let mut i = start as usize;
        while i < end {
            let pose = self.cell(i);
            let mut j = i + 1;
            while j < end && self.cell(j) == pose {
                j += 1;
            }
            let r = rect(x(i), lane.top(), (x(j) - x(i) - 1.).max(0.6), lane.height());
            p.rect_filled(
                r,
                4,
                match pose {
                    Cell::Mouth(None) => BUTTON,
                    Cell::Mouth(_) => TILE,
                    Cell::Eyes(None) => C::from_rgb(157, 157, 184),
                    Cell::Eyes(Some(_)) => EYE_TILE,
                },
            );
            if r.width() > 10. {
                if let Cell::Eyes(_) = pose {
                    let expr = self
                        .eye_override(i)
                        .map_or(self.settings.eyes.unwrap().expression, |p| p.expression);
                    let id = self.eye_icon(ui, expr);
                    eye_image(&p, id, r.shrink(2.));
                } else if let Cell::Mouth(Some(pose)) = pose {
                    let id = self
                        .track
                        .icon(ui.ctx(), style, pose, self.settings.procedural);
                    draw_icon(&p, id, r.shrink(2.));
                } else if r.width() > 46. {
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "Hidden",
                        FontId::proportional(12.),
                        MUTED,
                    );
                }
            }
            if self.has_changes() {
                for k in i..j {
                    if self.manual(k) {
                        p.rect_filled(rect(x(k), r.bottom() - 5., scale.max(1.), 5.), 0, GOLD);
                    }
                }
            }
            i = j;
        }
        if let Some(sel) = &self.track.selected {
            let r = rect(
                x(sel.start),
                lane.top(),
                x(sel.end) - x(sel.start),
                lane.height(),
            );
            p.rect_filled(r, 3, C::from_rgba_unmultiplied(35, 210, 157, 48));
            p.rect_stroke(r, 3, Stroke::new(3., MINT), StrokeKind::Inside);
        }
    }

    fn eye_palette(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        lane: Rect,
        active: bool,
        range: &mut Range<usize>,
    ) -> Option<Tool> {
        let width = area.width() / Expression::ALL.len() as f32;
        let base = self.settings.eyes.unwrap().expression;
        let current = self
            .eye_override(self.current_frame())
            .map_or(base, |p| p.expression);
        let mut command = None;
        for (i, expr) in Expression::ALL.into_iter().enumerate() {
            let slot = rect(
                area.left() + i as f32 * width,
                area.top(),
                width - 2.,
                area.height(),
            );
            let response = ui
                .interact(slot, ui.id().with(("eye-pose", i)), Sense::click_and_drag())
                .on_hover_text(format!("{expr:?} · Click to apply or drag to the track"));
            let id = self.eye_icon(ui, expr);
            ui.painter().rect_filled(
                slot,
                5,
                if response.hovered() {
                    WHITE
                } else if current == expr {
                    MINT
                } else {
                    EYE_TILE
                },
            );
            eye_image(ui.painter(), id, slot.shrink(2.));
            if expr == base {
                ui.painter().rect_filled(
                    rect(slot.center().x - 9., slot.bottom() - 5., 18., 3.),
                    1,
                    BG,
                );
            }
            if !active {
                continue;
            }
            if response.clicked() {
                command = Some(Tool::Eyes(expr));
            }
            if (response.dragged() || response.drag_stopped())
                && let Some(pt) = ui.input(|i| i.pointer.interact_pos())
            {
                let scale = lane.width() / self.track.span as f32;
                if lane.contains(pt) {
                    let at = ((pt.x - lane.left()) / scale + self.track.start as f32) as usize;
                    let first = at.min(self.timeline.len() - 1);
                    let target = if range.contains(&first) {
                        range.clone()
                    } else {
                        first..first + 1
                    };
                    let r = rect(
                        lane.left() + (target.start as f32 - self.track.start as f32) * scale,
                        lane.top(),
                        scale * target.len() as f32,
                        lane.height(),
                    );
                    ui.painter().with_clip_rect(lane).rect_stroke(
                        r,
                        3,
                        Stroke::new(3., MINT),
                        StrokeKind::Inside,
                    );
                    if response.drag_stopped() {
                        *range = target;
                        self.track.selected = Some(range.clone());
                        self.track.anchor = Some(first);
                        command = Some(Tool::Eyes(expr));
                    }
                }
                if response.dragged() {
                    let r = Rect::from_center_size(pt - vec2(0., 27.), vec2(70., 32.));
                    ui.painter().rect_filled(r, 5, EYE_TILE);
                    eye_image(ui.painter(), id, r);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
        }
        command
    }
    fn palette(&mut self, ui: &mut Ui, area: Rect, lane: Rect, active: bool) {
        let n = self.timeline.len();
        let current = self.current_frame();
        let mut range = self.track.selected.clone().unwrap_or(current..current + 1);
        let style = self.settings.style;
        let width = area.width() / POSES.len() as f32;
        let mut command = None;
        let y = area.bottom() + 5.;
        let x = area.left();
        if self.track.eyes {
            command = self.eye_palette(ui, area, lane, active, &mut range);
            label(
                ui,
                x,
                y + 14.,
                13.,
                MUTED,
                &format!("Base: {:?}", self.settings.eyes.unwrap().expression),
            );
        } else {
            for (i, &pose) in POSES.iter().enumerate() {
                let slot = rect(
                    area.left() + i as f32 * width,
                    area.top(),
                    width - 2.,
                    area.height(),
                );
                let response = ui
                    .interact(slot, ui.id().with(("pose", i)), Sense::click())
                    .on_hover_text(format!(
                        "{} · Apply to the selection or current frame",
                        NAMES[i]
                    ));
                let color = if response.hovered() {
                    WHITE
                } else if self.timeline[current] == Some(pose) {
                    MINT
                } else {
                    TILE
                };
                ui.painter().rect_filled(slot, 5, color);
                let id = self
                    .track
                    .icon(ui.ctx(), style, pose, self.settings.procedural);
                draw_icon(
                    ui.painter(),
                    id,
                    rect(slot.left(), slot.top(), slot.width(), slot.height() - 14.),
                );
                ui.painter().text(
                    pos2(slot.center().x, slot.bottom() - 8.),
                    Align2::CENTER_CENTER,
                    NAMES[i],
                    FontId::proportional(11.),
                    BG,
                );
                if active && response.clicked() {
                    command = Some(Tool::Pose(pose));
                }
            }

            if button(ui, rect(x, y, 78., 28.), "Close lips", false, active) {
                command = Some(Tool::Pose(Pose::Closed));
            }
            if button(ui, rect(x + 83., y, 75., 28.), "Hide", false, active) {
                command = Some(Tool::Hide);
            }
        }
        if button(
            ui,
            rect(x + 163., y, 64., 28.),
            "Revert",
            false,
            active && self.has_changes(),
        ) {
            command = Some(Tool::Auto);
        }
        if button(
            ui,
            rect(x + 232., y, 90., 28.),
            "Revert all",
            false,
            active && self.has_changes(),
        ) {
            self.track.clear_selection();
            if self.track.eyes {
                self.set_eyes(0..n, None);
            } else {
                self.edit_frames(0..n, None);
            }
            ui.ctx().request_repaint();
        }
        let delete_key = active
            && ui.is_enabled()
            && self.track.drag.is_none()
            && !ui.ctx().text_edit_focused()
            && !ui.ctx().any_popup_open()
            && ui.input_mut(|i| {
                !i.pointer.any_down()
                    && i.modifiers.is_none()
                    && i.consume_key(egui::Modifiers::NONE, Key::Delete)
            });
        if button(ui, rect(x + 327., y, 69., 28.), "Delete", false, active) || delete_key {
            if self.track.selected.is_none() {
                range = self.segment(current);
                self.track.selected = Some(range.clone());
                self.track.anchor = Some(range.start);
            }
            command = Some(Tool::Delete);
        }
        if let Some(value) = command {
            self.seek_frame(range.start);
            self.track.reveal(range.start, n);
            match value {
                Tool::Eyes(expression) => {
                    let mut pose = EyePose::from(self.settings.eyes.unwrap());
                    if let Some(existing) = self.eye_override(range.start)
                        && self.segment(range.start).end >= range.end
                    {
                        pose = existing;
                    }
                    pose.expression = expression;
                    self.set_eyes(range.clone(), Some(pose));
                }
                Tool::Delete | Tool::Auto if self.track.eyes => self.set_eyes(range.clone(), None),
                Tool::Pose(p) => self.edit_frames(range.clone(), Some(Edit::Fixed(Some(p)))),
                Tool::Hide => self.edit_frames(range.clone(), Some(Edit::Fixed(None))),
                Tool::Delete => self.edit_frames(range.clone(), Some(Edit::Gap)),
                Tool::Auto => self.edit_frames(range.clone(), None),
            }
            ui.ctx().request_repaint();
        }
        let info = if range.len() == 1 {
            format!("Frame {}", range.start + 1)
        } else {
            format!("{} - {}", range.start + 1, range.end)
        };
        if area.width() >= 580. {
            label(ui, x + 404., y + 14., 12., MUTED, &info);
        }
        if area.width() >= 710. {
            label(
                ui,
                x + 510.,
                y + 14.,
                12.,
                MUTED,
                &format!(
                    "{:.2} s visible",
                    self.track.span / self.settings.fps as f64
                ),
            );
        }
        if button(
            ui,
            rect(area.right() - 65., y, 65., 28.),
            "Fit all",
            false,
            active,
        ) {
            self.track.span = n as f64;
            self.track.start = 0.;
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn draw_track(&mut self, ui: &mut Ui, w: f32, y: f32, active: bool, duration: f64) {
        if self.settings.eyes.is_none() {
            self.track.close_eyes();
        }
        let n = self.timeline.len();
        let open = self.track.open && n > 0;
        let extra = if open { EXTRA } else { 0. };
        ui.painter()
            .rect_filled(rect(24., y - extra, w, 120. + extra), 12, PANEL);
        let wave = rect(44., y - extra + 9., w - 40., if open { 39. } else { 54. });
        let lane = rect(44., y - extra + 52., w - 40., 42.);
        let fps = self.settings.fps as f64;
        if active && n > 0 && ui.is_enabled() {
            self.step_frame(ui);
        }
        let total = n.max(1) as f64;
        if open {
            if self.track.span == 0. {
                self.track.span = total.min((wave.width() / 15.).floor() as f64);
                self.track.reveal(self.current_frame(), n);
            }
            self.track.span = self.track.span.min(total);
            self.track.start = self.track.start.clamp(0., total - self.track.span);
            if self.sink.is_some() {
                self.track.reveal(self.current_frame(), n);
            }
            // Pan a zoomed track while the dragged edge is held outside the lane.
            if active
                && ui.is_enabled()
                && matches!(self.track.drag, Some(Drag::Edge { .. } | Drag::Move { .. }))
                && let Some((pt, dt)) =
                    ui.input(|i| i.pointer.interact_pos().map(|p| (p, i.stable_dt.min(0.05))))
            {
                let overshoot = pt.x - pt.x.clamp(lane.left(), lane.right());
                let speed = (overshoot / 48.).clamp(-1., 1.);
                self.track.start = (self.track.start + f64::from(speed * dt) * self.track.span)
                    .clamp(0., total - self.track.span);
            } else if active
                && ui.is_enabled()
                && let Some(pt) = ui.input(|i| i.pointer.hover_pos())
                && wave.union(lane).contains(pt)
            {
                let scroll = wheel_delta(ui);
                if scroll.y != 0. {
                    self.track.zoom(
                        n,
                        ((pt.x - wave.left()) / wave.width()) as f64,
                        (-scroll.y as f64 * 0.006).exp(),
                    );
                }
                if scroll.x != 0. {
                    self.track.start = (self.track.start
                        - scroll.x as f64 * self.track.span / wave.width() as f64)
                        .clamp(0., total - self.track.span);
                }
            }
        }
        if open {
            let bar = rect(wave.left(), y + 52., wave.width(), 15.);
            let slider = ui
                .interact(bar, ui.id().with("pose-overview"), Sense::click_and_drag())
                .on_hover_text("Jump to another part of the recording");
            if active
                && (slider.clicked() || slider.dragged())
                && let Some(pt) = slider.interact_pointer_pos()
            {
                self.stop();
                self.track.clear_selection();
                let t = ((pt.x - bar.left()) / bar.width()).clamp(0., 1.) as f64 * total;
                self.track.start = (t - self.track.span / 2.).clamp(0., total - self.track.span);
                self.position = (t / fps).min(duration);
                ui.ctx().request_repaint();
            }
            let strip = rect(bar.left(), bar.top() + 4., bar.width(), 7.);
            ui.painter().rect_filled(strip, 4, BG);
            let thumb = (bar.width() * (self.track.span / total) as f32).max(5.);
            let left = (bar.width() * (self.track.start / total) as f32).min(bar.width() - thumb);
            ui.painter()
                .rect_filled(rect(bar.left() + left, strip.top(), thumb, 7.), 4, MINT);
        }
        let (start, span) = if open {
            (self.track.start, self.track.span)
        } else {
            (0., (fps * duration).max(0.001))
        };
        let scale = wave.width() / span as f32;
        if open && scale >= 8. {
            for i in start.ceil() as usize..=(start + span).floor() as usize {
                let x = wave.left() + (i as f64 - start) as f32 * scale;
                let tick = if i.is_multiple_of(self.settings.fps) {
                    10.
                } else {
                    4.
                };
                ui.painter().line_segment(
                    [pos2(x, lane.top() - tick), pos2(x, lane.top())],
                    Stroke::new(1., MUTED),
                );
            }
        }
        if open && active && ui.is_enabled() {
            self.lane_input(ui, lane, scale);
        }
        let seek = ui.allocate_rect(wave, Sense::click_and_drag());
        if active
            && (seek.clicked() || seek.dragged())
            && let Some(pt) = seek.interact_pointer_pos()
        {
            self.stop();
            self.track.clear_selection();
            self.position =
                ((start + ((pt.x - wave.left()) / wave.width()).clamp(0., 1.) as f64 * span) / fps)
                    .min(duration);
            ui.ctx().request_repaint();
        }
        let bars = (wave.width() / 3.) as usize;
        let pos = self.position * fps;
        for i in 0..bars {
            let at = i as f64 / bars as f64;
            let t = start + at * span;
            let peak = if open && let Some(c) = &self.clip {
                let stereo = &c.stereo;
                let sample = |v: f64| ((v / fps * 48000.) as usize * 2).min(stereo.len());
                let (a, b) = (sample(t), sample(t + span / bars as f64));
                stereo[a..b]
                    .iter()
                    .step_by(((b - a) / 96).max(1) | 1)
                    .map(|v| v.abs())
                    .fold(0., f32::max)
            } else {
                self.peaks
                    .get(i * self.peaks.len() / bars)
                    .copied()
                    .unwrap_or(0.)
            };
            let size = 1. + peak.min(1.).sqrt() * (wave.height() * 0.43);
            let x = wave.left() + at as f32 * wave.width();
            ui.painter().line_segment(
                [
                    pos2(x, wave.center().y - size),
                    pos2(x, wave.center().y + size),
                ],
                Stroke::new(
                    2.,
                    if t < pos {
                        MINT
                    } else {
                        C::from_rgb(103, 117, 148)
                    },
                ),
            );
        }
        if open {
            self.draw_lane(ui, lane, scale);
            self.palette(
                ui,
                rect(44., lane.bottom() + 6., wave.width(), 44.),
                lane,
                active,
            );
        }
        if pos >= start && pos <= start + span + 0.001 {
            let x = wave.left() + (pos - start) as f32 * scale;
            ui.painter().line_segment(
                [
                    pos2(x, wave.top()),
                    pos2(x, if open { lane.bottom() } else { wave.bottom() }),
                ],
                Stroke::new(2., WHITE),
            );
        }
        let mouth = button(
            ui,
            rect(276., y + 72., 88., 34.),
            "Visemes",
            open && !self.track.eyes,
            active && n > 0,
        );
        let eyes = self.settings.eyes.is_some()
            && button(
                ui,
                rect(372., y + 72., 62., 34.),
                "Eyes",
                open && self.track.eyes,
                active && n > 0,
            );
        if mouth || eyes {
            self.track.open = !open || eyes != self.track.eyes;
            self.track.eyes = eyes;
            if eyes && self.track.open && self.settings.eyes.is_some_and(|e| e.visible) {
                self.select_layer(Layer::Eyes);
            }
            self.track.clear_selection();
            if self.track.open {
                if !open {
                    self.track.span = total.min((wave.width() / 15.).floor() as f64);
                    self.track.reveal(self.current_frame(), n);
                }
                self.status = if eyes {
                    "Drag eyes onto the track. Move a block or drag its edges. Shift-drag to select."
                } else {
                    "Drag an edge to overwrite blocks. Delete clears the selection or current block."
                }.into();
                self.error = false;
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::qa::drag;
    use super::*;
    use eframe::App;
    fn click(ctx: &egui::Context, app: &mut Studio, x: f32, y: f32) {
        let pt = pos2(x, y);
        drag(ctx, app, pt, pt);
    }
    fn key(ctx: &egui::Context, app: &mut Studio, key: Key, mods: egui::Modifiers) {
        let mut frame = eframe::Frame::_new_kittest();
        let input = egui::RawInput {
            screen_rect: Some(rect(0., 0., 1130., 760.)),
            events: [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key,
                    modifiers: mods,
                    pressed,
                    physical_key: None,
                    repeat: false,
                })
                .collect(),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
            .textures_delta
            .clear();
    }
    fn scene(ctx: &egui::Context) -> Studio {
        let mut app = Studio::default();
        let mut c = Clip::test_clip();
        c.path = "voice.ogg".into();
        app.install_clip(Some(Arc::new(c)), 0.);
        app.saved = app.snapshot();
        click(ctx, &mut app, 320., 665.);
        assert!(app.track.open);
        app
    }
    fn x(frame: f32) -> f32 {
        44. + frame * 726. / 24.
    }

    fn blocks(ctx: &egui::Context) -> Studio {
        let mut app = scene(ctx);
        for (range, pose) in [
            (0..4, Pose::Open),
            (4..5, Pose::E),
            (5..9, Pose::O),
            (12..16, Pose::U),
            (16..24, Pose::L),
        ] {
            app.edit_frames(range, Some(Edit::Fixed(Some(pose))));
        }
        app.saved = app.snapshot();
        app
    }

    #[test]
    fn eye_blocks_own_transforms_even_when_adjacent_and_identical() {
        let ctx = egui::Context::default();
        let mut app = scene(&ctx);
        click(&ctx, &mut app, 236., 99.);
        click(&ctx, &mut app, 400., 665.);
        let base = app.settings.eyes.unwrap();
        let point = |i: f32| pos2(x(i), 520.);
        for frame in [3.5, 4.5] {
            drag(&ctx, &mut app, pos2(75., 570.), point(frame));
        }
        assert_eq!(app.segment(3), 3..4);
        assert_eq!(app.segment(4), 4..5);
        let center = pos2(407., 178. + 254. * 0.17);
        drag(&ctx, &mut app, center, center + vec2(0., 25.4));
        drag(&ctx, &mut app, pos2(640., 146.), pos2(590., 146.));
        drag(&ctx, &mut app, pos2(365., 146.), pos2(405., 146.));
        drag(&ctx, &mut app, pos2(490., 146.), pos2(530., 146.));
        let changed = app.eye_override(4).unwrap();
        assert!((changed.placement.y - 27.).abs() < 0.1);
        assert_eq!(changed.spacing, 75);
        assert_eq!(changed.placement.scale, 95.);
        assert_eq!(changed.placement.angle, 10.);
        assert_eq!(app.eye_override(3), Some(base.into()));
        assert_eq!(app.settings.eyes, Some(base));
        drag(&ctx, &mut app, point(5.), point(9.));
        drag(&ctx, &mut app, point(6.5), point(12.5));
        assert_eq!(app.segment(12), 10..15);
        assert_eq!(app.current_eyes(), Some(changed));
        click(&ctx, &mut app, 740., 146.);
        assert_eq!(app.eye_override(12), Some(base.into()));
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.eye_override(12), Some(changed));
        click(&ctx, &mut app, x(1.5), 520.);
        drag(&ctx, &mut app, pos2(640., 146.), pos2(680., 146.));
        assert_eq!(app.settings.eyes.unwrap().spacing, 120);
        assert_eq!(app.eye_override(3), Some(base.into()));
        assert_eq!(app.eye_override(12), Some(changed));
    }

    #[test]
    fn eye_track_drag_resize_move_and_restore() {
        let ctx = egui::Context::default();
        let mut app = scene(&ctx);
        let mouth = app.timeline.clone();
        let point = |i: f32| pos2(x(i), 520.);
        click(&ctx, &mut app, 236., 99.);
        click(&ctx, &mut app, 400., 665.);
        assert!(app.track.open && app.track.eyes);
        let angry = Some(Expression::Angry);
        drag(&ctx, &mut app, pos2(255., 570.), point(4.5));
        assert_eq!(app.eye_override(4).map(|p| p.expression), angry);
        assert_eq!(app.eye_override(5).map(|p| p.expression), None);
        assert_eq!(app.eye_preview.as_ref().unwrap().0, Expression::Angry);
        drag(&ctx, &mut app, point(5.), point(9.));
        assert_eq!(app.segment(5), 4..9);
        drag(&ctx, &mut app, point(4.), point(3.));
        assert_eq!(app.segment(5), 3..9);
        drag(&ctx, &mut app, point(5.5), point(14.5));
        assert_eq!(app.segment(14), 12..18);
        assert_eq!(app.eye_override(5).map(|p| p.expression), None);
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.segment(5), 3..9);
        key(&ctx, &mut app, Key::Y, egui::Modifiers::COMMAND);
        assert_eq!(app.segment(14), 12..18);
        drag(&ctx, &mut app, point(2.5), point(6.5));
        click(&ctx, &mut app, 75., 570.);
        assert_eq!(
            app.eye_override(4).map(|p| p.expression),
            Some(Expression::Friendly)
        );
        click(&ctx, &mut app, 575., 99.);
        click(&ctx, &mut app, 690., 242.);
        assert_eq!(
            app.settings.eyes.unwrap().expression,
            Expression::Unimpressed
        );
        assert_eq!(
            app.eye_override(4).map(|p| p.expression),
            Some(Expression::Friendly)
        );
        assert_eq!(app.eye_override(14).map(|p| p.expression), angry);
        click(&ctx, &mut app, 320., 665.);
        assert!(app.track.open && !app.track.eyes);
        assert_eq!(app.timeline, mouth);
        click(&ctx, &mut app, 400., 665.);
        click(&ctx, &mut app, x(14.5), 520.);
        key(&ctx, &mut app, Key::Delete, egui::Modifiers::NONE);
        assert_eq!(app.eye_override(14).map(|p| p.expression), None);
        assert_eq!(app.eye_preview.as_ref().unwrap().0, Expression::Unimpressed);
        assert_eq!(
            app.eye_override(4).map(|p| p.expression),
            Some(Expression::Friendly)
        );
        click(&ctx, &mut app, 754., 99.);
        assert!(app.settings.eyes.is_none() && !app.edits.has_eyes() && !app.track.open);
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(
            app.eye_override(4).map(|p| p.expression),
            Some(Expression::Friendly)
        );
        assert_eq!(app.timeline, mouth);
    }

    #[test]
    fn drag_across_blocks_and_back_is_one_edit() {
        let ctx = egui::Context::default();
        let mut app = blocks(&ctx);
        let point = |i: f32| pos2(x(i), 520.);
        let original = app.timeline.clone();
        let original_edits = app.edits.clone();
        // Sweep across one-frame E, O, a gap and U, then return partway before releasing.
        super::super::qa::drag_path(
            &ctx,
            &mut app,
            point(4.),
            &[point(5.), point(19.), point(14.)],
        );
        assert_eq!(&app.timeline[..14], &[Some(Pose::Open); 14]);
        assert_eq!(app.timeline[14..], original[14..]);
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.edits, original_edits);
        assert_eq!(app.timeline, original);
        key(&ctx, &mut app, Key::Y, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline[13], Some(Pose::Open));
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        drag(&ctx, &mut app, point(16.), point(2.));
        assert_eq!(&app.timeline[..2], &original[..2]);
        assert_eq!(app.timeline[2..], [Some(Pose::L); 22]);
        drag(&ctx, &mut app, point(2.), point(0.));
        assert_eq!(app.timeline, [Some(Pose::L); 24]);
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        drag(&ctx, &mut app, point(2.), point(24.));
        assert_eq!(app.timeline, [Some(Pose::Open); 24]);
        assert_eq!(app.current_frame(), 23);
    }

    #[test]
    fn dragging_beyond_zoomed_view_continues_into_next_blocks() {
        let ctx = egui::Context::default();
        let mut app = blocks(&ctx);
        app.track.span = 8.;
        let outside = pos2(822., 520.);
        super::super::qa::drag_path(&ctx, &mut app, pos2(407., 520.), &[outside; 24]);
        assert!(app.track.start > 0.);
        assert!(app.timeline[..10].iter().all(|&p| p == Some(Pose::Open)));
        assert_eq!(app.timeline[23], Some(Pose::L));
    }

    #[test]
    fn delete_then_revert_restores_automatic_poses() {
        let ctx = egui::Context::default();
        let mut app = scene(&ctx);
        let mut clip = Clip::test_clip();
        clip.stereo.fill(0.25);
        app.install_clip(Some(Arc::new(clip)), 0.);
        app.settings.hide_silence = false;
        app.refresh_timeline(Settings::default(), true);
        click(&ctx, &mut app, x(7.5), 520.);
        key(&ctx, &mut app, Key::Delete, egui::Modifiers::NONE);
        assert!(app.manual(7));
        assert_eq!(app.timeline[7], Some(Pose::Rest));
        click(&ctx, &mut app, 240., 610.);
        assert!(!app.edits.has_mouth_edits());
        assert_eq!(app.timeline, app.automatic);
    }

    #[test]
    fn delete_selection_then_extend_and_reopen() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = blocks(&ctx);
        let old = app.timeline.clone();
        drag(&ctx, &mut app, pos2(x(2.5), 520.), pos2(x(13.5), 520.));
        key(&ctx, &mut app, Key::Delete, egui::Modifiers::NONE);
        assert_eq!(app.timeline[2..14], [None; 12]);
        assert_eq!(app.timeline[..2], old[..2]);
        assert_eq!(app.timeline[14..], old[14..]);
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline, old);
        key(&ctx, &mut app, Key::Y, egui::Modifiers::COMMAND);
        drag(&ctx, &mut app, pos2(x(2.), 520.), pos2(x(6.), 520.));
        // Extend the deleted interval as well, preserving its visibility rule.
        drag(&ctx, &mut app, pos2(x(14.), 520.), pos2(x(18.), 520.));
        assert_eq!(app.timeline[..6], [Some(Pose::Open); 6]);
        assert_eq!(app.timeline[6..18], [None; 12]);
        assert_eq!(app.timeline[18..], [Some(Pose::L); 6]);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("song.cls");
        for hide in [true, false] {
            if app.settings.hide_silence != hide {
                click(&ctx, &mut app, 838., 245.);
            }
            let expected = if hide { None } else { Some(Pose::Rest) };
            assert_eq!(app.timeline[6..18], [expected; 12]);
            app.snapshot().save(&path)?;
            let project = Project::open(&path)?;
            assert_eq!(project.edits, app.edits);
            let clip = project.clip.as_ref().unwrap();
            assert_eq!(
                clip.edited_timeline(project.settings, &project.edits),
                app.timeline
            );
            let settings = Settings {
                fps: 60,
                hide_silence: !hide,
                ..project.settings
            };
            let frames = clip.edited_timeline(settings, &project.edits);
            assert_eq!(frames.len(), 60);
            assert_eq!(
                frames[15..45],
                [if hide { Some(Pose::Rest) } else { None }; 30]
            );
        }
        Ok(())
    }

    #[test]
    fn delete_button_targets_block_and_respects_closed_editor() {
        let ctx = egui::Context::default();
        let mut app = blocks(&ctx);
        app.seek_frame(7);
        click(&ctx, &mut app, 405., 610.);
        assert_eq!(app.track.selected, Some(5..9));
        assert_eq!(app.timeline[5..9], [None; 4]);
        assert_eq!(app.timeline[4], Some(Pose::E));
        click(&ctx, &mut app, 838., 245.);
        assert_eq!(app.timeline[5..9], [Some(Pose::Rest); 4]);
        click(&ctx, &mut app, 165., 610.);
        assert_eq!(app.timeline[5..9], [None; 4]);
        click(&ctx, &mut app, 320., 665.);
        assert!(!app.track.open);
        let before = app.edits.clone();
        key(&ctx, &mut app, Key::Delete, egui::Modifiers::NONE);
        assert_eq!(app.edits, before);
    }

    #[test]
    fn select_paint_resize_restore_and_export_timing() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = scene(&ctx);
        drag(&ctx, &mut app, pos2(x(4.5), 520.), pos2(x(8.5), 520.));
        assert_eq!(app.track.selected, Some(4..9));
        assert!(app.saved.same_content(&app.snapshot()));
        click(&ctx, &mut app, 213., 565.);
        assert_eq!(&app.timeline[4..9], &[Some(Pose::Open); 5]);
        assert!(app.timeline[3].is_none() && app.timeline[9].is_none());
        drag(&ctx, &mut app, pos2(x(9.), 520.), pos2(x(12.), 520.));
        assert_eq!(&app.timeline[4..12], &[Some(Pose::Open); 8]);
        assert!(app.timeline[12].is_none());
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline[8], Some(Pose::Open));
        assert!(app.timeline[9].is_none());
        key(&ctx, &mut app, Key::Y, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline[11], Some(Pose::Open));
        click(&ctx, &mut app, x(7.5), 520.);
        assert_eq!(app.track.selected, Some(4..12));
        click(&ctx, &mut app, 75., 610.);
        assert_eq!(app.timeline[5], Some(Pose::Closed));
        click(&ctx, &mut app, 165., 610.);
        assert!(app.timeline[5].is_none());
        assert!(app.manual(5));
        click(&ctx, &mut app, 240., 610.);
        assert!(!app.edits.has_mouth_edits());
        assert!(app.saved.same_content(&app.snapshot()));
        click(&ctx, &mut app, 213., 565.);
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("manual.cls");
        app.snapshot().save(&path)?;
        let mut fresh = Studio::default();
        fresh.restore(&ctx, Some(path.clone()), Project::open(&path)?);
        assert_eq!(app.timeline, fresh.timeline);
        assert_eq!(app.edits, fresh.edits);
        click(&ctx, &mut fresh, 1000., 483.);
        assert_eq!(fresh.settings.fps, 30);
        assert_eq!(&fresh.timeline[5..15], &[Some(Pose::Open); 10]);
        assert!(fresh.timeline[4].is_none() && fresh.timeline[15].is_none());
        click(&ctx, &mut fresh, 320., 665.);
        click(&ctx, &mut fresh, 315., 610.);
        assert!(!fresh.edits.has_mouth_edits());
        assert!(fresh.timeline.iter().all(Option::is_none));
        Ok(())
    }

    #[test]
    fn arrow_selection_zoom_and_clip_replacement() {
        let ctx = egui::Context::default();
        let mut app = scene(&ctx);
        key(&ctx, &mut app, Key::ArrowRight, egui::Modifiers::NONE);
        key(&ctx, &mut app, Key::ArrowRight, egui::Modifiers::SHIFT);
        assert_eq!(app.track.selected, Some(1..3));
        click(&ctx, &mut app, 213., 565.);
        assert_eq!(app.timeline[1], Some(Pose::Open));
        key(&ctx, &mut app, Key::ArrowLeft, egui::Modifiers::NONE);
        assert_eq!(app.current_frame(), 0);
        app.track.zoom(24, 0.5, 0.5);
        assert_eq!((app.track.start, app.track.span), (6., 12.));
        click(&ctx, &mut app, 407., 635.);
        assert_eq!(app.current_frame(), 12);
        let complete = |app: &mut Studio, done| {
            let (tx, rx) = mpsc::channel();
            app.job = Some(rx);
            assert!(tx.send(Ok(done)).is_ok());
            app.tick(&ctx);
        };
        complete(&mut app, Done::Filtered(Clip::test_clip()));
        assert_eq!(app.timeline[2], Some(Pose::Open));
        complete(&mut app, Done::Loaded(Clip::test_clip()));
        assert!(!app.edits.has_mouth_edits());
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline[1], Some(Pose::Open));
    }
}
