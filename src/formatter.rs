//! Format the output of syntect into an image.
use crate::error::FontError;
use crate::font::FontCollection;
use crate::utils::*;
use cosmic_text::LayoutLine;
use image::RgbaImage;
use syntect::highlighting::{Color, FontStyle, Style, Theme};

const CODE_PAD: u32 = 25;
const TITLE_PAD: u32 = 15;
const CONTROLS_WIDTH: u32 = 120;
const NUMBER_PAD: u32 = 6;

/// A reusable renderer with a font and glyph cache.
pub struct ImageFormatter {
    font: FontCollection,
    options: Options,
}

/// Configure rendering. With no fonts specified, the formatter uses embedded Hack.
#[derive(Default)]
pub struct ImageFormatterBuilder {
    font: Vec<(String, f32)>,
    options: Options,
}

struct Options {
    line_pad: u32,
    code_pad_right: u32,
    line_number: bool,
    highlight_lines: Vec<u32>,
    window_controls: bool,
    window_title: Option<String>,
    round_corner: bool,
    shadow_adder: Option<ShadowAdder>,
    tab_width: u8,
    line_offset: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            line_pad: 2,
            code_pad_right: 0,
            line_number: true,
            highlight_lines: Vec::new(),
            window_controls: true,
            window_title: None,
            round_corner: true,
            shadow_adder: None,
            tab_width: 4,
            line_offset: 0,
        }
    }
}

impl ImageFormatterBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Show or hide line numbers.
    pub fn line_number(mut self, show: bool) -> Self {
        self.options.line_number = show;
        self
    }

    /// Set the first line number.
    pub fn line_offset(mut self, offset: u32) -> Self {
        self.options.line_offset = offset;
        self
    }

    /// Set the gap between lines in pixels.
    pub fn line_pad(mut self, pad: u32) -> Self {
        self.options.line_pad = pad;
        self
    }

    /// Set the right padding in pixels.
    pub fn code_pad_right(mut self, pad: u32) -> Self {
        self.options.code_pad_right = pad;
        self
    }

    /// Set the ordered list of font families and their sizes in pixels.
    ///
    /// ```
    /// use silicon::formatter::ImageFormatterBuilder;
    ///
    /// let renderer = ImageFormatterBuilder::new().font(vec![("Hack", 26.0)]).build()?;
    /// # Ok::<_, silicon::error::FontError>(())
    /// ```
    pub fn font<S: Into<String>>(mut self, fonts: Vec<(S, f32)>) -> Self {
        self.font = fonts
            .into_iter()
            .map(|(name, size)| (name.into(), size))
            .collect();
        self
    }

    /// Show or hide the window controls.
    pub fn window_controls(mut self, show: bool) -> Self {
        self.options.window_controls = show;
        self
    }

    /// Set the window title.
    pub fn window_title(mut self, title: Option<String>) -> Self {
        self.options.window_title = title;
        self
    }

    /// Round the image corners.
    pub fn round_corner(mut self, b: bool) -> Self {
        self.options.round_corner = b;
        self
    }

    /// Add a background and shadow.
    pub fn shadow_adder(mut self, adder: ShadowAdder) -> Self {
        self.options.shadow_adder = Some(adder);
        self
    }

    /// Set the lines to highlight.
    pub fn highlight_lines(mut self, lines: Vec<u32>) -> Self {
        self.options.highlight_lines = lines;
        self
    }

    /// Set the number of spaces per tab.
    pub fn tab_width(mut self, width: u8) -> Self {
        self.options.tab_width = width;
        self
    }

    /// Load the selected fonts and prepare a reusable renderer.
    pub fn build(self) -> Result<ImageFormatter, FontError> {
        let font = if self.font.is_empty() {
            FontCollection::default()
        } else {
            FontCollection::new(&self.font)?
        };

        Ok(ImageFormatter {
            font,
            options: self.options,
        })
    }
}

fn width(lines: &[LayoutLine]) -> u32 {
    lines
        .iter()
        .map(|line| line.w.ceil() as u32)
        .max()
        .unwrap_or(0)
}

// bat encodes terminal palette indices in red with alpha 0, and defaults with alpha 1.
// Images have no terminal palette, so use Tomorrow Night colors in Base16 terminal order.
fn terminal_color(color: Color, default: u8) -> Color {
    const PALETTE: [u32; 16] = [
        0x1d1f21ff, 0xcc6666ff, 0xb5bd68ff, 0xf0c674ff, 0x81a2beff, 0xb294bbff, 0x8abeb7ff,
        0xc5c8c6ff, 0x969896ff, 0xde935fff, 0x282a2eff, 0x373b41ff, 0xb4b7b4ff, 0xe0e0e0ff,
        0xa3685aff, 0xffffffff,
    ];
    let index = match (color.a, color.r) {
        (0, 1..=15) => color.r,
        // base16-shell moves orange, brown and the two background shades to 16..19.
        (0, 16) => 9,
        (0, 17) => 14,
        (0, 18) => 10,
        (0, 19) => 11,
        // Index 0 as text assumes a contrasting token background, which we don't draw.
        (0 | 1, _) => default,
        _ => return color,
    };
    let [r, g, b, a] = PALETTE[index as usize].to_be_bytes();
    Color { r, g, b, a }
}

impl ImageFormatter {
    /// Render one row per highlighted line, sharing a baseline across font sizes.
    pub fn format(&mut self, v: &[Vec<(Style, &str)>], theme: &Theme) -> RgbaImage {
        let Self { font, options } = self;
        let foreground = theme.settings.foreground.unwrap_or(Color::BLACK);
        let background = theme.settings.background.unwrap_or(Color::WHITE);
        let terminal = matches!(
            (theme.name.as_deref(), foreground.a, background.a),
            (Some("ANSI"), 1, 1) | (Some("Base16" | "Base16 256"), 0, 0)
        );
        let resolve = |color: Color, default| {
            if terminal {
                terminal_color(color, default)
            } else {
                color
            }
        };
        let foreground = resolve(foreground, 7);
        let background = resolve(background, 0).to_rgba();
        let tab = " ".repeat(options.tab_width as usize);
        let lines: Vec<_> = v
            .iter()
            .map(|tokens| {
                if terminal {
                    let resolved: Vec<_> = tokens
                        .iter()
                        .map(|&(mut style, text)| {
                            style.foreground = resolve(style.foreground, 7);
                            (style, text)
                        })
                        .collect();
                    font.layout(&resolved, &tab)
                } else {
                    font.layout(tokens, &tab)
                }
            })
            .collect();
        let mut numbers = Vec::new();
        let mut left = CODE_PAD;
        if options.line_number {
            let mut color = foreground.to_rgba();
            for channel in &mut color.0 {
                *channel = channel.saturating_sub(20);
            }
            let [r, g, b, a] = color.0;
            let style = Style {
                foreground: Color { r, g, b, a },
                ..Style::default()
            };
            for i in 0..lines.len() {
                let number = (i as u64 + u64::from(options.line_offset)).to_string();
                numbers.push(font.layout(&[(style, &number)], &tab));
            }
            left += width(&numbers) + 2 * NUMBER_PAD;
        }

        let space = font.layout(&[(Style::default(), " ")], &tab);
        let mut ascent = space.max_ascent;
        let mut descent = space.max_descent;
        for line in lines.iter().chain(&numbers) {
            ascent = ascent.max(line.max_ascent);
            descent = descent.max(line.max_descent);
        }
        let row = ascent.ceil() as u32 + descent.ceil() as u32 + options.line_pad;
        let title = options.window_title.as_ref().map(|title| {
            let bold = Style {
                foreground,
                font_style: FontStyle::BOLD,
                ..Style::default()
            };
            font.layout(&[(bold, title)], &tab)
        });
        let title_x = if options.window_controls {
            CONTROLS_WIDTH + 2 * TITLE_PAD
        } else {
            TITLE_PAD
        };
        let mut bar_height = if options.window_controls { 40 } else { 0 };
        let mut content_width = left + width(&lines);
        if let Some(line) = &title {
            bar_height = 40.max((line.max_ascent + line.max_descent).ceil() as u32);
            content_width = content_width.max(title_x + line.w.ceil() as u32 + TITLE_PAD);
        }
        let top = if bar_height == 0 {
            CODE_PAD
        } else {
            TITLE_PAD + bar_height + 20
        };
        let width = (content_width + options.code_pad_right).max(150);
        let height = top + row * lines.len().max(1) as u32 + CODE_PAD;
        let mut image = RgbaImage::from_pixel(width, height, background);

        if !options.highlight_lines.is_empty() {
            let mut color = background;
            for channel in &mut color.0 {
                *channel = channel.saturating_add(40);
            }
            let highlight = RgbaImage::from_pixel(width, row, color);
            for &n in &options.highlight_lines {
                if (1..=lines.len() as u32).contains(&n) {
                    copy_alpha(&highlight, &mut image, 0, top + (n - 1) * row);
                }
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let baseline = top + i as u32 * row + ascent.ceil() as u32;
            if let Some(number) = numbers.get(i) {
                let x = left - 2 * NUMBER_PAD - number.w.ceil() as u32;
                font.draw(&mut image, x, baseline, number);
            }
            font.draw(&mut image, left, baseline, line);
        }
        if let Some(line) = title {
            let baseline = (bar_height as f32 + line.max_ascent - line.max_descent) / 2.0;
            font.draw(
                &mut image,
                title_x,
                TITLE_PAD + baseline.round() as u32,
                &line,
            );
        }
        if options.window_controls {
            add_window_controls(
                &mut image,
                &WindowControlsParams {
                    width: CONTROLS_WIDTH,
                    height: bar_height,
                    padding: TITLE_PAD,
                    radius: CONTROLS_WIDTH / 12,
                },
            );
        }
        if options.round_corner {
            round_corner(&mut image, 12);
        }
        if let Some(adder) = &options.shadow_adder {
            adder.apply_to(&image)
        } else {
            image
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_and_large_titles_keep_their_own_space() {
        let theme = Theme::default();
        let mut default = ImageFormatterBuilder::new().build().unwrap();
        assert!(default.format(&[], &theme).height() > 0);
        let mut formatter = ImageFormatterBuilder::new()
            .font(vec![("Hack".to_owned(), 96.0)])
            .window_title(Some("Title".into()))
            .window_controls(false)
            .line_number(false)
            .round_corner(false)
            .build()
            .unwrap();
        let image = formatter.format(&[vec![], vec![(Style::default(), "Code")]], &theme);
        let ink: Vec<_> = image
            .rows()
            .enumerate()
            .filter_map(|(y, mut row)| row.any(|px| px != image.get_pixel(0, 0)).then_some(y))
            .collect();
        assert!(ink[0] > 0);
        assert!(ink.windows(2).any(|rows| rows[1] - rows[0] > 96));
    }
}
