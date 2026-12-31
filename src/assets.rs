use std::path::Path;

use crate::directories;
use anyhow::{anyhow, bail, Result};
use syntect::dumps;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;

const DEFAULT_SYNTAXSET: &[u8] = include_bytes!("../assets/syntaxes.bin");
const DEFAULT_THEMESET: &[u8] = include_bytes!("../assets/themes.bin");

pub struct HighlightingAssets {
    pub syntax_set: SyntaxSet,
    pub theme_set: ThemeSet,
}

impl Default for HighlightingAssets {
    fn default() -> Self {
        Self::new()
    }
}

impl HighlightingAssets {
    pub fn new() -> Self {
        Self::from_dump_file().unwrap_or_else(|_| Self::from_bundled())
    }

    /// Load only the built-in syntaxes and themes, ignoring the user's cache.
    pub fn from_bundled() -> Self {
        Self {
            syntax_set: dumps::from_binary(DEFAULT_SYNTAXSET),
            theme_set: dumps::from_binary(DEFAULT_THEMESET),
        }
    }

    pub fn from_dump_file() -> Result<Self> {
        let cache_dir = directories::cache_dir()
            .ok_or_else(|| anyhow!("Could not determine cache directory"))?;
        Self::from_dump_dir(&cache_dir)
    }

    fn from_dump_dir(cache_dir: &Path) -> Result<Self> {
        let syntax_set: SyntaxSet = dumps::from_dump_file(cache_dir.join("syntaxes.bin"))?;
        if syntax_set.find_syntax_by_name("Plain Text").is_none() {
            bail!(
                "Cached syntaxes in {} are outdated (missing Plain Text). Run `silicon --build-cache` to rebuild the cache",
                cache_dir.display()
            );
        }
        let theme_set: ThemeSet = dumps::from_dump_file(cache_dir.join("themes.bin"))?;
        Ok(Self {
            syntax_set,
            theme_set,
        })
    }

    pub fn add_from_folder<P: AsRef<Path>>(&mut self, path: P) -> Result<()> {
        let path = path.as_ref();
        let theme_dir = path.join("themes");
        if theme_dir.is_dir() {
            self.theme_set.add_from_folder(theme_dir)?;
        }
        let syntaxes_dir = path.join("syntaxes");
        if syntaxes_dir.is_dir() {
            let mut builder = self.syntax_set.clone().into_builder();
            builder.add_from_folder(syntaxes_dir, true)?;
            self.syntax_set = builder.build();
        }
        Ok(())
    }

    pub fn dump_to_file<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        dumps::dump_to_file(&self.syntax_set, path.as_ref().join("syntaxes.bin"))?;
        dumps::dump_to_file(&self.theme_set, path.as_ref().join("themes.bin"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formatter::ImageFormatterBuilder;
    use crate::utils::ToRgba;
    use syntect::easy::HighlightLines;

    #[test]
    fn builtin_themes_render_visible_code() {
        let syntaxes: SyntaxSet = dumps::from_binary(DEFAULT_SYNTAXSET);
        let themes: ThemeSet = dumps::from_binary(DEFAULT_THEMESET);
        let rust = syntaxes.find_syntax_by_token("rs").unwrap();
        let mut formatter = ImageFormatterBuilder::new()
            .line_number(false)
            .window_controls(false)
            .round_corner(false)
            .build()
            .unwrap();

        for (name, theme) in &themes.themes {
            let background = theme.settings.background.unwrap().to_rgba();
            // Exercise both default text and a syntax color without any window decorations.
            for code in ["identifier", "1234567890"] {
                let line = HighlightLines::new(rust, theme)
                    .highlight_line(code, &syntaxes)
                    .unwrap();
                let ink = line[0].0.foreground.to_rgba();
                let image = formatter.format(&[line], theme);
                let bg = image.get_pixel(0, 0);
                assert_eq!(bg[3], 255, "{} background", name);
                let visible = image
                    .pixels()
                    .filter(|p| p[3] >= 128 && (0..3).any(|i| p[i].abs_diff(bg[i]) >= 64))
                    .count();
                assert!(visible > 50, "{}: {}", name, code);

                if !matches!(name.as_str(), "ansi" | "base16" | "base16-256") {
                    assert_eq!(*bg, background, "{}", name);
                    assert!(image.pixels().any(|p| *p == ink), "{}: {}", name, code);
                }
            }
        }
    }

    #[test]
    fn from_dump_dir_rejects_outdated_cache_without_plain_text() {
        let old_dir = tempfile::tempdir().unwrap();
        let old_assets = HighlightingAssets {
            syntax_set: SyntaxSet::new(),
            theme_set: ThemeSet::new(),
        };
        old_assets.dump_to_file(old_dir.path()).unwrap();

        let err = HighlightingAssets::from_dump_dir(old_dir.path())
            .err()
            .expect("outdated cache should be rejected");
        assert!(err.to_string().contains("Plain Text"), "{}", err);
        assert!(err.to_string().contains("--build-cache"), "{}", err);

        let valid_dir = tempfile::tempdir().unwrap();
        HighlightingAssets::from_bundled()
            .dump_to_file(valid_dir.path())
            .unwrap();
        let loaded = HighlightingAssets::from_dump_dir(valid_dir.path()).unwrap();
        assert!(loaded
            .syntax_set
            .find_syntax_by_name("Plain Text")
            .is_some());
    }
}
