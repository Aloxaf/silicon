#![cfg(feature = "bin")]

use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::process::{Command, Stdio};
use syntect::{dumps, highlighting::ThemeSet, parsing::SyntaxSet};

fn write_theme(dir: &std::path::Path, file: &str, name: &str) -> anyhow::Result<()> {
    fs::create_dir_all(dir.join("themes"))?;
    fs::write(
        dir.join(format!("themes/{file}.tmTheme")),
        format!(
            "<plist><dict><key>name</key><string>{name}</string>
            <key>settings</key><array><dict><key>settings</key><dict/></dict></array>
            </dict></plist>"
        ),
    )?;
    Ok(())
}

#[test]
fn build_cache_loads_working_directory_assets_and_renders_them() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let cwd = root.path().join("project");
    let cache = root.path().join("cache");
    let output = root.path().join("output");
    let config = root.path().join("config");
    fs::write(&config, "")?;
    fs::create_dir_all(cwd.join("syntaxes"))?;
    fs::write(
        cwd.join("syntaxes/example.sublime-syntax"),
        "name: CacheTest\nscope: source.example\nfile_extensions: [example259]\ncontexts: {main: []}",
    )?;
    write_theme(&cwd, "Local", "Local")?;

    let mut build = Command::new(env!("CARGO_BIN_EXE_silicon"));
    build
        .env("SILICON_CONFIG_PATH", &config)
        .env("SILICON_CACHE_PATH", &cache)
        .arg("--build-cache");
    #[cfg(unix)]
    build.env("XDG_CONFIG_HOME", root.path());

    assert!(build.current_dir(&cwd).status()?.success());
    let syntaxes: SyntaxSet = dumps::from_dump_file(cache.join("syntaxes.bin"))?;
    let themes: ThemeSet = dumps::from_dump_file(cache.join("themes.bin"))?;
    assert!(syntaxes.find_syntax_by_token("example259").is_some());
    assert!(themes.themes.contains_key("Local"));

    // Explicit output directory writes the rebuilt cache there as well.
    assert!(build.current_dir(&cwd).arg(&output).status()?.success());
    let syntaxes: SyntaxSet = dumps::from_dump_file(output.join("syntaxes.bin"))?;
    let themes: ThemeSet = dumps::from_dump_file(output.join("themes.bin"))?;
    assert!(syntaxes.find_syntax_by_token("example259").is_some());
    assert!(themes.themes.contains_key("Local"));

    // End-to-end: --list-themes reads the custom cache and shows Local.
    let mut list_cmd = Command::new(env!("CARGO_BIN_EXE_silicon"));
    list_cmd
        .env("SILICON_CONFIG_PATH", &config)
        .env("SILICON_CACHE_PATH", &cache)
        .current_dir(root.path())
        .arg("--list-themes");
    #[cfg(unix)]
    list_cmd.env("XDG_CONFIG_HOME", root.path());
    let list = list_cmd.output()?;
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    let listed = String::from_utf8(list.stdout)?;
    assert!(
        listed.lines().any(|line| line == "Local"),
        "expected Local theme in --list-themes output"
    );

    // End-to-end: render using the custom syntax and theme from the rebuilt cache.
    // Strip chrome so the non-blank check verifies actual rendered glyphs.
    let rendered = root.path().join("custom.png");
    let mut render_cmd = Command::new(env!("CARGO_BIN_EXE_silicon"));
    render_cmd
        .env("SILICON_CONFIG_PATH", &config)
        .env("SILICON_CACHE_PATH", &cache)
        .current_dir(root.path())
        .args([
            "-l",
            "example259",
            "--theme",
            "Local",
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
            "--no-round-corner",
            "--no-window-controls",
            "--no-line-number",
            "-o",
        ])
        .arg(&rendered)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    render_cmd.env("XDG_CONFIG_HOME", root.path());
    let mut child = render_cmd.spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"example custom syntax\n")?;
    let out = child.wait_with_output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("[warning]"));

    let img = image::open(&rendered)?.to_rgba8();
    assert!(img.width() > 0 && img.height() > 0);
    let corner = img.get_pixel(0, 0);
    assert!(
        img.pixels().any(|px| px != corner),
        "rendered image is blank"
    );

    Ok(())
}

#[cfg(unix)]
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
        write_theme(dir, file, name)?;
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
