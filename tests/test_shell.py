import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import unittest

from video_shell import Session
from video_shell.cache import Cache


class CacheTest(unittest.TestCase):
    def test_lru_and_reclaim(self):
        with tempfile.TemporaryDirectory() as tmp:
            c = Cache(400, tmp)
            a, b, d = (os.urandom(160) for _ in range(3))
            i, j = c.add(a), c.add(b)
            self.assertFalse(list(Path(tmp).iterdir()))
            self.assertEqual(c.get(i), a)
            k = c.add(d)
            self.assertEqual(set(c.cold), {j})
            self.assertEqual(c.get(j), b)
            self.assertEqual(set(c.hot), {k, j})
            c.collect({k})
            self.assertFalse(c.cold)
            self.assertEqual(c.get(k), d)
            c.close()
            self.assertFalse(list(Path(tmp).iterdir()))

    def test_empty_spill_workspace_reclaimed_during_session(self):
        with tempfile.TemporaryDirectory() as tmp:
            c = Cache(0, tmp)
            self.addCleanup(c.close)
            keep, discard = c.add(b"keep"), c.add(b"discard")
            c.collect({keep})
            self.assertEqual(c.get(keep), b"keep")
            self.assertNotIn(discard, c.cold)
            self.assertEqual(len(list(Path(tmp).iterdir())), 1)
            c.collect(set())
            self.assertFalse(list(Path(tmp).iterdir()))
            key = c.add(b"next edit")
            self.assertEqual(c.get(key), b"next edit")
            self.assertEqual(len(list(Path(tmp).iterdir())), 1)
            c.collect(set())
            self.assertFalse(list(Path(tmp).iterdir()))

    def test_zero_budget(self):
        c = Cache(0)
        self.addCleanup(c.close)
        key = c.add(b"sample")
        self.assertEqual(c.get(key), b"sample")
        self.assertEqual(c.stats()["peak_bytes"], 0)


class Integration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        cls.src = str(cls.root / "source file.mkv")
        sp.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                "testsrc=size=96x64:rate=30:duration=2", "-f", "lavfi", "-i",
                "sine=frequency=500:duration=2", "-c:a", "pcm_s16le", "-c:v", "ffv1",
                "-threads", "1", cls.src], check=True)

    def session(self, **kw):
        s = Session((96, 64), **kw)
        self.addCleanup(s.close)
        s.run(["read", "x", self.src, 5, 35])
        return s

    def test_range_and_copy_on_write(self):
        s = self.session()
        s.run(["read", "all", self.src])
        self.assertEqual(s.rgb("x", 0), s.rgb("all", 5))
        self.assertEqual(s.rgb("x", 29), s.rgb("all", 34))
        before = s.stats()["resident_bytes"]
        s.run("cut middle x 7 19")
        s.run("join out x middle")
        self.assertEqual(before, s.stats()["resident_bytes"])
        self.assertEqual(s.stats()["spill_writes"], 0)
        old = s.rgb("x", 7)
        s.put_rgb("middle", 0, bytes(len(old)))
        self.assertEqual(s.rgb("x", 7), old)
        self.assertNotEqual(s.rgb("middle", 0), old)
        s.run("undo")
        self.assertEqual(s.rgb("middle", 0), old)
        s.run("redo")
        self.assertNotEqual(s.rgb("middle", 0), old)
        s.run("undo")
        s.run("drop x")
        with self.assertRaises(ValueError):
            s.run("redo")

    def test_spill_audio_and_mp4(self):
        with tempfile.TemporaryDirectory() as tmp:
            with Session((96, 64), ram_mib=0, temp_dir=tmp) as s:
                s.run(["read", "one", self.src, 0, 30])
                s.run("cut half one 0 15")
                s.run("join out one half")
                s.run(["audio", "out", self.src])
                out = self.root / "av.mp4"
                s.run(["write", "out", out])
                size = out.stat().st_size
                with self.assertRaises(FileExistsError):
                    s.run(["write", "out", out])
                self.assertEqual(size, out.stat().st_size)
                self.assertGreater(s.stats()["spill_writes"], 0)
                self.assertEqual(s.stats()["resident_bytes"], 0)
            self.assertFalse(list(Path(tmp).iterdir()))
        streams = json.loads(sp.check_output(["ffprobe", "-v", "error", "-show_streams",
                                              "-of", "json", out]))["streams"]
        self.assertEqual(int(streams[0]["nb_frames"]), 45)
        self.assertEqual(streams[1]["codec_name"], "aac")
        self.assertAlmostEqual(float(streams[1]["duration"]), 1.5, delta=0.024)

    def test_external_filter_and_snapshot(self):
        s = self.session()
        old = s.rgb("x", 0)
        s.run(["pipe", "x", sys.executable, "-c",
               "import os,sys;assert os.environ['VSH_FRAMES']=='30';"
               "sys.stdout.buffer.write(sys.stdin.buffer.read().translate(bytes(range(255,-1,-1))))"])
        self.assertEqual(s.rgb("x", 0), bytes(255 - b for b in old))
        f = self.root / "still.png"
        s.run(["frame", "x", 0, f])
        s.run("undo")
        s.run(["replace", "x", 2, f])
        self.assertEqual(s.rgb("x", 2), bytes(255 - b for b in old))
        self.assertEqual(s.rgb("x", 0), old)

    def test_replace_at_low_fps_preserves_audio(self):
        with Session((96, 64), fps=5) as s:
            s.run(["read", "a", self.src, 0, 5])
            image = self.root / "low-fps.png"
            s.run(["frame", "a", 3, image])
            old, audio = s.clips["a"][0]
            self.assertIsNotNone(audio)
            s.run(["replace", "a", 0, image])
            self.assertEqual(s.rgb("a", 0), s.rgb("a", 3))
            self.assertEqual(s.clips["a"][0][1], audio)
            s.run("undo")
            self.assertEqual(s.clips["a"][0], (old, audio))

    def test_reject_failed_filters_atomically(self):
        s = self.session(timeout=0.6)
        old = s.stats()
        for code in ["pass", "raise SystemExit(7)", "import time; time.sleep(4)",
                     "print('x')", "import sys;sys.stdout.buffer.write(bytes(96*64*3*31))"]:
            with self.assertRaises((ValueError, RuntimeError, TimeoutError, BrokenPipeError)):
                s.run(["pipe", "x", sys.executable, "-c", code])
            self.assertEqual(s.stats()["resident_bytes"], old["resident_bytes"])
            self.assertEqual(s.stats()["undo"], old["undo"])

    def test_cli_fail_fast(self):
        r = sp.run([sys.executable, "-m", "video_shell"], input="stats\nunknown\nstats\n",
                   text=True, capture_output=True)
        self.assertEqual(r.returncode, 1)
        self.assertEqual([json.loads(line)["ok"] for line in r.stdout.splitlines()], [True, False])

    def test_invalid_operations(self):
        s = self.session()
        for cmd in ["cut bad x -1 5", "cut bad x 0 31", "frame x -1 no.png",
                    "drop", "join bad x missing", "pipe x", ["read", "bad", self.src, 59, 62]]:
            with self.assertRaises((ValueError, IndexError, KeyError)):
                s.run(cmd)
        self.assertEqual(s.stats()["clips"], {"x": 30})
        with self.assertRaises(ValueError):
            Session(fps=29)
        with self.assertRaises(ValueError):
            Session(size=(99, 64))


if __name__ == "__main__":
    unittest.main()
