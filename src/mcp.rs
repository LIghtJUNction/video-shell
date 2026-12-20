use crate::error::{Error, Result};
use crate::session::Session;
use serde_json::{Map, Value, json};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};

const LATEST: &str = "2025-11-25";
const PREVIOUS: &str = "2025-06-18";
const MAX_MESSAGE: usize = 1024 * 1024;

pub struct Root(PathBuf);
impl Root {
    pub fn new(root: &Path) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        if !root.is_dir() {
            return Err(Error::value("MCP root must be an existing directory"));
        }
        Ok(Self(root))
    }
    fn media(&self, path: &str, output_suffix: Option<&str>) -> Result<String> {
        let relative = Path::new(path);
        if path.is_empty()
            || !relative
                .components()
                .any(|c| matches!(c, Component::Normal(_)))
            || relative
                .components()
                .any(|c| !matches!(c, Component::CurDir | Component::Normal(_)))
        {
            return Err(Error::value(
                "use a file path relative to the MCP root without parent traversal",
            ));
        }
        let target = self.0.join(relative);
        let canonical = if let Some(suffix) = output_suffix {
            if !relative
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(suffix))
            {
                return Err(Error::value(format!(
                    "output must have the .{suffix} extension"
                )));
            }
            let dir = fs::canonicalize(target.parent().expect("joined relative filename"))?;
            if !dir.starts_with(&self.0) || !dir.is_dir() {
                return Err(Error::value(
                    "output directory is outside the MCP root or is not a directory",
                ));
            }
            let output = dir.join(
                relative
                    .file_name()
                    .ok_or_else(|| Error::value("output filename is required"))?,
            );
            match output.symlink_metadata() {
                Ok(_) => return Err(Error::new("FileExistsError", "output already exists")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => output,
                Err(e) => return Err(e.into()),
            }
        } else {
            let file = fs::canonicalize(target)?;
            if !file.starts_with(&self.0) || !file.is_file() {
                return Err(Error::value(
                    "input is outside the MCP root or is not a regular file",
                ));
            }
            file
        };
        canonical
            .into_os_string()
            .into_string()
            .map_err(|_| Error::value("media path must be valid UTF-8"))
    }
}

struct Tool {
    name: &'static str,
    command: &'static str,
    description: &'static str,
    fields: &'static [&'static str],
    optional: &'static [&'static str],
}
const TOOLS: &[Tool] = &[
    Tool {
        name: "video_read",
        command: "read",
        description: "Read a local video into a named clip. Optional start/stop are a paired half-open frame range.",
        fields: &["name", "file"],
        optional: &["start", "stop"],
    },
    Tool {
        name: "video_cut",
        command: "cut",
        description: "Create a named clip by cutting an existing clip over [start, stop).",
        fields: &["dest", "source", "start", "stop"],
        optional: &[],
    },
    Tool {
        name: "video_join",
        command: "join",
        description: "Join the existing clips in order. Picture and sound are retained.",
        fields: &["dest", "sources"],
        optional: &[],
    },
    Tool {
        name: "video_frame",
        command: "frame",
        description: "Export a zero-based frame to a new PNG path under the media root.",
        fields: &["name", "index", "file"],
        optional: &[],
    },
    Tool {
        name: "video_replace",
        command: "replace",
        description: "Replace one frame with a local image while retaining the existing audio.",
        fields: &["name", "index", "file"],
        optional: &[],
    },
    Tool {
        name: "video_audio",
        command: "audio",
        description: "Replace a clip's audio, trimming or adding silence to match its duration.",
        fields: &["name", "file"],
        optional: &[],
    },
    Tool {
        name: "video_write",
        command: "write",
        description: "Export a clip as a new H.264/AAC MP4 under the media root.",
        fields: &["name", "file"],
        optional: &[],
    },
    Tool {
        name: "video_drop",
        command: "drop",
        description: "Remove a clip from this session, without deleting any source file.",
        fields: &["name"],
        optional: &[],
    },
    Tool {
        name: "video_undo",
        command: "undo",
        description: "Undo the most recent clip edit.",
        fields: &[],
        optional: &[],
    },
    Tool {
        name: "video_redo",
        command: "redo",
        description: "Redo the most recently undone clip edit.",
        fields: &[],
        optional: &[],
    },
    Tool {
        name: "video_clear_history",
        command: "clear-history",
        description: "Discard undo and redo history and reclaim unreferenced cache blocks; preserve current clips and all source/export files.",
        fields: &[],
        optional: &[],
    },
    Tool {
        name: "video_stats",
        command: "stats",
        description: "Return clip lengths, format, history, and cache usage.",
        fields: &[],
        optional: &[],
    },
];

fn field_schema(field: &str) -> Value {
    match field {
        "start" | "stop" | "index" => json!({"type":"integer", "minimum":0}),
        "sources" => {
            json!({"type":"array", "items":{"type":"string", "minLength":1}, "minItems":1, "maxItems":1024})
        }
        "file" => {
            json!({"type":"string", "minLength":1, "description":"Path relative to the configured MCP media root."})
        }
        _ => json!({"type":"string", "minLength":1}),
    }
}

impl Tool {
    fn descriptor(&self) -> Value {
        let properties: Map<String, Value> = self
            .fields
            .iter()
            .chain(self.optional)
            .map(|field| ((*field).to_owned(), field_schema(field)))
            .collect();
        let mut schema = json!({"type":"object", "properties":properties, "required":self.fields, "additionalProperties":false});
        if self.command == "read" {
            schema["dependentRequired"] = json!({"start":["stop"],"stop":["start"]});
        }
        json!({"name":self.name, "description":self.description, "inputSchema":schema})
    }
    fn words(&self, args: &Map<String, Value>, root: &Root) -> Result<Vec<String>> {
        for key in args.keys() {
            if !self.fields.contains(&key.as_str()) && !self.optional.contains(&key.as_str()) {
                return Err(Error::value(format!("unexpected argument {key}")));
            }
        }
        if self.command == "read" && args.contains_key("start") != args.contains_key("stop") {
            return Err(Error::value("start and stop must be supplied together"));
        }
        let mut words = vec![self.command.to_owned()];
        for &field in self.fields.iter().chain(self.optional) {
            let value = match args.get(field) {
                Some(value) => value,
                None if self.optional.contains(&field) => continue,
                None => return Err(Error::value(format!("missing argument {field}"))),
            };
            let invalid = || Error::value(format!("invalid argument {field}"));
            match field {
                "start" | "stop" | "index" => {
                    let number = value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or_else(invalid)?;
                    words.push(number.to_string());
                }
                "sources" => {
                    let names = value
                        .as_array()
                        .filter(|n| (1..=1024).contains(&n.len()))
                        .ok_or_else(invalid)?;
                    for name in names {
                        words.push(nonempty_str(name).ok_or_else(invalid)?.to_owned());
                    }
                }
                "file" => {
                    let path = nonempty_str(value).ok_or_else(invalid)?;
                    let suffix = match self.command {
                        "frame" => Some("png"),
                        "write" => Some("mp4"),
                        _ => None,
                    };
                    words.push(root.media(path, suffix)?);
                }
                _ => words.push(nonempty_str(value).ok_or_else(invalid)?.to_owned()),
            }
        }
        Ok(words)
    }
}

fn nonempty_str(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains('\0'))
}

enum Phase {
    New,
    Initializing,
    Running,
}
struct Service<'a> {
    editor: &'a mut Session,
    root: Root,
    phase: Phase,
}

fn response(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "result":result})
}
fn rpc_error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}})
}
fn tool_result(value: Value, is_error: bool) -> Value {
    json!({
        "content":[{"type":"text","text":value.to_string()}],
        "structuredContent":value,
        "isError":is_error
    })
}

impl Service<'_> {
    fn message(&mut self, packet: &Value) -> Option<Value> {
        let id = packet.get("id");
        let method = packet.get("method").and_then(Value::as_str);
        let valid_id = id.is_none_or(|id| id.is_string() || id.is_i64() || id.is_u64());
        if packet.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || method.is_none()
            || !valid_id
        {
            return Some(rpc_error(&Value::Null, -32600, "Invalid Request"));
        }
        let method = method.expect("validated method");
        let Some(id) = id else {
            if method == "notifications/initialized" && matches!(self.phase, Phase::Initializing) {
                self.phase = Phase::Running;
            }
            // JSON-RPC notifications never receive a response.
            return None;
        };
        let params = packet.get("params");
        let bad_params = || rpc_error(id, -32602, "Invalid params");
        Some(match method {
            "ping" => response(id, json!({})),
            "initialize" => {
                if !matches!(self.phase, Phase::New) {
                    return Some(rpc_error(id, -32600, "MCP session is already initialized"));
                }
                let requested = params
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Value::as_str);
                let Some(requested) = requested else {
                    return Some(bad_params());
                };
                if params
                    .and_then(|p| p.get("capabilities"))
                    .and_then(Value::as_object)
                    .is_none()
                    || ["name", "version"].iter().any(|key| {
                        params
                            .and_then(|p| p.get("clientInfo"))
                            .and_then(|p| p.get(*key))
                            .and_then(nonempty_str)
                            .is_none()
                    })
                {
                    return Some(bad_params());
                }
                let protocol = match requested {
                    PREVIOUS => PREVIOUS,
                    _ => LATEST,
                };
                self.phase = Phase::Initializing;
                response(
                    id,
                    json!({
                        "protocolVersion":protocol,
                        "serverInfo":{"name":"video-shell","version":env!("CARGO_PKG_VERSION")},
                        "capabilities":{"tools":{"listChanged":false}}
                    }),
                )
            }
            "tools/list" | "tools/call" if !matches!(self.phase, Phase::Running) => {
                rpc_error(id, -32002, "MCP session is not ready")
            }
            "tools/list" => {
                if params.is_some_and(|p| !p.is_object())
                    || params.and_then(|p| p.get("cursor")).is_some()
                {
                    return Some(bad_params());
                }
                response(
                    id,
                    json!({"tools":TOOLS.iter().map(Tool::descriptor).collect::<Vec<_>>()}),
                )
            }
            "tools/call" => {
                let name = params.and_then(|p| p.get("name")).and_then(Value::as_str);
                let Some(tool) = TOOLS.iter().find(|t| Some(t.name) == name) else {
                    return Some(rpc_error(id, -32602, "Unknown or missing tool name"));
                };
                let empty = Map::new();
                let args = match params.and_then(|p| p.get("arguments")) {
                    None => &empty,
                    Some(Value::Object(args)) => args,
                    Some(_) => return Some(bad_params()),
                };
                let result = match tool
                    .words(args, &self.root)
                    .and_then(|words| self.editor.run(&words))
                {
                    Ok(value) => tool_result(value.unwrap_or_else(|| json!({})), false),
                    Err(err) => tool_result(json!({"error":err.kind,"message":err.message}), true),
                };
                response(id, result)
            }
            _ => rpc_error(id, -32601, "Method not found"),
        })
    }
}

enum Line {
    Eof,
    Message,
    Oversize,
}
fn read_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<Line> {
    line.clear();
    let mut overflow = false;
    loop {
        let pending = input.fill_buf()?;
        if pending.is_empty() {
            return Ok(if overflow {
                Line::Oversize
            } else if line.is_empty() {
                Line::Eof
            } else {
                Line::Message
            });
        }
        let end = pending.iter().position(|b| *b == b'\n');
        let length = end.unwrap_or(pending.len());
        if !overflow {
            if length > MAX_MESSAGE - line.len() {
                overflow = true;
                line.clear();
            } else {
                line.extend_from_slice(&pending[..length]);
            }
        }
        input.consume(length + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(if overflow {
                Line::Oversize
            } else {
                Line::Message
            });
        }
    }
}

pub fn serve(
    editor: &mut Session,
    root: Root,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let mut service = Service {
        editor,
        root,
        phase: Phase::New,
    };
    let mut line = Vec::new();
    loop {
        let message = match read_line(&mut input, &mut line)? {
            Line::Eof => return Ok(()),
            Line::Oversize => Some(rpc_error(&Value::Null, -32600, "MCP message exceeds 1 MiB")),
            Line::Message if line.iter().all(u8::is_ascii_whitespace) => continue,
            Line::Message => match serde_json::from_slice::<Value>(&line) {
                Ok(value) => service.message(&value),
                Err(_) => Some(rpc_error(&Value::Null, -32700, "Parse error")),
            },
        };
        if let Some(message) = message {
            writeln!(output, "{message}")?;
            output.flush()?;
        }
    }
}
