//! Checks the operator scripts in `scripts/` against synthetic fixtures.
//! Each test skips with a message when its external tool is missing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn script(name: &str) -> PathBuf {
    root().join("scripts").join(name)
}

fn have(tool: &str) -> bool {
    // ffmpeg and ffprobe accept only the single-dash form.
    ["--version", "-version"].iter().any(|flag| {
        Command::new(tool)
            .arg(flag)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    })
}

fn skip_without(tool: &str) -> bool {
    if have(tool) {
        return false;
    }
    eprintln!("skipped: {tool} is not installed");
    true
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn remux_command(dir: &Path, apply: bool) -> Command {
    let mut cmd = Command::new("bash");
    cmd.arg(script("remux-direct-play.sh")).current_dir(dir);
    cmd.env("ARCHIVE_DIR", dir.join("archive"));
    cmd.env("APPLY", if apply { "1" } else { "0" });
    cmd
}

fn remux(dir: &Path, apply: bool, args: &[&Path]) -> Output {
    remux_command(dir, apply).args(args).output().unwrap()
}

#[test]
fn remux_script_passes_shellcheck() {
    if skip_without("shellcheck") {
        return;
    }
    let output = Command::new("shellcheck")
        .arg(script("remux-direct-play.sh"))
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stdout}{stderr}");
}

#[test]
fn ffmpeg_log_audit_counts_each_recent_log_once() {
    if skip_without("python3") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("nested");
    fs::create_dir(&logs).unwrap();
    let copy = "ffmpeg\n  Stream #0:0 -> #0:0 (copy)\n  Stream #0:1 -> #0:1 (copy)\n";
    let encode =
        "  Stream #0:0 -> #0:0 (hevc (native) -> h264 (libx264))\n  Stream #0:1 -> #0:1 (copy)\n";
    for n in 0..3 {
        fs::write(logs.join(format!("FFmpeg.Remux-{n}.log")), copy).unwrap();
    }
    fs::write(logs.join("FFmpeg.Transcode.log"), encode).unwrap();
    fs::write(logs.join("FFmpeg.Probe.log"), "no stream mapping\n").unwrap();
    fs::write(logs.join("other.log"), encode).unwrap();
    let old = logs.join("FFmpeg.Old.log");
    fs::write(&old, encode).unwrap();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(40 * 86_400))
        .unwrap();

    let output = Command::new("python3")
        .arg(script("audit-ffmpeg-logs.py"))
        .arg(dir.path())
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stderr}");
    assert!(stdout.contains("'copy': 3"), "{stdout}");
    assert!(stdout.contains("'encoded': 1"), "{stdout}");
    assert!(stdout.contains("'unknown': 1"), "{stdout}");
    assert!(!stdout.contains("FFmpeg."), "paths leaked: {stdout}");
}

#[test]
fn codec_audit_prints_only_grouped_counts() {
    if skip_without("python3") || skip_without("ffprobe") {
        return;
    }
    let fixtures = root().join("tests").join("fixtures");
    let media = fixtures
        .read_dir()
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            [".mp4", ".mkv", ".webm", ".ts"]
                .iter()
                .any(|ext| name.ends_with(ext))
        })
        .count();
    let output = Command::new("python3")
        .arg(script("audit-codecs.py"))
        .arg(&fixtures)
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stderr}");
    let mut total = 0usize;
    for line in stdout.lines() {
        let (count, row) = line.split_once(' ').expect(line);
        total += count.parse::<usize>().expect(line);
        assert!(row.contains("video="), "{line}");
        assert!(!row.contains("fixtures") && !row.contains(".m"), "{line}");
    }
    assert_eq!(total, media, "{stdout}");
    assert!(stdout.contains("video=hevc"), "{stdout}");
    assert!(stdout.contains("audio=ac3/"), "{stdout}");
}

#[test]
fn remux_dry_run_classifies_fixtures_and_writes_nothing() {
    if skip_without("bash") || skip_without("ffprobe") {
        return;
    }
    let fixtures = root().join("tests").join("fixtures");
    let before: Vec<_> = fixtures
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("h264-aac.mp4", "OK"),
        ("vp9-eac3.mp4", "SKIP"),
        ("h264-dts.mkv", "PLAN"),
        ("hevc-ac3.mp4", "PLAN"),
    ];
    for (file, verdict) in cases {
        let output = remux(dir.path(), false, &[&fixtures.join(file)]);
        let (_, stderr) = text(&output);
        assert!(output.status.success(), "{file}: {stderr}");
        assert!(stderr.contains("DRY RUN"), "{file}: {stderr}");
        let line = stderr
            .lines()
            .find(|l| l.contains(file))
            .unwrap_or_else(|| panic!("{file}: {stderr}"));
        assert!(line.starts_with(verdict), "{file}: {line}");
    }
    let (_, dts) = text(&remux(dir.path(), false, &[&fixtures.join("h264-dts.mkv")]));
    assert!(dts.contains("eac3") && dts.contains("aac"), "{dts}");
    let (_, hevc) = text(&remux(dir.path(), false, &[&fixtures.join("hevc-ac3.mp4")]));
    assert!(
        hevc.contains("-tag:v hvc1") && hevc.contains("aac"),
        "{hevc}"
    );
    let (_, vp9) = text(&remux(dir.path(), false, &[&fixtures.join("vp9-eac3.mp4")]));
    assert!(vp9.contains("not H.264 or HEVC"), "{vp9}");

    let after: Vec<_> = fixtures
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(
        before.len(),
        after.len(),
        "dry run changed the fixtures folder"
    );
    assert!(!dir.path().join("archive").exists());
}

#[test]
fn remux_apply_converts_audio_and_archives_original() {
    if skip_without("bash") || skip_without("ffmpeg") || skip_without("ffprobe") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().canonicalize().unwrap().join("staging");
    fs::create_dir(&staging).unwrap();
    let input = staging.join("Film.mkv");
    fs::copy(root().join("tests/fixtures/h264-dts.mkv"), &input).unwrap();

    let recovery = staging.join(".remux.Film.mp4");
    fs::write(&recovery, b"previous conversion").unwrap();
    let output = remux(dir.path(), true, &[&input]);
    let (_, stderr) = text(&output);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("DONE"), "{stderr}");

    let out = staging.join("Film.mp4");
    assert!(out.is_file(), "no output: {stderr}");
    assert!(!input.exists(), "original left in place");
    let archived = dir
        .path()
        .join("archive")
        .join(input.strip_prefix("/").unwrap_or(&input));
    assert!(
        archived.is_file(),
        "original not archived at {}",
        archived.display()
    );
    assert_eq!(fs::read(recovery).unwrap(), b"previous conversion");
    assert_eq!(staging.read_dir().unwrap().count(), 2);

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(&out)
        .output()
        .unwrap();
    let (streams, _) = text(&probe);
    assert!(streams.contains("h264,video"), "{streams}");
    assert!(streams.contains("eac3,audio"), "{streams}");
    assert!(streams.contains("aac,audio"), "{streams}");
}

#[test]
fn remux_plans_relative_mp4() {
    if skip_without("bash") || skip_without("ffmpeg") || skip_without("ffprobe") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let input = Path::new("Film.mp4");
    fs::copy(
        root().join("tests/fixtures/hevc-ac3.mp4"),
        dir.path().join(input),
    )
    .unwrap();
    let output = remux(dir.path(), false, &[input]);
    let (_, stderr) = text(&output);
    assert!(
        output.status.success() && stderr.contains("PLAN "),
        "{stderr}"
    );
}

#[test]
fn remux_adds_stereo_from_main_audio_for_surround_or_commentary_aac() {
    if skip_without("bash") || skip_without("ffmpeg") || skip_without("ffprobe") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    for (name, options, expected) in [
        (
            "surround.mp4",
            &["-map", "0:a", "-c:a", "aac", "-ac", "6"][..],
            "-map 0:a:0 -c:a:1 aac -ac:a:1 2",
        ),
        (
            "commentary.mkv",
            &[
                "-map",
                "0:a",
                "-map",
                "0:a",
                "-c:a:0",
                "copy",
                "-disposition:a:0",
                "comment",
                "-c:a:1",
                "ac3",
                "-disposition:a:1",
                "default",
            ][..],
            "-map 0:a:1 -c:a:2 aac -ac:a:2 2",
        ),
    ] {
        let input = dir.path().join(name);
        let fixture = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(root().join("tests/fixtures/h264-aac.mp4"))
            .args(["-map", "0:v", "-c:v", "copy"])
            .args(options)
            .arg(&input)
            .output()
            .unwrap();
        assert!(fixture.status.success(), "{}", text(&fixture).1);
        let output = remux(dir.path(), false, &[&input]);
        let (_, stderr) = text(&output);
        assert!(
            output.status.success() && stderr.contains(expected),
            "{stderr}"
        );
    }
}

#[cfg(unix)]
#[test]
fn remux_reports_both_recovery_paths_when_publish_fails() {
    use std::os::unix::fs::PermissionsExt;
    if skip_without("bash") || skip_without("ffmpeg") || skip_without("ffprobe") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().canonicalize().unwrap().join("Film.mkv");
    let original = root().join("tests/fixtures/h264-dts.mkv");
    fs::copy(&original, &input).unwrap();
    let stub = dir.path().join("mv");
    fs::write(
        &stub,
        r#"#!/bin/sh
case "$3" in
    */Film.mp4) exit 1 ;;
    *) exec /bin/mv "$@" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let paths = std::iter::once(dir.path().to_owned()).chain(std::env::split_paths(&path));
    let output = remux_command(dir.path(), true)
        .env("PATH", std::env::join_paths(paths).unwrap())
        .arg(&input)
        .output()
        .unwrap();
    let (_, stderr) = text(&output);
    assert!(
        !output.status.success() && !stderr.contains("DONE"),
        "{stderr}"
    );
    assert!(!dir.path().join("Film.mp4").exists());
    let archive = dir
        .path()
        .join("archive")
        .join(input.strip_prefix("/").unwrap());
    assert_eq!(fs::read(&archive).unwrap(), fs::read(original).unwrap());
    let temp = dir
        .path()
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".remux.")
        })
        .unwrap();
    assert!(temp.metadata().unwrap().len() > 0);
    for file in [archive, temp] {
        assert!(stderr.contains(file.to_str().unwrap()), "{stderr}");
    }
}

#[test]
fn remux_preserves_physical_parent_after_symlink() {
    if skip_without("bash") || skip_without("ffmpeg") || skip_without("ffprobe") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap().join("real");
    fs::create_dir_all(real.join("sub")).unwrap();
    std::os::unix::fs::symlink("real/sub", dir.path().join("link")).unwrap();
    let fixture = root().join("tests/fixtures/h264-dts.mkv");
    let target = real.join("Film.mkv");
    let other = dir.path().join("Film.mkv");
    fs::copy(&fixture, &target).unwrap();
    fs::copy(&fixture, &other).unwrap();
    let output = remux(dir.path(), false, &[Path::new("link/../Film.mkv")]);
    let (_, stderr) = text(&output);
    assert!(output.status.success());
    assert!(
        stderr.contains(&format!("PLAN {} ->", target.display())),
        "{stderr}"
    );
    assert!(other.exists() && target.exists());
}
