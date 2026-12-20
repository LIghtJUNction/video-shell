use crate::cache::{Key, Store};
use crate::error::{Error, Result};
use crate::workspace::{self, EXPORT_PREFIX, Workspace};
use serde_json::Value;
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

pub type Frame = (Key, Option<Key>);

#[derive(Clone, Copy)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rgb_bytes: usize,
}
impl Format {
    fn audio_samples(self) -> usize {
        (48_000 / self.fps) as usize
    }
    fn pcm_bytes(self) -> usize {
        self.audio_samples() * 4
    }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-xerror",
        "-threads",
        "2",
        "-filter_threads",
        "2",
    ]);
    cmd
}
fn checked(name: &str, status: ExitStatus) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(Error::new(
            "RuntimeError",
            format!("{name} exited with {status}"),
        ))
    }
}

pub struct Source {
    path: PathBuf,
    confined: bool,
    pub video: bool,
    pub audio: bool,
}
fn restrict_input(cmd: &mut Command, confined: bool) {
    if confined {
        // Keep MCP inputs on conventional self-contained local media. Avoid
        // concat, playlists, image sequences, and FFmpeg network protocols.
        cmd.args([
            "-protocol_whitelist", "file",
            "-format_whitelist",
            "aac,aiff,avi,flac,gif,gif_pipe,jpeg_pipe,matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,mp3,ogg,png_pipe,wav,webp_pipe",
        ]);
    }
}

pub fn probe(path: &Path, confined: bool) -> Result<Source> {
    let path = fs::canonicalize(path)?;
    if !path.is_file() {
        return Err(Error::value("expected a local file"));
    }
    let mut cmd = Command::new("ffprobe");
    restrict_input(&mut cmd, confined);
    let report = cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "json",
        ])
        .arg(&path)
        .stderr(Stdio::inherit())
        .output()?;
    checked("ffprobe", report.status)?;
    let metadata: Value = serde_json::from_slice(&report.stdout)?;
    let streams = metadata
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::value("invalid ffprobe stream metadata"))?;
    let has = |kind| {
        streams
            .iter()
            .any(|s| s.get("codec_type").and_then(Value::as_str) == Some(kind))
    };
    Ok(Source {
        path,
        confined,
        video: has("video"),
        audio: has("audio"),
    })
}

fn input(source: &Source, fmt: Format, start: usize) -> Command {
    let mut cmd = ffmpeg();
    restrict_input(&mut cmd, source.confined);
    cmd.arg("-ss")
        .arg(format!("{:.12}", start as f64 / fmt.fps as f64))
        .arg("-i")
        .arg(&source.path);
    cmd
}
fn block_size(size: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(size)
        .map_err(|_| Error::value("media block is too large"))?;
    data.resize(size, 0);
    Ok(data)
}
fn read_block(reader: &mut impl Read, block: &mut [u8]) -> Result<bool> {
    let mut got = 0;
    while got < block.len() {
        match reader.read(&mut block[got..]) {
            Ok(0) if got == 0 => return Ok(false),
            Ok(0) => {
                return Err(Error::value(format!(
                    "incomplete block: got {got} of {} bytes",
                    block.len()
                )));
            }
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

fn decode(mut cmd: Command, size: usize, cache: &Store) -> Result<Vec<Key>> {
    let mut block = block_size(size)?;
    let mut process = Process(cmd.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?);
    let mut output = process.0.stdout.take().expect("piped ffmpeg stdout");
    let mut keys = Vec::new();
    while read_block(&mut output, &mut block)? {
        keys.push(cache.add(&block)?);
    }
    checked("ffmpeg", process.0.wait()?)?;
    Ok(keys)
}

pub fn pictures(
    source: &Source,
    fmt: Format,
    start: usize,
    count: Option<usize>,
    cache: &Store,
    still: bool,
) -> Result<Vec<Key>> {
    let mut cmd = input(source, fmt, start);
    let rate = if still {
        String::new()
    } else {
        format!("fps={},", fmt.fps)
    };
    let filter = format!(
        "{rate}scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1",
        w = fmt.width,
        h = fmt.height
    );
    cmd.args(["-map", "0:v:0", "-vf", &filter]);
    if let Some(count) = count {
        cmd.arg("-frames:v").arg(count.to_string());
    }
    cmd.args(["-f", "rawvideo", "-threads", "1", "-pix_fmt", "rgb24", "-"]);
    decode(cmd, fmt.rgb_bytes, cache)
}
pub fn soundtrack(
    source: &Source,
    fmt: Format,
    start: usize,
    count: usize,
    cache: &Store,
) -> Result<Vec<Key>> {
    let mut cmd = input(source, fmt, start);
    let samples = count
        .checked_mul(fmt.audio_samples())
        .ok_or_else(|| Error::value("audio range is too large"))?;
    let filter = format!("aresample=48000:async=1:first_pts=0,apad,atrim=end_sample={samples}");
    cmd.args([
        "-map", "0:a:0", "-af", &filter, "-ac", "2", "-f", "s16le", "-",
    ]);
    let result = decode(cmd, fmt.pcm_bytes(), cache)?;
    if result.len() != count {
        return Err(Error::value("could not align audio to picture"));
    }
    Ok(result)
}

fn video_feed(mut input: impl Write, cache: &Store, clip: &[Frame]) -> Result<()> {
    for &(key, _) in clip {
        input.write_all(&cache.get(key)?)?;
    }
    Ok(())
}

fn group_kill(pid: u32) {
    // The child was created with pgid == pid. Closing the entire group also
    // releases inherited pipes held by descendants when a filter times out.
    unsafe {
        libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
    }
}
pub fn filtered(
    cache: &Store,
    clip: &[Frame],
    fmt: Format,
    args: &[String],
    timeout: Duration,
) -> Result<Vec<Frame>> {
    let mut block = block_size(fmt.rgb_bytes)?;
    let mut proc = Process(
        Command::new(&args[0])
            .args(&args[1..])
            .env("VSH_WIDTH", fmt.width.to_string())
            .env("VSH_HEIGHT", fmt.height.to_string())
            .env("VSH_FPS", fmt.fps.to_string())
            .env("VSH_FRAMES", clip.len().to_string())
            .env("VSH_FORMAT", "rgb24")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()?,
    );
    let pid = proc.0.id();
    let input = proc.0.stdin.take().expect("piped filter stdin");
    let mut output = proc.0.stdout.take().expect("piped filter stdout");
    let timed_out = AtomicBool::new(false);
    let (stop, signal) = mpsc::channel();
    thread::scope(|scope| {
        let timer_flag = &timed_out;
        let timer = scope.spawn(move || {
            if matches!(
                signal.recv_timeout(timeout),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                timer_flag.store(true, Ordering::Release);
                group_kill(pid);
            }
        });
        let writer = scope.spawn(move || video_feed(input, cache, clip));
        let results = (|| {
            let mut result = Vec::new();
            while read_block(&mut output, &mut block)? {
                if result.len() >= clip.len() {
                    return Err(Error::value("filter emitted too many frames"));
                }
                result.push((cache.add(&block)?, clip[result.len()].1));
            }
            Ok(result)
        })();
        drop(output);
        if results.is_err() {
            group_kill(pid);
        }
        let written = writer
            .join()
            .map_err(|_| Error::new("RuntimeError", "filter input worker panicked"));
        // Keep the watchdog live until the direct child exits, even if it
        // closes stdout early but remains running.
        let status = proc.0.wait();
        let _ = stop.send(());
        timer
            .join()
            .map_err(|_| Error::new("RuntimeError", "filter watchdog panicked"))?;
        if timed_out.load(Ordering::Acquire) {
            return Err(Error::new("TimeoutError", "filter timed out"));
        }
        let result = results?;
        checked(&args[0], status?)?;
        written??;
        if result.len() != clip.len() {
            return Err(Error::value("filter emitted too few frames"));
        }
        Ok(result)
    })
}

fn raw_input(fmt: Format) -> Command {
    let mut cmd = ffmpeg();
    cmd.args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-s"])
        .arg(format!("{}x{}", fmt.width, fmt.height))
        .arg("-framerate")
        .arg(fmt.fps.to_string())
        .args(["-i", "pipe:0"]);
    cmd
}

fn new_file(
    target: &Path,
    render: impl FnOnce(&tempfile::NamedTempFile) -> Result<()>,
) -> Result<()> {
    if target.symlink_metadata().is_ok() {
        return Err(Error::new(
            "FileExistsError",
            format!("output already exists: {}", target.display()),
        ));
    }
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    workspace::sweep(dir, EXPORT_PREFIX);
    let workspace = Workspace::new(dir, EXPORT_PREFIX)?;
    let output = tempfile::Builder::new()
        .prefix("output-")
        .tempfile_in(workspace.path())?;
    render(&output)?;
    // Atomic creation without clobbering an output that appeared while encoding.
    output
        .persist_noclobber(target)
        .map_err(|e| Error::from(e.error))?;
    Ok(())
}

pub fn snapshot(cache: &Store, key: Key, fmt: Format, target: &Path) -> Result<()> {
    new_file(target, |out| {
        let mut cmd = raw_input(fmt);
        cmd.args([
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
        let rgb = cache.get(key)?;
        let mut proc = Process(
            cmd.stdin(Stdio::piped())
                .stdout(out.as_file().try_clone()?)
                .spawn()?,
        );
        let feed = proc
            .0
            .stdin
            .take()
            .expect("piped ffmpeg stdin")
            .write_all(&rgb);
        if feed.is_err() {
            let _ = proc.0.kill();
        }
        feed?;
        checked("ffmpeg", proc.0.wait()?)
    })
}

pub fn encode(cache: &Store, clip: &[Frame], fmt: Format, target: &Path, crf: u32) -> Result<()> {
    new_file(target, |out| {
        let mut cmd = raw_input(fmt);
        let pipe = if clip.iter().any(|f| f.1.is_some()) {
            Some(io::pipe()?)
        } else {
            None
        };
        if let Some((reader, _)) = &pipe {
            let fd = reader.as_raw_fd();
            cmd.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
                .arg(format!("pipe:{fd}"))
                .args(["-c:a", "aac", "-b:a", "192k"]);
            // The parent's pipe remains close-on-exec. Clear the flag on the
            // read end in the child alone so FFmpeg can consume PCM via pipe:fd.
            unsafe {
                cmd.pre_exec(move || {
                    if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                        Err(io::Error::last_os_error())
                    } else {
                        Ok(())
                    }
                });
            }
        }
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf"])
            .arg(crf.to_string())
            .args([
                "-threads",
                "4",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "mp4",
                "-movflags",
                "+faststart",
                "-y",
            ])
            .arg(out.path());
        let mut proc = Process(cmd.stdin(Stdio::piped()).spawn()?);
        let stdin = proc.0.stdin.take().expect("piped ffmpeg stdin");
        let writer = pipe.map(|(reader, writer)| {
            drop(reader);
            writer
        });
        thread::scope(|scope| {
            let audio = writer.map(|mut writer| {
                scope.spawn(move || -> Result<()> {
                    let silence = vec![0; fmt.pcm_bytes()];
                    for &(_, key) in clip {
                        if let Some(key) = key {
                            writer.write_all(&cache.get(key)?)?;
                        } else {
                            writer.write_all(&silence)?;
                        }
                    }
                    Ok(())
                })
            });
            let video = video_feed(stdin, cache, clip);
            if video.is_err() {
                let _ = proc.0.kill();
            }
            let status = proc.0.wait();
            if let Some(audio) = audio {
                audio
                    .join()
                    .map_err(|_| Error::new("RuntimeError", "audio input worker panicked"))??;
            }
            video?;
            checked("ffmpeg", status?)
        })
    })
}
