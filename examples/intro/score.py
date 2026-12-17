"""Original score, timed on a 48 kHz stereo clock. Uses the installed GM soundfont."""

import math as m
import os
from ctypes import CDLL
from ctypes import c_char_p as S
from ctypes import c_double as D
from ctypes import c_int as I
from ctypes import c_void_p as P

import numpy as np
import soundfile as sf
from clock import FPS, N, start, temp, timeline
from scipy.signal import butter, resample_poly, sosfilt

R = 48000


def pcm(seconds):
    return np.zeros((round(seconds * R), 2), np.float32)


def place(dst, src, at, gain=1, pan=0):
    i = round(at * R)
    n = min(len(src), len(dst) - i)
    if n <= 0:
        return
    if src.ndim == 1:
        src = src[:, None]
    j = max(-i, 0)
    if j < n:
        dst[i + j : i + n] += src[j:n] * (
            gain * np.array([1 - pan, 1 + pan], np.float32) ** 0.5
        )


def voice(num):
    a, r = sf.read(f"voice/v{num:02}.opus", dtype="float32")
    if a.ndim == 2:
        a = a.mean(axis=1)
    if not np.any(np.abs(a) > 0.014):
        raise ValueError(f"Voice take {num} is silent or too quiet")
    a = sosfilt(butter(2, 95, fs=r, btype="high", output="sos"), a)
    a = resample_poly(a, R, r)
    active = a[np.abs(a) > 0.014]
    if not active.size:
        raise ValueError(f"Voice take {num} has no energy after filtering")
    r0 = np.sqrt(np.mean(active**2))
    return np.tanh(1.1 * a * 0.15 / r0) * 0.94


def bump(gain=1, k=0):
    t = np.arange(17760) / R
    f = 60 + 17 * k
    return (
        gain
        * np.sin(2 * m.pi * (t * f + 1.51 * (1 - np.exp(-40 * t))))
        * np.exp(-t * (14 + 4 * k))
        * (1 - np.exp(-550 * t))
    )


def lub(dst, t, v=0.48):
    place(dst, bump(), t, v)
    place(dst, bump(1, 1), t + 0.184, v * 0.68)


class Band:
    def __init__(self):
        self.events = []
        self.lib = CDLL("libfluidsynth.so.3")

        def bind(name, r, *types):
            f = getattr(self.lib, name)
            f.restype = r
            f.argtypes = types
            return f

        self.set = bind("new_fluid_settings", P)()
        bind("fluid_settings_setnum", I, P, S, D)(self.set, b"synth.sample-rate", R)
        bind("fluid_settings_setnum", I, P, S, D)(self.set, b"synth.gain", 0.57)
        self.s = bind("new_fluid_synth", P, P)(self.set)
        if (
            bind("fluid_synth_sfload", I, P, S, I)(
                self.s, b"/usr/share/sounds/sf2/TimGM6mb.sf2", 1
            )
            < 0
        ):
            raise RuntimeError("TimGM6mb.sf2 unavailable")
        self.program = bind("fluid_synth_program_change", I, P, I, I)
        self.cc = bind("fluid_synth_cc", I, P, I, I, I)
        self.on = bind("fluid_synth_noteon", I, P, I, I, I)
        self.off = bind("fluid_synth_noteoff", I, P, I, I)
        self.out = bind("fluid_synth_write_float", I, P, I, P, I, I, P, I, I)
        self.stop = bind("delete_fluid_synth", None, P)
        self.release = bind("delete_fluid_settings", None, P)
        for i, (prog, pan) in enumerate(
            [
                (4, 55),
                (33, 64),
                (28, 79),
                (11, 42),
                (89, 80),
                (45, 68),
                (80, 74),
                (0, 50),
                (24, 68),
            ]
        ):
            self.program(self.s, i, prog)
            self.cc(self.s, i, 10, pan)
            self.cc(self.s, i, 91, 22)

    def note(self, ch, t, k, v=72, d=0.24):
        at = round(t * R)
        self.events.extend([(at, 1, ch, k, v), (at + round(d * R), 0, ch, k, 0)])

    def render(self, dur):
        a = pcm(dur)
        j = 0
        for i, on, c, k, v in sorted(self.events) + [(len(a), 0, 0, 0, 0)]:
            i = min(len(a), max(0, i))
            if i > j:
                self.out(
                    self.s, i - j, a.ctypes.data, 2 * j, 2, a.ctypes.data, 2 * j + 1, 2
                )
            if on:
                self.on(self.s, c, k, v)
            else:
                self.off(self.s, c, k)
            j = i
        self.stop(self.s)
        self.release(self.set)
        return a


def ts(k, t=0):
    return start[k] / FPS + t


def bassline(b):
    # Electric piano, finger bass, palm-muted guitar and swung drums.
    chords = [
        (30, [52, 57, 61, 68]),
        (35, [51, 57, 61, 66]),
        (28, [51, 56, 59, 66]),
        (33, [49, 56, 59, 64]),
        (32, [54, 59, 63, 66]),
        (37, [53, 59, 62, 68]),
        (30, [52, 57, 61, 68]),
        (35, [51, 57, 61, 64]),
    ]
    for j in range(39):
        root, c = chords[j % 8]
        base = j * 2 + 0.012
        dense = 8 <= j < 18 or 24 <= j < 34
        if j in [18, 19, 20, 23, 34, 35, 36]:
            continue
        if j >= 37:
            for ii, key in enumerate([40, 51, 56, 59, 66, 71]):
                b.note(0, 74.3 + ii * 0.032, key, 83 - ii * 2, 2.04)
            for ii, key in enumerate([68, 73, 71]):
                b.note(3, 74.76 + ii * 0.24, key, 65, 0.7)
            break
        for off, v, d in (
            [(0, 74, 0.32), (0.79, 65, 0.29), (1.50, 69, 0.32)]
            if dense
            else [(0, 61, 0.54), (1.28, 61, 0.33)]
        ):
            for n, key in enumerate(c):
                b.note(0, base + off + 0.013 * n, key, v - n * 2, d)
        for off, k, v, d in [
            (0, root, 98, 0.39),
            (0.783, root + 12, 91, 0.18),
            (1.003, root, 94, 0.28),
            (1.64, root + 7, 78, 0.21),
        ]:
            if j < 2 and off > 0.4:
                continue
            b.note(1, base + off, k, v, d)
        if j > 1:
            for i in range(8):
                if i % 2 and not dense and i != 3:
                    continue
                b.note(
                    9,
                    base + i * 0.25 + 0.027 * (i % 2),
                    46 if i == 7 and j % 4 == 3 else 42,
                    [66, 49, 72, 55, 68, 46, 71, 46][i],
                    0.09,
                )
            for off in [0.515, 1.512]:
                b.note(9, base + off, 38 if dense else 37, 77 if dense else 89, 0.13)
            for off in [0, 0.764, 1.27] if dense else [0, 1.04]:
                b.note(9, base + off, 36, 102, 0.2)
        if j >= 3:
            for ii, (off, v) in enumerate(
                [(0.29, 78), (0.644, 51), (1.285, 79), (1.8, 58)]
            ):
                b.note(2, base + off, c[(ii + j) % len(c)] + 12, v, 0.07)
        if j % 2 == 0 and j not in [0, 22, 24, 32]:
            for ii, off in enumerate([0.02, 0.42, 0.77, 1.52]):
                b.note(3, base + off, c[[2, 1, 2, 3][ii]] + 12, 64 - ii * 2, 0.21)


def make_audio():
    total = N / 30
    b = Band()
    bassline(b)
    mus = b.render(total)
    print("score peak rms", abs(mus).max(), np.mean(mus * mus) ** 0.5)
    spoken = pcm(total)
    fx = pcm(total)
    for k, n, num, off, items in timeline:
        if num is not None and os.environ.get("VSH_VOICE") == "1":
            v = voice(num)
            place(spoken, v, ts(k, off / 30), 1)
    b = Band()
    for k, t, drum, vol in [
        ("intro", 0.08, 37, 88),
        ("intro", 1, 49, 56),
        ("intro", 3, 36, 102),
        ("human", 1.4, 37, 108),
        ("ai", 1.34, 39, 77),
        ("name", 1.39, 35, 101),
        ("read", 0.01, 37, 99),
        ("count", 1.29, 39, 75),
        ("pipe", 0.03, 36, 107),
        ("pixels", 2.37, 37, 102),
        ("undo", 0.07, 37, 124),
        ("ask", 0.04, 36, 112),
        ("zero", 0.11, 35, 118),
        ("ram", 0, 37, 96),
        ("budget", 0.77, 36, 102),
        ("git", 0.05, 36, 106),
        ("git", 3.15, 37, 108),
        ("wait", 0.05, 56, 59),
        ("redo", 1.73, 37, 109),
    ]:
        b.note(9, ts(k, t), drum, vol, 0.17)
    for k, t, chord in [
        ("intro", 1, [66, 69, 73, 80]),
        ("name", 1.42, [59, 61, 66, 73]),
        ("firstheart", 0, [57, 61, 64, 68, 73]),
        ("zero", 0.08, [42, 61, 69]),
        ("return", 0, [56, 59, 63, 66, 71]),
    ]:
        for j, key in enumerate(chord):
            b.note(0, ts(k, t) + j * 0.026, key, 91 - j, 1.16)
    for k, offset in [("firstheart", 0), ("return", 0), ("out", 0)]:
        for i in range(2):
            lub(fx, ts(k, i), 0.45 if k != "out" else 0.31)
    lub(fx, ts("blush"), 0.22)
    for i in range(8):
        b.note(5, ts("rewind", 0.06 + (i / 8) ** 1.3), 81 - i * 2, 63, 0.08)
    for i in range(12):
        b.note(9, ts("spill", 0.62 + 0.147 * i), 37, 40 + i % 4 * 7, 0.055)
    for i in range(6):
        b.note(2, ts("read", 0.08 + 0.26 * i), [73, 68, 66, 64, 61, 57][i], 77, 0.08)
    for i, key in enumerate([68, 71, 75, 80, 83]):
        b.note(2, ts("pixels", 3.72 + i * 0.156), key, 75 + i * 3, 0.12)
    fx += b.render(total) * 1.42
    for k, off, g in [
        ("intro", 1, 0.29),
        ("name", 1.44, 0.28),
        ("read", 0, 0.27),
        ("pipe", 0, 0.29),
        ("zero", 0.1, 0.37),
        ("credit", 0.03, 0.24),
    ]:
        place(fx, bump(), ts(k, off), g)
    # Voice-led music automation. Leave air before undo and redo.
    r = np.arange(len(mus), dtype=np.float32) / R
    gain = np.interp(
        r,
        [
            0,
            0.65,
            1.1,
            5.5,
            8,
            14,
            15.6,
            16.3,
            16.8,
            23.5,
            28,
            35.8,
            36.12,
            39,
            41.7,
            42.1,
            44,
            45.8,
            46.21,
            47.3,
            47.66,
            48,
            49.1,
            57.9,
            58.6,
            62.8,
            64.9,
            67.9,
            68.24,
            70.1,
            72.2,
            74.18,
            74.8,
            76.43,
            77.10,
        ],
        [
            0.2,
            0.25,
            1.14,
            0.88,
            0.95,
            1.05,
            1.42,
            1.15,
            0.88,
            1.11,
            1,
            0.92,
            0,
            0,
            0,
            1,
            0.72,
            0.66,
            0.08,
            0,
            0.19,
            0.88,
            1,
            1.3,
            0.95,
            0.95,
            1.05,
            0.84,
            0,
            0,
            0,
            0.7,
            1.56,
            1.26,
            0,
        ],
    )
    mus *= gain[:, None].astype("float32")
    bed = np.sqrt(np.mean(mus**2))
    mus *= 0.035 / max(0.001, bed)
    mix = spoken + mus + fx
    # A very short stereo early reflection softens the dry voice.
    place(mix, spoken[:-2352], 0.049, 0.044, 0.56)
    place(mix, spoken[:-3504], 0.073, 0.032, -0.66)
    mix = np.tanh(mix * 1.15) * 0.93
    for fname, x in [("mambo", spoken), ("music", mus), ("fx", fx), ("mix", mix)]:
        if not x.any():
            continue
        sf.write(temp / (fname + ".wav"), x, 48000, subtype="PCM_24")
        print(
            fname,
            "duration",
            len(x) / R,
            "rms",
            20 * np.log10(np.mean(x * x) ** 0.5),
            "peak",
            20 * np.log10(np.abs(x).max()),
        )


if __name__ == "__main__":
    make_audio()
