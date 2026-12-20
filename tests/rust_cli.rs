#![cfg(unix)]

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_video-shell");

fn cli(input: &str, flags: &[&str]) -> Output {
    let mut child = Command::new(BIN)
        .args(flags)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The scripts are short, and their commands do not require interaction.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn reports(output: &Output) -> Vec<Value> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn ff(binary: &str, args: &[&str], path: &Path) -> Output {
    let output = Command::new(binary).args(args).arg(path).output().unwrap();
    assert!(
        output.status.success(),
        "{binary}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn fixture(dir: &TempDir) -> PathBuf {
    let source = dir.path().join("source file.mkv");
    ff(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=96x64:rate=30:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:duration=2",
            "-c:a",
            "pcm_s16le",
            "-c:v",
            "ffv1",
            "-threads",
            "1",
        ],
        &source,
    );
    source
}

#[test]
fn command_protocol_and_fail_fast() {
    let input = "# comment\n\nstats# attached\nunknown\nhelp\nquit\n";
    let output = cli(input, &["--size", "4x4"]);
    assert_eq!(output.status.code(), Some(1));
    let rows = reports(&output);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["line"], 3);
    assert_eq!(rows[0]["size"], serde_json::json!([4, 4]));
    assert_eq!(rows[1]["error"], "ValueError");

    let output = cli(input, &["--keep-going", "-"]);
    assert_eq!(output.status.code(), Some(1));
    let rows = reports(&output);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["read"], "NAME FILE [START STOP]");
    assert_eq!(cli("stats\n", &["--fps", "29"]).status.code(), Some(2));
    assert_eq!(cli("stats\n", &["--size", "5x4"]).status.code(), Some(2));
    assert_eq!(cli("stats\n", &["--timeout", "NaN"]).status.code(), Some(2));

    let out = Command::new(BIN).arg("--version").output().unwrap();
    assert!(out.stdout.starts_with(b"video-shell "));
}

#[test]
fn audio_video_range_cache_and_commit() {
    let dir = TempDir::new().unwrap();
    let spill = dir.path().join("spill");
    std::fs::create_dir(&spill).unwrap();
    let src = fixture(&dir);
    let a = dir.path().join("cut.png");
    let b = dir.path().join("whole.png");
    let c = dir.path().join("inverted.png");
    let d = dir.path().join("redo.png");
    let e = dir.path().join("replaced.png");
    let result = dir.path().join("joined.mp4");
    let script = format!(
        "read x '{src}' 5 35\nread all '{src}'\ncut middle x 7 19\njoin out x middle\n         frame x 7 '{a}'\nframe all 12 '{b}'\n         pipe middle ffmpeg -nostdin -v error -f rawvideo -pix_fmt rgb24 -s 96x64 -r 30 -i pipe:0 -vf negate -threads 1 -c:v rawvideo -f rawvideo -pix_fmt rgb24 pipe:1\n         frame middle 0 '{c}'\nundo\nredo\nframe middle 0 '{d}'\n         replace x 7 '{d}'\nframe x 7 '{e}'\n         audio out '{src}'\nwrite out '{result}'\nwrite out '{result}'\n         read bad '{src}' 59 62\ndrop x\nquit\n",
        src = src.display(),
        a = a.display(),
        b = b.display(),
        c = c.display(),
        d = d.display(),
        e = e.display(),
        result = result.display()
    );
    let out = cli(
        &script,
        &[
            "--size",
            "96x64",
            "--ram-mib",
            "0",
            "--temp-dir",
            spill.to_str().unwrap(),
            "--keep-going",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows = reports(&out);
    assert_eq!(rows.len(), 18, "{}", String::from_utf8_lossy(&out.stdout));
    assert!(
        rows[..15].iter().all(|row| row["ok"] == true),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(
        rows[1]["spill_writes"], rows[3]["spill_writes"],
        "cut and join reuse frame data"
    );
    assert_eq!(rows[3]["resident_bytes"], 0);
    assert_eq!(rows[3]["peak_bytes"], 0);
    assert_eq!(rows[3]["clips"]["out"], 42);
    assert_eq!(rows[15]["error"], "FileExistsError");
    assert_eq!(rows[16]["message"], "requested range exceeds source");
    assert_eq!(
        rows[17]["clips"],
        serde_json::json!({"all":60, "middle":12, "out":42})
    );
    assert_eq!(std::fs::read_dir(&spill).unwrap().count(), 0);
    let bytes = |p| std::fs::read(p).unwrap();
    assert_eq!(bytes(&a), bytes(&b));
    assert_ne!(bytes(&a), bytes(&c));
    assert_eq!(bytes(&c), bytes(&d));
    assert_eq!(bytes(&c), bytes(&e));

    let meta = ff(
        "ffprobe",
        &["-v", "error", "-show_streams", "-of", "json"],
        &result,
    );
    let streams = serde_json::from_slice::<Value>(&meta.stdout).unwrap();
    assert_eq!(streams["streams"][0]["codec_name"], "h264");
    assert_eq!(streams["streams"][0]["nb_frames"], "42");
    assert_eq!(streams["streams"][1]["codec_name"], "aac");
    let seconds: f64 = streams["streams"][1]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (seconds - 1.4).abs() < 0.025,
        "wrong audio length {seconds}"
    );
}

#[test]
fn filter_errors_roll_back_and_timeout_descendants() {
    let dir = TempDir::new().unwrap();
    let source = fixture(&dir);
    let script = format!(
        "read x '{src}' 0 8\n         pipe x true\n         pipe x sh -c 'exit 7'\n         pipe x sh -c 'printf x'\n         pipe x sh -c 'head -c 200000 /dev/zero'\n         pipe x sh -c 'sleep 8 & wait'\n         stats\n",
        src = source.display()
    );
    let now = Instant::now();
    let out = cli(
        &script,
        &["--size", "96x64", "--timeout", "0.4", "--keep-going"],
    );
    assert!(now.elapsed() < Duration::from_secs(5));
    assert_eq!(out.status.code(), Some(1));
    let rows = reports(&out);
    assert!(rows[1..6].iter().all(|row| row["ok"] == false));
    assert_eq!(rows[5]["error"], "TimeoutError");
    assert_eq!(rows[6]["resident_bytes"], rows[0]["resident_bytes"]);
    assert_eq!(rows[6]["undo"], rows[0]["undo"]);
    assert_eq!(rows[6]["clips"], rows[0]["clips"]);
}

#[test]
fn low_fps_still_replace_and_audio_padding() {
    let dir = TempDir::new().unwrap();
    let dir_path = dir.path();
    let source = fixture(&dir);
    let still = dir_path.join("still.png");
    let replaced = dir_path.join("replaced still.png");
    let out = dir_path.join("padded.mp4");
    let script = format!(
        "read a '{source}' 0 5\nframe a 3 '{still}'\nreplace a 0 '{still}'\nframe a 0 '{replaced}'\n         join out a a a\naudio out '{source}'\nwrite out '{out}'\n",
        source = source.display(),
        still = still.display(),
        replaced = replaced.display(),
        out = out.display(),
    );
    let output = cli(
        &script,
        &["--size", "96x64", "--fps", "5", "--history", "0"],
    );
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read(still).unwrap(),
        std::fs::read(replaced).unwrap()
    );
    let report = reports(&output);
    assert_eq!(report.last().unwrap()["undo"], 0);
    let meta = ff(
        "ffprobe",
        &["-v", "error", "-show_streams", "-of", "json"],
        &out,
    );
    let streams = serde_json::from_slice::<Value>(&meta.stdout).unwrap();
    assert_eq!(streams["streams"][0]["nb_frames"], "15");
    let seconds: f64 = streams["streams"][1]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (seconds - 3.0).abs() < 0.025,
        "wrong padded audio length {seconds}"
    );
}

const LIVE_WAIT: Duration = Duration::from_secs(10);

struct LiveCli {
    child: std::process::Child,
    input: Option<std::process::ChildStdin>,
    rows: std::sync::mpsc::Receiver<std::io::Result<String>>,
}

impl LiveCli {
    fn start(flags: &[&str]) -> Self {
        use std::io::BufRead;
        let mut child = Command::new(BIN)
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start video-shell");
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rows) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = std::io::BufReader::new(stdout);
            loop {
                let mut line = String::new();
                let read = reader.read_line(&mut line);
                if matches!(read, Ok(0)) {
                    break;
                }
                let failed = read.is_err();
                if tx.send(read.map(|_| line)).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            child,
            input: Some(input),
            rows,
        }
    }

    fn send(&mut self, cmd: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{cmd}").unwrap();
        input.flush().unwrap();
    }

    fn row(&self, cmd: &str) -> Value {
        let raw = self
            .rows
            .recv_timeout(LIVE_WAIT)
            .unwrap_or_else(|e| panic!("{cmd}: no response while stdin is open: {e}"))
            .unwrap();
        assert!(raw.ends_with('\n'), "{cmd}: incomplete JSON line: {raw:?}");
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{cmd}: {e}: {raw:?}"))
    }

    fn exchange(&mut self, cmd: &str, line: u64, ok: bool) -> Value {
        assert!(self.child.try_wait().unwrap().is_none(), "premature exit");
        self.send(cmd);
        let row = self.row(cmd);
        assert_eq!(row["line"], line, "{cmd}: {row}");
        assert_eq!(row["ok"], ok, "{cmd}: {row}");
        row
    }

    fn wait(&mut self, code: i32) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(code), "unexpected exit: {status}");
                break;
            }
            assert!(start.elapsed() < LIVE_WAIT, "video-shell did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            matches!(
                self.rows.recv_timeout(LIVE_WAIT),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ),
            "unexpected trailing stdout"
        );
    }
}

impl Drop for LiveCli {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn live_pipe_flushes_recovers_and_reuses_cache_until_quit() {
    let dir = TempDir::new().unwrap();
    let source = fixture(&dir);
    let spill = dir.path().join("spill");
    std::fs::create_dir(&spill).unwrap();
    let mut live = LiveCli::start(&[
        "--keep-going",
        "--size",
        "96x64",
        "--ram-mib",
        "0",
        "--temp-dir",
        spill.to_str().unwrap(),
        "-",
    ]);
    let first = live.exchange("stats", 1, true);
    assert_eq!(first["clips"], serde_json::json!({}));
    assert_eq!(first["backed_blocks"], 0);

    let read = live.exchange(&format!("read base '{}' 0 20", source.display()), 2, true);
    assert_eq!(read["clips"], serde_json::json!({"base":20}));
    assert!(read["backed_blocks"].as_u64().unwrap() > 0);
    assert!(std::fs::read_dir(&spill).unwrap().next().is_some());

    let error = live.exchange(
        &format!("read broken '{}' 59 63", source.display()),
        3,
        false,
    );
    assert_eq!(error["message"], "requested range exceeds source");
    let after = live.exchange("stats", 4, true);
    for key in ["clips", "undo", "redo", "resident_bytes", "backed_blocks"] {
        assert_eq!(after[key], read[key], "failed command changed {key}");
    }

    let cut = live.exchange("cut short base 2 7", 5, true);
    assert_eq!(cut["clips"], serde_json::json!({"base":20, "short":5}));
    assert_eq!(cut["spill_writes"], after["spill_writes"]);
    let undo = live.exchange("undo", 6, true);
    assert_eq!(undo["clips"], read["clips"]);
    assert_eq!(undo["redo"], 1);
    let redo = live.exchange("redo", 7, true);
    assert_eq!(redo["clips"], cut["clips"]);
    assert_eq!(redo["spill_writes"], cut["spill_writes"]);
    assert_eq!(redo["redo"], 0);

    // quit, not EOF, terminates even though this parent still holds ChildStdin.
    live.send("quit");
    live.wait(1);
    assert!(live.input.is_some());
    assert!(std::fs::read_dir(&spill).unwrap().next().is_none());
    assert!(source.is_file());
}

#[test]
fn default_pipe_still_fails_fast_and_named_batch_keeps_exit_semantics() {
    let mut live = LiveCli::start(&[]);
    live.exchange("stats", 1, true);
    let error = live.exchange("unknown", 2, false);
    assert_eq!(error["error"], "ValueError");
    // Nothing closes stdin or supplies a second command before it exits.
    live.wait(1);
    assert!(live.input.is_some());

    let dir = TempDir::new().unwrap();
    let script = dir.path().join("batch.vsh");
    std::fs::write(&script, "stats\nunknown\nstats\n").unwrap();
    for (keep_going, len) in [(false, 2), (true, 3)] {
        let mut cmd = Command::new(BIN);
        if keep_going {
            cmd.arg("--keep-going");
        }
        let out = cmd.arg(&script).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let rows = reports(&out);
        assert_eq!(rows.len(), len);
        assert_eq!(rows[1]["ok"], false);
        if keep_going {
            assert_eq!(rows[2]["ok"], true);
            assert_eq!(rows[2]["line"], 3);
        }
    }
}

#[test]
fn killed_session_is_reclaimed_without_touching_live_sessions_or_media() {
    let dir = TempDir::new().unwrap();
    let source = fixture(&dir);
    let spill = dir.path().join("spill");
    std::fs::create_dir(&spill).unwrap();
    let flags = [
        "--keep-going",
        "--size",
        "96x64",
        "--ram-mib",
        "0",
        "--temp-dir",
        spill.to_str().unwrap(),
    ];
    let read = format!("read a '{}' 0 10", source.display());
    let mut dead = LiveCli::start(&flags);
    dead.exchange(&read, 1, true);
    let orphan = std::fs::read_dir(&spill)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut live = LiveCli::start(&flags);
    live.exchange(&read, 1, true);
    assert!(orphan.exists(), "another live session was swept");
    dead.child.kill().unwrap();
    dead.child.wait().unwrap();
    assert!(
        orphan.exists(),
        "SIGKILL should leave a workspace for this test"
    );
    let sentinel = spill.join("video-shell-user-data");
    std::fs::create_dir(&sentinel).unwrap();
    std::fs::write(sentinel.join("keep"), b"user data").unwrap();
    let fresh = cli("stats\n", &flags);
    assert!(fresh.status.success());
    assert!(!orphan.exists());
    assert!(sentinel.join("keep").exists());
    let stats = live.exchange("drop a", 2, true);
    assert!(stats["history_bytes"].as_u64().unwrap() > 0);
    assert!(stats["backed_bytes"].as_u64().unwrap() > 0);
    let clear = live.exchange("clear-history", 3, true);
    assert_eq!(clear["undo"], 0);
    assert_eq!(clear["redo"], 0);
    assert_eq!(clear["history_bytes"], 0);
    assert_eq!(clear["backed_bytes"], 0);
    assert_eq!(std::fs::read_dir(&spill).unwrap().count(), 1);
    live.exchange("undo", 4, false);
    live.send("quit");
    live.wait(1);
    assert!(source.is_file());
    assert!(sentinel.is_dir());
}
