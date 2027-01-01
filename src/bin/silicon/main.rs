#[macro_use]
extern crate anyhow;

use anyhow::Error;
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::env;
use std::fmt::Display;
use std::io::{self, Cursor, Write};
use std::path::Path;
use std::process::ExitCode;
use structopt::StructOpt;
use syntect::easy::HighlightLines;

#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

mod config;
mod snippet;
use crate::config::{config_file, get_args_from_config_file, Config};
use silicon::assets::HighlightingAssets;

#[cfg(target_os = "linux")]
pub fn dump_image_to_clipboard(image: RgbaImage) -> Result<(), Error> {
    let is_wayland = std::env::var("XDG_SESSION_TYPE").ok().as_deref() == Some("wayland");
    let (program, args, tip): (&str, &[&str], &str) = if is_wayland {
        (
            "wl-copy",
            &["--type", "image/png"],
            " (Tip: do you have wl-copy installed ?)",
        )
    } else {
        (
            "xclip",
            &["-sel", "clip", "-t", "image/png"],
            " (Tip: do you have xclip installed ?)",
        )
    };

    let mut cursor = Cursor::new(Vec::new());
    image.write_to(&mut cursor, ImageFormat::Png)?;

    let mut command = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format_err!("Failed to copy image to clipboard: {}{}", e, tip))?;

    {
        let mut stdin = command.stdin.take().unwrap();
        stdin.write_all(cursor.get_ref())?;
    }

    let status = command
        .wait()
        .map_err(|e| format_err!("Failed to copy image to clipboard: {}", e))?;
    if !status.success() {
        return Err(format_err!(
            "Failed to copy image to clipboard: {} exited with {}",
            program,
            status
        ));
    }

    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn dump_image_to_clipboard(image: RgbaImage) -> Result<(), Error> {
    let (width, height) = image.dimensions();
    let image_data = arboard::ImageData {
        width: width as usize,
        height: height as usize,
        bytes: image.into_raw().into(),
    };

    let mut ctx =
        arboard::Clipboard::new().map_err(|e| format_err!("Couldn't open clipboard: {}", e))?;
    ctx.set_image(image_data)
        .map_err(|e| format_err!("Failed to copy image to clipboard: {}", e))?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn dump_image_to_clipboard(_image: RgbaImage) -> Result<(), Error> {
    Err(format_err!(
        "This feature hasn't been implemented for your system"
    ))
}

fn print_lines(lines: impl IntoIterator<Item = impl Display>) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    for line in lines {
        match writeln!(stdout, "{}", line) {
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => break,
            result => result?,
        }
    }
    Ok(())
}

fn load_highlighting_assets() -> HighlightingAssets {
    match HighlightingAssets::from_dump_file() {
        Ok(assets) => assets,
        Err(err) => {
            let has_cache = silicon::directories::cache_dir().is_some_and(|dir| {
                dir.join("syntaxes.bin").exists() || dir.join("themes.bin").exists()
            });
            if has_cache {
                eprintln!(
                    "[warning] {}. Falling back to built-in syntaxes and themes.",
                    err
                );
            }
            HighlightingAssets::from_bundled()
        }
    }
}

fn save_image(image: RgbaImage, path: &Path) -> Result<(), Error> {
    let format = ImageFormat::from_path(path)?;
    let mut encoded = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut encoded, format)?;
    std::fs::write(path, encoded.into_inner())?;
    Ok(())
}

fn run() -> Result<(), Error> {
    let mut args = get_args_from_config_file();
    let mut args_cli = std::env::args_os();
    args.insert(0, args_cli.next().unwrap());
    args.extend(args_cli);
    let config: Config = Config::from_iter(args);

    if let Some(output_dir) = config.build_cache {
        let config_dir = silicon::directories::config_dir();
        let cwd = env::current_dir()?;
        let mut ha = HighlightingAssets::from_bundled();
        if let Some(config_dir) = config_dir.as_deref() {
            ha.add_from_folder(config_dir)?;
        }
        let same_dir = config_dir.as_deref().is_some_and(|config_dir| {
            match (cwd.canonicalize(), config_dir.canonicalize()) {
                (Ok(cwd), Ok(config_dir)) => cwd == config_dir,
                _ => cwd == config_dir,
            }
        });
        if !same_dir {
            ha.add_from_folder(cwd)?;
        }
        let output_dir = match output_dir {
            Some(dir) => dir,
            None => silicon::directories::cache_dir()
                .ok_or_else(|| format_err!("Could not determine cache directory"))?,
        };
        std::fs::create_dir_all(&output_dir).map_err(|e| {
            format_err!(
                "Failed to create cache directory {}: {}",
                output_dir.display(),
                e
            )
        })?;
        return ha.dump_to_file(&output_dir);
    }

    if config.list_fonts {
        return print_lines(silicon::font::FontCollection::families());
    } else if config.config_file {
        let path =
            config_file().ok_or_else(|| format_err!("Could not determine config file path"))?;
        return print_lines([path.display()]);
    }

    let ha = load_highlighting_assets();
    let (ps, ts) = (ha.syntax_set, ha.theme_set);
    if config.list_themes {
        return print_lines(ts.themes.keys());
    }

    let (syntax, syntax_set, code) = config.get_source_code(&ps)?;

    let theme = config.theme(&ts)?;

    let mut highlight = snippet::highlight(
        &code,
        HighlightLines::new(syntax, &theme),
        syntax_set,
        config.select_lines.as_ref(),
    )?;
    let tab;
    if config.trim_indent {
        tab = " ".repeat(config.tab_width.into());
        snippet::trim_indent(&mut highlight, &tab);
    }

    let mut formatter = config.get_formatter()?;

    let image = formatter.format(&highlight, &theme);

    if config.to_clipboard {
        dump_image_to_clipboard(image)?;
    } else {
        let path = config.get_expanded_output().unwrap();
        save_image(image, &path)
            .map_err(|e| format_err!("Failed to save image to {}: {}", path.display(), e))?;
    }

    Ok(())
}

fn main() -> ExitCode {
    env_logger::init();

    if let Err(e) = run() {
        eprintln!("[error] {}", e);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
