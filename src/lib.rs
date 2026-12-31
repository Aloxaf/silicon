//! Render syntax-highlighted code to an RGBA image. The default formatter uses
//! embedded Hack at 26 px and looks up installed fonts for missing characters.
//!
//! # Example
//!
//! ```
//! use syntect::easy::HighlightLines;
//! use syntect::util::LinesWithEndings;
//! use silicon::utils::ShadowAdder;
//! use silicon::formatter::ImageFormatterBuilder;
//! use silicon::assets::HighlightingAssets;
//!
//! let ha = HighlightingAssets::new();
//! let (ps, ts) = (ha.syntax_set, ha.theme_set);
//! let code = r#"fn main() {
//!     println!("Hello, world!");
//! }
//! "#;
//!
//! let syntax = ps.find_syntax_by_token("rs").unwrap();
//! let theme = &ts.themes["Dracula"];
//!
//! let mut h = HighlightLines::new(syntax, theme);
//! let highlight = LinesWithEndings::from(&code)
//!     .map(|line| h.highlight_line(line, &ps))
//!     .collect::<Result<Vec<_>, _>>()
//!     .unwrap();
//!
//! let mut formatter = ImageFormatterBuilder::new()
//!     .shadow_adder(ShadowAdder::default())
//!     .build()
//!     .unwrap();
//! let image = formatter.format(&highlight, theme);
//!
//! assert!(image.width() > 0);
//! ```
pub mod assets;
pub mod blur;
pub mod directories;
pub mod error;
pub mod font;
pub mod formatter;
pub mod utils;
