#![cfg(all(unix, feature = "bin"))]

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;
use syntect::{dumps, highlighting::ThemeSet, parsing::SyntaxSet};

#[test]
fn rebuild_cache_from_config_and_working_directory() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let config = root.path().join("config");
    let cwd = root.path().join("project");
    let cache = root.path().join("cache");
    let output = root.path().join("output");
    fs::create_dir_all(config.join("syntaxes"))?;
    symlink(&config, root.path().join("silicon"))?;
    fs::write(
        config.join("syntaxes/example.sublime-syntax"),
        "name: CacheTest\nscope: source.example\nfile_extensions: [example259]\ncontexts: {main: []}",
    )?;
    for (dir, file, name) in [
        (&config, "Shared", "Config"),
        (&cwd, "Shared", "Project"),
        (&cwd, "Local", "Local"),
    ] {
        fs::create_dir_all(dir.join("themes"))?;
        fs::write(
            dir.join(format!("themes/{file}.tmTheme")),
            format!(
                "<plist><dict><key>name</key><string>{name}</string>
                <key>settings</key><array><dict><key>settings</key><dict/></dict></array>
                </dict></plist>"
            ),
        )?;
    }

    let mut build = Command::new(env!("CARGO_BIN_EXE_silicon"));
    build
        .env_remove("SILICON_CONFIG_PATH")
        .env("XDG_CONFIG_HOME", root.path())
        .env("SILICON_CACHE_PATH", &cache)
        .arg("--build-cache");
    assert!(build.current_dir(&cwd).status()?.success());
    let syntaxes: SyntaxSet = dumps::from_dump_file(cache.join("syntaxes.bin"))?;
    let themes: ThemeSet = dumps::from_dump_file(cache.join("themes.bin"))?;
    assert!(syntaxes.find_syntax_by_token("example259").is_some());
    assert!(themes.themes.contains_key("Local"));
    assert_eq!(themes.themes["Shared"].name.as_deref(), Some("Project"));

    // The working directory now matches the symlinked config directory.
    assert!(build.current_dir(config).arg(&output).status()?.success());
    let syntaxes: SyntaxSet = dumps::from_dump_file(output.join("syntaxes.bin"))?;
    let themes: ThemeSet = dumps::from_dump_file(output.join("themes.bin"))?;
    let custom = syntaxes.syntaxes().iter().filter(|s| s.name == "CacheTest");
    assert_eq!(custom.count(), 1);
    assert!(!themes.themes.contains_key("Local"));
    assert_eq!(themes.themes["Shared"].name.as_deref(), Some("Config"));
    Ok(())
}
