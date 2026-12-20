use super::{Done, MUTED, PANEL, Studio, button, handles, label, rect};
use crate::{
    picture::{Fit, Picture},
    placement::Placement,
};
use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Ui, Vec2, vec2};
use std::path::PathBuf;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(super) enum Layer {
    #[default]
    Mouth,
    Eyes,
    Background,
}

pub(super) struct Photo {
    pub picture: Picture,
    pub visible: bool,
    texture: TextureHandle,
}

impl Photo {
    fn new(ctx: &egui::Context, picture: Picture) -> Self {
        let pixels = &picture.pixels;
        let image = egui::ColorImage::from_rgba_premultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.data(),
        );
        let texture = ctx.load_texture("background", image, egui::TextureOptions::LINEAR);
        Self {
            picture,
            visible: true,
            texture,
        }
    }
    pub fn fitted_size(&self, frame: Rect) -> Vec2 {
        let (w, h) = self.picture.dimensions();
        vec2(w, h) * self.picture.fit_scale(frame.width(), frame.height())
    }
    pub fn paint(&self, ui: &Ui, frame: Rect) {
        let t = self.picture.transform(frame.width(), frame.height());
        let center = frame.min + vec2(t.tx, t.ty);
        let mut mesh = egui::Mesh::with_texture(self.texture.id());
        let size = self.fitted_size(frame) * (self.picture.placement.scale / 100.);
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, size),
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        mesh.rotate(
            egui::emath::Rot2::from_angle(self.picture.placement.angle.to_radians()),
            center,
        );
        ui.painter()
            .with_clip_rect(frame)
            .add(egui::Shape::mesh(mesh));
    }
}

// egui-winit consumes Ctrl+V key-down for text paste. A bitmap-only clipboard
// produces no Paste(String), but the V key-up remains available.
fn paste_requested(ctx: &egui::Context) -> bool {
    !ctx.text_edit_focused()
        && ctx.input(|i| {
            i.events.iter().any(|event| match event {
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed: false,
                    modifiers,
                    ..
                } => modifiers.command || modifiers.ctrl,
                _ => false,
            })
        })
}

impl Studio {
    pub(super) fn visible_photo(&self) -> Option<&Photo> {
        self.photo.as_ref().filter(|photo| photo.visible)
    }
    pub(super) fn set_picture(&mut self, ctx: &egui::Context, picture: Picture) {
        let (w, h) = picture.dimensions();
        self.photo = Some(Photo::new(ctx, picture));
        self.select_layer(Layer::Background);
        self.status =
            format!("Image size: {w} × {h}. Select a layer above the preview to move it.");
        self.error = false;
    }
    pub(super) fn select_layer(&mut self, layer: Layer) {
        self.editor = handles::Editor::default();
        self.layer = layer;
        if layer == Layer::Eyes {
            self.settings
                .eyes
                .get_or_insert_with(Default::default)
                .visible = true;
        }
        if layer == Layer::Background
            && let Some(photo) = self.photo.as_mut()
        {
            photo.visible = true;
        }
    }
    pub(super) fn load_picture(&mut self, path: Option<PathBuf>) {
        self.start("Loading image…", move || {
            let photo = match path {
                Some(p) => Picture::open(&p)?,
                None => Picture::paste()?,
            };
            Ok(Done::Picture(photo))
        });
    }
    pub(super) fn picture_buttons(&mut self, ui: &mut Ui, x: f32) {
        let ready = self.job.is_none();
        if self.settings.format == super::Format::Dat {
            label(ui, x, 611., 14., MUTED, "Text");
        } else if self.settings.format.alpha() {
            label(ui, x, 611., 14., MUTED, "Alpha");
        } else {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(rect(x, 598., 50., 26.)),
                |ui| {
                    ui.spacing_mut().interact_size = vec2(48., 26.);
                    ui.color_edit_button_srgb(&mut self.settings.color)
                        .on_hover_text("Background color behind the image");
                },
            );
        }
        if button(
            ui,
            rect(x + 54., 595., 97., 32.),
            if self.photo.is_some() {
                "Replace"
            } else {
                "+ Image"
            },
            false,
            ready,
        ) && let Some(path) = rfd::FileDialog::new()
            .set_title("Open image")
            .add_filter("Image", &["png", "jpg", "jpeg"])
            .pick_file()
        {
            self.load_picture(Some(path));
        }
        let paste = button(ui, rect(x + 157., 595., 99., 32.), "Paste", false, ready);
        if ui.is_enabled() && self.job.is_none() && (paste || paste_requested(ui.ctx())) {
            self.load_picture(None);
        }
    }
    pub(super) fn active_placement(&mut self) -> &mut Placement {
        if self.layer == Layer::Eyes
            && let Some(eyes) = &mut self.settings.eyes
        {
            return &mut eyes.placement;
        }
        if self.layer == Layer::Background
            && let Some(photo) = &mut self.photo
        {
            &mut photo.picture.placement
        } else {
            &mut self.settings.placement
        }
    }
    pub(super) fn layer_bar(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 9, PANEL);
        let y = r.min.y + 5.;
        let x = r.left() + 8.;
        let end = r.right() - 8.;
        label(ui, x, y + 14., 14., MUTED, "Layer");
        if button(
            ui,
            rect(x + 44., y, 61., 28.),
            "Mouth",
            self.layer == Layer::Mouth,
            true,
        ) {
            self.select_layer(Layer::Mouth);
        }
        if button(
            ui,
            rect(x + 111., y, 61., 28.),
            "Image",
            self.layer == Layer::Background,
            self.photo.is_some(),
        ) {
            self.select_layer(Layer::Background);
        }
        let (caption, width) = match self.settings.eyes {
            None => ("+ Eyes", 62.),
            Some(e) if !e.visible => ("Show eyes", 87.),
            Some(_) => ("Eyes", 62.),
        };
        if button(
            ui,
            rect(x + 178., y, width, 28.),
            caption,
            self.layer == Layer::Eyes,
            true,
        ) {
            self.select_layer(Layer::Eyes);
        }
        if self.layer == Layer::Eyes {
            self.eye_controls(ui, end, y);
            return;
        }
        let Some(photo) = &mut self.photo else { return };
        let editing = self.layer == Layer::Background;
        let span = (end - x - 270. - 144.).min(189.);
        let width = (span - 6.) / 2.;
        for (name, fit, offset) in [
            ("Fit", Fit::Contain, 144. + span),
            ("Fill", Fit::Cover, 144. + width),
        ] {
            if button(
                ui,
                rect(end - offset, y, width, 28.),
                name,
                editing && photo.picture.fit == fit,
                editing,
            ) {
                photo.picture.fit = fit;
                photo.picture.placement = Placement::default();
            }
        }
        if button(
            ui,
            rect(end - 138., y, 96., 28.),
            if photo.visible {
                "Hide image"
            } else {
                "Show image"
            },
            false,
            true,
        ) {
            photo.visible = !photo.visible;
            self.layer = Layer::Mouth;
            self.editor = Default::default();
        }
        let remove = rect(end - 36., y, 36., 28.);
        if ui
            .place(
                remove,
                egui::Button::new("×")
                    .min_size(remove.size())
                    .corner_radius(8)
                    .fill(super::BUTTON),
            )
            .on_hover_text("Remove the image from the project")
            .clicked()
        {
            self.photo = None;
            self.select_layer(Layer::Mouth);
            self.status = "Image removed".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::qa::drag;
    use egui::{Context, Event, RawInput, pos2};
    #[test]
    fn background_and_mouth_move_independently() {
        let ctx = Context::default();
        let mut app = Studio::default();
        let pic = Picture::from_rgba(image::RgbaImage::new(60, 60)).unwrap();
        app.set_picture(&ctx, pic.clone());
        assert!(app.layer == Layer::Background);
        let center = pos2(407., 369.);
        drag(&ctx, &mut app, center, pos2(475., 369.));
        let bg = app.photo.as_ref().unwrap().picture.placement;
        assert!(bg.x > 59. && bg.x < 61.);
        assert_eq!(app.settings.placement, Placement::default());
        let click = |app: &mut Studio, x: f32| drag(&ctx, app, pos2(x, 99.), pos2(x, 99.));
        click(&mut app, 100.);
        drag(&ctx, &mut app, center, pos2(407., 440.));
        let mouth = app.settings.placement;
        assert!(mouth.y > 65.);
        assert_eq!(app.photo.as_ref().unwrap().picture.placement, bg);
        click(&mut app, 160.);
        click(&mut app, 580.);
        assert!(app.photo.as_ref().unwrap().picture.fit == Fit::Cover);
        assert_eq!(*app.active_placement(), Placement::default());
        assert_eq!(mouth, app.settings.placement);
        click(&mut app, 700.);
        assert!(app.visible_photo().is_none() && app.layer == Layer::Mouth);
        click(&mut app, 700.);
        assert!(app.visible_photo().is_some());
        let (tx, rx) = std::sync::mpsc::channel();
        app.job = Some(rx);
        tx.send(Err(anyhow::anyhow!("Clipboard is empty"))).unwrap();
        app.tick(&ctx);
        assert!(app.error && app.visible_photo().unwrap().picture.fit == Fit::Cover);
        app.set_picture(&ctx, pic);
        assert_eq!(mouth, app.settings.placement);
        click(&mut app, 760.);
        assert!(app.photo.is_none() && app.layer == Layer::Mouth);
        assert_eq!(mouth, app.settings.placement);
    }
    #[test]
    fn background_paste_shortcut() {
        let ctx = Context::default();
        for ctrl in [false, true] {
            let event = Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl,
                    ..Default::default()
                },
            };
            let mut out = ctx.run_ui(
                RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ui| assert_eq!(paste_requested(ui.ctx()), ctrl),
            );
            out.textures_delta.clear();
        }
    }
}
