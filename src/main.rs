#[cfg(not(unix))]
compile_error!("video-shell currently requires Linux or macOS for inherited media pipes");

mod cache;
mod error;
mod mcp;
mod media;
mod session;
mod workspace;

use clap::{Parser, error::ErrorKind};
use serde_json::json;
use std::fs::File;
use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    version,
    about = "Memory-first video editor. One JSON result per command."
)]
struct Options {
    /// Run the Model Context Protocol server on stdin/stdout.
    #[arg(long, requires = "root", conflicts_with_all = ["script", "keep_going"])]
    mcp: bool,
    /// Limit MCP media paths to this existing local directory.
    #[arg(long, requires = "mcp")]
    root: Option<PathBuf>,
    /// Batch file; omit to read stdin.
    script: Option<PathBuf>,
    #[arg(long, default_value = "1280x720", value_name = "WIDTHxHEIGHT")]
    size: String,
    #[arg(long, default_value_t = 30)]
    fps: u32,
    #[arg(long, default_value_t = 256)]
    ram_mib: usize,
    #[arg(long)]
    temp_dir: Option<PathBuf>,
    /// Maximum number of undo/redo steps.
    #[arg(long, default_value_t = 12)]
    history: usize,
    /// Maximum additional compressed history payload, in MiB (0 disables history).
    #[arg(long, default_value_t = 1024)]
    history_mib: usize,
    /// Seconds per external filter.
    #[arg(long, default_value_t = 120.0)]
    timeout: f64,
    #[arg(long, default_value_t = 17)]
    crf: u32,
    /// Continue on command errors; still exit nonzero.
    #[arg(long)]
    keep_going: bool,
}

fn run() -> io::Result<ExitCode> {
    let opt = Options::parse();
    let mut editor = session::Session::new(
        &opt.size,
        opt.fps,
        opt.ram_mib,
        (opt.history, opt.history_mib),
        opt.temp_dir,
        opt.timeout,
        opt.crf,
    )
    .unwrap_or_else(|e| clap::Error::raw(ErrorKind::ValueValidation, e.to_string()).exit());
    if let Some(root) = opt.root {
        editor.restrict_media();
        let root = mcp::Root::new(&root)
            .unwrap_or_else(|e| clap::Error::raw(ErrorKind::ValueValidation, e.to_string()).exit());
        mcp::serve(&mut editor, root, io::stdin().lock(), io::stdout().lock())?;
        return Ok(ExitCode::SUCCESS);
    }
    let interactive =
        opt.script.as_ref().is_none_or(|p| p.as_os_str() == "-") && io::stdin().is_terminal();
    let mut source: Box<dyn BufRead> = match opt.script {
        Some(path) if path.as_os_str() != "-" => Box::new(BufReader::new(File::open(path)?)),
        _ => Box::new(io::stdin().lock()),
    };
    let mut out = io::stdout().lock();
    let mut buffer = String::new();
    let mut line = 0u64;
    let mut ok = true;
    loop {
        buffer.clear();
        if interactive {
            eprint!("vsh> ");
            io::stderr().flush()?;
        }
        if source.read_line(&mut buffer)? == 0 || matches!(buffer.trim(), "quit" | "exit") {
            break;
        }
        line += 1;
        let value = match session::parse_words(&buffer).and_then(|words| editor.run(&words)) {
            Ok(Some(mut result)) => {
                result["ok"] = json!(true);
                result["line"] = json!(line);
                result
            }
            Ok(None) => continue,
            Err(error) => {
                ok = false;
                json!({"ok":false, "line":line, "error":error.kind, "message":error.message})
            }
        };
        let success = value["ok"] == true;
        writeln!(out, "{value}")?;
        out.flush()?;
        if !success && !opt.keep_going && !interactive {
            break;
        }
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            if error.kind() != io::ErrorKind::BrokenPipe {
                eprintln!("video-shell: {error}");
            }
            ExitCode::FAILURE
        }
    }
}
