//! A basic font manager with fallback support
//!
//! # Example
//!
//! ```rust
//! use image::{RgbImage, Rgb};
//! use silicon::font::{FontCollection, FontStyle};
//!
//! let mut image = RgbImage::new(250, 100);
//! let font = FontCollection::new(&[("Hack", 27.0), ("FiraCode", 27.0)]).unwrap();
//!
//! font.draw_text_mut(&mut image, Rgb([255, 0, 0]), 0, 0, FontStyle::REGULAR, "Hello, world");
//! ```
use crate::error::FontError;
#[cfg(feature = "harfbuzz")]
use crate::hb_wrapper::{feature_from_tag, HBBuffer, HBFont};
#[cfg(feature = "harfbuzz")]
use anyhow::Result;
use font_kit::canvas::{Canvas, Format, RasterizationOptions};
use font_kit::error::{FontLoadingError, SelectionError};
use font_kit::font::Font;
use font_kit::hinting::HintingOptions;
use font_kit::properties::{Stretch, Style, Weight};
use font_kit::source::SystemSource;
use image::{GenericImage, Pixel, Rgba, RgbaImage};
use imageproc::definitions::Clamp;
use imageproc::pixelops::weighted_sum;
use pathfinder_geometry::transform2d::Transform2F;
use std::collections::HashMap;
use std::sync::Arc;
use syntect::highlighting;

/// a single line text drawer
pub trait TextLineDrawer {
    /// get the height of the text
    fn height(&mut self, text: &str) -> u32;
    /// get the width of the text
    fn width(&mut self, text: &str) -> u32;
    /// draw the text
    fn draw_text(
        &mut self,
        image: &mut RgbaImage,
        color: Rgba<u8>,
        x: u32,
        y: u32,
        font_style: FontStyle,
        text: &str,
    );
}

impl TextLineDrawer for FontCollection {
    fn height(&mut self, _text: &str) -> u32 {
        self.get_font_height()
    }

    fn width(&mut self, text: &str) -> u32 {
        self.layout(text, REGULAR).1
    }

    fn draw_text(
        &mut self,
        image: &mut RgbaImage,
        color: Rgba<u8>,
        x: u32,
        y: u32,
        font_style: FontStyle,
        text: &str,
    ) {
        self.draw_text_mut(image, color, x, y, font_style, text);
    }
}

/// Font style
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum FontStyle {
    REGULAR,
    ITALIC,
    BOLD,
    BOLDITALIC,
}

impl From<highlighting::FontStyle> for FontStyle {
    fn from(style: highlighting::FontStyle) -> Self {
        if style.contains(highlighting::FontStyle::BOLD) {
            if style.contains(highlighting::FontStyle::ITALIC) {
                BOLDITALIC
            } else {
                BOLD
            }
        } else if style.contains(highlighting::FontStyle::ITALIC) {
            ITALIC
        } else {
            REGULAR
        }
    }
}

use pathfinder_geometry::rect::RectI;
use pathfinder_geometry::vector::Vector2I;
use FontStyle::*;

/// A single font with specific size
#[derive(Debug)]
pub struct ImageFont {
    pub fonts: HashMap<FontStyle, Font>,
    pub size: f32,
}

impl Default for ImageFont {
    /// It will use Hack font (size: 26.0) by default
    fn default() -> Self {
        let l = vec![
            (
                REGULAR,
                include_bytes!("../assets/fonts/Hack-Regular.ttf").to_vec(),
            ),
            (
                ITALIC,
                include_bytes!("../assets/fonts/Hack-Italic.ttf").to_vec(),
            ),
            (
                BOLD,
                include_bytes!("../assets/fonts/Hack-Bold.ttf").to_vec(),
            ),
            (
                BOLDITALIC,
                include_bytes!("../assets/fonts/Hack-BoldItalic.ttf").to_vec(),
            ),
        ];
        let mut fonts = HashMap::new();
        for (style, bytes) in l {
            let font = Font::from_bytes(Arc::new(bytes), 0).unwrap();
            fonts.insert(style, font);
        }

        Self { fonts, size: 26.0 }
    }
}

impl ImageFont {
    pub fn new(name: &str, size: f32) -> Result<Self, FontError> {
        if !size.is_finite() || size <= 0.0 {
            return Err(FontError::InvalidSize(size));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(SelectionError::NotFound.into());
        }

        // Silicon already contains Hack font
        if name == "Hack" {
            let font = ImageFont {
                size,
                ..Default::default()
            };
            return Ok(font);
        }

        let family = SystemSource::new().select_family_by_name(name)?;
        Self::from_faces(family.fonts().iter().map(|handle| handle.load()), size)
    }

    fn from_faces(
        faces: impl IntoIterator<Item = Result<Font, FontLoadingError>>,
        size: f32,
    ) -> Result<Self, FontError> {
        let mut fonts = HashMap::new();
        let mut best = None;
        let mut load_error = FontError::NoFonts;
        for face in faces {
            let font = match face {
                Ok(font) => font,
                Err(err) => {
                    debug!("Skipping font face that failed to load: {}", err);
                    load_error = err.into();
                    continue;
                }
            };
            let properties = font.properties();
            debug!("{:?} - {:?}", font, properties);

            // Prefer upright faces and the closest weight to regular (medium on ties).
            // For the same weight, prefer the width closest to normal.
            let rank = (
                properties.style != Style::Normal,
                (properties.weight.0 - Weight::NORMAL.0).abs(),
                properties.weight != Weight::MEDIUM,
                (properties.stretch.0 - Stretch::NORMAL.0).abs(),
            );
            if best.is_none_or(|previous| rank < previous) {
                fonts.insert(REGULAR, font.clone());
                best = Some(rank);
            }

            match properties.style {
                Style::Normal if properties.weight == Weight::BOLD => {
                    fonts.insert(BOLD, font);
                }
                Style::Italic => {
                    if properties.weight == Weight::NORMAL {
                        fonts.insert(ITALIC, font);
                    } else if properties.weight == Weight::BOLD {
                        fonts.insert(BOLDITALIC, font);
                    } else if properties.weight == Weight::MEDIUM && !fonts.contains_key(&ITALIC) {
                        fonts.insert(ITALIC, font);
                    }
                }
                _ => (),
            }
        }

        if fonts.is_empty() {
            return Err(load_error);
        }
        Ok(Self { fonts, size })
    }

    /// Get a font by style. If there is no such a font, it will return the REGULAR font.
    pub fn get_by_style(&self, style: FontStyle) -> &Font {
        self.fonts
            .get(&style)
            .unwrap_or_else(|| self.fonts.get(&REGULAR).unwrap())
    }

    /// Get the regular font
    pub fn get_regular(&self) -> &Font {
        self.fonts.get(&REGULAR).unwrap()
    }

    /// Get the height of the font
    pub fn get_font_height(&self) -> u32 {
        let font = self.get_regular();
        let metrics = font.metrics();
        ((metrics.ascent - metrics.descent) / metrics.units_per_em as f32 * self.size).ceil() as u32
    }
}

/// A collection of font
///
/// It can be used to draw text on the image.
#[derive(Debug)]
pub struct FontCollection {
    fonts: Vec<ImageFont>,
}

impl Default for FontCollection {
    fn default() -> Self {
        Self {
            fonts: vec![ImageFont::default()],
        }
    }
}

impl FontCollection {
    /// Create a FontCollection with several fonts.
    pub fn new<S: AsRef<str>>(font_list: &[(S, f32)]) -> Result<Self, FontError> {
        let mut fonts = vec![];
        for (name, size) in font_list {
            let name = name.as_ref();
            match ImageFont::new(name, *size) {
                Ok(font) => fonts.push(font),
                Err(err) => eprintln!("[warning] Failed to load font `{}`: {}", name, err),
            }
        }
        if fonts.is_empty() {
            return Err(FontError::NoFonts);
        }
        Ok(Self { fonts })
    }

    fn glyph_for_char(&self, c: char, style: FontStyle) -> Option<(u32, &ImageFont, &Font)> {
        for font in &self.fonts {
            let result = font.get_by_style(style);
            if let Some(id) = result.glyph_for_char(c) {
                return Some((id, font, result));
            }
        }
        eprintln!("[warning] No font found for character `{}`", c);
        None
    }

    /// get max height of all the fonts
    pub fn get_font_height(&self) -> u32 {
        self.fonts
            .iter()
            .map(|font| font.get_font_height())
            .max()
            .unwrap()
    }

    #[cfg(feature = "harfbuzz")]
    fn shape_text(&self, font: &mut HBFont, text: &str) -> Result<Vec<u32>> {
        // feature tags
        let features = vec![
            feature_from_tag("kern")?,
            feature_from_tag("clig")?,
            feature_from_tag("liga")?,
        ];
        let mut buf = HBBuffer::new()?;
        buf.add_str(text);
        buf.guess_segments_properties();
        font.shape(&buf, features.as_slice());
        let hb_infos = buf.get_glyph_infos();
        let mut glyph_ids = Vec::new();
        for info in hb_infos.iter() {
            glyph_ids.push(info.codepoint);
        }
        Ok(glyph_ids)
    }

    #[cfg(feature = "harfbuzz")]
    fn split_by_font(&self, text: &str, style: FontStyle) -> Vec<(&ImageFont, &Font, String)> {
        let mut result: Vec<(&ImageFont, &Font, String)> = vec![];
        for c in text.chars() {
            if let Some((_, imfont, font)) = self.glyph_for_char(c, style) {
                if result.is_empty() || !std::ptr::eq(result.last().unwrap().0, imfont) {
                    result.push((imfont, font, String::new()));
                }
                if std::ptr::eq(result.last().unwrap().0, imfont) {
                    result.last_mut().unwrap().2.push(c);
                }
            }
        }
        log::trace!("{:#?}", &result);
        result
    }

    #[cfg(feature = "harfbuzz")]
    fn layout(&self, text: &str, style: FontStyle) -> (Vec<PositionedGlyph>, u32) {
        let mut delta_x = 0;
        let height = self.get_font_height();

        let mut glyphs = Vec::with_capacity(text.len());
        for (imfont, font, text) in self.split_by_font(text, style) {
            let mut hb_font = HBFont::new(font);
            // apply font features especially ligature with a shape engine
            let Ok(shaped_glyphs) = self.shape_text(&mut hb_font, &text) else {
                continue;
            };
            glyphs.extend(shaped_glyphs.into_iter().filter_map(|id| {
                PositionedGlyph::layout(font, id, imfont.size, &mut delta_x, height)
            }));
        }

        (glyphs, delta_x)
    }

    #[cfg(not(feature = "harfbuzz"))]
    fn layout(&self, text: &str, style: FontStyle) -> (Vec<PositionedGlyph>, u32) {
        let mut delta_x = 0;
        let height = self.get_font_height();

        let glyphs = text
            .chars()
            .filter_map(|c| {
                let (id, imfont, font) = self.glyph_for_char(c, style)?;
                PositionedGlyph::layout(font, id, imfont.size, &mut delta_x, height)
            })
            .collect();

        (glyphs, delta_x)
    }

    /// Get the width of the given text
    pub fn get_text_len(&self, text: &str) -> u32 {
        self.layout(text, REGULAR).1
    }

    /// Draw the text to a image
    /// return the width of written text
    pub fn draw_text_mut<I>(
        &self,
        image: &mut I,
        color: I::Pixel,
        x: u32,
        y: u32,
        style: FontStyle,
        text: &str,
    ) -> u32
    where
        I: GenericImage,
        <I::Pixel as Pixel>::Subpixel: Into<f32> + Clamp<f32>,
    {
        let metrics = self.fonts[0].get_regular().metrics();
        let offset =
            (metrics.descent / metrics.units_per_em as f32 * self.fonts[0].size).round() as i32;

        let (glyphs, width) = self.layout(text, style);

        for glyph in glyphs {
            glyph.draw(offset, |px, py, v| {
                if v <= f32::EPSILON {
                    return;
                }
                let (x, y) = ((px + x as i32) as u32, (py + y as i32) as u32);
                let pixel = image.get_pixel(x, y);
                let weighted_color = weighted_sum(pixel, color, 1.0 - v, v);
                image.put_pixel(x, y, weighted_color);
            })
        }

        width
    }
}

#[derive(Debug)]
struct PositionedGlyph {
    id: u32,
    font: Font,
    size: f32,
    position: Vector2I,
    raster_rect: RectI,
}

impl PositionedGlyph {
    fn layout(font: &Font, id: u32, size: f32, x: &mut u32, height: u32) -> Option<Self> {
        let origin = Vector2I::new(*x as i32, height as i32);
        let advance = font.advance(id).ok()?;
        *x += (advance / font.metrics().units_per_em as f32 * size)
            .x()
            .ceil() as u32;
        let raster_rect = font
            .raster_bounds(
                id,
                size,
                Transform2F::default(),
                HintingOptions::None,
                RasterizationOptions::GrayscaleAa,
            )
            .ok()?;
        Some(Self {
            id,
            font: font.clone(),
            size,
            position: origin + raster_rect.origin(),
            raster_rect,
        })
    }

    fn draw<O: FnMut(i32, i32, f32)>(&self, offset: i32, mut o: O) {
        let mut canvas = Canvas::new(self.raster_rect.size(), Format::A8);

        // don't rasterize whitespace(https://github.com/pcwalton/font-kit/issues/7)
        if canvas.size != Vector2I::new(0, 0) {
            if let Err(err) = self.font.rasterize_glyph(
                &mut canvas,
                self.id,
                self.size,
                Transform2F::from_translation(-self.raster_rect.origin().to_f32()),
                HintingOptions::None,
                RasterizationOptions::GrayscaleAa,
            ) {
                warn!("Failed to rasterize glyph {}: {}", self.id, err);
                return;
            }
        }

        for y in (0..self.raster_rect.height()).rev() {
            let (row_start, row_end) =
                (y as usize * canvas.stride, (y + 1) as usize * canvas.stride);
            let row = &canvas.pixels[row_start..row_end];

            for x in 0..self.raster_rect.width() {
                let val = f32::from(row[x as usize]) / 255.0;
                let px = self.position.x() + x;
                let py = self.position.y() + y + offset;

                o(px, py, val);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_font_sizes() {
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(ImageFont::new("Hack", size).is_err());
        }
    }

    #[test]
    fn regular_falls_back_to_an_available_face() {
        let hack = ImageFont::default();
        let regular = hack.get_regular().clone();
        let italic = hack.get_by_style(ITALIC).clone();
        let bold = hack.get_by_style(BOLD).clone();
        let family = ImageFont::from_faces([Ok(regular), Ok(bold.clone())], 26.0).unwrap();
        assert_eq!(family.get_regular().properties().weight, Weight::NORMAL);

        let faces = [Ok(italic.clone()), Err(FontLoadingError::Parse), Ok(bold)];
        let upright = ImageFont::from_faces(faces, 26.0).unwrap();
        assert_eq!(upright.get_regular().properties().style, Style::Normal);
        let italic_only = ImageFont::from_faces([Ok(italic)], 26.0).unwrap();
        assert_eq!(
            italic_only.get_by_style(BOLD).properties().style,
            Style::Italic
        );
    }

    #[test]
    fn collection_requires_at_least_one_usable_font() {
        assert!(FontCollection::new::<&str>(&[]).is_err());
        let missing = ("SiliconMissingTestFont", 26.0);
        assert!(FontCollection::new(&[missing]).is_err());
        let fonts = FontCollection::new(&[missing, ("Hack", 26.0)]).unwrap();
        assert!(fonts.get_font_height() > 0);
        assert!(fonts.get_text_len("Hello") > 0);
    }
}
