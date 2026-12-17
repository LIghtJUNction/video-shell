"""Edits share immutable block IDs. Undo moves snapshots, never media files."""

import math
import shlex
from collections import deque

from . import media
from .cache import Cache

COMMANDS = {
    "read": "NAME FILE [START STOP]",
    "cut": "DEST SOURCE START STOP",
    "join": "DEST SOURCE [SOURCE ...]",
    "pipe": "NAME PROGRAM [ARG ...]",
    "audio": "NAME FILE",
    "frame": "NAME INDEX OUTPUT.png",
    "replace": "NAME INDEX IMAGE",
    "write": "NAME OUTPUT.mp4",
    "drop": "NAME",
    "undo": "", "redo": "", "stats": "", "help": "",
}


class Session:
    """Single-caller API. Use as a context manager to release spill files."""

    def __init__(self, size=(1280, 720), fps=30, ram_mib=256, history=12,
                 temp_dir=None, timeout=120, crf=17):
        w, h = size
        if any(not isinstance(n, int) or n < 2 or n % 2 for n in (w, h)):
            raise ValueError("dimensions must be positive even integers")
        if not isinstance(fps, int) or not 1 <= fps <= 240 or 48000 % fps:
            raise ValueError("fps must divide 48000 and be in [1, 240]")
        if not 0 <= crf <= 51 or timeout <= 0 or not math.isfinite(timeout):
            raise ValueError("invalid CRF or timeout")
        self.size = w, h
        self.fps, self.timeout, self.crf = fps, timeout, crf
        self.cache = Cache(int(ram_mib * 1024**2), temp_dir)
        self.past, self.future = deque(maxlen=history), deque(maxlen=history)
        self.clips = {}
        self.closed = False

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        self.closed = True
        self.clips.clear()
        self.past.clear()
        self.future.clear()
        self.cache.close()

    def _collect(self):
        live = {key for state in (*self.past, self.clips, *self.future)
                for clip in state.values() for pair in clip for key in pair if key is not None}
        self.cache.collect(live)

    def stats(self):
        return dict(size=self.size, fps=self.fps, clips={n: len(c) for n, c in self.clips.items()},
                    undo=len(self.past), redo=len(self.future), **self.cache.stats())

    def rgb(self, name, index):
        """Read one RGB24 frame as bytes, top-to-bottom, no padding."""
        if not 0 <= index < len(self.clips[name]):
            raise IndexError("frame out of range")
        return self.cache.get(self.clips[name][index][0])

    def _commit(self, name, clip):
        if not name or any(c.isspace() for c in name):
            raise ValueError("clip name must be one word")
        new = self.clips.copy()
        if clip is None:
            del new[name]
        else:
            if not clip:
                raise ValueError("empty clip")
            new[name] = tuple(clip)
        self.past.append(self.clips)
        self.clips = new
        self.future.clear()

    def put_rgb(self, name, index, data):
        """Replace one picture, preserving the audio at that frame."""
        if len(data) != self.size[0] * self.size[1] * 3:
            raise ValueError("wrong RGB24 frame length")
        clip = list(self.clips[name])
        if not 0 <= index < len(clip):
            raise IndexError("frame out of range")
        clip[index] = (self.cache.add(data), clip[index][1])
        self._commit(name, clip)
        self._collect()

    def _read(self, filename, start="0", stop=None):
        start = int(start)
        count = int(stop) - start if stop is not None else None
        if start < 0 or (count is not None and count <= 0):
            raise ValueError("expected 0 <= start < stop")
        path, types = media.probe(filename)
        if "video" not in types:
            raise ValueError("no video stream")
        video = media.pictures(path, self.size, self.fps, start, count, self.cache)
        if not video or (count is not None and len(video) != count):
            raise ValueError("requested range exceeds source")
        audio = [None] * len(video)
        if "audio" in types:
            audio = media.soundtrack(path, self.fps, start, len(video), self.cache)
        return tuple(zip(video, audio))

    def run(self, command):
        """Execute one command, either as text or a list of literal arguments."""
        if self.closed:
            raise RuntimeError("session closed")
        words = shlex.split(command, comments=True) if isinstance(command, str) else list(command)
        if not words:
            return {}
        op, *args = words
        if op not in COMMANDS:
            raise ValueError(f"unknown command {op!r}, try help")
        argc = len(args)
        valid = {"read": argc in (2, 4), "pipe": argc >= 2, "join": argc >= 2}
        if not valid.get(op, argc == len(COMMANDS[op].split())):
            raise ValueError(f"usage: {op} {COMMANDS[op]}")
        try:
            if op == "help":
                return COMMANDS.copy()
            if op in ("undo", "redo"):
                src, dst = (self.past, self.future) if op == "undo" else (self.future, self.past)
                if not src:
                    raise ValueError(f"nothing to {op}")
                dst.append(self.clips)
                self.clips = src.pop()
            elif op != "stats":
                self._execute(op, *args)
        finally:
            self._collect()
        return self.stats()

    def _execute(self, op, name, *args):
        if op == "read":
            self._commit(name, self._read(*args))
        elif op == "join":
            self._commit(name, tuple(pair for n in args for pair in self.clips[n]))
        elif op == "cut":
            source, a, b = args
            a, b = int(a), int(b)
            if not 0 <= a < b <= len(self.clips[source]):
                raise ValueError("expected 0 <= start < stop <= clip length")
            self._commit(name, self.clips[source][a:b])
        elif op == "drop":
            self._commit(name, None)
        else:
            clip = self.clips[name]
            if op == "pipe":
                result = media.filtered(self.cache, clip, self.size, self.fps, args, self.timeout)
                self._commit(name, result)
            elif op == "audio":
                path, types = media.probe(args[0])
                if "audio" not in types:
                    raise ValueError("no audio stream")
                keys = media.soundtrack(path, self.fps, 0, len(clip), self.cache)
                self._commit(name, tuple((p[0], k) for p, k in zip(clip, keys)))
            elif op in ("frame", "replace"):
                i, filename = int(args[0]), args[1]
                if not 0 <= i < len(clip):
                    raise IndexError("frame out of range")
                if op == "frame":
                    media.snapshot(self.cache, clip[i][0], self.size, self.fps, filename)
                else:
                    path, types = media.probe(filename)
                    if "video" not in types:
                        raise ValueError("no image stream")
                    frames = media.pictures(path, self.size, self.fps, 0, 1,
                                            self.cache, still=True)
                    if not frames:
                        raise ValueError("no image decoded")
                    key = frames[0]
                    self._commit(name, clip[:i] + ((key, clip[i][1]),) + clip[i + 1:])
            elif op == "write":
                media.encode(self.cache, clip, self.size, self.fps, args[0], self.crf)
