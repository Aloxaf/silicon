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

#[cfg(test)]
mod tests {
    use super::*;
    use silicon::assets::HighlightingAssets;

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
}
