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
