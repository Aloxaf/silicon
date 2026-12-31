#![cfg(feature = "bin")]

use std::fs;
use std::process::Command;

fn render(code: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let input = dir.path().join("code.txt");
    let output = dir.path().join("snippet.png");
    fs::write(&config, "").unwrap();
    fs::write(&input, code).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_silicon"))
        .env("SILICON_CONFIG_PATH", config)
        .env("SILICON_CACHE_PATH", dir.path())
        .arg(input)
        .arg("-o")
        .arg(&output)
        .args(args)
        .output()
        .unwrap();
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    Ok(fs::read(output).unwrap())
}

#[test]
fn selected_snippet_matches_manually_prepared_input() {
    let code = "skip\n  first\n\tsecond\n  third\nskip\n";
    let snippet = "first\n second\nthird\n";
    let mut args = vec![
        "--select-lines",
        "2-4",
        "--trim-indent",
        "--tab-width",
        "3",
        "--highlight-lines",
        "1;3;5",
    ];
    let selected = render(code, &args).unwrap();
    let expected = render(snippet, &["--line-offset", "2", "--highlight-lines", "2"]).unwrap();
    assert!(
        selected == expected,
        "selected snippet differs from reference"
    );

    args.extend(["--line-offset", "1"]);
    let renumbered = render(code, &args).unwrap();
    let expected = render(snippet, &["--highlight-lines", "2"]).unwrap();
    assert!(
        renumbered == expected,
        "renumbered snippet differs from reference"
    );
    assert!(renumbered != selected);
}

#[test]
fn selection_clamps_at_eof_and_rejects_missing_lines() {
    let code = "first\nsecond\n";
    assert!(render(code, &["--select-lines", "-13"]).unwrap() == render(code, &[]).unwrap());
    assert!(render(code, &["--select-lines=-1"]).unwrap() == render("first\n", &[]).unwrap());
    for (input, spec) in [
        ("", "1"),
        (code, "3-"),
        (code, "2-1"),
        (code, "0"),
        (code, "--trim-indent"),
    ] {
        let error = render(input, &["--select-lines", spec]).unwrap_err();
        assert!(error.contains("--select-lines"), "{}", error);
    }
}
