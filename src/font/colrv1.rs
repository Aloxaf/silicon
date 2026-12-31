//! Supplement Swash for COLRv1 glyphs only, using the original layout and font instance.
use cosmic_text::{
    fontdb,
    skrifa::{
        color::ColorGlyphFormat,
        instance::Size,
        raw::{FontRef, TableProvider},
        GlyphId, MetadataProvider, Tag,
    },
    CacheKey, Color, FontSystem, PenikoFont, Placement, SwashContent, SwashImage,
};
use image::{imageops, RgbaImage};
use std::collections::HashMap;
use vello_cpu::{peniko, Glyph, Pixmap, RenderContext, Resources};

#[derive(Default)]
pub(super) struct Cache {
    resources: Resources,
    fonts: HashMap<fontdb::ID, Option<PenikoFont>>,
    images: HashMap<(CacheKey, [u8; 3]), Option<SwashImage>>,
}

impl Cache {
    pub(super) fn get(
        &mut self,
        system: &mut FontSystem,
        key: CacheKey,
        color: Color,
    ) -> Option<&SwashImage> {
        let font = self
            .fonts
            .entry(key.font_id)
            .or_insert_with(|| {
                let font = system.get_font(key.font_id, key.font_weight)?.as_peniko();
                let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
                (face.colr().ok()?.version() == 1).then_some(font)
            })
            .as_ref()?;
        // Palette index 0xffff uses the text color. Apply opacity once, after
        // all layers have been composited, so it needn't be part of the key.
        let rgb = [color.r(), color.g(), color.b()];
        let resources = &mut self.resources;
        self.images
            .entry((key, rgb))
            .or_insert_with(|| render(resources, font, key, rgb))
            .as_ref()
    }
}

fn render(
    resources: &mut Resources,
    font: &PenikoFont,
    key: CacheKey,
    [r, g, b]: [u8; 3],
) -> Option<SwashImage> {
    let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let id = u32::from(key.glyph_id);
    let glyph = face
        .color_glyphs()
        .get_with_format(GlyphId::new(id), ColorGlyphFormat::ColrV1)?;
    let size = f32::from_bits(key.font_size_bits);
    let location = face
        .axes()
        .location([(Tag::new(b"wght"), f32::from(key.font_weight.0))]);
    let coords: Vec<_> = location.coords().iter().map(|c| c.to_bits()).collect();

    // COLRv1 clip boxes are optional. Allow overhang on both sides when
    // absent and crop to the actual ink before retaining any pixels.
    let (left, top, right, bottom) = match glyph.bounding_box(&location, Size::new(size)) {
        Some(b) => (b.x_min, b.y_max, b.x_max, b.y_min),
        None => (-size, 2.0 * size, 2.0 * size, -size),
    };
    let left = left.floor() - 1.0;
    let top = top.ceil() + 1.0;
    let width = (right.ceil() - left + 2.0) as u16;
    let height = (top - bottom.floor() + 2.0) as u16;
    let mut ctx = RenderContext::new(width, height);
    ctx.set_paint(peniko::Color::from_rgb8(r, g, b));
    let point = Glyph {
        id,
        x: key.x_bin.as_float() - left,
        y: key.y_bin.as_float() + top,
    };
    ctx.glyph_run(resources, font)
        .font_size(size)
        .normalized_coords(&coords)
        .fill_glyphs(std::iter::once(point))
        .ok()?;
    let mut pixmap = Pixmap::new(width, height);
    ctx.render(&mut pixmap, resources);
    let data = pixmap.take_rgba8(peniko::ImageAlphaType::Alpha);
    let image = RgbaImage::from_raw(width.into(), height.into(), data)?;
    crop(&image, left as i32, top as i32)
}

fn crop(image: &RgbaImage, left: i32, top: i32) -> Option<SwashImage> {
    let (mut min_x, mut min_y) = image.dimensions();
    let (mut max_x, mut max_y) = (0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[3] != 0 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x + 1);
            max_y = max_y.max(y + 1);
        }
    }
    if max_x == 0 {
        return None;
    }
    let width = max_x - min_x;
    let height = max_y - min_y;
    Some(SwashImage {
        placement: Placement {
            left: left + min_x as i32,
            top: top - min_y as i32,
            width,
            height,
        },
        content: SwashContent::Color,
        data: imageops::crop_imm(image, min_x, min_y, width, height)
            .to_image()
            .into_raw(),
        ..SwashImage::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn crop_preserves_position_and_faint_edges() {
        let mut pixels = RgbaImage::new(20, 24);
        assert!(crop(&pixels, -8, 15).is_none());
        pixels.put_pixel(3, 7, Rgba([255, 0, 0, 1]));
        pixels.put_pixel(9, 11, Rgba([0, 255, 0, 255]));
        let glyph = crop(&pixels, -8, 15).unwrap();
        let p = glyph.placement;
        assert_eq!((p.left, p.top, p.width, p.height), (-5, 8, 7, 5));
        assert_eq!(glyph.data.len(), 7 * 5 * 4);
    }
}
