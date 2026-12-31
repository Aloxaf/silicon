use anyhow::Error;
use std::ops::RangeInclusive;
use syntect::easy::HighlightLines;
use syntect::highlighting::Style;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

type Line<'a> = Vec<(Style, &'a str)>;

pub fn highlight<'a>(
    code: &'a str,
    mut highlighter: HighlightLines<'_>,
    syntaxes: &SyntaxSet,
    selection: Option<&RangeInclusive<u32>>,
) -> Result<Vec<Line<'a>>, Error> {
    let start = selection.map_or(1, |r| *r.start() as usize);
    let end = selection.map_or(usize::MAX, |r| *r.end() as usize);
    let mut lines = Vec::new();
    for (i, line) in LinesWithEndings::from(code).take(end).enumerate() {
        // Earlier lines may open a multiline string or comment.
        let tokens = highlighter.highlight_line(line, syntaxes)?;
        if i + 1 >= start {
            lines.push(tokens);
        }
    }
    ensure!(
        selection.is_none() || !lines.is_empty(),
        "--select-lines: start line {} is past the end of the input",
        start
    );
    Ok(lines)
}

fn indentation(line: &Line<'_>, tab_width: usize) -> Option<usize> {
    let mut columns = 0;
    for byte in line.iter().flat_map(|(_, text)| text.bytes()) {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += tab_width,
            b'\r' | b'\n' => (),
            _ => return Some(columns),
        }
    }
    None
}

pub fn trim_indent<'a>(lines: &mut [Line<'a>], tab: &'a str) {
    let Some(common) = lines.iter().filter_map(|l| indentation(l, tab.len())).min() else {
        return;
    };
    for line in lines {
        trim_line(line, common, tab);
    }
}

fn trim_line<'a>(line: &mut Line<'a>, mut remaining: usize, tab: &'a str) {
    for (i, (style, text)) in line.iter_mut().enumerate() {
        while remaining > 0 && !text.is_empty() {
            let width = match text.as_bytes()[0] {
                b' ' => 1,
                b'\t' => tab.len(),
                _ => return,
            };
            *text = &text[1..];
            if width > remaining {
                // A cut through a tab leaves spaces in the tab's original style.
                let spaces = (*style, &tab[remaining..]);
                line.insert(i, spaces);
                return;
            }
            remaining -= width;
        }
        if remaining == 0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use silicon::assets::HighlightingAssets;
    use syntect::highlighting::FontStyle;

    #[test]
    fn selected_lines_keep_multiline_comment_styles() {
        let assets = HighlightingAssets::from_bundled();
        let ps = &assets.syntax_set;
        let rust = ps.find_syntax_by_token("rs").unwrap();
        let highlighter = || HighlightLines::new(rust, &assets.theme_set.themes["Dracula"]);
        let code = "/*\nlet x = 1;\n*/\nlet x = 1;\n";
        let full = highlight(code, highlighter(), ps, None).unwrap();
        let selected = highlight(code, highlighter(), ps, Some(&(2..=3))).unwrap();
        assert_eq!(selected, full[1..3]);
        assert_ne!(selected[0], full[3]);
    }

    #[test]
    fn trim_across_styles_and_split_tabs() {
        let plain = Style::default();
        let bold = Style {
            font_style: FontStyle::BOLD,
            ..plain
        };
        let mut lines = [
            vec![(plain, "  a\r\n")],
            vec![(plain, " "), (plain, ""), (bold, "\t"), (plain, "b\r\n")],
            vec![(plain, " \r\n")],
            vec![],
        ];
        trim_indent(&mut lines, "    ");
        assert_eq!(lines[0], [(plain, "a\r\n")]);
        lines[1].retain(|(_, text)| !text.is_empty());
        assert_eq!(lines[1], [(bold, "   "), (plain, "b\r\n")]);
        assert_eq!(lines[2], [(plain, "\r\n")]);
        assert!(lines[3].is_empty());
    }

    #[test]
    fn trim_only_ascii_indentation() {
        let style = Style::default();
        for (tab, input, expected) in [
            ("    ", ["\ta", "\t\tb"], ["a", "\tb"]),
            ("", ["\t a", "  b"], ["a", " b"]),
            ("    ", ["  \u{a0}a", "   b"], ["\u{a0}a", " b"]),
            ("    ", [" \r\n", "\t\n"], [" \r\n", "\t\n"]),
        ] {
            let mut lines = input.map(|s| vec![(style, s)]);
            trim_indent(&mut lines, tab);
            assert_eq!(lines, expected.map(|s| vec![(style, s)]));
        }
    }
}
