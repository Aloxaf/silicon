#![cfg(feature = "bin")]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use syntect::{highlighting::ThemeSet, parsing::SyntaxSet};

fn silicon_in(dir: &Path) -> Command {
    let config = dir.join("config");
    if !config.exists() {
        fs::write(&config, "").unwrap();
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_silicon"));
    cmd.env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir.join("xdg_config"))
        .env("SILICON_CONFIG_PATH", config)
        .env("SILICON_CACHE_PATH", dir.join("cache"));
    cmd
}

fn cli_args(args: &str) -> Vec<String> {
    shell_words::split(args).unwrap()
}

fn run_with_stdin(cmd: &mut Command, input: &str) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(err) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe, "{}", err);
    }
    child.wait_with_output().unwrap()
}

#[test]
fn highlight_lines_are_visible_on_light_and_dark_themes() {
    let dir = tempfile::tempdir().unwrap();
    let code = "fn main() {}\nlet x = 1;\n";

    for theme in ["GitHub", "Dracula"] {
        let base_path = dir.path().join(format!("{theme}_base.png"));
        let hl_path = dir.path().join(format!("{theme}_hl.png"));
        let base_args = cli_args("-l rs --no-window-controls --no-round-corner --no-line-number");

        let base_out = run_with_stdin(
            silicon_in(dir.path())
                .args(&base_args)
                .arg("--theme")
                .arg(theme)
                .arg("-o")
                .arg(&base_path),
            code,
        );
        assert!(
            base_out.status.success(),
            "{}",
            String::from_utf8_lossy(&base_out.stderr)
        );
        let hl_out = run_with_stdin(
            silicon_in(dir.path())
                .args(&base_args)
                .args(cli_args("--highlight-lines 1"))
                .arg("--theme")
                .arg(theme)
                .arg("-o")
                .arg(&hl_path),
            code,
        );
        assert!(
            hl_out.status.success(),
            "{}",
            String::from_utf8_lossy(&hl_out.stderr)
        );

        let base = image::open(&base_path).unwrap().to_rgba8();
        let hl = image::open(&hl_path).unwrap().to_rgba8();
        assert_eq!(base.dimensions(), hl.dimensions());
        assert_ne!(
            hl, base,
            "{} highlight should change rendered output",
            theme
        );
    }
}

#[test]
fn cache_without_plain_text_keeps_custom_assets_and_uses_built_in_fallbacks() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    fs::create_dir_all(cache.join("syntaxes")).unwrap();
    fs::create_dir_all(cache.join("themes")).unwrap();
    fs::write(
        cache.join("syntaxes/CacheProbe.sublime-syntax"),
        "---\nname: CacheProbe\nfile_extensions: [cacheprobe]\nfirst_line_match: '^#!'\n\
         scope: source.cacheprobe\ncontexts:\n  main:\n    - match: PROBE\n      scope: keyword.control.cacheprobe\n",
    )
    .unwrap();
    for name in ["CacheProbe", "GitHub"] {
        fs::write(
            cache.join("themes").join(format!("{name}.tmTheme")),
            r##"<plist><dict><key>settings</key><array>
                <dict><key>settings</key><dict>
                    <key>background</key><string>#123456</string>
                    <key>foreground</key><string>#ffffff</string>
                </dict></dict>
                <dict><key>scope</key><string>keyword.control.cacheprobe</string>
                    <key>settings</key><dict><key>foreground</key><string>#ff0000</string></dict>
                </dict>
            </array></dict></plist>"##,
        )
        .unwrap();
    }
    let mut assets = silicon::assets::HighlightingAssets {
        syntax_set: SyntaxSet::new(),
        theme_set: ThemeSet::new(),
    };
    assets.add_from_folder(&cache).unwrap();
    assets.dump_to_file(&cache).unwrap();

    let code = "#!/bin/bash\nPROBE\n";
    let note = dir.path().join("note.txt");
    fs::write(&note, code).unwrap();
    let out_path = dir.path().join("rendered.png");
    let render = |args: &str, file: Option<&Path>, code: &str| {
        let mut cmd = silicon_in(dir.path());
        cmd.args(cli_args(args)).args(file).arg("-o").arg(&out_path);
        let output = run_with_stdin(&mut cmd, code);
        assert!(
            output.status.success(),
            "{args}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        image::open(&out_path).unwrap().to_rgba8()
    };
    let custom = render("-l cacheprobe --theme CacheProbe", None, code);
    let plain = render("-l plain --theme CacheProbe", None, code);
    assert_ne!(custom, plain);
    assert_eq!(custom, render("--theme CacheProbe", None, code));
    assert_eq!(plain, render("--theme CacheProbe", Some(&note), code));
    assert_eq!(custom, render("-l cacheprobe --theme GitHub", None, code));
    assert_eq!(
        render("-l plain --theme CacheProbe", None, "PROBE\n"),
        render("--theme CacheProbe", None, "PROBE\n")
    );
    render("-l plain --theme 'Catppuccin Mocha'", None, code);

    let list = silicon_in(dir.path())
        .arg("--list-themes")
        .output()
        .unwrap();
    assert!(list.status.success());
    let stdout = String::from_utf8_lossy(&list.stdout);
    for theme in ["CacheProbe", "Catppuccin Mocha"] {
        assert!(stdout.lines().any(|name| name == theme), "{}", stdout);
    }
}

#[test]
fn save_preserves_existing_file_on_unsupported_format_and_writes_jpeg() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("existing.webp");
    let sentinel = b"keep-this-content-intact";
    fs::write(&existing, sentinel).unwrap();

    let failed = run_with_stdin(
        silicon_in(dir.path())
            .args(cli_args("-l rs"))
            .arg("-o")
            .arg(&existing),
        "fn main() {}\n",
    );
    assert!(!failed.status.success());
    assert_eq!(fs::read(&existing).unwrap(), sentinel);

    let jpg = dir.path().join("output.jpg");
    let ok = run_with_stdin(
        silicon_in(dir.path())
            .args(cli_args("-l rs"))
            .arg("-o")
            .arg(&jpg),
        "fn main() {}\n",
    );
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(image::open(&jpg).is_ok());

    #[cfg(target_os = "linux")]
    if Path::new("/dev/full").exists() {
        // A small PNG fits inside BufWriter's 8 KiB buffer, so /dev/full catches dropped flush errors.
        let full = dir.path().join("full.png");
        std::os::unix::fs::symlink("/dev/full", &full).unwrap();
        let failed = run_with_stdin(
            silicon_in(dir.path())
                .args(cli_args(
                    "-l plain --no-window-controls --no-round-corner --no-line-number --pad-horiz 0 --pad-vert 0",
                ))
                .arg("-o")
                .arg(&full),
            "a\n",
        );
        assert!(
            !failed.status.success(),
            "writing to /dev/full should propagate ENOSPC"
        );
    }
}

#[test]
fn empty_color_flags_return_error_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let out_path = dir.path().join("out.png");

    for flag in ["--background", "--shadow-color"] {
        let output = run_with_stdin(
            silicon_in(dir.path())
                .args(cli_args("-l plain"))
                .arg(flag)
                .arg("")
                .arg("-o")
                .arg(&out_path),
            "hello\n",
        );
        assert!(!output.status.success());
        assert_ne!(output.status.code(), Some(101), "{} panicked", flag);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("Invalid color"), "{}: {}", flag, stderr);
        assert!(!stderr.contains("panicked"), "{}: {}", flag, stderr);
    }
}

#[test]
fn malformed_config_file_warns_without_failing() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("broken_config");
    let out_path = dir.path().join("out.png");
    fs::write(&config, "--no-line-number\n--theme \"Dracula\n").unwrap();

    let mut cmd = silicon_in(dir.path());
    cmd.env("SILICON_CONFIG_PATH", &config)
        .args(cli_args("-l plain"))
        .arg("-o")
        .arg(&out_path);
    let output = run_with_stdin(&mut cmd, "hello\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}", stderr);
    assert!(
        stderr.contains("[warning]") && stderr.contains("line 2"),
        "{}",
        stderr
    );
    assert!(image::open(&out_path).is_ok());
}

#[cfg(unix)]
#[test]
fn read_only_and_uncreatable_home_allow_reading_and_rendering() {
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions<'a>(&'a Path);
    impl Drop for RestorePermissions<'_> {
        fn drop(&mut self) {
            let _ = fs::set_permissions(self.0, fs::Permissions::from_mode(0o755));
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let ro_home = dir.path().join("ro_home");
    fs::create_dir_all(&ro_home).unwrap();
    fs::set_permissions(&ro_home, fs::Permissions::from_mode(0o555)).unwrap();
    let _guard = RestorePermissions(&ro_home);

    // A regular file as HOME makes create_dir_all fail with ENOTDIR even when running as root.
    let file_home = dir.path().join("file_home");
    fs::write(&file_home, "").unwrap();

    let base_cmd = |home: &Path| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_silicon"));
        cmd.env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_CACHE_HOME")
            .env_remove("SILICON_CONFIG_PATH")
            .env_remove("SILICON_CACHE_PATH")
            .env("HOME", home);
        cmd
    };

    for (label, home) in [
        ("read-only", ro_home.as_path()),
        ("not-a-dir", file_home.as_path()),
    ] {
        let list = base_cmd(home).arg("--list-themes").output().unwrap();
        let stderr = String::from_utf8_lossy(&list.stderr);
        assert!(list.status.success(), "{} --list-themes: {}", label, stderr);
        assert!(
            String::from_utf8_lossy(&list.stdout).contains("Dracula"),
            "{} missing Dracula",
            label
        );

        let out_path = dir.path().join(format!("{label}.png"));
        let render = run_with_stdin(
            base_cmd(home)
                .args(cli_args("-l plain"))
                .arg("-o")
                .arg(&out_path),
            "hello\n",
        );
        let stderr = String::from_utf8_lossy(&render.stderr);
        assert!(render.status.success(), "{} render: {}", label, stderr);
        assert!(image::open(&out_path).is_ok());
    }

    // Writing a cache into an uncreatable HOME returns a clean error instead of panicking.
    let build = base_cmd(&file_home).arg("--build-cache").output().unwrap();
    let stderr = String::from_utf8_lossy(&build.stderr);
    assert!(!build.status.success());
    assert_ne!(build.status.code(), Some(101), "panicked: {}", stderr);
    assert!(stderr.contains("[error]"), "{}", stderr);
    assert!(!stderr.contains("panicked"), "{}", stderr);

    if fs::File::create(ro_home.join(".write-check")).is_err() {
        let build = base_cmd(&ro_home).arg("--build-cache").output().unwrap();
        let stderr = String::from_utf8_lossy(&build.stderr);
        assert!(!build.status.success());
        assert_ne!(build.status.code(), Some(101), "panicked: {}", stderr);
        assert!(stderr.contains("[error]"), "{}", stderr);
        assert!(!stderr.contains("panicked"), "{}", stderr);
    }
}
