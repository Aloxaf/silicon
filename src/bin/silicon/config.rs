use anyhow::{Context, Error};
use arboard::Clipboard;
use colorgrad::{CatmullRomGradient, GradientBuilder};
use image::Rgba;
use silicon::formatter::{ImageFormatter, ImageFormatterBuilder};
use silicon::utils::{Background, ShadowAdder, ToRgba};
use std::ffi::{OsStr, OsString};
use std::io::{stdin, Read};
use std::num::ParseIntError;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use structopt::clap::AppSettings::{AllArgsOverrideSelf, ColoredHelp};
use structopt::StructOpt;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet, SyntaxSetBuilder};

static PLAIN_TEXT_SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let mut builder = SyntaxSetBuilder::new();
    builder.add_plain_text_syntax();
    builder.build()
});

pub fn config_file() -> Option<PathBuf> {
    std::env::var_os("SILICON_CONFIG_PATH")
        .map(PathBuf::from)
        .filter(|config_path| config_path.is_file())
        .or_else(|| silicon::directories::config_dir().map(|dir| dir.join("config")))
}

fn parse_config_args(content: &str) -> Result<Vec<OsString>, (usize, shell_words::ParseError)> {
    let mut args = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words = shell_words::split(line).map_err(|err| (idx + 1, err))?;
        args.extend(words.into_iter().map(OsString::from));
    }
    Ok(args)
}

pub fn get_args_from_config_file() -> Vec<OsString> {
    let Some(path) = config_file() else {
        return Vec::new();
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    match parse_config_args(&content) {
        Ok(args) => args,
        Err((line, err)) => {
            eprintln!(
                "[warning] Failed to parse config file {} (line {}): {}",
                path.display(),
                line,
                err
            );
            Vec::new()
        }
    }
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

fn parse_gradient_angle(s: &str) -> Result<f32, Error> {
    let angle = s.parse::<f32>()?;
    ensure!(angle.is_finite(), "Gradient angle must be finite");
    Ok(angle)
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

fn parse_selection(s: &str) -> Result<RangeInclusive<u32>, Error> {
    let number = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|&n| n > 0 && part.bytes().all(|b| b.is_ascii_digit()))
            .context("Expected a positive line number or a range like 1-3, 1- or -3")
    };
    let (start, end) = match s.split_once('-') {
        None => {
            let n = number(s)?;
            (n, n)
        }
        Some(("", end)) => (1, number(end)?),
        Some((start, "")) => (number(start)?, u32::MAX),
        Some((start, end)) => (number(start)?, number(end)?),
    };
    ensure!(start <= end, "Start line {start} exceeds end line {end}");
    Ok(start..=end)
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

    /// Gradient angle in degrees clockwise (0° left to right, 90° top to bottom)
    #[structopt(
        long,
        value_name = "ANGLE",
        default_value = "45",
        parse(try_from_str = parse_gradient_angle)
    )]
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

    /// Source lines to highlight, e.g. '1-3;4'. Unaffected by --line-offset.
    #[structopt(long, value_name = "LINES", parse(try_from_str = parse_line_range))]
    pub highlight_lines: Option<Lines>,

    /// Language name ("Rust") or extension ("rs"). Use "plain" for no highlighting.
    #[structopt(short, value_name = "LANG", long)]
    pub language: Option<String>,

    /// Pad between lines
    #[structopt(long, value_name = "PAD", default_value = "2")]
    pub line_pad: u32,

    /// Add PAD padding to the right of the code.
    #[structopt(long, value_name = "PAD", default_value = "25")]
    pub code_pad_right: u32,

    /// First displayed line number (defaults to the first selected line or 1)
    #[structopt(long, value_name = "OFFSET")]
    pub line_offset: Option<u32>,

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

    /// Select source lines (1-based, inclusive) with N, START-END, START- or -END
    #[structopt(
        long,
        value_name = "RANGE",
        allow_hyphen_values = true,
        parse(try_from_str = parse_selection)
    )]
    pub select_lines: Option<RangeInclusive<u32>>,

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

    /// Wrap long lines at this many columns (0 disables wrapping).
    #[structopt(long, value_name = "COLUMNS")]
    pub wrap_width: Option<u32>,

    /// The syntax highlight theme. It can be a theme name or path to a .tmTheme file.
    #[structopt(long, value_name = "THEME", default_value = "Dracula")]
    pub theme: String,

    /// Copy the output image to clipboard.
    #[structopt(short = "c", long)]
    pub to_clipboard: bool,

    /// Remove common indentation from the displayed lines
    #[structopt(long)]
    pub trim_indent: bool,
    // Draw a custom text on the bottom right corner
    // #[structopt(long)]
    // watermark: Option<String>,
    /// build syntax definition and theme cache
    #[structopt(long, value_name = "OUTPUT_DIR")]
    pub build_cache: Option<Option<PathBuf>>,
}

fn resolve_syntax<'a>(
    ps: &'a SyntaxSet,
    language: Option<&str>,
    path: Option<&Path>,
    code: &str,
) -> Result<(&'a SyntaxReference, &'a SyntaxSet, bool), Error> {
    let (syntax, fell_back) = match language {
        Some(language) => {
            let syntax = ps.find_syntax_by_token(language);
            ensure!(
                syntax.is_some()
                    || matches!(
                        language.to_ascii_lowercase().as_str(),
                        "txt" | "text" | "plaintext" | "plain" | "plain text"
                    ),
                "Unsupported language: {}",
                language
            );
            (syntax, false)
        }
        None => {
            // Follow syntect's filename, extension, first-line order without reopening the file.
            let filename = path.and_then(Path::file_name);
            let extension = path.and_then(Path::extension);
            let by_extension = |name: &OsStr| ps.find_syntax_by_extension(name.to_str()?);
            let syntax = filename
                .and_then(by_extension)
                .or_else(|| extension.and_then(by_extension));
            // Older caches may lack the built-in association for .txt files.
            let is_txt = extension
                .or(filename)
                .and_then(OsStr::to_str)
                .is_some_and(|name| name.eq_ignore_ascii_case("txt"));
            if syntax.is_some() || is_txt {
                (syntax, false)
            } else {
                let syntax = ps.find_syntax_by_first_line(code.lines().next().unwrap_or_default());
                (syntax, syntax.is_none())
            }
        }
    };

    if let Some(syntax) = syntax.or_else(|| ps.find_syntax_by_name("Plain Text")) {
        Ok((syntax, ps, fell_back))
    } else {
        let ps = &*PLAIN_TEXT_SYNTAXES;
        Ok((ps.find_syntax_plain_text(), ps, fell_back))
    }
}

impl Config {
    pub fn get_source_code<'a>(
        &self,
        ps: &'a SyntaxSet,
    ) -> Result<(&'a SyntaxReference, &'a SyntaxSet, String), Error> {
        let (code, path) = if self.from_clipboard {
            let mut ctx =
                Clipboard::new().map_err(|e| format_err!("failed to access clipboard: {}", e))?;
            let code = ctx
                .get_text()
                .map_err(|e| format_err!("failed to access clipboard: {}", e))?;
            (code, None)
        } else if let Some(path) = self.file.as_deref() {
            (std::fs::read_to_string(path)?, Some(path))
        } else {
            let mut code = String::new();
            stdin().read_to_string(&mut code)?;
            (code, None)
        };

        let (syntax, ps, fell_back) = resolve_syntax(ps, self.language.as_deref(), path, &code)?;
        if fell_back {
            eprintln!("[warning] Failed to detect the language. Falling back to plain text.");
        }
        Ok((syntax, ps, code))
    }

    pub fn theme(&self, ts: &ThemeSet) -> Result<Theme, Error> {
        if let Some(theme) = ts.themes.get(&self.theme) {
            Ok(theme.clone())
        } else {
            ThemeSet::get_theme(&self.theme)
                .context(format!("Cannot load the theme: {}", self.theme))
        }
    }

    fn line_numbers(&self) -> (u32, Lines) {
        let mut highlights = self.highlight_lines.clone().unwrap_or_default();
        let mut start = 1;
        if let Some(selection) = &self.select_lines {
            start = *selection.start();
            highlights.retain(|n| selection.contains(n));
            for n in &mut highlights {
                *n -= start - 1;
            }
        }
        (self.line_offset.unwrap_or(start), highlights)
    }

    pub fn get_formatter(&self) -> Result<ImageFormatter, Error> {
        let (offset, highlights) = self.line_numbers();
        let formatter = ImageFormatterBuilder::new()
            .line_pad(self.line_pad)
            .window_controls(!self.no_window_controls)
            .window_title(self.window_title.clone())
            .line_number(!self.no_line_number)
            .font(self.font.clone().unwrap_or_default())
            .round_corner(!self.no_round_corner)
            .shadow_adder(self.get_shadow_adder()?)
            .tab_width(self.tab_width)
            .wrap_width(self.wrap_width)
            .highlight_lines(highlights)
            .line_offset(offset)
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
    use super::{parse_config_args, parse_font_str, parse_selection, resolve_syntax, Config};
    use std::path::Path;
    use structopt::StructOpt;
    use syntect::{dumps, parsing::SyntaxSet};

    fn syntaxes() -> SyntaxSet {
        dumps::from_binary(include_bytes!("../../../assets/syntaxes.bin"))
    }

    #[test]
    fn parse_line_selections() {
        for (spec, expected) in [
            ("7", 7..=7),
            ("11-13", 11..=13),
            ("11-", 11..=u32::MAX),
            ("-13", 1..=13),
        ] {
            assert_eq!(parse_selection(spec).unwrap(), expected);
        }
        for spec in [
            "", "-", "0", "0-1", "1-0", "13-11", "1-2-3", "1;3", "a", "+1",
        ] {
            assert!(parse_selection(spec).is_err(), "accepted {:?}", spec);
        }
    }

    #[test]
    fn highlights_use_source_lines_even_when_renumbered() {
        let args = ["silicon", "-c", "--highlight-lines", "1;10-14"];
        let config = Config::from_iter_safe(args).unwrap();
        assert_eq!(config.line_numbers(), (1, vec![1, 10, 11, 12, 13, 14]));

        let mut args = args.to_vec();
        args.extend(["--select-lines", "11-13"]);
        let config = Config::from_iter_safe(&args).unwrap();
        assert_eq!(config.line_numbers(), (11, vec![1, 2, 3]));

        args.extend(["--line-offset", "1"]);
        let config = Config::from_iter_safe(&args).unwrap();
        assert_eq!(config.line_numbers(), (1, vec![1, 2, 3]));
    }

    #[test]
    fn explicit_plain_text_overrides_file_detection() {
        let ps = syntaxes();
        for language in ["TXT", "text", "PlainText", "plain", "Plain Text"] {
            let (syntax, _, fell_back) =
                resolve_syntax(&ps, Some(language), Some(Path::new("code.rs")), "").unwrap();
            assert_eq!((syntax.name.as_str(), fell_back), ("Plain Text", false));
        }
    }

    #[test]
    fn unknown_explicit_language_is_an_error() {
        let error = resolve_syntax(&syntaxes(), Some("rsut"), None, "").unwrap_err();
        assert_eq!(error.to_string(), "Unsupported language: rsut");
    }

    #[test]
    fn detect_language_or_fall_back_to_plain_text() {
        let ps = syntaxes();
        for (file, code, expected) in [
            (Some("code.rs"), "", ("Rust", false)),
            (Some("note.txt"), "#!/bin/bash", ("Plain Text", false)),
            (Some("LICENSE"), "MIT License", ("Plain Text", true)),
            (None, "#!/usr/bin/env python3\nprint(1)", ("Python", false)),
            (None, "plain", ("Plain Text", true)),
            (None, "plain\n#!/bin/bash\n", ("Plain Text", true)),
        ] {
            let (syntax, _, fell_back) =
                resolve_syntax(&ps, None, file.map(Path::new), code).unwrap();
            assert_eq!((syntax.name.as_str(), fell_back), expected, "{:?}", code);
        }
    }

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
    fn cli_can_disable_configured_wrapping() {
        let args = ["silicon", "-c", "--wrap-width", "80"];
        assert_eq!(Config::from_iter_safe(args).unwrap().wrap_width, Some(80));
        let cli = ["--wrap-width", "0"];
        let config = Config::from_iter_safe(args.iter().chain(&cli)).unwrap();
        assert_eq!(config.wrap_width, Some(0));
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

    #[test]
    fn parse_config_args_handles_comments_and_reports_syntax_errors() {
        let valid = "# comment\n--theme \"Solarized (light)\"\n\n--no-line-number\n";
        assert_eq!(
            parse_config_args(valid).unwrap(),
            ["--theme", "Solarized (light)", "--no-line-number"]
        );

        let broken = "--no-line-number\n# comment\n--theme \"Dracula\n";
        let (line, _) = parse_config_args(broken).unwrap_err();
        assert_eq!(line, 3);
    }
}
