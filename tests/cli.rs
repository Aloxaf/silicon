#![cfg(feature = "bin")]

use image::{ImageFormat, ImageReader, Rgba, RgbaImage};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

struct TestEnv {
    dir: TempDir,
    config: PathBuf,
    cache: PathBuf,
}

impl TestEnv {
    fn new() -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("config");
        let cache = dir.path().join("cache");
        fs::write(&config, "")?;
        fs::create_dir_all(&cache)?;
        Ok(Self { dir, config, cache })
    }

    fn write_config(&self, content: &str) -> anyhow::Result<()> {
        fs::write(&self.config, content)?;
        Ok(())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_silicon"));
        cmd.env("SILICON_CONFIG_PATH", &self.config)
            .env("SILICON_CACHE_PATH", &self.cache);
        #[cfg(unix)]
        cmd.env("XDG_CONFIG_HOME", self.dir.path());
        cmd
    }

    fn write_stdin(stdin: &mut std::process::ChildStdin, input: &str) -> anyhow::Result<()> {
        match stdin.write_all(input.as_bytes()) {
            // Subprocess may exit early on CLI/config error before reading stdin.
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            result => Ok(result?),
        }
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> anyhow::Result<Output> {
        let mut cmd = self.command();
        cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        match stdin {
            Some(input) => {
                let mut child = cmd.stdin(Stdio::piped()).spawn()?;
                Self::write_stdin(&mut child.stdin.take().unwrap(), input)?;
                Ok(child.wait_with_output()?)
            }
            None => Ok(cmd.stdin(Stdio::null()).output()?),
        }
    }

    fn render(
        &self,
        filename: &str,
        args: &[&str],
        stdin: &str,
    ) -> anyhow::Result<(Output, PathBuf)> {
        let output_path = self.path(filename);
        let mut cmd = self.command();
        cmd.args(args)
            .arg("-o")
            .arg(&output_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        Self::write_stdin(&mut child.stdin.take().unwrap(), stdin)?;
        Ok((child.wait_with_output()?, output_path))
    }
}

fn open_rgba(path: &Path) -> anyhow::Result<RgbaImage> {
    Ok(image::open(path)?.to_rgba8())
}

fn assert_non_blank(img: &RgbaImage) {
    assert!(
        img.width() > 0 && img.height() > 0,
        "image has zero dimension"
    );
    let corner = img.get_pixel(0, 0);
    assert!(
        img.pixels().any(|px| px != corner),
        "expected rendered image to contain more than a single uniform color"
    );
}

#[test]
fn stdin_language_detection_and_fallbacks() -> anyhow::Result<()> {
    let env = TestEnv::new()?;

    // Explicit Rust syntax over stdin.
    let (out, path) = env.render("rust.png", &["-l", "rs"], "fn main() {}\n")?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("[warning]"));
    assert_non_blank(&open_rgba(&path)?);

    // Shebang detection over stdin should not emit a fallback warning.
    let (out, path) = env.render(
        "shebang.png",
        &[],
        "#!/usr/bin/env python3\nprint('hello')\n",
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("[warning]"));
    assert_non_blank(&open_rgba(&path)?);

    // Plain stdin without -l falls back to plain text with a warning.
    let (out, path) = env.render("fallback.png", &[], "hello world\n")?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("[warning]"));
    assert_non_blank(&open_rgba(&path)?);

    // Explicit plain language suppresses the fallback warning.
    let (out, path) = env.render("plain.png", &["-l", "plain"], "hello world\n")?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("[warning]"));
    assert_non_blank(&open_rgba(&path)?);

    // Unknown explicit language fails.
    let (out, _) = env.render("unknown.png", &["-l", "__unknown__"], "hello\n")?;
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Unsupported language"));

    Ok(())
}

#[test]
fn config_file_precedence_and_cross_source_conflicts() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let code = "let answer = 42;\n";

    // Baseline without config window title to verify the quoted title takes effect.
    let (out, plain_path) = env.render(
        "no-title.png",
        &[
            "-l",
            "rs",
            "--no-window-controls",
            "--pad-horiz",
            "20",
            "--pad-vert",
            "20",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let no_title_height = open_rgba(&plain_path)?.height();

    env.write_config(
        "\
# Comment line with leading hash

--background \"#112233\"
--theme \"Solarized (dark)\"
--window-title \"Config Title\"
--no-window-controls
--no-round-corner
--pad-horiz 20
--pad-vert 20
",
    )?;

    // Config options (including quoted values with spaces) take effect.
    let (out, cfg_path) = env.render("from-config.png", &["-l", "rs"], code)?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cfg_img = open_rgba(&cfg_path)?;
    assert_eq!(cfg_img.get_pixel(0, 0), &Rgba([0x11, 0x22, 0x33, 0xff]));
    // Inner top-left corner of the code window uses Solarized (dark) background (#002b36).
    assert_eq!(cfg_img.get_pixel(20, 20), &Rgba([0x00, 0x2b, 0x36, 0xff]));
    assert!(
        cfg_img.height() > no_title_height,
        "expected quoted --window-title from config to increase image height"
    );

    // CLI option overrides the same option from the config file.
    let (out, override_path) = env.render(
        "cli-override.png",
        &["-l", "rs", "--background", "#445566"],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let override_img = open_rgba(&override_path)?;
    assert_eq!(
        override_img.get_pixel(0, 0),
        &Rgba([0x44, 0x55, 0x66, 0xff])
    );

    // Cross-source mutually exclusive background options are rejected.
    let (out, _) = env.render(
        "conflict.png",
        &["-l", "rs", "--gradient", "red,blue"],
        code,
    )?;
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cannot be used with") && stderr.contains("--gradient"),
        "unexpected conflict error: {}",
        stderr
    );

    Ok(())
}

#[test]
fn output_formats_png_and_jpeg() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let code = "fn main() { println!(\"hello\"); }\n";

    let (png_out, png_path) = env.render("out.png", &["-l", "rs"], code)?;
    assert!(
        png_out.status.success(),
        "{}",
        String::from_utf8_lossy(&png_out.stderr)
    );
    let (jpg_out, jpg_path) = env.render("out.jpg", &["-l", "rs"], code)?;
    assert!(
        jpg_out.status.success(),
        "{}",
        String::from_utf8_lossy(&jpg_out.stderr)
    );

    assert_eq!(
        ImageReader::open(&png_path)?
            .with_guessed_format()?
            .format(),
        Some(ImageFormat::Png)
    );
    assert_eq!(
        ImageReader::open(&jpg_path)?
            .with_guessed_format()?
            .format(),
        Some(ImageFormat::Jpeg)
    );

    let png_img = open_rgba(&png_path)?;
    let jpg_img = open_rgba(&jpg_path)?;
    assert_eq!(png_img.dimensions(), jpg_img.dimensions());
    assert_non_blank(&png_img);
    assert_non_blank(&jpg_img);

    Ok(())
}

#[test]
fn round_corner_and_transparent_background_invariants() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let code = "let x = 1;\n";

    // Default rounded corners expose the background color at all four outer corners.
    let bg = Rgba([0xff, 0x00, 0x00, 0xff]);
    let (out, rounded_path) = env.render(
        "rounded.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
            "--background",
            "#ff0000",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rounded = open_rgba(&rounded_path)?;
    let (w, h) = rounded.dimensions();
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        assert_eq!(
            rounded.get_pixel(x, y),
            &bg,
            "rounded corner ({}, {})",
            x,
            y
        );
    }
    let window_bg = *rounded.get_pixel(w / 2, 0);
    assert_ne!(window_bg, bg);

    // --no-round-corner fills all four corners with the window background.
    let (out, square_path) = env.render(
        "square.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
            "--background",
            "#ff0000",
            "--no-round-corner",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let square = open_rgba(&square_path)?;
    assert_eq!(square.dimensions(), (w, h));
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        assert_eq!(
            square.get_pixel(x, y),
            &window_bg,
            "square corner ({}, {})",
            x,
            y
        );
    }

    // Fully transparent background keeps outer corners transparent while the window stays opaque.
    let (out, transparent_path) = env.render(
        "transparent.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "20",
            "--pad-vert",
            "20",
            "--background",
            "#00000000",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let transparent = open_rgba(&transparent_path)?;
    let (tw, th) = transparent.dimensions();
    for (x, y) in [(0, 0), (tw - 1, 0), (0, th - 1), (tw - 1, th - 1)] {
        assert_eq!(
            transparent.get_pixel(x, y)[3],
            0,
            "corner ({}, {}) alpha",
            x,
            y
        );
    }
    assert_eq!(transparent.get_pixel(tw / 2, th / 2)[3], 255);
    assert_non_blank(&transparent);

    Ok(())
}

#[test]
fn shadow_blur_and_padding_dimensions() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let code = "fn shadow() -> u32 { 7 }\n";

    let (out, base_path) = env.render(
        "base.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
            "--shadow-blur-radius",
            "0",
            "--background",
            "#ffffff",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let base = open_rgba(&base_path)?;

    let (out, padded_path) = env.render(
        "padded.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "40",
            "--pad-vert",
            "50",
            "--shadow-blur-radius",
            "0",
            "--background",
            "#ffffff",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let padded = open_rgba(&padded_path)?;

    let (out, shadowed_path) = env.render(
        "shadowed.png",
        &[
            "-l",
            "rs",
            "--pad-horiz",
            "40",
            "--pad-vert",
            "50",
            "--shadow-blur-radius",
            "20",
            "--shadow-color",
            "#000000",
            "--background",
            "#ffffff",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let shadowed = open_rgba(&shadowed_path)?;

    assert_eq!(shadowed.width(), base.width() + 80);
    assert_eq!(shadowed.height(), base.height() + 100);
    assert_eq!(padded.dimensions(), shadowed.dimensions());

    let white = Rgba([255, 255, 255, 255]);
    // Without shadow blur, the left padding strip stays pure white.
    for y in 50..(50 + base.height()) {
        for x in 0..40 {
            assert_eq!(padded.get_pixel(x, y), &white);
        }
    }
    // With blur radius 20, the shadow spreads darkened pixels into the left padding strip.
    let mut darkened = 0usize;
    for y in 50..(50 + base.height()) {
        for x in 0..40 {
            let px = shadowed.get_pixel(x, y);
            if px[0] < 250 && px[1] < 250 && px[2] < 250 && px[3] == 255 {
                darkened += 1;
            }
        }
    }
    assert!(
        darkened > 0,
        "expected diffused shadow pixels in padding region"
    );
    let near_window = shadowed.get_pixel(39, 50 + base.height() / 2);
    let far_corner = shadowed.get_pixel(0, 0);
    assert!(
        near_window[0] < far_corner[0],
        "expected shadow to be darker near the window than at the outer corner"
    );

    Ok(())
}

#[test]
fn gradient_and_background_image_modes() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let code = "let bg = true;\n";

    // Horizontal gradient from red (left) to blue (right).
    let (out, grad_path) = env.render(
        "gradient.png",
        &[
            "-l",
            "rs",
            "--gradient",
            "red, blue",
            "--gradient-angle",
            "0",
            "--pad-horiz",
            "40",
            "--pad-vert",
            "40",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let grad = open_rgba(&grad_path)?;
    let (w, h) = grad.dimensions();
    let left = grad.get_pixel(0, h / 2);
    let right = grad.get_pixel(w - 1, h / 2);
    assert!(
        left[0] > 200 && left[2] < 50,
        "left edge should be red: {:?}",
        left
    );
    assert!(
        right[2] > 200 && right[0] < 50,
        "right edge should be blue: {:?}",
        right
    );

    // Background image resized behind the code window.
    let bg_color = Rgba([0x12, 0xab, 0x34, 0xff]);
    let bg_path = env.path("bg.png");
    RgbaImage::from_pixel(16, 16, bg_color).save(&bg_path)?;
    let bg_str = bg_path.to_str().unwrap();
    let (out, img_bg_path) = env.render(
        "bg-image.png",
        &[
            "-l",
            "rs",
            "--background-image",
            bg_str,
            "--pad-horiz",
            "40",
            "--pad-vert",
            "40",
        ],
        code,
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let img_bg = open_rgba(&img_bg_path)?;
    let (bw, bh) = img_bg.dimensions();
    for (x, y) in [(0, 0), (bw - 1, 0), (0, bh - 1), (bw - 1, bh - 1)] {
        assert_eq!(
            img_bg.get_pixel(x, y),
            &bg_color,
            "background image corner ({}, {})",
            x,
            y
        );
    }
    assert_non_blank(&img_bg);

    Ok(())
}

#[test]
fn external_tmtheme_loads_and_unknown_theme_fails() -> anyhow::Result<()> {
    let env = TestEnv::new()?;
    let theme_path = env.path("custom.tmTheme");
    fs::write(
        &theme_path,
        "\
<plist version=\"1.0\"><dict>
  <key>name</key><string>CustomTestTheme</string>
  <key>settings</key><array><dict><key>settings</key><dict>
    <key>background</key><string>#102030</string>
    <key>foreground</key><string>#e0e0e0</string>
  </dict></dict></array>
</dict></plist>
",
    )?;

    let theme_str = theme_path.to_str().unwrap();
    let (out, img_path) = env.render(
        "custom-theme.png",
        &[
            "-l",
            "rs",
            "--theme",
            theme_str,
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
            "--no-round-corner",
            "--no-window-controls",
            "--no-line-number",
        ],
        "let theme = 1;\n",
    )?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let img = open_rgba(&img_path)?;
    assert_eq!(img.get_pixel(0, 0), &Rgba([0x10, 0x20, 0x30, 0xff]));
    assert_non_blank(&img);

    let (out, _) = env.render(
        "missing-theme.png",
        &["-l", "rs", "--theme", "__no_such_theme__"],
        "let theme = 1;\n",
    )?;
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Cannot load the theme"));

    Ok(())
}

#[test]
fn info_subcommands_report_themes_and_config_path() -> anyhow::Result<()> {
    let env = TestEnv::new()?;

    let themes = env.run(&["--list-themes"], None)?;
    assert!(
        themes.status.success(),
        "{}",
        String::from_utf8_lossy(&themes.stderr)
    );
    let stdout = String::from_utf8(themes.stdout)?;
    assert!(
        stdout.lines().any(|line| line == "Dracula"),
        "expected Dracula in --list-themes output"
    );

    let config_out = env.run(&["--config-file"], None)?;
    assert!(
        config_out.status.success(),
        "{}",
        String::from_utf8_lossy(&config_out.stderr)
    );
    let reported = String::from_utf8(config_out.stdout)?;
    assert_eq!(reported.trim(), env.config.to_string_lossy());

    Ok(())
}

#[cfg(unix)]
#[test]
fn list_themes_exits_cleanly_on_broken_pipe() -> anyhow::Result<()> {
    use silicon::assets::HighlightingAssets;
    use std::io::{BufRead, BufReader};
    use syntect::{
        dumps,
        highlighting::{Theme, ThemeSet},
    };

    let env = TestEnv::new()?;
    // Populate enough theme names to exceed the OS pipe buffer so closing the
    // read end after the first line deterministically triggers EPIPE.
    let mut themes = ThemeSet::new();
    for i in 0..4000 {
        themes.themes.insert(
            format!("theme-{i:04}-padding-to-exceed-pipe-buffer"),
            Theme::default(),
        );
    }
    let syntaxes = HighlightingAssets::from_bundled().syntax_set;
    dumps::dump_to_file(&syntaxes, env.cache.join("syntaxes.bin"))?;
    dumps::dump_to_file(&themes, env.cache.join("themes.bin"))?;

    let mut child = env
        .command()
        .arg("--list-themes")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut first_line = String::new();
    let bytes = stdout.read_line(&mut first_line)?;
    assert!(bytes > 0, "expected at least one line from --list-themes");
    drop(stdout);

    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "expected clean exit on broken pipe, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr on broken pipe: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    Ok(())
}

#[test]
fn list_fonts_includes_hack_and_smoke_renders_system_font() -> anyhow::Result<()> {
    let env = TestEnv::new()?;

    let fonts_out = env.run(&["--list-fonts"], None)?;
    assert!(
        fonts_out.status.success(),
        "{}",
        String::from_utf8_lossy(&fonts_out.stderr)
    );
    let stdout = String::from_utf8(fonts_out.stdout)?;
    let families: Vec<&str> = stdout.lines().collect();
    assert!(
        families.contains(&"Hack"),
        "expected bundled Hack in --list-fonts output"
    );

    let eligible = |name: &&str| {
        !name.is_empty()
            && !name.eq_ignore_ascii_case("Hack")
            && name.trim() == *name
            && !name.starts_with('-')
            && !name.contains([';', '='])
    };
    let candidate = families
        .iter()
        .copied()
        .find(|name| eligible(name) && name.starts_with(|c: char| c.is_ascii_alphabetic()))
        .or_else(|| families.iter().copied().find(eligible));

    if let Some(font) = candidate {
        // Strip chrome so assert_non_blank verifies actual code glyph rendering.
        let (out, img_path) = env.render(
            "system-font.png",
            &[
                "-l",
                "rs",
                "-f",
                font,
                "--pad-horiz",
                "0",
                "--pad-vert",
                "0",
                "--no-round-corner",
                "--no-window-controls",
                "--no-line-number",
            ],
            "fn main() {}\n",
        )?;
        assert!(
            out.status.success(),
            "rendering with system font {:?} failed: {}",
            font,
            String::from_utf8_lossy(&out.stderr)
        );
        assert_non_blank(&open_rgba(&img_path)?);
    }

    Ok(())
}
