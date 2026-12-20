use super::*;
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
    start: f64,
    span: f64,
    selected: Option<Range<usize>>,
    anchor: Option<usize>,
    drag: Option<Drag>,
    icons: std::collections::HashMap<(Pose, Style, bool), egui::TextureHandle>,
}
enum Tool {
    Pose(Pose),
    Hide,
    Delete,
    Auto,
}
enum Drag {
    Select(usize),
    Edge {
        boundary: usize,
        left: Edit,
        right: Edit,
        base: Edits,
    },
}
impl Track {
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
fn draw_icon(p: &egui::Painter, id: egui::TextureId, r: Rect) {
    let w = r.width().min(r.height() * 1.76);
    p.image(
        id,
        Rect::from_center_size(r.center(), vec2(w, w / 1.76)),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        C::WHITE,
    );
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
    fn samples(&self) -> usize {
        self.clip.as_ref().map_or(0, |c| c.stereo.len() / 2)
    }
    fn manual(&self, i: usize) -> bool {
        self.edits
            .at(i, self.settings.fps, self.samples())
            .is_some()
    }
    fn segment(&self, frame: usize) -> Range<usize> {
        let pose = self.timeline[frame];
        let same = |i: usize| self.timeline[i] == pose;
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
    fn edge_value(&self, frame: usize) -> Edit {
        // Preserve the difference between a gap and an explicitly hidden or closed pose.
        self.edits
            .at(frame, self.settings.fps, self.samples())
            .unwrap_or_else(|| match self.timeline[frame] {
                None | Some(Pose::Rest) => Edit::Gap,
                pose => Edit::Fixed(pose),
            })
    }
    fn edit_frames(&mut self, range: Range<usize>, pose: Option<Edit>) {
        self.stop();
        let samples = self.samples();
        self.edits.set(range, self.settings.fps, samples, pose);
        self.refresh_timeline(self.settings, true);
    }
    fn lane_input(&mut self, ui: &mut Ui, lane: Rect, scale: f32) {
        let n = self.timeline.len();
        let start = self.track.start as f32;
        let offset = |x: f32| start + (x - lane.left()) / scale;
        let frame = |x: f32| (offset(x).floor() as usize).min(n - 1);
        let edge = |x: f32| {
            let t = offset(x);
            let k = t.round() as usize;
            (k > 0 && k < n && (t - k as f32).abs() * scale <= 4.0_f32.min(scale * 0.32))
                .then_some(k)
        };
        let response = ui.interact(lane, ui.id().with("pose-lane"), Sense::click_and_drag());
        let boundary = |x: f32| edge(x).filter(|&k| self.timeline[k - 1] != self.timeline[k]);
        if response
            .hover_pos()
            .and_then(|pos| boundary(pos.x))
            .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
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
                        left: self.edge_value(k - 1),
                        right: self.edge_value(k),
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
                        self.edit_frames(
                            k.min(target)..k.max(target),
                            Some(if target > k { *left } else { *right }),
                        );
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
            let pose = self.timeline[i];
            let mut j = i + 1;
            while j < end && self.timeline[j] == pose {
                j += 1;
            }
            let r = rect(x(i), lane.top(), (x(j) - x(i) - 1.).max(0.6), lane.height());
            p.rect_filled(r, 4, if pose.is_some() { TILE } else { BUTTON });
            if r.width() > 10. {
                if let Some(pose) = pose {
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
            if !self.edits.is_empty() {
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

    fn palette(&mut self, ui: &mut Ui, area: Rect, active: bool) {
        let n = self.timeline.len();
        let current = self.current_frame();
        let mut range = self.track.selected.clone().unwrap_or(current..current + 1);
        let style = self.settings.style;
        let width = area.width() / POSES.len() as f32;
        let mut command = None;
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
        let y = area.bottom() + 5.;
        let x = area.left();
        if button(ui, rect(x, y, 78., 28.), "Close lips", false, active) {
            command = Some(Tool::Pose(Pose::Closed));
        }
        if button(ui, rect(x + 83., y, 75., 28.), "Hide", false, active) {
            command = Some(Tool::Hide);
        }
        if button(
            ui,
            rect(x + 163., y, 64., 28.),
            "Revert",
            false,
            active && !self.edits.is_empty(),
        ) {
            command = Some(Tool::Auto);
        }
        if button(
            ui,
            rect(x + 232., y, 90., 28.),
            "Revert all",
            false,
            active && !self.edits.is_empty(),
        ) {
            self.track.clear_selection();
            self.edit_frames(0..n, None);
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
            self.edit_frames(
                range.clone(),
                match value {
                    Tool::Pose(p) => Some(Edit::Fixed(Some(p))),
                    Tool::Hide => Some(Edit::Fixed(None)),
                    Tool::Delete => Some(Edit::Gap),
                    Tool::Auto => None,
                },
            );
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
                && matches!(self.track.drag, Some(Drag::Edge { .. }))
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
                let scroll = ui.input(|i| i.smooth_scroll_delta);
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
            self.palette(ui, rect(44., lane.bottom() + 6., wave.width(), 44.), active);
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
        if button(
            ui,
            rect(276., y + 72., 88., 34.),
            "Visemes",
            open,
            active && n > 0,
        ) {
            self.track.open = !open;
            self.track.reset();
            if !open {
                self.track.span = total.min((wave.width() / 15.).floor() as f64);
                self.track.reveal(self.current_frame(), n);
                self.status = "Drag an edge to overwrite blocks. Delete clears the selection or current block.".into();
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
        assert!(app.edits.is_empty());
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
        assert!(app.edits.is_empty());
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
        assert!(fresh.edits.is_empty());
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
        assert!(app.edits.is_empty());
        key(&ctx, &mut app, Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.timeline[1], Some(Pose::Open));
    }
}
