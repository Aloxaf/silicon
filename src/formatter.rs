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

/// Renders syntax-highlighted code into an image.
pub struct ImageFormatter {
    font: FontCollection,
    options: Options,
}

/// Builder for [`ImageFormatter`]. Uses bundled Hack (26 px) when no fonts are specified.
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
    center_title: bool,
    round_corner: bool,
    shadow_adder: Option<ShadowAdder>,
    tab_width: u8,
    wrap_width: Option<u32>,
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
            center_title: false,
            round_corner: true,
            shadow_adder: None,
            tab_width: 4,
            wrap_width: None,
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

    /// Center the title across the window. By default, the title is left-aligned.
    pub fn center_title(mut self, center: bool) -> Self {
        self.options.center_title = center;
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

    /// Wrap code at the given number of primary font columns.
    /// Both `None` (the default) and `Some(0)` disable wrapping.
    pub fn wrap_width(mut self, width: Option<u32>) -> Self {
        self.options.wrap_width = width.filter(|&w| w > 0);
        self
    }

    /// Build an [`ImageFormatter`].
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

fn highlight_color(background: image::Rgba<u8>) -> image::Rgba<u8> {
    let [r, g, b, a] = background.0;
    // Use Rec. 601 perceived luminance so light themes darken and dark themes brighten.
    let is_light = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) >= 128_000;
    let adjust = |channel: u8| {
        if is_light {
            channel.saturating_sub(40)
        } else {
            channel.saturating_add(40)
        }
    };
    image::Rgba([adjust(r), adjust(g), adjust(b), a])
}

impl ImageFormatter {
    /// Format highlighted lines into an RGBA image.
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
        // Allow for rounding when summing fractional glyph advances.
        let max_width = options
            .wrap_width
            .map(|n| font.column_width() * (n as f32 + 0.01));
        let mut rows = Vec::with_capacity(v.len());
        let lines: Vec<_> = v
            .iter()
            .map(|tokens| {
                let start = rows.len();
                if terminal {
                    let resolved: Vec<_> = tokens
                        .iter()
                        .map(|&(mut style, text)| {
                            style.foreground = resolve(style.foreground, 7);
                            (style, text)
                        })
                        .collect();
                    rows.extend(font.layout_lines(&resolved, &tab, max_width));
                } else {
                    rows.extend(font.layout_lines(tokens, &tab, max_width));
                }
                start..rows.len()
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
        for line in rows.iter().chain(&numbers) {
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
        let mut title_x = if options.window_controls {
            CONTROLS_WIDTH + 2 * TITLE_PAD
        } else {
            TITLE_PAD
        };
        let mut bar_height = if options.window_controls { 40 } else { 0 };
        let mut width = (left + width(&rows) + options.code_pad_right).max(150);
        if let Some(line) = &title {
            bar_height = 40.max((line.max_ascent + line.max_descent).ceil() as u32);
            let title_width = line.w.ceil() as u32;
            if options.center_title {
                // Reserve the controls' space on both sides of the title.
                width = width.max(2 * title_x + title_width);
                title_x = (width - title_width) / 2;
            } else {
                width = width.max(title_x + title_width + TITLE_PAD + options.code_pad_right);
            }
        }
        let top = if bar_height == 0 {
            CODE_PAD
        } else {
            TITLE_PAD + bar_height + 20
        };
        let height = top + row * rows.len().max(1) as u32 + CODE_PAD;
        let mut image = RgbaImage::from_pixel(width, height, background);

        if !options.highlight_lines.is_empty() {
            let highlight = RgbaImage::from_pixel(width, row, highlight_color(background));
            for &n in &options.highlight_lines {
                if (1..=lines.len() as u32).contains(&n) {
                    for i in lines[n as usize - 1].clone() {
                        copy_alpha(&highlight, &mut image, 0, top + i as u32 * row);
                    }
                }
            }
        }
        for (i, range) in lines.iter().enumerate() {
            let mut baseline = top + range.start as u32 * row + ascent.ceil() as u32;
            if let Some(number) = numbers.get(i) {
                let x = left - 2 * NUMBER_PAD - number.w.ceil() as u32;
                font.draw(&mut image, x, baseline, number);
            }
            for line in &rows[range.clone()] {
                font.draw(&mut image, left, baseline, line);
                baseline += row;
            }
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

    fn plain() -> ImageFormatterBuilder {
        ImageFormatterBuilder::new()
            .window_controls(false)
            .round_corner(false)
            .line_number(false)
    }

    fn render(builder: ImageFormatterBuilder, lines: &[&str]) -> RgbaImage {
        let style = Style {
            foreground: Color::WHITE,
            ..Style::default()
        };
        let lines: Vec<_> = lines.iter().map(|&s| vec![(style, s)]).collect();
        let mut theme = Theme::default();
        theme.settings.background = Some(Color::BLACK);
        theme.settings.foreground = Some(Color::WHITE);
        builder.build().unwrap().format(&lines, &theme)
    }

    #[test]
    fn wrapping_is_opt_in_and_fits_the_content() {
        let exact = "a".repeat(80);
        let long = format!("{exact}b");
        let wrapped = || plain().wrap_width(Some(80));
        for text in ["short", &exact, "שלום"] {
            assert_eq!(render(wrapped(), &[text]), render(plain(), &[text]));
        }
        let full = render(plain(), &[&long]);
        assert_eq!(render(plain().wrap_width(Some(0)), &[&long]), full);
        let split = render(wrapped(), &[&long]);
        assert!(split.width() < full.width() && split.height() > full.height());
        assert_eq!(split, render(plain(), &[&exact, "b"]));
        let titled = || plain().window_title(Some("A long window title".into()));
        assert_eq!(
            render(titled().wrap_width(Some(1)), &["x"]),
            render(titled(), &["x"])
        );
    }

    #[test]
    fn indentation_stays_with_the_first_word() {
        for len in [38, 45] {
            let word = "a".repeat(len);
            let code = format!("\t{word}");
            let first = format!("    {}", &word[..36]);
            assert_eq!(
                render(plain().wrap_width(Some(40)), &[&code]),
                render(plain(), &[&first, &word[36..]])
            );
        }
        assert_eq!(
            render(plain().wrap_width(Some(4)), &["        ", "    ab"]),
            render(plain(), &["", "   a", "b"])
        );
    }

    #[test]
    fn numbers_and_highlights_follow_logical_lines() {
        let numbered = |n| plain().line_number(true).line_offset(n);
        let wrapped = render(numbered(41).wrap_width(Some(4)), &["abcdefgh", "ij"]);
        let numbers = render(numbered(41), &["abcd", "ij"]);
        let row = wrapped.height() - numbers.height();
        let gutter = |image: &RgbaImage, i| {
            image::imageops::crop_imm(image, 0, CODE_PAD + i * row, 60, row).to_image()
        };
        assert_eq!(gutter(&wrapped, 0), gutter(&numbers, 0));
        assert!(gutter(&wrapped, 1)
            .pixels()
            .all(|p| p == wrapped.get_pixel(0, 0)));
        assert_eq!(gutter(&wrapped, 2), gutter(&numbers, 1));
        assert_ne!(
            gutter(&wrapped, 0),
            gutter(&render(numbered(10), &["abcd"]), 0)
        );

        let highlighted = render(
            plain().wrap_width(Some(4)).highlight_lines(vec![2]),
            &["a", "bcde fgh", "i"],
        );
        assert_eq!(
            highlighted,
            render(
                plain().highlight_lines(vec![2, 3]),
                &["a", "bcde", "fgh", "i"]
            )
        );
        assert_ne!(highlighted, render(plain(), &["a", "bcde", "fgh", "i"]));
    }

    #[test]
    fn wrapping_preserves_styles_and_wide_characters() {
        let normal = Style::default();
        let accent = Style {
            foreground: Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            font_style: FontStyle::UNDERLINE,
            ..normal
        };
        let theme = Theme::default();
        let mut wrapped = plain().wrap_width(Some(3)).build().unwrap();
        let mut unwrapped = plain().build().unwrap();
        let code = [vec![(normal, "abe"), (accent, "\u{301}cdef")]];
        let lines = [
            vec![(normal, "abé")],
            vec![(accent, "cde")],
            vec![(accent, "f")],
        ];
        assert_eq!(
            wrapped.format(&code, &theme),
            unwrapped.format(&lines, &theme)
        );
        for text in ["中", "👩‍💻", "🇨🇳", "❤️", "ש"] {
            assert_eq!(
                render(plain().wrap_width(Some(1)), &[text]),
                render(plain(), &[text]),
                "{}",
                text
            );
        }
    }

    #[test]
    fn centered_title_stays_clear_of_window_controls() {
        let titled = || {
            plain()
                .window_controls(true)
                .window_title(Some("Title".into()))
        };
        let left = render(titled(), &[]);
        let centered = render(titled().center_title(true), &[]);
        // A narrow window grows to the right without moving the title over the controls.
        assert_eq!(centered.width(), left.width() + CONTROLS_WIDTH + TITLE_PAD);
        assert_eq!(
            image::imageops::crop_imm(&centered, 0, 0, left.width(), left.height()).to_image(),
            left
        );
    }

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

    #[test]
    fn highlight_lines_are_visible_on_light_and_dark_themes() {
        let themes = crate::assets::HighlightingAssets::from_bundled().theme_set;
        let code = [
            vec![(Style::default(), "first")],
            vec![(Style::default(), "second")],
        ];

        for (name, expect_darker) in [("GitHub", true), ("Dracula", false)] {
            let theme = &themes.themes[name];
            let base = plain().build().unwrap().format(&code, theme);
            let highlighted = plain()
                .highlight_lines(vec![1])
                .build()
                .unwrap()
                .format(&code, theme);

            assert_ne!(highlighted, base, "{}", name);
            let bg = base.get_pixel(0, CODE_PAD);
            let hl = highlighted.get_pixel(0, CODE_PAD);
            assert_eq!(hl[3], bg[3], "{} alpha changed", name);
            if expect_darker {
                assert!(hl[0] < bg[0], "{} highlight should darken background", name);
            } else {
                assert!(
                    hl[0] > bg[0],
                    "{} highlight should brighten background",
                    name
                );
            }
            assert_eq!(
                highlighted.get_pixel(0, highlighted.height() - CODE_PAD - 1),
                bg,
                "{} unhighlighted row changed",
                name
            );
        }
    }
}
