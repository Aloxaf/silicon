use anyhow::{Context, Error};
use arboard::Clipboard;
use colorgrad::{CatmullRomGradient, GradientBuilder};
use image::Rgba;
use silicon::directories::PROJECT_DIRS;
use silicon::font::FontCollection;
use silicon::formatter::{ImageFormatter, ImageFormatterBuilder};
use silicon::utils::{Background, ShadowAdder, ToRgba};
use std::ffi::OsString;
use std::fs::File;
use std::io::{stdin, Read};
use std::num::ParseIntError;
use std::path::PathBuf;
use structopt::clap::AppSettings::{AllArgsOverrideSelf, ColoredHelp};
use structopt::StructOpt;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};

pub fn config_file() -> PathBuf {
    std::env::var("SILICON_CONFIG_PATH")
        .ok()
        .map(PathBuf::from)
        .filter(|config_path| config_path.is_file())
        .unwrap_or_else(|| PROJECT_DIRS.config_dir().join("config"))
}

pub fn get_args_from_config_file() -> Vec<OsString> {
    let args = std::fs::read_to_string(config_file())
        .ok()
        .and_then(|content| {
            content
                .split('\n')
                .map(|line| line.trim())
                .filter(|line| !line.starts_with('#') && !line.is_empty())
                .map(shell_words::split)
                .collect::<Result<Vec<_>, _>>()
                .ok()
        })
        .unwrap_or_default();
    args.iter().flatten().map(OsString::from).collect()
}

fn parse_str_color(s: &str) -> Result<Rgba<u8>, Error> {
    s.to_rgba()
        .map_err(|_| format_err!("Invalid color: `{}`", s))
}

fn parse_str_gradient(s: &str) -> Result<CatmullRomGradient, Error> {
    GradientBuilder::new()
        .css(s)
        .mode(colorgrad::BlendMode::Oklab)
        .build::<CatmullRomGradient>()
        .map_err(|_| format_err!("Invalid CSS gradient: `{}`", s))
}

fn parse_font_str(s: &str) -> Result<FontList, Error> {
    s.split(';')
        .map(|font| {
            let (name, size) = font.split_once('=').unwrap_or((font, "26"));
            let name = name.trim();
            ensure!(!name.is_empty(), "Font name cannot be empty");
            let size = size
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|size| size.is_finite() && *size > 0.0)
                .ok_or_else(|| format_err!("Expected a positive finite font size in `{}`", font))?;
            Ok((name.to_owned(), size))
        })
        .collect()
}

fn parse_line_range(s: &str) -> Result<Vec<u32>, ParseIntError> {
    let mut result = vec![];
    for range in s.split(';') {
        let range: Vec<u32> = range
            .split('-')
            .map(|s| s.parse::<u32>())
            .collect::<Result<Vec<_>, _>>()?;
        if range.len() == 1 {
            result.push(range[0])
        } else {
            for i in range[0]..=range[1] {
                result.push(i);
            }
        }
    }
    Ok(result)
}

// https://github.com/TeXitoi/structopt/blob/master/CHANGELOG.md#support-optional-vectors-of-arguments-for-distinguishing-between--o-1-2--o-and-no-option-provided-at-all-by-sphynx-180
type FontList = Vec<(String, f32)>;
type Lines = Vec<u32>;

#[derive(StructOpt, Debug)]
#[structopt(name = "silicon")]
#[structopt(global_setting(ColoredHelp))]
#[structopt(setting(AllArgsOverrideSelf))]
pub struct Config {
    /// Background image
    #[structopt(long, value_name = "IMAGE", conflicts_with = "background")]
    pub background_image: Option<PathBuf>,

    /// Background color of the image
    #[structopt(
        long,
        short,
        value_name = "COLOR",
        default_value = "#aaaaff",
        parse(try_from_str = parse_str_color)
    )]
    pub background: Rgba<u8>,

    /// Gradient background. eg. 'seagreen, #b4dA55, rgb(0, 125, 200)'
    #[structopt(
        long,
        value_name = "CSS-GRADIENT",
        conflicts_with_all = &["background", "background-image"],
        parse(try_from_str = parse_str_gradient)
    )]
    pub gradient: Option<CatmullRomGradient>,

    /// Gradient angle (in degrees)
    #[structopt(long, value_name = "ANGLE", default_value = "45")]
    pub gradient_angle: f32,

    /// Show the path of silicon config file
    #[structopt(long)]
    pub config_file: bool,

    /// Read input from clipboard.
    #[structopt(long)]
    pub from_clipboard: bool,

    /// File to read. If not set, stdin will be use.
    #[structopt(value_name = "FILE", parse(from_os_str))]
    pub file: Option<PathBuf>,

    /// The fallback font list. eg. 'Hack; SimSun=31'
    #[structopt(long, short, value_name = "FONT", parse(try_from_str = parse_font_str))]
    pub font: Option<FontList>,

    /// Lines to highlight. eg. '1-3;4'
    #[structopt(long, value_name = "LINES", parse(try_from_str = parse_line_range))]
    pub highlight_lines: Option<Lines>,

    /// The language for syntax highlighting. You can use full name ("Rust") or file extension ("rs").
    #[structopt(short, value_name = "LANG", long)]
    pub language: Option<String>,

    /// Pad between lines
    #[structopt(long, value_name = "PAD", default_value = "2")]
    pub line_pad: u32,

    /// Add PAD padding to the right of the code.
    #[structopt(long, value_name = "PAD", default_value = "25")]
    pub code_pad_right: u32,

    /// Line number offset
    #[structopt(long, value_name = "OFFSET", default_value = "1")]
    pub line_offset: u32,

    /// List all themes.
    #[structopt(long)]
    pub list_themes: bool,

    /// List all available fonts in your system
    #[structopt(long)]
    pub list_fonts: bool,

    /// Write output image to specific location instead of cwd.
    #[structopt(
        short,
        long,
        value_name = "PATH",
        required_unless_one = &["config-file", "list-fonts", "list-themes", "to-clipboard", "build-cache"]
    )]
    pub output: Option<PathBuf>,

    /// Hide the window controls.
    #[structopt(long)]
    pub no_window_controls: bool,

    /// Show window title
    #[structopt(long, value_name = "WINDOW_TITLE")]
    pub window_title: Option<String>,

    /// Hide the line number.
    #[structopt(long)]
    pub no_line_number: bool,

    /// Don't round the corner
    #[structopt(long)]
    pub no_round_corner: bool,

    /// Pad horiz
    #[structopt(long, value_name = "PAD", default_value = "80")]
    pub pad_horiz: u32,

    /// Pad vert
    #[structopt(long, value_name = "PAD", default_value = "100")]
    pub pad_vert: u32,

    /// Color of shadow
    #[structopt(
        long,
        value_name = "COLOR",
        default_value = "#555555",
        parse(try_from_str = parse_str_color)
    )]
    pub shadow_color: Rgba<u8>,

    /// Blur radius of the shadow. (set it to 0 to hide shadow)
    #[structopt(long, value_name = "R", default_value = "0")]
    pub shadow_blur_radius: f32,

    /// Shadow's offset in Y axis
    #[structopt(long, value_name = "Y", default_value = "0")]
    pub shadow_offset_y: i32,

    /// Shadow's offset in X axis
    #[structopt(long, value_name = "X", default_value = "0")]
    pub shadow_offset_x: i32,

    /// Tab width
    #[structopt(long, value_name = "WIDTH", default_value = "4")]
    pub tab_width: u8,

    /// The syntax highlight theme. It can be a theme name or path to a .tmTheme file.
    #[structopt(long, value_name = "THEME", default_value = "Dracula")]
    pub theme: String,

    /// Copy the output image to clipboard.
    #[structopt(short = "c", long)]
    pub to_clipboard: bool,
    // Draw a custom text on the bottom right corner
    // #[structopt(long)]
    // watermark: Option<String>,
    /// build syntax definition and theme cache
    #[structopt(long, value_name = "OUTPUT_DIR")]
    pub build_cache: Option<Option<PathBuf>>,
}

impl Config {
    pub fn get_source_code<'a>(
        &self,
        ps: &'a SyntaxSet,
    ) -> Result<(&'a SyntaxReference, String), Error> {
        let possible_language = self.language.as_ref().map(|language| {
            ps.find_syntax_by_token(language)
                .ok_or_else(|| format_err!("Unsupported language: {}", language))
        });

        if self.from_clipboard {
            let mut ctx =
                Clipboard::new().map_err(|e| format_err!("failed to access clipboard: {}", e))?;
            let code = ctx
                .get_text()
                .map_err(|e| format_err!("failed to access clipboard: {}", e))?;

            let language = possible_language.unwrap_or_else(|| {
                ps.find_syntax_by_first_line(&code)
                    .ok_or_else(|| format_err!("Failed to detect the language"))
            })?;

            return Ok((language, code));
        }

        if let Some(path) = &self.file {
            let mut s = String::new();
            let mut file = File::open(path)?;
            file.read_to_string(&mut s)?;

            let language = possible_language.unwrap_or_else(|| {
                ps.find_syntax_for_file(path)?
                    .ok_or_else(|| format_err!("Failed to detect the language"))
            })?;

            return Ok((language, s));
        }

        let mut stdin = stdin();
        let mut s = String::new();
        stdin.read_to_string(&mut s)?;

        let language = possible_language.unwrap_or_else(|| {
            ps.find_syntax_by_first_line(&s)
                .ok_or_else(|| format_err!("Failed to detect the language"))
        })?;

        Ok((language, s))
    }

    pub fn theme(&self, ts: &ThemeSet) -> Result<Theme, Error> {
        if let Some(theme) = ts.themes.get(&self.theme) {
            Ok(theme.clone())
        } else {
            ThemeSet::get_theme(&self.theme)
                .context(format!("Cannot load the theme: {}", self.theme))
        }
    }

    pub fn get_formatter(&self) -> Result<ImageFormatter<FontCollection>, Error> {
        let formatter = ImageFormatterBuilder::new()
            .line_pad(self.line_pad)
            .window_controls(!self.no_window_controls)
            .window_title(self.window_title.clone())
            .line_number(!self.no_line_number)
            .font(self.font.clone().unwrap_or_default())
            .round_corner(!self.no_round_corner)
            .shadow_adder(self.get_shadow_adder()?)
            .tab_width(self.tab_width)
            .highlight_lines(self.highlight_lines.clone().unwrap_or_default())
            .line_offset(self.line_offset)
            .code_pad_right(self.code_pad_right);

        Ok(formatter.build()?)
    }

    pub fn get_shadow_adder(&self) -> Result<ShadowAdder, Error> {
        Ok(ShadowAdder::new()
            .background(match &self.background_image {
                Some(path) => Background::Image(image::open(path)?.to_rgba8()),
                None => match &self.gradient {
                    Some(gradient) => Background::Gradient(gradient.clone(), self.gradient_angle),
                    None => Background::Solid(self.background),
                },
            })
            .shadow_color(self.shadow_color)
            .blur_radius(self.shadow_blur_radius)
            .pad_horiz(self.pad_horiz)
            .pad_vert(self.pad_vert)
            .offset_x(self.shadow_offset_x)
            .offset_y(self.shadow_offset_y))
    }

    pub fn get_expanded_output(&self) -> Option<PathBuf> {
        let need_expand = self.output.as_ref().map(|p| p.starts_with("~")) == Some(true);

        if let (Ok(home_dir), true) = (std::env::var("HOME"), need_expand) {
            self.output
                .as_ref()
                .map(|p| p.to_string_lossy().replacen('~', &home_dir, 1).into())
        } else {
            self.output.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_font_str, Config};
    use structopt::StructOpt;

    #[test]
    fn later_options_override_config_values() {
        let defaults = ["--theme=Catppuccin Frappe", "-o", "old.png"];
        let cli = ["--theme", "Dracula", "--theme=Nord", "--output=new.png"];
        let config =
            Config::from_iter_safe(["silicon"].iter().chain(&defaults).chain(&cli)).unwrap();

        assert_eq!(config.theme, "Nord");
        assert_eq!(config.output, Some("new.png".into()));
    }

    #[test]
    fn repeated_flags_stay_enabled() {
        let flags = [
            "silicon",
            "--no-line-number",
            "-c",
            "--no-line-number",
            "--to-clipboard",
        ];
        let config = Config::from_iter_safe(flags).unwrap();
        assert!(config.no_line_number && config.to_clipboard);
    }

    #[test]
    fn extra_files_and_conflicting_backgrounds_are_rejected() {
        assert!(Config::from_iter_safe(["silicon", "-c", "one.rs", "two.rs"]).is_err());
        let args = ["silicon", "-c", "-b", "#fff", "--gradient", "red,blue"];
        assert!(Config::from_iter_safe(args).is_err());
    }

    #[test]
    fn parse_fallback_fonts() {
        assert_eq!(
            parse_font_str("Hack; Fira Code=24.5").unwrap(),
            [("Hack".to_owned(), 26.0), ("Fira Code".to_owned(), 24.5)]
        );
    }

    #[test]
    fn reject_malformed_fonts() {
        for spec in [
            "",
            " ",
            "=20",
            "Hack;",
            "Hack;;Fira",
            "Hack=",
            "Hack=20=30",
            "Hack=abc",
            "Hack=NaN",
            "Hack=inf",
            "Hack=0",
            "Hack=-1",
        ] {
            assert!(parse_font_str(spec).is_err(), "accepted {:?}", spec);
        }
    }
}
