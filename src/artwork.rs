//! The mini consumes the same bytes as the desktop WebView. Decode off the UI
//! thread and pass only a bounded, square BGRA thumbnail back to the window.
use image::{ImageReader, Limits};
use std::{
    collections::VecDeque,
    io::Cursor,
    ptr::null_mut,
    sync::{Arc, Mutex},
};
use windows_sys::Win32::Graphics::GdiPlus as gp;

const SIDE: i32 = 96;
const BYTES: usize = (SIDE * SIDE * 4) as usize;
const FALLBACK: &[u8; BYTES] = include_bytes!("../dist/cover-fallback.bgra");
const EXPAND: &[u8; BYTES] = include_bytes!("../dist/expand.bgra");

#[derive(Clone)]
pub struct Picture {
    pub url: String,
    pub mime: &'static str,
    pub data: Arc<[u8]>,
}
impl Picture {
    pub fn new(data: Vec<u8>) -> Option<Self> {
        let mime = if data.starts_with(&[255, 216, 255]) {
            "image/jpeg"
        } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            return None;
        };
        Some(Self {
            url: format!("/cover/{}", uuid::Uuid::new_v4()),
            mime,
            data: data.into(),
        })
    }
}
// Only in-memory, already authorized bytes are addressable by the UI. An
// opaque URL never maps to a file path, remote cover ID or login session.
#[derive(Default)]
pub struct Pictures {
    pub current: Option<Picture>,
    entries: VecDeque<(String, Picture)>,
    bytes: usize,
}
pub type SharedPictures = Arc<Mutex<Pictures>>;
impl Pictures {
    pub fn insert(&mut self, id: String, pic: Picture) {
        self.bytes += pic.data.len();
        self.entries.push_back((id, pic));
        while self.entries.len() > 128 || self.bytes > 24 * crate::model::MIB as usize {
            self.bytes -= self.entries.pop_front().unwrap().1.data.len();
        }
    }
    pub fn get(&mut self, id: &str) -> Option<Picture> {
        let index = self.entries.iter().position(|(key, _)| key == id)?;
        let entry = self.entries.remove(index)?;
        let pic = entry.1.clone();
        self.entries.push_back(entry);
        Some(pic)
    }
    pub fn by_url(&self, path: &str) -> Option<Picture> {
        self.current
            .iter()
            .chain(self.entries.iter().map(|(_, pic)| pic))
            .find(|pic| pic.url == path)
            .cloned()
    }
    pub fn clear_list(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

pub struct Cover(Vec<u8>);
impl Cover {
    pub fn decode(data: &[u8]) -> Option<Self> {
        let mut reader = ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .ok()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let img = reader.decode().ok()?;
        let (w, h) = (img.width(), img.height());
        let size = w.min(h);
        if size == 0 {
            return None;
        }
        let square = if w == h {
            img
        } else {
            img.crop_imm((w - size) / 2, (h - size) / 2, size, size)
        };
        let mut pixels = square
            .thumbnail_exact(SIDE as u32, SIDE as u32)
            .into_rgba8()
            .into_raw();
        if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            return None;
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Some(Self(pixels))
    }
}

unsafe fn bitmap(g: *mut gp::GpGraphics, pixels: &[u8], x: i32, y: i32, size: i32) -> bool {
    let mut bmp = null_mut();
    // PixelFormat32bppARGB. The backing bytes outlive the temporary GDI+ bitmap.
    if gp::GdipCreateBitmapFromScan0(SIDE, SIDE, SIDE * 4, 0x26200A, pixels.as_ptr(), &mut bmp) != 0
    {
        return false;
    }
    let drawn = gp::GdipDrawImageRectI(g, bmp.cast(), x, y, size, size) == 0;
    gp::GdipDisposeImage(bmp.cast());
    drawn
}

pub unsafe fn draw(
    pixels: &mut [u8],
    width: i32,
    cover: Option<&Cover>,
    x: i32,
    y: i32,
    size: i32,
    hover: f32,
) {
    // Draw directly into the layered window's premultiplied BGRA pixels.
    let stride = width * 4;
    let height = (pixels.len() / stride as usize) as i32;
    if size <= 0 || x < 0 || y < 0 || x + size > width || y + size > height {
        return;
    }
    let mut target = null_mut();
    if gp::GdipCreateBitmapFromScan0(
        width,
        height,
        stride,
        0xE200B,
        pixels.as_mut_ptr(),
        &mut target,
    ) != 0
    {
        return;
    }
    let mut g = null_mut();
    if gp::GdipGetImageGraphicsContext(target.cast(), &mut g) == 0 {
        gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBicubic);
        gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetModeHalf);
        if !cover.is_some_and(|c| bitmap(g, &c.0, x, y, size)) {
            bitmap(g, FALLBACK, x, y, size);
        }
        if hover > 0.0 {
            let mut brush = null_mut();
            let tint = ((hover * 158.0) as u32) << 24 | 0x00141320;
            if gp::GdipCreateSolidFill(tint, &mut brush) == 0 {
                gp::GdipFillRectangleI(g, brush.cast(), x, y, size, size);
                gp::GdipDeleteBrush(brush.cast());
            }
            let icon = (size as f32 * 0.65 * hover).round() as i32;
            if icon > 0 {
                let offset = (size - icon) / 2;
                bitmap(g, EXPAND, x + offset, y + offset, icon);
            }
        }
        gp::GdipDeleteGraphics(g);
    }
    gp::GdipDisposeImage(target.cast());

    // Keep the 5 px radius of a 32 px cover at every scale. Mask the finished
    // artwork and hover overlay together, including all premultiplied channels.
    let radius = size as f32 * 5.0 / 32.0;
    for dy in 0..radius.ceil() as i32 {
        for dx in 0..radius.ceil() as i32 {
            let distance = (radius - dx as f32 - 0.5).hypot(radius - dy as f32 - 0.5);
            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            if coverage == 1.0 {
                continue;
            }
            for row in [y + dy, y + size - 1 - dy] {
                for col in [x + dx, x + size - 1 - dx] {
                    let start = ((row * width + col) * 4) as usize;
                    for channel in &mut pixels[start..start + 4] {
                        *channel = (*channel as f32 * coverage).round() as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

    #[test]
    fn jpeg_png_and_webp_produce_native_pixels() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(164, 116, Rgb([25, 120, 230])));
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let mut bytes = Cursor::new(Vec::new());
            img.write_to(&mut bytes, format).unwrap();
            let cover = Cover::decode(bytes.get_ref()).unwrap();
            assert_eq!(cover.0.len(), BYTES);
            assert!(cover.0[0] > 210 && cover.0[2] < 40 && cover.0[3] == 255);
        }
        if let Some(file) = std::env::var_os("RMUSIC_TEST_COVER") {
            let bytes = std::fs::read(file).unwrap();
            assert!(
                Cover::decode(&bytes).is_some(),
                "sample cover failed to decode"
            );
        }
    }

    #[test]
    fn cover_cache_evicts_cold_entries_and_keeps_the_now_playing_picture() {
        let image = || Picture::new(include_bytes!("../assets/rmusic.png").to_vec()).unwrap();
        let mut cache = Pictures::default();
        let current = image();
        cache.current = Some(current.clone());
        for i in 0..128 {
            cache.insert(i.to_string(), image());
        }
        let first = cache.get("0").unwrap();
        cache.insert("128".into(), image());
        assert!(cache.get("1").is_none());
        assert_eq!(cache.by_url(&first.url).unwrap().mime, "image/png");
        assert!(cache.by_url("/cover/../../settings.json").is_none());
        cache.clear_list();
        assert!(cache.by_url(&first.url).is_none());
        assert!(cache.by_url(&current.url).is_some());
    }
    #[test]
    fn bad_or_empty_covers_use_fallback() {
        assert!(Cover::decode(&[]).is_none());
        assert!(Cover::decode(b"RIFFxxxxWEBPVP8 ").is_none());
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(32, 32)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        assert!(Cover::decode(bytes.get_ref()).is_none());
    }
}
