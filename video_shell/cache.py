"""Immutable, session-local blocks. Only cold blocks get a backing file."""

import tempfile
import threading
import zlib
from collections import OrderedDict
from pathlib import Path


class Cache:
    def __init__(self, limit, directory=None):
        if limit < 0:
            raise ValueError("negative cache limit")
        self.limit = limit
        self.directory = directory
        self.workspace = None
        self.hot = OrderedDict()
        self.cold = {}
        self.used = self.peak = self.spills = self.sequence = 0
        # External filters drain the previous version while we add a new one.
        self.lock = threading.RLock()

    def add(self, data):
        payload = zlib.compress(data, 1)
        with self.lock:
            self.sequence += 1
            key = self.sequence
            self._admit(key, payload)
            return key

    def _admit(self, key, payload):
        while self.hot and self.used + len(payload) > self.limit:
            old = next(iter(self.hot))
            self._spill(old, self.hot[old])
            self.used -= len(self.hot.pop(old))
        if len(payload) > self.limit:
            self._spill(key, payload)
        else:
            self.hot[key] = payload
            self.used += len(payload)
            self.peak = max(self.peak, self.used)

    def _spill(self, key, payload):
        if key in self.cold:
            return
        if self.workspace is None:
            self.workspace = tempfile.TemporaryDirectory(prefix="video-shell-", dir=self.directory)
        path = Path(self.workspace.name) / str(key)
        try:
            path.write_bytes(payload)
        except OSError:
            path.unlink(missing_ok=True)
            raise
        self.cold[key] = path
        self.spills += 1

    def get(self, key):
        with self.lock:
            if key in self.hot:
                payload = self.hot[key]
                self.hot.move_to_end(key)
            else:
                payload = self.cold[key].read_bytes()
                if len(payload) <= self.limit:
                    self._admit(key, payload)
        return zlib.decompress(payload)

    def collect(self, live):
        for key in self.hot.keys() - live:
            self.used -= len(self.hot.pop(key))
        for key in self.cold.keys() - live:
            self.cold.pop(key).unlink(missing_ok=True)
        if not self.cold and self.workspace is not None:
            self.workspace.cleanup()
            self.workspace = None

    def stats(self):
        return dict(limit_bytes=self.limit, resident_bytes=self.used, peak_bytes=self.peak,
                    resident_blocks=len(self.hot), backed_blocks=len(self.cold),
                    spill_writes=self.spills)

    def close(self):
        self.hot.clear()
        self.cold.clear()
        self.used = 0
        if self.workspace is not None:
            self.workspace.cleanup()
            self.workspace = None
