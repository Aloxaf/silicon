# Changelog

## [Unreleased](https://github.com/Aloxaf/silicon/compare/v0.6.0...HEAD)

<!-- Add user-visible changes here in the PR that introduces them. Omit empty sections.
At release time, move the entries under a dated version, update the comparison
links and use that version's entries for the GitHub release notes. -->

### Added

- `--center-title` centers the window title, leaving room for the window
  controls on the left. ([#271](https://github.com/Aloxaf/silicon/issues/271))

### Fixed

- CSS generic font families (`monospace`, `serif`, `sans-serif`, `cursive`,
  `fantasy`) now resolve properly instead of failing to load, honoring
  Fontconfig rules via `fc-match` on Unix systems with a pure-Rust fallback.
  ([#297](https://github.com/Aloxaf/silicon/pull/297))
- `--highlight-lines` now darkens the highlight on light themes such as `GitHub`
  instead of saturating to white. ([#299](https://github.com/Aloxaf/silicon/pull/299))
- Plain-text rendering works with older caches that lack a plain-text syntax,
  while preserving cached custom syntaxes and themes. ([#299](https://github.com/Aloxaf/silicon/pull/299))
- Saving to an unsupported image format no longer truncates an existing output
  file, and write errors are no longer silently ignored when saving images. ([#299](https://github.com/Aloxaf/silicon/pull/299))
- Empty color values (such as `--background ""`) now return an error instead of
  panicking. ([#299](https://github.com/Aloxaf/silicon/pull/299))
- Malformed config files now print a warning to stderr instead of being
  silently ignored. ([#299](https://github.com/Aloxaf/silicon/pull/299))
- Read-only or unavailable `HOME` environments no longer panic on read-only
  commands or rendering; cache directories are only created when running
  `--build-cache`. ([#299](https://github.com/Aloxaf/silicon/pull/299))

## [0.6.0](https://github.com/Aloxaf/silicon/releases/tag/v0.6.0) - 2026-12-31

You can now render part of a file and keep the original line numbers. Try this
from the Silicon repository to capture just the `match` expression in the
factorial example.

```sh
silicon example/example.rs --select-lines 2-5 --trim-indent --highlight-lines 4 -o snippet.png
```

Silicon removes the indentation shared by the selected lines. It reads the
preceding lines too, so it knows if your snippet starts inside a comment or
string. To start numbering at 1, add `--line-offset 1`. The highlight still
lands on line 4 of the source file. ([#291](https://github.com/Aloxaf/silicon/pull/291))

### Added

- `--wrap-width 80` wraps long lines at 80 columns. Wrapping is off by default.
  Use `--wrap-width 0` to disable it for one command. ([#290](https://github.com/Aloxaf/silicon/pull/290))
- `--gradient '#c4e0ff, #ccb8ff' --gradient-angle 90` draws a top-to-bottom
  gradient. If your config sets `--background` or `--background-image`, remove
  that option first. ([#270](https://github.com/Aloxaf/silicon/pull/270), [#293](https://github.com/Aloxaf/silicon/pull/293))
- `--code-pad-right` sets the space between the code and the right edge of the
  window. ([#245](https://github.com/Aloxaf/silicon/pull/245))

### Changed

- Silicon now uses cosmic-text and Swash. You no longer need HarfBuzz to
  build it. Ligatures can span syntax tokens, and fonts with COLRv1 glyphs
  can display emoji in color. Text spacing and image dimensions may change. ([#287](https://github.com/Aloxaf/silicon/pull/287))
- Command-line values override the same option in your config. You can keep
  a default theme there and pick another one for a single image. ([#286](https://github.com/Aloxaf/silicon/pull/286))
- If Silicon can't detect the language, it renders plain text. Use `-l plain`
  to skip detection. ([#288](https://github.com/Aloxaf/silicon/pull/288))
- `--build-cache` loads syntaxes and themes from the config directory, then
  the working directory. Local definitions take precedence. ([#289](https://github.com/Aloxaf/silicon/pull/289))

### Fixed

- On Linux, `--to-clipboard` now reports an error if `wl-copy` or `xclip`
  exits unsuccessfully.
- Silicon skips missing fonts when another family in the list is available.
  Invalid font sizes now produce an error. ([#285](https://github.com/Aloxaf/silicon/pull/285))
- Piping `--list-fonts` into `head` no longer causes a broken pipe panic.
  Silicon also skips font names that contain a null byte. ([#285](https://github.com/Aloxaf/silicon/pull/285), [#292](https://github.com/Aloxaf/silicon/pull/292))
- The built-in `ansi`, `base16` and `base16-256` themes now render their
  terminal colors. ([#284](https://github.com/Aloxaf/silicon/pull/284))
- Shadow blur now works on images narrower than the blur radius. ([#280](https://github.com/Aloxaf/silicon/pull/280))

### Breaking changes for Rust users

- Remove the `harfbuzz` feature from your dependencies. The defaults are now
  `bin` and `colrv1`. For a library-only build, set `default-features = false`
  and enable `colrv1` if you need it.
- Drop the type parameter from `ImageFormatterBuilder`. You can still pass
  your font list to `.font(...)`.
- `ImageFormatter::format` now returns `image::RgbaImage` (image 0.25).
  `ShadowAdder::apply_to` takes `&RgbaImage` and returns `RgbaImage`.
- The `hb_wrapper` module, `ImageFont` and `font::FontStyle` are gone.
  Use `FontCollection::families()` to list fonts.
- If you match on `FontError`, the variants are now `EmptyList`, `NoUsableFonts`
  and `InvalidSize`. Exhaustive matches on `Background` need a `Gradient` arm.

This release includes the changes from [v0.5.3](https://github.com/Aloxaf/silicon/releases/tag/v0.5.3),
which was only available on GitHub.

[Full diff since 0.5.2](https://github.com/Aloxaf/silicon/compare/v0.5.2...v0.6.0) · [Earlier releases](https://github.com/Aloxaf/silicon/releases)
