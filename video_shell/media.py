"""All media crossing a process boundary is RGB24 or 48 kHz stereo PCM."""

import json
import os
import signal
import subprocess as sp
import threading
from contextlib import contextmanager
from pathlib import Path

FF = ["ffmpeg", "-nostdin", "-loglevel", "error", "-xerror", "-threads", "2",
      "-filter_threads", "2"]


def probe(path):
    path = Path(path).resolve(strict=True)
    if not path.is_file():
        raise ValueError("expected a local file")
    report = sp.check_output(["ffprobe", "-v", "error", "-show_entries",
                              "stream=codec_type", "-of", "json", str(path)])
    return str(path), {s["codec_type"] for s in json.loads(report)["streams"]}


def checked(proc):
    if proc.wait():
        raise RuntimeError(f"{proc.args[0]} exited with status {proc.returncode}")


@contextmanager
def output_stream(args):
    with sp.Popen(args, stdout=sp.PIPE) as proc:
        try:
            yield proc.stdout
            checked(proc)
        finally:
            if proc.poll() is None:
                proc.kill()


def read_units(stream, size):
    while True:
        block = stream.read(size)
        if not block:
            return
        if len(block) != size:
            raise ValueError(f"incomplete block: got {len(block)} of {size} bytes")
        yield block


def input_args(path, start, fps):
    return FF + ["-ss", f"{start / fps:.12f}", "-i", path]


def pictures(path, size, fps, start, count, cache, *, still=False):
    w, h = size
    # A single PNG often carries a nominal 1/25 s duration. At 12 fps or
    # below, a frame-rate conversion could discard the entire image.
    rate = "" if still else f"fps={fps},"
    video_filter = (f"{rate}scale={w}:{h}:force_original_aspect_ratio=decrease,"
                    f"pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1")
    args = input_args(path, start, fps) + ["-map", "0:v:0", "-vf", video_filter]
    if count is not None:
        args += ["-frames:v", str(count)]
    with output_stream(args + ["-f", "rawvideo", "-threads", "1", "-pix_fmt", "rgb24", "-"]) as pipe:
        return [cache.add(b) for b in read_units(pipe, w * h * 3)]


def soundtrack(path, fps, start, count, cache):
    samples = 48000 // fps
    af = f"aresample=48000:async=1:first_pts=0,apad,atrim=end_sample={count * samples}"
    args = input_args(path, start, fps) + ["-map", "0:a:0", "-af", af, "-ac", "2", "-f", "s16le", "-"]
    with output_stream(args) as pipe:
        keys = [cache.add(b) for b in read_units(pipe, samples * 4)]
    if len(keys) != count:
        raise ValueError("could not align audio to picture")
    return keys


def feed(stream, blocks, errors):
    try:
        with stream:
            for data in blocks:
                stream.write(data)
    except Exception as err:
        errors.append(err)


def filtered(cache, clip, size, fps, args, timeout):
    w, h = size
    env = dict(os.environ, VSH_WIDTH=str(w), VSH_HEIGHT=str(h),
               VSH_FPS=str(fps), VSH_FRAMES=str(len(clip)), VSH_FORMAT="rgb24")
    # Separate reader/writer: even filters buffering multiple frames cannot
    # stall on a full pipe in the opposite direction.
    with sp.Popen(args, stdin=sp.PIPE, stdout=sp.PIPE, env=env, start_new_session=True) as p:
        errors = []
        timed_out = threading.Event()

        def terminate():
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

        def expire():
            timed_out.set()
            terminate()

        timer = threading.Timer(timeout, expire)
        worker = threading.Thread(target=feed, args=(p.stdin, (cache.get(v) for v, _ in clip), errors))
        timer.start()
        worker.start()
        result = []
        try:
            for frame in read_units(p.stdout, w * h * 3):
                if len(result) >= len(clip):
                    raise ValueError("filter emitted too many frames")
                result.append((cache.add(frame), clip[len(result)][1]))
            p.wait()
            worker.join()
            if timed_out.is_set():
                raise TimeoutError("filter timed out")
            checked(p)
            if errors:
                raise errors[0]
            if len(result) != len(clip):
                raise ValueError("filter emitted too few frames")
            return tuple(result)
        finally:
            timer.cancel()
            if p.poll() is None or worker.is_alive():
                terminate()
            worker.join()
            timer.join()


def raw_input(size, fps):
    return ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "%dx%d" % size,
            "-framerate", str(fps), "-i", "pipe:0"]


@contextmanager
def new_file(target):
    """Reserve the exact output path. Never replace an existing file."""
    target = Path(target).absolute()
    with target.open("xb") as dest:
        try:
            yield dest
        except BaseException:
            target.unlink(missing_ok=True)
            raise


def snapshot(cache, key, size, fps, target):
    with new_file(target) as dest:
        sp.run(FF + raw_input(size, fps) + ["-frames:v", "1", "-c:v", "png",
               "-f", "image2pipe", "pipe:1"], input=cache.get(key), stdout=dest, check=True)


def encode(cache, clip, size, fps, target, crf):
    """Pass PCM through a second inherited pipe. No temporary WAV."""
    audio = any(a is not None for _, a in clip)
    args = FF + raw_input(size, fps)
    # MP4 requires a seekable fd. FFmpeg's file muxer can use a real path;
    # reserve it exclusively before opening with -y.
    with new_file(target) as dest:
        errors = []
        fds = ()
        if audio:
            r, w = os.pipe()
            fds = (r,)
            args += ["-f", "s16le", "-ar", "48000",
                     "-ac", "2", "-i", f"pipe:{r}", "-c:a", "aac", "-b:a", "192k"]
        args += ["-c:v", "libx264", "-preset", "veryfast", "-crf", str(crf),
                 "-threads", "4", "-pix_fmt", "yuv420p", "-f", "mp4",
                 "-movflags", "+faststart", "-y", str(dest.name)]
        try:
            proc = sp.Popen(args, stdin=sp.PIPE, pass_fds=fds)
        except BaseException:
            if audio:
                os.close(r)
                os.close(w)
            raise
        with proc:
            if audio:
                os.close(r)
                silence = bytes(4 * (48000 // fps))
                blocks = (cache.get(a) if a is not None else silence for _, a in clip)
                worker = threading.Thread(target=feed, args=(os.fdopen(w, "wb"), blocks, errors))
                worker.start()
            try:
                feed(proc.stdin, (cache.get(v) for v, _ in clip), errors)
                checked(proc)
            finally:
                if proc.poll() is None:
                    proc.kill()
                if audio:
                    worker.join()
            if errors:
                raise errors[0]
