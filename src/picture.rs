use crate::placement::Placement;
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::{path::Path, sync::Arc};
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Contain,
    Cover,
}

#[derive(Clone)]
pub struct Picture {
    pub pixels: Arc<Pixmap>,
    pub placement: Placement,
    pub fit: Fit,
}
impl Picture {
    pub fn open(path: &Path) -> Result<Self> {
        let reader = ImageReader::open(path)?.with_guessed_format()?;
        ensure!(
            matches!(
                reader.format(),
                Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
            ),
            "Choose a PNG or JPEG image"
        );
        let mut decoder = reader.into_decoder()?;
        let (w, h) = decoder.dimensions();
        Self::check_size(w, h)?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Self::from_rgba(image.into_rgba8())
    }
    pub fn paste() -> Result<Self> {
        let mut clip = arboard::Clipboard::new().context("Could not access the clipboard")?;
        if let Ok(data) = clip.get_image() {
            return Self::from_clipboard(data);
        }
        let files = clip
            .get()
            .file_list()
            .context("Copy an image or a PNG or JPEG file to the clipboard")?;
        let path = files.first().context("The clipboard contains no image")?;
        Self::open(path)
    }
    fn from_clipboard(data: arboard::ImageData<'_>) -> Result<Self> {
        let w = data.width.try_into()?;
        let h = data.height.try_into()?;
        Self::check_size(w, h)?;
        Self::from_rgba(
            RgbaImage::from_raw(w, h, data.bytes.into_owned())
                .context("Invalid image dimensions")?,
        )
    }
    fn check_size(w: u32, h: u32) -> Result<()> {
        ensure!(
            w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 50_000_000,
            "Choose an image of up to 50 megapixels"
        );
        Ok(())
    }
    pub fn from_rgba(mut image: RgbaImage) -> Result<Self> {
        Self::check_size(image.width(), image.height())?;
        // Premultiply before filtering so transparent pixels do not bleed into edges.
        for p in image.as_mut().as_chunks_mut::<4>().0 {
            let a = p[3] as u16;
            if a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u16 * a + 127) / 255) as u8;
                }
            }
        }
        if image.width().max(image.height()) > 4096 {
            image = image::DynamicImage::ImageRgba8(image)
                .resize(4096, 4096, image::imageops::FilterType::Triangle)
                .into_rgba8();
        }
        let size = IntSize::from_wh(image.width(), image.height()).context("The image is empty")?;
        let pixels = Pixmap::from_vec(image.into_raw(), size).context("The image is damaged")?;
        Ok(Self {
            pixels: Arc::new(pixels),
            placement: Placement::default(),
            fit: Fit::Contain,
        })
    }
    pub fn dimensions(&self) -> (f32, f32) {
        (self.pixels.width() as f32, self.pixels.height() as f32)
    }
    pub fn fit_scale(&self, w: f32, h: f32) -> f32 {
        let (iw, ih) = self.dimensions();
        match self.fit {
            Fit::Contain => (w / iw).min(h / ih),
            Fit::Cover => (w / iw).max(h / ih),
        }
    }
    pub fn transform(&self, w: f32, h: f32) -> Transform {
        self.placement.transform_at(w, h, self.fit_scale(w, h))
    }
    pub fn render(&self, w: u32, h: u32, color: Option<[u8; 3]>) -> Pixmap {
        let mut base = crate::art::canvas(w, h, color);
        let (iw, ih) = self.dimensions();
        let t = self
            .transform(w as f32, h as f32)
            .pre_translate(-iw * 0.5, -ih * 0.5);
        base.draw_pixmap(
            0,
            0,
            self.pixels.as_ref().as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..Default::default()
            },
            t,
            None,
        );
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn background_clipboard_pixels_and_alpha() {
        let image = Picture::from_clipboard(arboard::ImageData {
            width: 1,
            height: 1,
            bytes: vec![255, 0, 0, 128].into(),
        })
        .unwrap();
        let a = image.render(4, 4, None);
        assert_eq!(&a.data()[..4], &[128, 0, 0, 128]);
        let b = image.render(4, 4, Some([0, 255, 0]));
        assert_eq!(&b.data()[..4], &[128, 127, 0, 255]);
        assert!(
            Picture::from_clipboard(arboard::ImageData {
                width: 4,
                height: 3,
                bytes: vec![1, 2, 3].into()
            })
            .is_err()
        );
    }
    #[test]
    fn background_fits_without_stretching_and_rotates() {
        let mut picture =
            Picture::from_rgba(RgbaImage::from_pixel(100, 50, Rgba([40, 90, 170, 255]))).unwrap();
        let count = |p: &Pixmap| p.pixels().iter().filter(|v| v.alpha() > 127).count();
        let pic = picture.render(80, 80, None);
        assert_eq!(count(&pic), 80 * 40);
        assert_eq!(pic.pixel(40, 0).unwrap().alpha(), 0);
        picture.placement.angle = 90.;
        let rotated = picture.render(80, 80, None);
        assert_eq!(count(&rotated), 80 * 40);
        assert_eq!(rotated.pixel(40, 10).unwrap().alpha(), 255);
        picture.placement = Placement {
            x: 25.,
            scale: 50.,
            ..Default::default()
        };
        let moved = picture.render(80, 80, None);
        assert_eq!(count(&moved), 40 * 20);
        assert_eq!(moved.pixel(10, 40).unwrap().alpha(), 255);
        assert_eq!(moved.pixel(60, 40).unwrap().alpha(), 0);
        picture.placement = Placement::default();
        picture.fit = Fit::Cover;
        assert_eq!(count(&picture.render(80, 80, None)), 80 * 80);
    }
    #[test]
    fn background_accepts_png_jpeg_and_rejects_bad_data() {
        let dir = std::env::temp_dir().join(format!("липсинк-фон-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for ext in ["jpg", "png"] {
            let path = dir.join(format!("кот 1.{ext}"));
            image::RgbImage::new(72, 41).save(&path).unwrap();
            assert_eq!(Picture::open(&path).unwrap().dimensions(), (72., 41.));
            std::fs::write(&path, b"invalid").unwrap();
            assert!(Picture::open(&path).is_err());
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
