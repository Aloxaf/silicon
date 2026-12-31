use super::FontCollection;
use cosmic_text::{CacheKey, Color, LayoutLine, SwashContent, SwashImage};
use image::{Rgba, RgbaImage};
use swash::scale::Source;

impl FontCollection {
    fn raster(&mut self, key: CacheKey, _color: Color) -> Option<&SwashImage> {
        #[cfg(feature = "colrv1")]
        if let Some(image) = self.colr.get(&mut self.system, key, _color) {
            return Some(image);
        }
        self.cache.get_image(&mut self.system, key).as_ref()
    }

    pub(crate) fn draw(&mut self, image: &mut RgbaImage, x: u32, baseline: u32, line: &LayoutLine) {
        for glyph in &line.glyphs {
            let color = glyph.color_opt.unwrap_or(Color::rgb(255, 255, 255));
            let physical = glyph.physical((x as f32, baseline as f32), 1.0);
            if let Some(raster) = self.raster(physical.cache_key, color) {
                paint(image, physical.x, physical.y, raster, color);
            }
            if glyph.metadata != 0 {
                let y = baseline + (glyph.font_size / 12.0).round() as u32;
                for col in glyph.x.round() as u32..(glyph.x + glyph.w).round() as u32 {
                    if let Some(dst) = image.get_pixel_mut_checked(x + col, y) {
                        blend(dst, color.as_rgba(), 255);
                    }
                }
            }
        }
    }
}

fn paint(image: &mut RgbaImage, x: i32, y: i32, raster: &SwashImage, color: Color) {
    let bounds = raster.placement;
    let channels = match raster.content {
        SwashContent::Mask => 1,
        SwashContent::Color => 4,
        SwashContent::SubpixelMask => return,
    };
    if bounds.width == 0 {
        return;
    }
    let rows = raster.data.chunks_exact(bounds.width as usize * channels);
    for (dy, row) in rows.enumerate() {
        for (dx, pixel) in row.chunks_exact(channels).enumerate() {
            let mut rgba = match *pixel {
                [coverage] => [color.r(), color.g(), color.b(), coverage],
                [r, g, b, a] => [r, g, b, a],
                _ => unreachable!(),
            };
            if rgba[3] == 0 {
                continue;
            }
            // Swash composites COLRv0 layers in premultiplied RGBA. Its PNG
            // bitmaps and the Vello output already use straight channels.
            if matches!(raster.source, Source::ColorOutline(_)) {
                let a = u16::from(rgba[3]);
                for c in &mut rgba[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
            let col = x + bounds.left + dx as i32;
            let row = y - bounds.top + dy as i32;
            if let Some(dst) = image.get_pixel_mut_checked(col as u32, row as u32) {
                blend(dst, rgba, color.a());
            }
        }
    }
}

// Straight-alpha source-over. Keep coverage and foreground opacity at full
// precision until the final division, including on a transparent background.
fn blend(dst: &mut Rgba<u8>, src: [u8; 4], opacity: u8) {
    let alpha = u32::from(src[3]) * u32::from(opacity);
    if alpha == 0 {
        return;
    }
    let fg = alpha * 255;
    let bg = u32::from(dst[3]) * (255 * 255 - alpha);
    let total = fg + bg;
    for i in 0..3 {
        dst[i] = ((u32::from(src[i]) * fg + u32::from(dst[i]) * bg + total / 2) / total) as u8;
    }
    dst[3] = ((total + 255 * 255 / 2) / (255 * 255)) as u8;
}
