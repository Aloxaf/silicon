use super::*;
use image::{Rgba, RgbaImage};
use syntect::highlighting::Color as Foreground;

// Tiny purpose-built fonts with rectangular glyphs. Both have an fi ligature.
// Only Silicon Color has B, a wght axis, a red COLRv0 smile and a COLRv1
// heart painted with 50% of the current foreground.
fn fonts(families: &[(&str, f32)]) -> FontCollection {
    static CATALOG: LazyLock<Database> = LazyLock::new(|| {
        let mut db = Database::new();
        for data in [
            include_bytes!("../../tests/fonts/SiliconText.ttf").as_slice(),
            include_bytes!("../../tests/fonts/SiliconColor.ttf"),
        ] {
            db.load_font_source(fontdb::Source::Binary(Arc::new(data)));
        }
        db
    });
    FontCollection::from_database(&CATALOG, families).unwrap()
}

fn paint(fonts: &mut FontCollection, line: &LayoutLine, background: [u8; 4]) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(100, 60, Rgba(background));
    fonts.draw(&mut image, 0, 45, line);
    image
}

#[test]
fn empty_or_unusable_font_lists_are_rejected() {
    assert!(matches!(
        FontCollection::new::<&str>(&[]),
        Err(FontError::EmptyList)
    ));
    assert!(matches!(
        FontCollection::new(&[("Hack", f32::NAN)]),
        Err(FontError::InvalidSize { .. })
    ));
}

#[test]
fn bundled_hack_needs_no_system_fonts_for_covered_characters() {
    static UNAVAILABLE: LazyLock<Database> = LazyLock::new(|| panic!("scanned system fonts"));
    let mut fonts = FontCollection::from_database(&UNAVAILABLE, &[("hAcK", 26.0)]).unwrap();
    let line = fonts.layout(&[(Token::default(), "let x = '◽';\r\n")], " ");
    assert!(line.glyphs.iter().all(|g| g.glyph_id != 0));
}

#[test]
fn mixed_directions_stay_in_one_paragraph() {
    let mut fonts = FontCollection::default();
    for separator in [
        "\r", "\n", "\r\n", "\u{1c}", "\u{1d}", "\u{1e}", "\u{85}", "\u{2028}", "\u{2029}",
    ] {
        let text = format!("abc{separator}שלום");
        let line = fonts.layout(&[(Token::default(), &text)], " ");
        assert!(line.glyphs.iter().any(|g| g.level.is_rtl()));
        assert!(line.glyphs.iter().any(|g| g.level.is_ltr()));
    }
}

#[test]
fn syntax_boundaries_preserve_ligatures_and_graphemes() {
    let normal = Token::default();
    let other = Token {
        foreground: Foreground::WHITE,
        font_style: FontStyle::UNDERLINE,
        ..normal
    };
    let mut fonts = fonts(&[("silicon text", 30.0), ("Silicon Color", 31.0)]);
    let ligature = fonts.layout(&[(normal, "f"), (other, "i")], " ");
    assert_eq!(ligature.glyphs.len(), 1);
    assert_eq!(
        ligature.glyphs[0].glyph_id,
        fonts.layout(&[(normal, "fi")], " ").glyphs[0].glyph_id
    );
    let underlined = fonts.layout(&[(other, "f"), (other, "i")], " ");
    let ink = paint(&mut fonts, &underlined, [0; 4]);
    assert!(ink
        .rows()
        .skip(46)
        .any(|row| row.take(underlined.w as usize).all(|p| p[3] > 0)));
    let mut hack = FontCollection::default();
    let split = hack.layout(&[(normal, "e"), (other, "\u{301}")], " ");
    let whole = hack.layout(&[(normal, "é")], " ");
    assert_eq!(
        paint(&mut hack, &split, [0; 4]),
        paint(&mut hack, &whole, [0; 4])
    );
    let emoji = fonts.layout(&[(normal, "👩"), (other, "\u{200d}💻")], " ");
    assert_eq!(emoji.glyphs.len(), 1);
    assert_eq!(emoji.glyphs[0].font_size, 31.0);
}

#[test]
fn family_priority_precedes_weight_and_style() {
    let mut fonts = fonts(&[("SILICON TEXT", 22.0), ("Silicon Color", 31.0)]);
    let style = Token {
        font_style: FontStyle::BOLD | FontStyle::ITALIC,
        ..Token::default()
    };
    let line = fonts.layout(&[(style, "AB")], " ");
    let sizes: Vec<_> = line.glyphs.iter().map(|g| g.font_size).collect();
    assert_eq!(sizes, [22.0, 31.0]);
    assert_eq!(line.glyphs[0].font_weight, Weight::NORMAL);
    assert_eq!(line.glyphs[1].font_weight, Weight::BOLD);
}

#[test]
fn variable_weight_changes_both_advance_and_ink() {
    let mut fonts = fonts(&[("Silicon Color", 40.0)]);
    let regular = Token::default();
    let bold = Token {
        font_style: FontStyle::BOLD,
        ..regular
    };
    let normal = fonts.layout(&[(regular, "A")], " ");
    let heavy = fonts.layout(&[(bold, "A")], " ");
    assert!(heavy.w > normal.w);
    let ink = |image: RgbaImage| image.pixels().filter(|p| p[3] > 0).count();
    assert!(ink(paint(&mut fonts, &heavy, [0; 4])) > ink(paint(&mut fonts, &normal, [0; 4])));
}

#[test]
fn emoji_presentation_respects_text_selectors() {
    let mut fonts = fonts(&[("Silicon Text", 20.0), ("Silicon Color", 32.0)]);
    for (text, size) in [
        ("❤︎", 20.0),
        ("❤️", 32.0),
        ("😀", 32.0),
        ("😀︎", 20.0),
        ("👩🏽", 32.0),
        ("🇨🇳", 32.0),
    ] {
        let line = fonts.layout(&[(Token::default(), text)], " ");
        assert!(
            line.glyphs.iter().all(|g| g.font_size == size),
            "{:?}",
            text
        );
    }
}

#[test]
fn mask_and_color_layers_apply_foreground_opacity_once() {
    let mut fonts = fonts(&[("Silicon Color", 40.0)]);
    let style = Token {
        foreground: Foreground {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        },
        ..Token::default()
    };
    let cases = [
        ("A", 128u8),
        ("😀", 64),
        #[cfg(feature = "colrv1")]
        ("❤", 64),
    ];
    for (text, alpha) in cases {
        let line = fonts.layout(&[(style, text)], " ");
        let clear = paint(&mut fonts, &line, [0; 4]);
        let pixel = clear.get_pixel(10, 32);
        assert_eq!(pixel[0], 255);
        assert!(pixel[3].abs_diff(alpha) <= 1);
        let half = paint(&mut fonts, &line, [0, 0, 255, 128]);
        let expected = if alpha == 128 {
            [170, 0, 85, 192]
        } else {
            [102, 0, 153, 160]
        };
        for (&channel, value) in half.get_pixel(10, 32).0.iter().zip(expected) {
            assert!(channel.abs_diff(value) <= 2, "{:?}", half.get_pixel(10, 32));
        }
    }
}

#[cfg(feature = "colrv1")]
#[test]
fn colrv1_uses_current_foreground_and_variable_outline() {
    let mut fonts = fonts(&[("Silicon Color", 40.0)]);
    for (r, b) in [(255, 0), (0, 255), (255, 0)] {
        let style = Token {
            foreground: Foreground { r, g: 0, b, a: 128 },
            ..Token::default()
        };
        let line = fonts.layout(&[(style, "❤")], " ");
        let image = paint(&mut fonts, &line, [0; 4]);
        assert_eq!(image.get_pixel(10, 32).0, [r, 0, b, 64]);
        assert_eq!(image.get_pixel(20, 32)[3], 0);
        let heavy = fonts.layout(
            &[(
                Token {
                    font_style: FontStyle::BOLD,
                    ..style
                },
                "❤",
            )],
            " ",
        );
        let image = paint(&mut fonts, &heavy, [0; 4]);
        assert_eq!(image.get_pixel(20, 32).0, [r, 0, b, 64]);
    }
}

#[test]
fn automatic_emoji_fallback_uses_the_primary_size() {
    let mut fonts = fonts(&[("Hack", 40.0)]);
    for (text, family) in [
        ("❤\u{fe0e}", "Silicon Text"),
        ("❤\u{fe0f}", "Silicon Color"),
        ("😀", "Silicon Color"),
        ("👩\u{200d}💻", "Silicon Color"),
        ("🇨🇳", "Silicon Color"),
    ] {
        let line = fonts.layout(&[(Token::default(), text)], " ");
        let first = &line.glyphs[0];
        assert_eq!(first.font_size, 40.0);
        assert_eq!(
            fonts.system.db().face(first.font_id).unwrap().families[0].0,
            family,
            "{:?}",
            text
        );
    }
}

#[test]
fn wrapping_keeps_ligatures_and_emoji_intact() {
    let mut fonts = fonts(&[("Silicon Text", 24.0), ("Silicon Color", 40.0)]);
    let plain = Token::default();
    let other = Token {
        font_style: FontStyle::UNDERLINE,
        ..plain
    };
    for (left, right) in [
        ("f", "i"),
        ("👩", "\u{200d}💻"),
        ("🇨", "🇳"),
        ("❤", "\u{fe0f}"),
    ] {
        let rows = fonts.layout_lines(
            &[(plain, "A"), (plain, left), (other, right)],
            "",
            Some(1.0),
        );
        let whole = fonts.layout(&[(plain, &format!("{left}{right}"))], "");
        assert_eq!(rows.len(), 2, "{left}{right}");
        assert_eq!(rows[1].w, whole.w);
        assert_eq!(
            paint(&mut fonts, &rows[1], [0; 4]),
            paint(&mut fonts, &whole, [0; 4])
        );
    }
}

#[test]
fn wrapped_rtl_clusters_stay_inside_their_rows() {
    let mut fonts = fonts(&[("Silicon Text", 24.0), ("Silicon Color", 40.0)]);
    // Only one of the flag's two glyphs fits beside the first letter.
    let rows = fonts.layout_lines(&[(Token::default(), "ש🇨🇳ב12")], "", Some(44.0));
    assert_eq!(rows.len(), 3);
    for row in rows {
        let mut right = row.w;
        for glyph in row.glyphs {
            assert!(glyph.x >= 0.0 && glyph.x + glyph.w <= right + 0.001);
            right = glyph.x;
        }
    }
}

#[test]
fn generic_families_resolve_from_database_or_fall_back_to_bundled_hack() {
    static CONFIGURED: LazyLock<Database> = LazyLock::new(|| {
        let mut db = Database::new();
        for data in [
            include_bytes!("../../tests/fonts/SiliconText.ttf").as_slice(),
            include_bytes!("../../tests/fonts/SiliconColor.ttf"),
        ] {
            db.load_font_source(fontdb::Source::Binary(Arc::new(data)));
        }
        db.set_monospace_family("Silicon Text");
        db.set_serif_family("Silicon Color");
        db
    });
    let mut configured =
        FontCollection::from_database(&CONFIGURED, &[("MONOSPACE", 24.0), ("Serif", 30.0)])
            .unwrap();
    let line = configured.layout(&[(Token::default(), "AB")], " ");
    let sizes: Vec<_> = line.glyphs.iter().map(|g| g.font_size).collect();
    assert_eq!(sizes, [24.0, 30.0]);
    assert_eq!(
        configured
            .system
            .db()
            .face(line.glyphs[0].font_id)
            .unwrap()
            .families[0]
            .0,
        "Silicon Text"
    );
    assert_eq!(
        configured
            .system
            .db()
            .face(line.glyphs[1].font_id)
            .unwrap()
            .families[0]
            .0,
        "Silicon Color"
    );

    static MINIMAL: LazyLock<Database> = LazyLock::new(Database::new);
    let mut fallback = FontCollection::from_database(&MINIMAL, &[("monospace", 22.0)]).unwrap();
    let line = fallback.layout(&[(Token::default(), "A")], " ");
    assert_eq!(line.glyphs[0].font_size, 22.0);
    assert_eq!(
        fallback
            .system
            .db()
            .face(line.glyphs[0].font_id)
            .unwrap()
            .families[0]
            .0,
        "Hack"
    );
    assert!(matches!(
        FontCollection::from_database(&MINIMAL, &[("serif", 22.0)]),
        Err(FontError::NoUsableFonts)
    ));
    assert!(matches!(
        FontCollection::from_database(&MINIMAL, &[("__silicon_unknown_font__", 22.0)]),
        Err(FontError::NoUsableFonts)
    ));
}
