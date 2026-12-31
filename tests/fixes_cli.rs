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

    for (theme, expect_darker) in [("GitHub", true), ("Dracula", false)] {
        let base_path = dir.path().join(format!("{theme}_base.png"));
        let hl_path = dir.path().join(format!("{theme}_hl.png"));
        let common = [
            "-l",
            "rs",
            "--theme",
            theme,
            "--no-window-controls",
            "--no-round-corner",
            "--no-line-number",
            "--pad-horiz",
            "0",
            "--pad-vert",
            "0",
        ];

        let base_out = run_with_stdin(
            silicon_in(dir.path())
                .args(common)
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
                .args(common)
                .args(["--highlight-lines", "1"])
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

        let bg_px = base.get_pixel(0, 25);
        let hl_px = hl.get_pixel(0, 25);
        assert_eq!(hl_px[3], bg_px[3], "{} alpha changed", theme);
        if expect_darker {
            assert!(hl_px[0] < bg_px[0], "{} should darken highlight row", theme);
        } else {
            assert!(
                hl_px[0] > bg_px[0],
                "{} should brighten highlight row",
                theme
            );
        }
        assert_eq!(
            hl.get_pixel(0, hl.height() - 26),
            bg_px,
            "{} unhighlighted row changed",
            theme
        );
    }
}

#[test]
fn outdated_cache_warns_and_falls_back_while_valid_cache_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let old_cache = dir.path().join("old_cache");
    fs::create_dir_all(&old_cache).unwrap();
    silicon::assets::HighlightingAssets {
        syntax_set: SyntaxSet::new(),
        theme_set: ThemeSet::new(),
    }
    .dump_to_file(&old_cache)
    .unwrap();

    // Plain-text rendering and undetected-language fallback both succeed with a warning.
    for (name, extra_args) in [("explicit", &["-l", "plain"][..]), ("auto", &[][..])] {
        let out_path = dir.path().join(format!("{name}.png"));
        let mut cmd = silicon_in(dir.path());
        cmd.env("SILICON_CACHE_PATH", &old_cache)
            .args(extra_args)
            .arg("-o")
            .arg(&out_path);
        let output = run_with_stdin(&mut cmd, "plain text line\n");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}: {}", name, stderr);
        assert!(
            stderr.contains("[warning]") && stderr.contains("--build-cache"),
            "{}: {}",
            name,
            stderr
        );
        assert!(image::open(&out_path).is_ok());
    }

    // --list-themes also falls back to built-in themes instead of hiding new themes.
    let list = silicon_in(dir.path())
        .env("SILICON_CACHE_PATH", &old_cache)
        .arg("--list-themes")
        .output()
        .unwrap();
    assert!(list.status.success());
    let stdout = String::from_utf8_lossy(&list.stdout);
    let stderr = String::from_utf8_lossy(&list.stderr);
    assert!(stdout.contains("Catppuccin Mocha"), "{}", stdout);
    assert!(stderr.contains("[warning]"), "{}", stderr);

    // A valid cache built by --build-cache keeps custom themes without warnings.
    let project = dir.path().join("project");
    let custom_cache = dir.path().join("custom_cache");
    fs::create_dir_all(project.join("themes")).unwrap();
    fs::write(
        project.join("themes/CustomFixTest.tmTheme"),
        "<plist><dict><key>name</key><string>CustomFixTest</string>
        <key>settings</key><array><dict><key>settings</key><dict/></dict></array>
        </dict></plist>",
    )
    .unwrap();
    let build = silicon_in(dir.path())
        .current_dir(&project)
        .env("SILICON_CACHE_PATH", &custom_cache)
        .arg("--build-cache")
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let list_custom = silicon_in(dir.path())
        .env("SILICON_CACHE_PATH", &custom_cache)
        .arg("--list-themes")
        .output()
        .unwrap();
    assert!(list_custom.status.success());
    let custom_stdout = String::from_utf8_lossy(&list_custom.stdout);
    let custom_stderr = String::from_utf8_lossy(&list_custom.stderr);
    assert!(custom_stdout.contains("CustomFixTest"), "{}", custom_stdout);
    assert!(
        custom_stderr.is_empty(),
        "unexpected stderr: {}",
        custom_stderr
    );
}

#[test]
fn save_preserves_existing_file_on_unsupported_format_and_writes_jpeg() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("existing.webp");
    let sentinel = b"keep-this-content-intact";
    fs::write(&existing, sentinel).unwrap();

    let failed = run_with_stdin(
        silicon_in(dir.path())
            .args(["-l", "rs"])
            .arg("-o")
            .arg(&existing),
        "fn main() {}\n",
    );
    assert!(!failed.status.success());
    assert_eq!(fs::read(&existing).unwrap(), sentinel);

    let jpg = dir.path().join("output.jpg");
    let ok = run_with_stdin(
        silicon_in(dir.path())
            .args(["-l", "rs"])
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
                .args([
                    "-l",
                    "plain",
                    "--no-window-controls",
                    "--no-round-corner",
                    "--no-line-number",
                    "--pad-horiz",
                    "0",
                    "--pad-vert",
                    "0",
                ])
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
                .args(["-l", "plain", flag, ""])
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
        .args(["-l", "plain"])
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
                .args(["-l", "plain"])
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
