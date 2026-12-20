#![cfg(unix)]

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_video-shell");

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    id: u64,
}
impl Mcp {
    fn start(root: &Path) -> Self {
        let mut child = Command::new(BIN)
            .args(["--mcp", "--root"])
            .arg(root)
            .args(["--size", "96x64"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            id: 0,
        }
    }
    fn send(&mut self, value: &Value) {
        writeln!(self.stdin.as_mut().unwrap(), "{value}").unwrap();
    }
    fn receive(&mut self) -> Value {
        let mut line = String::new();
        assert_ne!(
            self.stdout.read_line(&mut line).unwrap(),
            0,
            "MCP stdout closed"
        );
        serde_json::from_str(&line).expect("only JSON messages on stdout")
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(&json!({"jsonrpc":"2.0","method":method,"id":self.id,"params":params}));
        let response = self.receive();
        assert_eq!(response["id"], self.id);
        assert_eq!(response["jsonrpc"], "2.0");
        response
    }
    fn initialize(&mut self, requested: &str, expected: &str) {
        let init = self.call(
            "initialize",
            json!({
                "protocolVersion":requested,
                "capabilities":{},
                "clientInfo":{"name":"fixture","version":"0.1"}
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], expected);
        assert_eq!(init["result"]["serverInfo"]["name"], "video-shell");
        assert_eq!(
            init["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        self.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }
    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.call("tools/call", json!({"name":name,"arguments":arguments}))
    }
    fn edit(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.tool(name, arguments);
        let result = &response["result"];
        assert_eq!(result["isError"], false, "{response}");
        assert_eq!(
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            result["structuredContent"]
        );
        result["structuredContent"].clone()
    }
    fn close(mut self) {
        self.stdin.take();
        assert!(self.child.wait().unwrap().success());
    }
}
impl Drop for Mcp {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn fixture(path: &Path) {
    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=96x64:rate=30:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:duration=1",
            "-c:a",
            "pcm_s16le",
            "-c:v",
            "ffv1",
            "-threads",
            "1",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn mcp_lifecycle_edit_and_video_export() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    fixture(&base.join("source file.mkv"));
    let mut mcp = Mcp::start(base);
    assert_eq!(mcp.call("tools/list", json!({}))["error"]["code"], -32002);
    mcp.initialize("2025-11-25", "2025-11-25");
    let list = mcp.call("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);
    assert!(tools.iter().any(|t| t["name"] == "video_clear_history"));
    assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
    assert!(tools.iter().all(|t| t["name"] != "video_pipe"));
    assert_eq!(mcp.tool("video_pipe", json!({}))["error"]["code"], -32602);

    let read = mcp.edit(
        "video_read",
        json!({"name":"a","file":"source file.mkv","start":2,"stop":17}),
    );
    assert_eq!(read["clips"]["a"], 15);
    let cleared = mcp.edit("video_clear_history", json!({}));
    assert_eq!(cleared["undo"], 0);
    assert_eq!(cleared["redo"], 0);
    assert_eq!(cleared["clips"], read["clips"]);

    assert_eq!(
        mcp.edit(
            "video_cut",
            json!({"dest":"part","source":"a","start":0,"stop":6})
        )["clips"]["part"],
        6
    );
    assert_eq!(
        mcp.edit("video_join", json!({"dest":"final","sources":["a","part"]}))["clips"]["final"],
        21
    );
    let before = mcp.edit("video_stats", json!({}));
    mcp.edit(
        "video_frame",
        json!({"name":"final","index":4,"file":"still.png"}),
    );
    assert!(
        fs::read(base.join("still.png"))
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    mcp.edit(
        "video_replace",
        json!({"name":"final","index":0,"file":"still.png"}),
    );
    mcp.edit(
        "video_audio",
        json!({"name":"final","file":"source file.mkv"}),
    );
    mcp.edit("video_write", json!({"name":"final","file":"edited.mp4"}));
    let original = fs::read(base.join("edited.mp4")).unwrap();
    assert!(!original.is_empty());
    let duplicate = mcp.tool("video_write", json!({"name":"final","file":"edited.mp4"}));
    assert_eq!(duplicate["result"]["isError"], true);
    assert_eq!(
        duplicate["result"]["structuredContent"]["error"],
        "FileExistsError"
    );
    assert_eq!(fs::read(base.join("edited.mp4")).unwrap(), original);
    mcp.edit("video_drop", json!({"name":"final"}));
    assert_eq!(mcp.edit("video_undo", json!({}))["clips"]["final"], 21);
    assert!(
        mcp.edit("video_redo", json!({}))["clips"]
            .get("final")
            .is_none()
    );
    assert_eq!(before["spill_writes"], 0);
    mcp.close();

    let check = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,nb_frames",
            "-of",
            "json",
        ])
        .arg(base.join("edited.mp4"))
        .output()
        .unwrap();
    assert!(check.status.success());
    let streams: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(streams["streams"][0]["codec_name"], "h264");
    assert_eq!(streams["streams"][0]["nb_frames"], "21");
    assert_eq!(streams["streams"][1]["codec_name"], "aac");
}

#[test]
fn mcp_rejects_escapes_and_playlists_without_connecting() {
    let root = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let outside_media = outside.path().join("outside.mkv");
    fixture(&outside_media);
    std::os::unix::fs::symlink(&outside_media, root.path().join("escape.mkv")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("external-dir")).unwrap();
    fs::copy(&outside_media, root.path().join("source.mkv")).unwrap();
    fs::write(
        root.path().join("redirect.ffconcat"),
        format!("ffconcat version 1.0\nfile '{}'\n", outside_media.display()),
    )
    .unwrap();

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    fs::write(root.path().join("network.m3u8"), format!(
        "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nhttp://127.0.0.1:{port}/outside.ts\n#EXT-X-ENDLIST\n"
    )).unwrap();
    let (matched, stop) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (seen, finish) = (matched.clone(), stop.clone());
    let endpoint = thread::spawn(move || {
        while !finish.load(Ordering::Relaxed) {
            if let Ok((mut socket, _)) = listener.accept() {
                seen.store(true, Ordering::Relaxed);
                let _ = socket.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    let mut mcp = Mcp::start(root.path());
    mcp.initialize("2025-06-18", "2025-06-18");
    let attempts = [
        "../outside.mkv".to_owned(),
        outside_media.to_str().unwrap().to_owned(),
        "escape.mkv".to_owned(),
        "redirect.ffconcat".to_owned(),
        "network.m3u8".to_owned(),
        format!("http://127.0.0.1:{port}/outside.ts"),
    ];
    let results: Vec<_> = attempts
        .iter()
        .map(|file| mcp.tool("video_read", json!({"name":"bad","file":file})))
        .collect();
    stop.store(true, Ordering::Relaxed);
    endpoint.join().unwrap();
    assert!(
        !matched.load(Ordering::Relaxed),
        "FFmpeg opened a network connection"
    );
    for (file, result) in attempts.iter().zip(results) {
        assert_eq!(result["result"]["isError"], true, "{file}: {result}");
    }
    mcp.edit(
        "video_read",
        json!({"name":"valid","file":"source.mkv","start":0,"stop":4}),
    );
    for file in ["../bad.png", "external-dir/bad.png", "bad.txt"] {
        let result = mcp.tool("video_frame", json!({"name":"valid","index":0,"file":file}));
        assert_eq!(result["result"]["isError"], true, "{file}: {result}");
    }
    assert!(!outside.path().join("bad.png").exists());
    mcp.close();
}

#[test]
fn mcp_bounds_and_standard_cli_remain_available() {
    let root = TempDir::new().unwrap();
    let mut mcp = Mcp::start(root.path());
    writeln!(mcp.stdin.as_mut().unwrap(), "{{not-json}}").unwrap();
    assert_eq!(mcp.receive()["error"]["code"], -32700);
    mcp.stdin
        .as_mut()
        .unwrap()
        .write_all(&vec![b'x'; 1024 * 1024 + 1])
        .unwrap();
    writeln!(mcp.stdin.as_mut().unwrap()).unwrap();
    assert_eq!(mcp.receive()["error"]["code"], -32600);
    mcp.initialize("2099-09-09", "2025-11-25");
    assert_eq!(mcp.call("ping", json!({}))["result"], json!({}));
    assert_eq!(mcp.call("made-up", json!({}))["error"]["code"], -32601);
    assert_eq!(
        mcp.tool("video_read", json!({"name":"x","file":"test","start":0}))["result"]["isError"],
        true
    );
    mcp.close();

    let p = root.path().join("batch.vsh");
    fs::write(&p, "stats\nquit\n").unwrap();
    let out = Command::new(BIN).arg(&p).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["ok"],
        true
    );
    assert_eq!(
        Command::new(BIN)
            .arg("--mcp")
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        Command::new(BIN)
            .arg("--root")
            .arg(root.path())
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        Command::new(BIN)
            .args(["--mcp", "--root"])
            .arg(root.path())
            .arg(&p)
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}
