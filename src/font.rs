//! Ordered font families for syntax-highlighted code.
//!
//! ```
//! use silicon::font::FontCollection;
//!
//! let fonts = FontCollection::new(&[("hack", 24.0)])?;
//! assert!(FontCollection::families().contains("Hack"));
//! # Ok::<_, silicon::error::FontError>(())
//! ```
use crate::error::FontError;
use cosmic_text::{
    fontdb::{self, Database, Query},
    Align, Attrs, AttrsList, Color, Family, Font, FontSystem, Hinting, LayoutLine, Metrics,
    ShapeLine, Shaping, Style, SwashCache, Weight, Wrap,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use swash::proxy::CharmapProxy;
use syntect::highlighting::{FontStyle, Style as Token};
use unicode_properties::{EmojiStatus, UnicodeEmoji};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(feature = "colrv1")]
mod colrv1;
mod render;

static SYSTEM_FONTS: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    db
});

static HACK: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::new();
    for bytes in [
        include_bytes!("../assets/fonts/Hack-Regular.ttf").as_slice(),
        include_bytes!("../assets/fonts/Hack-Italic.ttf"),
        include_bytes!("../assets/fonts/Hack-Bold.ttf"),
        include_bytes!("../assets/fonts/Hack-BoldItalic.ttf"),
    ] {
        db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
    }
    db
});

struct Face {
    name: String,
    font: Arc<Font>,
    map: CharmapProxy,
    weight: Weight,
    style: Style,
    size: f32,
    presentation: Presentation,
}

impl Face {
    fn load(system: &mut FontSystem, id: fontdb::ID, weight: Weight, size: f32) -> Option<Self> {
        let font = system.get_font(id, weight)?;
        let face = system.db().face(id)?;
        let data = font.as_swash();
        // Cosmic only considers exact weights (or a supported variable instance)
        // for a named family. Use the closest static face before trying another family.
        let weight = match data.variations().find_by_tag(u32::from_be_bytes(*b"wght")) {
            Some(axis) if axis.min_value() <= axis.max_value() => {
                Weight(f32::from(weight.0).clamp(axis.min_value(), axis.max_value()) as u16)
            }
            _ => face.weight,
        };
        Some(Self {
            name: face.families.first()?.0.clone(),
            map: data.charmap().proxy(),
            presentation: presentation_of(data),
            font,
            weight,
            style: face.style,
            size,
        })
    }

    fn covers(&self, cluster: &str) -> bool {
        covers(self.map.materialize(&self.font.as_swash()), cluster)
    }

    fn attrs(&self, token: Token) -> Attrs<'_> {
        let c = token.foreground;
        Attrs::new()
            .family(Family::Name(&self.name))
            .weight(self.weight)
            .style(self.style)
            .metrics(Metrics::new(self.size, self.size))
            .color(Color::rgba(c.r, c.g, c.b, c.a))
            .metadata(token.font_style.contains(FontStyle::UNDERLINE) as usize)
    }
}

fn covers(map: swash::Charmap<'_>, cluster: &str) -> bool {
    cluster.chars().all(|c| {
        // Join controls, variation selectors and tag characters need no standalone glyph.
        matches!(c,
            '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}'
        ) || map.map(c) != 0
    })
}

fn presentation_of(font: swash::FontRef<'_>) -> Presentation {
    if [*b"COLR", *b"CBDT", *b"sbix"]
        .iter()
        .any(|tag| font.table(u32::from_be_bytes(*tag)).is_some())
    {
        Presentation::Emoji
    } else {
        Presentation::Text
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Presentation {
    Text,
    Emoji,
}

fn presentation(cluster: &str) -> Option<Presentation> {
    use EmojiStatus::*;
    if cluster.is_ascii() {
        return None;
    }
    if cluster.contains('\u{fe0e}') {
        return Some(Presentation::Text);
    }
    let emoji = cluster.chars().any(|c| {
        c == '\u{fe0f}'
            || matches!(
                c.emoji_status(),
                EmojiPresentation
                    | EmojiPresentationAndModifierBase
                    | EmojiPresentationAndEmojiComponent
                    | EmojiPresentationAndModifierAndEmojiComponent
            )
    }) || (cluster.contains('\u{200d}') && cluster.chars().any(|c| c.is_emoji_char()));
    emoji.then_some(Presentation::Emoji)
}

fn presentation_fallback(
    db: &Database,
    cluster: &str,
    preference: Presentation,
) -> Option<fontdb::ID> {
    // Prefer families with complete flag sequences over fonts that only map
    // individual regional indicators. Still accept other installed color fonts.
    let preferred: &[&str] = if preference == Presentation::Emoji {
        &[
            "Noto Color Emoji",
            "Apple Color Emoji",
            "Blobmoji",
            "Segoe UI Emoji",
        ]
    } else {
        &[]
    };
    let candidates = preferred.iter().filter_map(|name| {
        db.query(&Query {
            families: &[Family::Name(name)],
            ..Query::default()
        })
    });
    let regular =
        |face: &&fontdb::FaceInfo| face.weight == Weight::NORMAL && face.style == Style::Normal;
    let faces = db
        .faces()
        .filter(regular)
        .chain(db.faces().filter(|face| !regular(face)));
    candidates.chain(faces.map(|face| face.id)).find(|&id| {
        db.with_face_data(id, |data, index| {
            swash::FontRef::from_index(data, index as usize).is_some_and(|font| {
                presentation_of(font) == preference && covers(font.charmap(), cluster)
            })
        }) == Some(true)
    })
}

/// A font list in priority order, with per-family sizes in pixels.
pub struct FontCollection {
    system: FontSystem,
    faces: HashMap<(Weight, Style), Vec<Face>>,
    size: f32,
    fallback: Option<&'static LazyLock<Database>>,
    presentations: HashMap<String, Option<Face>>,
    cache: SwashCache,
    #[cfg(feature = "colrv1")]
    colr: colrv1::Cache,
}

impl Default for FontCollection {
    fn default() -> Self {
        Self::new(&[("Hack", 26.0)]).expect("bundled Hack font")
    }
}

impl FontCollection {
    /// List installed family names, including the bundled Hack family.
    pub fn families() -> BTreeSet<String> {
        SYSTEM_FONTS
            .faces()
            .flat_map(|face| &face.families)
            .filter(|(name, _)| !name.contains('\0'))
            .map(|(name, _)| name.clone())
            .chain(["Hack".to_owned()])
            .collect()
    }

    /// Match families case-insensitively. Unavailable families are skipped with
    /// a warning. An empty list, invalid size or no usable family is an error.
    pub fn new<S: AsRef<str>>(fonts: &[(S, f32)]) -> Result<Self, FontError> {
        Self::from_database(&SYSTEM_FONTS, fonts)
    }

    fn from_database<S: AsRef<str>>(
        catalog: &'static LazyLock<Database>,
        fonts: &[(S, f32)],
    ) -> Result<Self, FontError> {
        if fonts.is_empty() {
            return Err(FontError::EmptyList);
        }
        let mut db = HACK.clone();
        // Keep Cosmic's matching database small until a cluster needs system fallback.
        let mut families = Vec::new();
        for (name, size) in fonts {
            let name = name.as_ref().trim();
            if !size.is_finite() || *size <= 0.0 {
                return Err(FontError::InvalidSize {
                    family: name.to_owned(),
                    size: *size,
                });
            }
            let lower = name.to_lowercase();
            let matches = |face: &fontdb::FaceInfo| {
                face.families.iter().any(|(n, _)| n.to_lowercase() == lower)
            };
            if !db.faces().any(matches) {
                for face in catalog.faces().filter(|face| matches(face)) {
                    db.push_face_info(face.clone());
                }
            }
            let family = db
                .faces()
                .flat_map(|face| &face.families)
                .find(|(n, _)| n.to_lowercase() == lower)
                .map(|(name, _)| name.clone());
            families.push((family.unwrap_or_else(|| name.to_owned()), *size));
        }
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
        let mut system = FontSystem::new_with_locale_and_db(locale, db);
        let mut faces = HashMap::<_, Vec<Face>>::new();
        let mut primary = None;
        for (name, size) in families {
            let query = Query {
                families: &[Family::Name(&name)],
                ..Query::default()
            };
            let regular = system.db().query(&query);
            let Some(regular) = regular.filter(|id| system.get_font(*id, Weight::NORMAL).is_some())
            else {
                eprintln!("[warning] Could not load font family '{name}', skipping it");
                continue;
            };
            primary.get_or_insert(size);
            for weight in [Weight::NORMAL, Weight::BOLD] {
                for style in [Style::Normal, Style::Italic] {
                    let best = system.db().query(&Query {
                        weight,
                        style,
                        ..query
                    });
                    let candidates = faces.entry((weight, style)).or_default();
                    for id in best
                        .filter(|&id| id != regular)
                        .into_iter()
                        .chain([regular])
                    {
                        if let Some(face) = Face::load(&mut system, id, weight, size) {
                            candidates.push(face);
                        }
                    }
                }
            }
        }
        Ok(Self {
            system,
            faces,
            size: primary.ok_or(FontError::NoUsableFonts)?,
            fallback: Some(catalog),
            presentations: HashMap::new(),
            cache: SwashCache::new(),
            #[cfg(feature = "colrv1")]
            colr: colrv1::Cache::default(),
        })
    }

    fn select(&mut self, cluster: &str, flags: FontStyle) -> &Face {
        let weight = if flags.contains(FontStyle::BOLD) {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };
        let style = if flags.contains(FontStyle::ITALIC) {
            Style::Italic
        } else {
            Style::Normal
        };
        let faces = &self.faces[&(weight, style)];
        let preference = presentation(cluster);
        let mut first = None;
        for face in faces {
            if face.covers(cluster) {
                if preference.is_none_or(|p| p == face.presentation) {
                    return face;
                }
                first.get_or_insert(face);
            }
        }
        // A default emoji presentation alone needn't trigger a system scan
        // when a requested font already covers the character (e.g. Hack's ◽).
        if let Some(face) = first {
            if cluster.chars().nth(1).is_none() {
                return face;
            }
        }
        if let Some(catalog) = self.fallback.take() {
            let db = self.system.db_mut();
            let loaded: HashSet<_> = db.faces().map(|f| f.post_script_name.clone()).collect();
            for face in catalog
                .faces()
                .filter(|f| !loaded.contains(&f.post_script_name))
            {
                db.push_face_info(face.clone());
            }
        }
        if let Some(preference) = preference {
            let system = &mut self.system;
            let size = self.size;
            let preferred = self
                .presentations
                .entry(cluster.to_owned())
                .or_insert_with(|| {
                    let id = presentation_fallback(system.db(), cluster, preference)?;
                    Face::load(system, id, Weight::NORMAL, size)
                });
            if let Some(face) = preferred {
                return face;
            }
        }
        // For other scripts Cosmic applies its platform and script fallback lists.
        first.unwrap_or(&faces[0])
    }

    pub(crate) fn column_width(&mut self) -> f32 {
        for cell in ["0", " "] {
            if self.faces[&(Weight::NORMAL, Style::Normal)][0].covers(cell) {
                let width = self.layout(&[(Token::default(), cell)], "").w;
                if width > 0.0 {
                    return width;
                }
            }
        }
        self.size * 0.6
    }

    pub(crate) fn layout(&mut self, tokens: &[(Token, &str)], tab: &str) -> LayoutLine {
        self.layout_lines(tokens, tab, None)
            .pop()
            .expect("unwrapped layout always includes an empty line")
    }

    pub(crate) fn layout_lines(
        &mut self,
        tokens: &[(Token, &str)],
        tab: &str,
        max_width: Option<f32>,
    ) -> Vec<LayoutLine> {
        let mut text = String::new();
        let mut spans = Vec::with_capacity(tokens.len());
        for &(style, part) in tokens {
            for c in part.chars() {
                match c {
                    '\t' => text.push_str(tab),
                    // A ShapeLine must be one bidi paragraph, even for mixed RTL/LTR input.
                    '\n'
                    | '\r'
                    | '\u{b}'
                    | '\u{c}'
                    | '\u{1c}'..='\u{1e}'
                    | '\u{85}'
                    | '\u{2028}'
                    | '\u{2029}' => (),
                    _ => text.push(c),
                }
            }
            spans.push((text.len(), style));
        }

        // Use the style at the start of a grapheme, even if a syntax boundary
        // cuts through a combining sequence. Coalesce runs before allocating attributes.
        let mut attrs = AttrsList::new(&Attrs::new());
        let mut span = 0;
        let mut previous = None;
        for (i, cluster) in text.grapheme_indices(true) {
            while i >= spans[span].0 {
                span += 1;
            }
            let token = spans[span].1;
            let face = self.select(cluster, token.font_style);
            let key = (face.font.id(), face.weight, token);
            if previous != Some(key) {
                // A later span replaces only the tail of this one.
                attrs.add_span(i..text.len(), &face.attrs(token));
                previous = Some(key);
            }
        }
        let mut line = ShapeLine::new(&mut self.system, &text, &attrs, Shaping::Advanced, 4);
        let Some(width) = max_width else {
            return line.layout(self.size, None, Wrap::None, None, None, Hinting::Disabled);
        };
        keep_indent_with_word(&mut line, self.size, width);
        let mut rows = line.layout(
            self.size,
            Some(width),
            Wrap::WordOrGlyph,
            Some(Align::Left),
            None,
            Hinting::Disabled,
        );
        rows.dedup_by(rejoin_cluster);
        if line.rtl {
            // Cosmic emits glyphs right to left, even in embedded LTR runs.
            // Align oversized glyphs and both rows of a rejoined cluster to the left.
            for row in &mut rows {
                let mut x = 0.0;
                for glyph in row.glyphs.iter_mut().rev() {
                    glyph.x = x;
                    x += glyph.w;
                }
            }
        }
        rows
    }
}

// Cosmic treats each leading space as a word break. Keep the indent with the
// first word so an oversized word doesn't leave a row of just spaces behind.
fn keep_indent_with_word(line: &mut ShapeLine, size: f32, width: f32) {
    let Some(span) = line.spans.first_mut() else {
        return;
    };
    if line.rtl || span.level.is_rtl() {
        return;
    }
    let words = &mut span.words;
    let indent = words.iter().take_while(|word| word.blank).count();
    if indent == 0 {
        return;
    }
    // Reserve room for at least the first glyph. On whitespace-only lines,
    // keep the last space as the word so the line still occupies one row.
    let first = indent.min(words.len() - 1);
    let mut used = words[first].glyphs.first().map_or(0.0, |g| g.width(size));
    let mut glyphs: Vec<_> = words
        .drain(..first)
        .flat_map(|word| word.glyphs)
        .take_while(|g| {
            used += g.width(size);
            used <= width
        })
        .collect();
    glyphs.append(&mut words[0].glyphs);
    words[0].glyphs = glyphs;
}

// Glyph wrapping can split a single cluster, e.g. a flag rendered as two
// regional indicators, or an oversized emoji and its variation selector.
fn rejoin_cluster(next: &mut LayoutLine, prev: &mut LayoutLine) -> bool {
    let Some(last) = prev.glyphs.last() else {
        return false;
    };
    let split = next
        .glyphs
        .iter()
        .take_while(|g| g.start == last.start)
        .count();
    if split == 0 {
        return false;
    }
    let mut moved = 0.0;
    for mut glyph in next.glyphs.drain(..split) {
        glyph.x += prev.w;
        moved += glyph.w;
        prev.glyphs.push(glyph);
    }
    prev.w += moved;
    if next.glyphs.is_empty() {
        prev.max_ascent = prev.max_ascent.max(next.max_ascent);
        prev.max_descent = prev.max_descent.max(next.max_descent);
        return true;
    }
    next.w -= moved;
    for glyph in &mut next.glyphs {
        glyph.x -= moved;
    }
    false
}

#[cfg(test)]
mod tests;
