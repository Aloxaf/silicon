# Silicon

[![Crates.io](https://img.shields.io/crates/v/silicon.svg)](https://crates.io/crates/silicon)
[![Documentation](https://docs.rs/silicon/badge.svg)](https://docs.rs/silicon)
[![CI](https://github.com/Aloxaf/silicon/workflows/CI/badge.svg)](https://github.com/Aloxaf/silicon/actions?query=workflow%3ACI)
![License](https://img.shields.io/crates/l/silicon.svg)

Silicon is an alternative to [Carbon](https://github.com/dawnlabs/carbon) implemented in Rust.

It can render your source code into a beautiful image.

<img width="66%" src="example/example.png">

## Why Silicon

Carbon is a wonderful tool to create a beautiful image of your source code.

But it is a web application, which brings the following disadvantages:
 - Cannot work without Internet & browser.
 - Doesn't work well with shell. (Although there is _carbon-now-cli_, its experience is not very good, especially when the network is not so good.)

However, Silicon doesn't have these problems.
It's is implemented in Rust and can work without browser & Internet.

Silicon can render your source code on the fly while _carbon-now-cli_ takes several seconds on it.

## Disadvantages

It's not as beautiful as Carbon...

## Install

### Cargo

```bash
cargo install silicon
```

To build without COLRv1 color emoji support:

```bash
cargo install silicon --no-default-features --features bin
```

### AUR

Silicon is available in the official repository:

```bash
pacman -S silicon
```

### Homebrew

You can install Silicon using [Homebrew](https://brew.sh):

```bash
brew install silicon
```

## Dependencies

On Linux, `--to-clipboard` requires `wl-copy` (Wayland) or `xclip` (X11).

## Examples

Read code from file

```bash
silicon main.rs -o main.png 
```

Read code from clipboard, and copy the result image to clipboard

```bash
silicon --from-clipboard -l rs --to-clipboard
```

Specify a fallback font list and their size (default 26 px, use `--list-fonts` to list installed fonts)

```bash
silicon -o main.png -l bash -f 'Hack; SimSun=31; code2000' <<EOF
echo Hello
echo 你好
echo ∠( ᐛ 」∠)＿
EOF
```

Highlight specified line

```bash
silicon main.rs -o main.png --highlight-lines '1;3-4'
```

Wrap long lines at 80 columns (use `--wrap-width 0` to override wrapping in your config)

```bash
silicon main.rs -o main.png --wrap-width 80
```

Render lines 11 through 13, highlight line 12 and remove common indentation

```bash
silicon main.rs -o snippet.png --select-lines 11-13 --highlight-lines 12 --trim-indent
```

Use `--select-lines 11` for a single line, `--select-lines 11-` to read to the end,
or `--select-lines -13` to read from the start. Add `--line-offset 1` to restart
numbering at 1. Highlights always refer to the original source lines.

Custom the image

```bash
silicon ./target/test.rs -o test.png \
    --shadow-color '#555' --background '#fff' \
    --shadow-blur-radius 30 --no-window-controls
```

Transparent background

The color can be `#RGB[A]` or `#RRGGBB[AA]`

```bash
silicon ./target/test.rs -o test.png --background '#fff0'
```

Show a window title. Add `--center-title` to center it across the window.

```bash
silicon ./target/test.rs -o test.png --window-title "target/test.rs"
```

see `silicon --help` for detail

## Adding new syntaxes / themes

Put `.sublime-syntax` files in `syntaxes/` and `.tmTheme` files in `themes/`
next to Silicon's default config file. Run `silicon --config-file` to find it
with `SILICON_CONFIG_PATH` unset. Either subdirectory can be omitted.

Run `silicon --build-cache` from any directory. Each rebuild starts with the
built-in syntaxes and themes, then loads Silicon's config directory, followed
by `syntaxes/` and `themes/` in the current working directory. Local files take
precedence for matching syntax extensions and theme names. To remove a custom
syntax or theme, delete its file and rebuild.

By default, Silicon writes `syntaxes.bin` and `themes.bin` to its cache
directory. Set `SILICON_CACHE_PATH` to change where Silicon reads and writes
the cache. `silicon --build-cache <OUTPUT_DIR>` changes only the destination
for that build.

## Configuration file

You can write some common args to `silicon --config-file`.

Example:
```shell
# enable shadow
--shadow-color '#555'
--background '#fff'
--shadow-blur-radius 30
--no-window-controls
```

# Related projects

- [vim-silicon](https://github.com/segeljakt/vim-silicon)
- [silicon.el](https://github.com/iensu/silicon-el)
- [silicon.lua](https://github.com/narutoxy/silicon.lua)
