#![cfg(unix)]

use serde_json::{Value, json};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(10);

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<io::Result<String>>,
}

impl Client {
    fn start(root: &Path, spill: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_video-shell"))
            .args(["--mcp", "--root"])
            .arg(root)
            .args([
                "--size",
                "32x24",
                "--fps",
                "5",
                "--ram-mib",
                "0",
                "--temp-dir",
            ])
            .arg(spill)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start MCP server");
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input: Some(input),
            output,
        }
    }

    fn send(&mut self, line: &str) {
        let input = self.input.as_mut().expect("stdin should still be open");
        writeln!(input, "{line}").expect("write MCP request");
        input.flush().expect("flush MCP request");
    }

    fn response(&self, context: &str) -> Value {
        let line = self
            .output
            .recv_timeout(WAIT)
            .unwrap_or_else(|err| panic!("{context}: no flushed MCP response before EOF: {err}"))
            .expect("read MCP stdout");
        serde_json::from_str(&line)
            .unwrap_or_else(|err| panic!("{context}: invalid JSON on MCP stdout: {err}; {line:?}"))
    }

    fn request(&mut self, id: i32, method: &str, params: Value) -> Value {
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string());
        let reply = self.response(method);
        assert_eq!(reply["jsonrpc"], "2.0", "{reply}");
        assert_eq!(reply["id"], id, "{reply}");
        reply
    }

    fn initialize(&mut self) {
        let reply = self.request(
            1,
            "initialize",
            json!({
                "protocolVersion":"2025-11-25",
                "capabilities":{},
                "clientInfo":{"name":"stream-regression","version":"0"}
            }),
        );
        assert_eq!(reply["result"]["protocolVersion"], "2025-11-25", "{reply}");
        assert_eq!(
            reply["result"]["serverInfo"]["name"], "video-shell",
            "{reply}"
        );
        self.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    }

    fn call(&mut self, id: i32, name: &str, arguments: Value, is_error: bool) -> Value {
        let reply = self.request(id, "tools/call", json!({"name":name,"arguments":arguments}));
        let result = &reply["result"];
        assert_eq!(result["isError"], is_error, "{name}: {reply}");
        let payload = &result["structuredContent"];
        let text = result["content"][0]["text"]
            .as_str()
            .expect("MCP text result");
        assert_eq!(&serde_json::from_str::<Value>(text).unwrap(), payload);
        payload.clone()
    }

    fn finish(mut self) {
        // Close stdin only after all expected responses have arrived.
        drop(self.input.take());
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for MCP child") {
                assert!(status.success(), "MCP exit after EOF: {status}");
                break;
            }
            assert!(start.elapsed() < WAIT, "MCP did not exit after EOF");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            matches!(
                self.output.recv_timeout(WAIT),
                Err(RecvTimeoutError::Disconnected)
            ),
            "MCP stdout did not close cleanly or emitted unexpected trailing lines"
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // On assertion failure or timeout, kill and reap rather than leaking the
        // long-lived process or hanging the test suite.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn mcp_reuses_one_live_session_across_errors_and_edits() {
    let root = TempDir::new().unwrap();
    let spill = root.path().join("spill");
    fs::create_dir(&spill).unwrap();
    let source = root.path().join("synthetic source.mkv");
    let fixture = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=32x24:rate=5:duration=1.2",
            "-c:v",
            "ffv1",
            "-threads",
            "1",
        ])
        .arg(&source)
        .output()
        .expect("generate synthetic FFV1 test clip");
    assert!(
        fixture.status.success(),
        "ffmpeg: {}",
        String::from_utf8_lossy(&fixture.stderr)
    );

    let mut client = Client::start(root.path(), &spill);
    client.initialize();
    let tools = client.request(2, "tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().expect("MCP tool list");
    assert!(tools.iter().any(|tool| tool["name"] == "video_stats"));

    let baseline = client.call(3, "video_stats", json!({}), false);
    assert_eq!(baseline["clips"], json!({}));
    assert_eq!(baseline["backed_blocks"], 0);

    let read = client.call(
        4,
        "video_read",
        json!({"name":"original","file":"synthetic source.mkv","start":0,"stop":6}),
        false,
    );
    assert_eq!(read["clips"], json!({"original":6}));
    assert_eq!(read["resident_bytes"], 0);
    assert!(read["backed_blocks"].as_u64().unwrap() > 0);
    assert!(fs::read_dir(&spill).unwrap().count() > 0);

    // Both a bad JSON-RPC line and a media-operation error must recover on
    // this connection. This range lets a decode produce a partial result.
    client.send("{not valid json}");
    let bad = client.response("malformed MCP request");
    assert_eq!(bad["id"], Value::Null, "{bad}");
    assert_eq!(bad["error"]["code"], -32700, "{bad}");
    let error = client.call(
        5,
        "video_read",
        json!({"name":"failed","file":"synthetic source.mkv","start":5,"stop":8}),
        true,
    );
    assert_eq!(error["message"], "requested range exceeds source");
    let unchanged = client.call(6, "video_stats", json!({}), false);
    for key in ["clips", "undo", "redo", "resident_bytes", "backed_blocks"] {
        assert_eq!(unchanged[key], read[key], "failed read changed {key}");
    }

    let cut = client.call(
        7,
        "video_cut",
        json!({"dest":"slice","source":"original","start":1,"stop":4}),
        false,
    );
    assert_eq!(cut["clips"], json!({"original":6,"slice":3}));
    assert_eq!(cut["spill_writes"], unchanged["spill_writes"]);
    assert_eq!(cut["backed_blocks"], read["backed_blocks"]);

    let undo = client.call(8, "video_undo", json!({}), false);
    assert_eq!(undo["clips"], json!({"original":6}));
    assert_eq!(undo["redo"], 1);
    let redo = client.call(9, "video_redo", json!({}), false);
    assert_eq!(redo["clips"], cut["clips"]);
    assert_eq!(redo["redo"], 0);
    assert_eq!(redo["spill_writes"], cut["spill_writes"]);

    let original = client.call(
        10,
        "video_frame",
        json!({"name":"original","index":1,"file":"original.png"}),
        false,
    );
    let replayed = client.call(
        11,
        "video_frame",
        json!({"name":"slice","index":0,"file":"replayed.png"}),
        false,
    );
    assert_eq!(replayed["spill_writes"], original["spill_writes"]);
    let bytes = fs::read(root.path().join("original.png")).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(fs::read(root.path().join("replayed.png")).unwrap(), bytes);

    client.finish();
    assert_eq!(fs::read_dir(&spill).unwrap().count(), 0);
    assert!(source.is_file());

    let mut fresh = Client::start(root.path(), &spill);
    fresh.initialize();
    assert_eq!(fresh.call(2, "video_stats", json!({}), false), baseline);
    fresh.finish();
}
