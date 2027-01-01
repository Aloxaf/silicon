#![cfg(feature = "bin")]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct TestDir(PathBuf);

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_families_warn_and_only_fail_if_none_are_usable() {
    let path = std::env::temp_dir().join(format!("silicon-font-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let dir = TestDir(path);
    let config = dir.0.join("config");
    let output = dir.0.join("output.png");
    // Supply an empty config so that the user's preferences cannot affect the test.
    fs::File::create_new(&config).unwrap();
    let render = |fonts: &str| {
        Command::new(env!("CARGO_BIN_EXE_silicon"))
            .env("SILICON_CONFIG_PATH", &config)
            .args(["-l", "rs", "-f", fonts, "-o"])
            .arg(&output)
            .output()
            .unwrap()
    };
    let missing = "__silicon_unavailable_font__";
    let failed = render(missing);
    let success = render(&format!("{missing}; hAcK = 30"));
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("None of the requested fonts"));
    assert!(success.status.success());
    let warning = String::from_utf8_lossy(&success.stderr);
    assert!(warning.contains("[warning]") && warning.contains(missing));
}

#[test]
fn generic_monospace_family_renders_without_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let output = dir.path().join("output.png");
    fs::File::create_new(&config).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_silicon"))
        .env("SILICON_CONFIG_PATH", &config)
        .args(["-l", "rs", "-f", "monospace", "-o"])
        .arg(&output)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&result.stderr).contains("[warning]"),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(fs::metadata(&output).unwrap().len() > 0);
}

#[cfg(target_os = "linux")]
#[test]
fn generic_family_honors_fontconfig_match_rules_and_falls_back_without_fc_match() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    fs::File::create_new(&config).unwrap();

    // Pure-Rust fallback must still resolve `monospace` when `fc-match` is unavailable.
    let no_fc_output = dir.path().join("no-fc-match.png");
    let no_fc = Command::new(env!("CARGO_BIN_EXE_silicon"))
        .env("SILICON_CONFIG_PATH", &config)
        .env("PATH", "")
        .args(["-l", "rs", "-f", "monospace", "-o"])
        .arg(&no_fc_output)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        no_fc.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&no_fc.stderr)
    );
    assert!(fs::metadata(&no_fc_output).unwrap().len() > 0);

    // If `fc-match` is installed, verify multi-candidate `<match target="pattern">` rules.
    let default_mono = match Command::new("fc-match")
        .env("HOME", dir.path())
        .env_remove("FONTCONFIG_FILE")
        .env_remove("FONTCONFIG_PATH")
        .args(["-f", "%{family[0]}", ":family=monospace"])
        .output()
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        _ => return,
    };
    let installed = silicon::font::FontCollection::families();
    let candidates = [
        "Liberation Mono",
        "Noto Sans Mono",
        "Ubuntu Mono",
        "FreeMono",
        "DejaVu Serif",
        "Liberation Serif",
        "DejaVu Sans",
        "Liberation Sans",
        "DejaVu Sans Mono",
    ];
    let Some(chosen) = candidates
        .iter()
        .copied()
        .find(|&name| name != default_mono && installed.contains(name))
        .or_else(|| {
            candidates
                .iter()
                .copied()
                .find(|&name| installed.contains(name))
        })
    else {
        return;
    };

    let xdg_config = dir.path().join("xdg-config");
    let fc_dir = xdg_config.join("fontconfig");
    fs::create_dir_all(&fc_dir).unwrap();
    fs::write(
        fc_dir.join("fonts.conf"),
        format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <match target="pattern">
    <test qual="any" name="family">
      <string>monospace</string>
    </test>
    <edit name="family" mode="prepend" binding="strong">
      <string>__silicon_missing_font__</string>
      <string>{chosen}</string>
    </edit>
  </match>
</fontconfig>
"#
        ),
    )
    .unwrap();

    let input = dir.path().join("sample.rs");
    fs::write(&input, "fn main() { println!(\"hello 0O1lI\"); }\n").unwrap();

    let generic_out = dir.path().join("generic.png");
    let direct_out = dir.path().join("direct.png");
    for (font, out) in [("monospace", &generic_out), (chosen, &direct_out)] {
        let status = Command::new(env!("CARGO_BIN_EXE_silicon"))
            .env("HOME", dir.path())
            .env("SILICON_CONFIG_PATH", &config)
            .env("XDG_CONFIG_HOME", &xdg_config)
            .env_remove("FONTCONFIG_FILE")
            .env_remove("FONTCONFIG_PATH")
            .arg(&input)
            .args(["-f", font, "-o"])
            .arg(out)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "font={font}, stderr={}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    assert_eq!(
        fs::read(&generic_out).unwrap(),
        fs::read(&direct_out).unwrap(),
        "expected `-f monospace` to match `-f {chosen}` via fontconfig <match>"
    );
}
