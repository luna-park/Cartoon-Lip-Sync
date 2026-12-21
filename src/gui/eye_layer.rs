use super::{BUTTON, MINT, Studio, button, rect};
use crate::eyes::{Expression, EyePose, HEIGHT, WIDTH};
use eframe::egui::{self, Color32, Rect, Ui, vec2};

fn texture(
    ui: &Ui,
    expression: Expression,
    spacing: u8,
    w: u32,
    h: u32,
    scale: f32,
) -> egui::TextureHandle {
    let mut image = tiny_skia::Pixmap::new(w, h).unwrap();
    let t = tiny_skia::Transform::from_row(scale, 0., 0., scale, w as f32 / 2., h as f32 / 2.);
    expression.draw(&mut image, t, spacing);
    let pixels = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], image.data());
    ui.ctx().load_texture(
        format!("eyes-{expression:?}"),
        pixels,
        egui::TextureOptions::LINEAR,
    )
}

impl Studio {
    pub(super) fn eye_icon(&mut self, ui: &Ui, expr: Expression) -> egui::TextureId {
        self.eye_thumbnails
            .entry(expr)
            .or_insert_with(|| {
                texture(
                    ui,
                    expr,
                    crate::eyes::DEFAULT_SPACING,
                    90,
                    35,
                    90. / WIDTH as f32,
                )
            })
            .id()
    }
    pub(super) fn eye_override(&self, frame: usize) -> Option<EyePose> {
        self.edits.eye_at(frame, self.settings.fps, self.samples())
    }
    pub(super) fn current_eyes(&self) -> Option<EyePose> {
        let base = self.settings.eyes.filter(|eyes| eyes.visible)?;
        Some(
            self.eye_override(self.current_frame())
                .unwrap_or_else(|| base.into()),
        )
    }
    pub(super) fn store_eye_transform(&mut self, pose: EyePose) {
        if let Some(index) =
            self.edits
                .eye_index(self.current_frame(), self.settings.fps, self.samples())
        {
            self.edits.update_eye(index, pose);
        } else if let Some(base) = &mut self.settings.eyes {
            base.placement = pose.placement;
            base.spacing = pose.spacing;
        }
    }
    pub(super) fn paint_eyes(&mut self, ui: &Ui, frame: Rect, eyes: EyePose) {
        // Keep only the current pair while dragging the spacing field. Placement
        // changes rotate and scale the same mesh without regenerating the texture.
        let width = (crate::eyes::half_distance(eyes.spacing).ceil() as u32 + 64) * 2;
        let id = match &self.eye_preview {
            Some((expr, spacing, tex)) if (*expr, *spacing) == (eyes.expression, eyes.spacing) => {
                tex.id()
            }
            _ => {
                let tex = texture(ui, eyes.expression, eyes.spacing, width * 4, HEIGHT * 4, 4.);
                let id = tex.id();
                self.eye_preview = Some((eyes.expression, eyes.spacing, tex));
                id
            }
        };
        let t = eyes.placement.transform(frame.width(), frame.height());
        let center = frame.min + vec2(t.tx, t.ty);
        let mut mesh = egui::Mesh::with_texture(id);
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, vec2(width as f32, HEIGHT as f32) * t.get_scale().0),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        mesh.rotate(
            egui::emath::Rot2::from_angle(eyes.placement.angle.to_radians()),
            center,
        );
        ui.painter()
            .with_clip_rect(frame)
            .add(egui::Shape::mesh(mesh));
    }
    pub(super) fn eye_controls(&mut self, ui: &mut Ui, end: f32, y: f32) {
        let Some(eyes) = self.settings.eyes else {
            return;
        };
        let menu = ui.place(
            rect(end - 274., y, 130., 28.),
            egui::Button::new(format!("{:?}  ⏷", eyes.expression))
                .fill(BUTTON)
                .corner_radius(8),
        );
        let menu = menu.on_hover_text("Base expression for frames without an eye block");
        egui::Popup::menu(&menu).show(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 5.);
            for row in Expression::ALL.chunks(4) {
                ui.horizontal(|ui| {
                    for &expr in row {
                        let id = self.eye_icon(ui, expr);
                        let selected = eyes.expression == expr;
                        let image = egui::Image::new((id, vec2(90., 35.)));
                        let thumb = egui::Button::image(image)
                            .fill(if selected {
                                MINT
                            } else {
                                Color32::from_rgb(212, 204, 251)
                            })
                            .corner_radius(7);
                        let resp = ui
                            .add_sized([100., 46.], thumb)
                            .on_hover_text(format!("{expr:?}"));
                        if resp.clicked() {
                            self.settings.eyes.as_mut().unwrap().expression = expr;
                            ui.close();
                        }
                    }
                });
            }
        });
        if button(ui, rect(end - 138., y, 96., 28.), "Hide eyes", false, true) {
            self.settings.eyes.as_mut().unwrap().visible = false;
            self.select_layer(super::Layer::Mouth);
        }
        if ui
            .place(
                rect(end - 36., y, 36., 28.),
                egui::Button::new("×").fill(BUTTON).corner_radius(8),
            )
            .on_hover_text("Remove eyes and their timeline from the project")
            .clicked()
        {
            self.settings.eyes = None;
            self.edits.clear_eyes();
            self.track.close_eyes();
            self.select_layer(super::Layer::Mouth);
        }
    }
}
