"""Technical sequences, drawn directly from the measured title frames."""

import json
import math as m
import sys
from functools import lru_cache

import cv2
import numpy as np
import skia as sk
from clock import H, W, clip, duration, ease, step, temp
from enamel import badge, gem, throb
from gfx import FIRE, GRAY, PINK, WHITE, Art, K, paint
from openers import BLACK, stream

data = json.loads((temp / "proof.json").read_text())


def bgra(img):
    return cv2.cvtColor(img, cv2.COLOR_BGR2BGRA)


@lru_cache(180)
def tile(i, heart=False):
    return bgra(
        cv2.imread(str(temp / f"{'heart' if heart else 'star'}{i % 60:02}.png"))
    )


@lru_cache(100)
def small(i):
    return bgra(cv2.imread(str(temp / f"open{i:03}.png")))


def prep():
    f = cv2.VideoCapture(str(temp / "open.mkv"))
    i = 0
    while f.grab():
        if i % 6 == 0:
            ok, v = f.retrieve()
            assert ok
            cv2.imwrite(
                str(temp / f"open{i:03}.png"),
                cv2.resize(v, (252, 448), interpolation=3),
            )
        i += 1
    f.release()


def frame(g, img, x, y, w, angle=0, edge=0xFF555555, alpha=1, ratio=16 / 9):
    g.c.save()
    g.c.translate(x, y)
    g.c.rotate(angle)
    h = ratio * w
    g.rect(-w / 2 - 1, -h / 2 - 1, w + 2, h + 2, edge, alpha)
    g.image(img, 0, 0, w, h, a=alpha)
    g.c.restore()


def request(g, k, t, f):
    if k == "rewind":
        p = clip(t / 1.52)
        track = (1 - ease(p * 0.83)) * 70.5 + 6.5
        for j in range(16, -1, -1):
            z = j - (track - int(track))
            w = 650 * pow(0.812, z)
            x = 540 + z * (63 - 38 * p)
            y = 888 - 43 * z
            i = int(clip(int(track) + j, 0, 81)) * 6
            frame(
                g,
                small(i),
                x,
                y,
                w,
                7 * m.sin(0.14 * track) - 1.75 * z + j * 1.6,
                0xFF898988,
            )
        g.text(f"{int(track) * 6:03}", 143, 381, 155, "mb", FIRE, sp=-4)
        g.text("<<", 905, 381, 98, "mb", WHITE)
        g.rect(0, 1454, 1080, 150, K)
    if k == "wish":
        u = step(0, 0.64, t)
        v = step(1, 1.56, t)
        if t < 1.7:
            n = int(535 + u * 290)
            g.image(badge(10 + f, False, n), 531, 805, w=n * (1 - 0.6 * v), a=1 - v)
        g.focus(539, 805, 683 + 125 * u, 682 + 125 * u, FIRE, d=70, sw=6)
        if v:
            for j in range(14):
                a = clip((t - 1.14 - j * 0.052) * 3.3)
                if a <= 0:
                    continue
                p = sk.Path()
                for i in range(int(200 * a) + 1):
                    z = i * m.pi / 100
                    x = m.sin(z) ** 3
                    y = (
                        13 * m.cos(z)
                        - 5 * m.cos(2 * z)
                        - 2 * m.cos(3 * z)
                        - m.cos(4 * z)
                        + 2.7
                    ) / 16
                    r = 326 - j * 18 + 6 * m.sin(5 * t + j * 0.3)
                    (p.moveTo if not i else p.lineTo)(540 + x * r, 806 - y * r)
                g.c.drawPath(p, paint(PINK, 1 - j * 0.046, 5 if j < 1 else 2.2))
            g.circle(540, 808, 16 * throb(t), PINK)
        g.text("01.000", 135, 1277, 177, "mono", WHITE, align=-1)
        g.text("03.000", 939, 1277, 177, "mono", WHITE, align=1)
        g.line(346, 1277, 716, 1277, WHITE, 0.47, 2)
        g.circle(346 + 370 * clip(t / 2.86), 1277, 8, FIRE)
    if k == "read":
        g.c.clear(WHITE)
        p = step(0, 1.67, t)
        g.text("[30, 90)", 538, 443, 735, "mb", K, sp=-5)
        g.code("read a open.mkv 30 90", 642, 909, K)
        for j in range(-2, 9):
            x = 540 + (j - 4 * p) * 250
            if x < -180 or x > 1240:
                continue
            i = max(
                0, [30, 45, 60, 75, 89, 90, 102, 114, 126][j] if j >= 0 else 30 + 12 * j
            )
            if 30 <= i < 90:
                img = tile(i - 30)
            else:
                img = small(i // 6 * 6)
            y = 986 + 50 * (1 - p) * m.sin(t * 6 + j * 0.25)
            frame(g, img, x, y, 233, 0, K)
            g.text(f"{i:03}", x, y + 254, 86, "mb", K if i != 90 else FIRE)
        g.rect(415, 766, 251, 441, FIRE, 1, 11)
        g.rect(533, 730, 14, 39, FIRE)

        if t > 1.4:
            # At the exclusive endpoint, 90 is not part of the trim.
            x = 540 + (5 - 4 * p) * 250
            g.rect(x - 118, 770, 235, 491, WHITE, 0.79)
            g.line(x - 99, 1170, x + 103, 805, FIRE, 1, 8)
        g.subtitle(k, t, K)
        return
    if k == "count":
        g.c.clear(WHITE)
        p = ease(t / 1.51)
        u = step(1.03, 1.52, t)
        # 60 separate source frames fan out along an eccentric ring.
        for i in range(60):
            a = (i / 60) * (2 * m.pi) * p + t * 0.39
            x = 540 + 417 * m.sin(a)
            y = 873 - 425 * m.cos(a)
            frame(g, tile(i), x, y, 97, m.degrees(a) + 22, K)
        g.text(
            "60" if u > 0.5 else "30",
            534,
            814,
            539,
            "narrow",
            K,
            h=330 - 80 * m.sin(u * m.pi),
            sp=-5,
            slant=-0.10,
        )
        g.text(
            "FRAMES" if u > 0.5 else "FPS",
            540,
            1067,
            296 if u > 0.5 else 144,
            "mb",
            FIRE,
            sp=8,
        )
        g.subtitle(k, t, K)
        return
    g.subtitle(k, t)


def pipe(g, t, f):
    # Script as a fold in the moving strip. The same indexed frame is on each side.
    p = ease(t / 0.72)
    z = step(3.43, 4.97, t)
    g.text("pipe", 532, 449 - 24 * z, 626, "roman", WHITE, sp=-4)
    g.code("pipe a python3 heart.py", 707, 920, WHITE, x=531)
    for j in range(-12, 13):
        q = j + (t * 3.2) % 1
        x = 540 + 166 * q
        if x < -217 or x > 1297:
            continue
        y = 1060 + 70 * m.sin(0.75 * q + t) - q * 22
        ang = 12 * m.cos(0.75 * q + t) - 6
        i = (int(t * 3.2) - j + 27) % 60
        frame(
            g, tile(i, q >= 0), x + 30 * (1 - p), y, 173, ang, FIRE if q >= 0 else GRAY
        )
    g.rect(530, 790, 12, 617, FIRE)
    g.circle(536, 794, 11, FIRE)
    g.circle(536, 1406, 11, FIRE)
    for x, txt in [(263, "stdin"), (801, "stdout")]:
        g.text(
            txt, x, 1387, 126 if x < 500 else 148, "mono", WHITE, step(0.34, 0.89, t)
        )
    g.subtitle("pipe", t)


def pixels(g, t, f):
    u = step(1.73, 2.94, t)
    # A nearest-neighbour raster makes the individual samples visible.
    q = f % 60
    star = tile(q)[66:360, 15:309, :3]
    heart = tile(q, True)[66:360, 15:309, :3]
    p = round(294 * u)
    a = star.copy()
    a[:, :p] = heart[:, :p]
    n = round(100 - 55 * m.sin(t * 1.23) ** 2)
    rgb = cv2.resize(a, (n, n), interpolation=3)
    x = round(n * (0.55 - 0.13 * m.sin(t * 1.8)))
    y = round(n * (0.47 + 0.032 * m.cos(1.7 * t)))
    values = rgb[y, x, ::-1]
    g.text(
        "stdin" if t < 2.3 else "stdout",
        99,
        328,
        435 if t < 2.3 else 526,
        "bold",
        WHITE,
        sp=-4,
        align=-1,
    )
    g.text("RGB24", 945, 342, 158, "mb", FIRE, align=1)
    a = cv2.resize(rgb, (850, 850), interpolation=cv2.INTER_NEAREST)
    g.image(bgra(a), 534, 877)
    m0 = 850 / n
    for j in range(n + 1):
        g.line(109, 452 + j * m0, 959, 452 + j * m0, K, 0.8, 1.7)
        g.line(109 + j * m0, 452, 109 + j * m0, 1302, K, 0.8, 1.7)
    if 0 < p < 294:
        g.line(109 + 850 * u, 458, 109 + 850 * u, 1280, WHITE, 1, 4)
    X = 109 + (x + 0.5) * m0
    Y = 452 + (y + 0.5) * m0
    g.focus(X, Y, 72, 72, WHITE, d=22, sw=4)
    g.line(X + 36, Y + 36, 948, 1258, WHITE, 0.65, 2)
    g.line(948, 1258, 948, 1367, WHITE, 0.65, 2)
    g.line(948, 1367, 855, 1367, WHITE, 0.65, 2)
    g.focus(534, 877, 866, 870, FIRE, d=45, sw=4)
    for j, c in enumerate([0xFFFF4E31, 0xFF94E796, 0xFF969DFF]):
        g.text("RGB"[j] + " %03d" % values[j], 213 + 238 * j, 1367, 172, "mb", c, sp=3)
    g.subtitle("pixels", t)


def turn(g, k, t, f):
    if k == "blush":
        d = ease((t - 0.15) / 1.28)
        scale = 666 + 148 * d
        for i in range(8):
            a = i * m.pi / 4 + 0.63 * t
            r = 380 + 240 * step(0.61, 1.9, t - 0.08 * (i % 3))
            x = 540 + r * m.sin(a)
            y = 759 + r * m.cos(a) * 0.90
            v = clip((t - 0.5 - 0.047 * i) * 1.79)
            if v:
                img = tile((i * 9 + f) % 60, True)[116:314, 61:264].copy()
                img[img[:, :, 2] < 88] = 0
                g.image(img, x, y, (135 + (i % 3) * 46) * v, ang=i * 49)
        g.image(badge(f, True, round(scale)), 540, 772)
        g.text("?", 859, 399, 141, "roman", WHITE, ease(t * 5), ang=11)
        g.subtitle(k, t)
    if k == "undo":
        q = ease((t - 0.04) / 0.33)
        g.image(badge(f, False, 666), 540, 806, w=656 * q, ang=28 * (1 - q))
        g.code("undo", 1308, 292, x=540)
        g.subtitle(k, t)
    if k == "ask":
        p = step(0.1, 1.4, t)
        u = step(1.47, 2.47, t)
        g.c.clear(WHITE)
        if t < 2.6:
            for j in range(8):
                r = clip((t - j * 0.09) / 0.38) * (1 - u)
                if r > 0:
                    frame(
                        g,
                        tile((j * 7 + f) % 60, j % 2 == 0),
                        536 + 302 * m.sin(t * 2 + j * 0.51) * p,
                        796 + (j - 4) * 91 * p,
                        438 * r,
                        10 * m.sin(t * 4 - j * 0.17),
                        K,
                    )
        if t > 1.55:
            g.text(
                "?", 528, 833, 499 * u, "roman", K, u, h=850 * u, ang=4 * m.sin(t * 3)
            )
            g.text("spill_writes", 540, 1376, 465, "mono", K, u)
        g.subtitle(k, t, K)
    if k == "zero":
        g.c.clear(WHITE)
        z = ease((t + 0.05) / 0.38)
        g.text(
            str(data["edited"]["spill_writes"]),
            525,
            768,
            585 * z,
            "narrow",
            FIRE,
            1,
            h=800 * z,
            slant=-0.12,
        )
        g.text("spill_writes", 540, 1337, 461, "mono", K)
        g.subtitle(k, t, K)
    if k == "ram":
        g.text("RAM", 528, 479, 718, "bold", WHITE, sp=-6)
        q = ease((t + 0.05) / 0.74)
        for j in (0, 1):
            x = 540 + (j * 2 - 1) * 213 * q
            y = 911
            frame(g, tile(f % 60, bool(j)), x, y, 319, (j * 2 - 1) * 7 * q, GRAY)
        ram = data["edited"]["resident_bytes"] / 1048576
        g.text(f"{ram:.1f} / 256 MiB", 540, 1341, 566, "mb", FIRE)
        g.subtitle(k, t)


def memory(g, k, t, f):
    low = data["low"]
    cold = low["backed_blocks"]
    if k == "budget":
        q = step(0.24, 1.12, t)
        g.text("--ram-mib", 540, 401, 582, "mb", WHITE, sp=-2)
        g.text(
            "8" if q > 0.67 else "256",
            521,
            866,
            444 if q > 0.67 else 811,
            "narrow",
            FIRE,
            h=605 - 140 * m.sin(q * m.pi),
            sp=-3,
            slant=-0.1,
        )
        g.code("read a open.mkv 30 90", 1316, 895, x=540)
        g.subtitle(k, t)
    if k == "spill":
        g.c.clear(WHITE)
        u = step(0.53, 2.87, t)
        count = round(cold * u)
        g.text("RAM", 93, 385, 174, "mb", K, align=-1)
        g.text(str(60 - count).zfill(2), 974, 385, 101, "mb", K, align=1)
        g.text("DISK", 93, 1343, 211, "mb", K, align=-1)
        g.text(str(count).zfill(2), 974, 1343, 101, "mb", FIRE, align=1)
        for i in range(60):
            col = i % 12
            row = i // 12
            x = 106 + 71.5 * col
            p = (
                step(0.61 + 1.86 * i / cold, 1.15 + 1.86 * i / cold, t)
                if i < cold
                else 0
            )
            y = 475 + 60 * row + 505 * p
            off = 113 * m.sin(p * m.pi) * m.sin(3 * t + i * 0.14)
            g.rect(x + off, y, 61, 50, FIRE if p > 0.49 else K)
            g.text("%02d" % (30 + i), x + off + 30, y + 25, 33, "mb", WHITE)
        g.line(104, 866, 956, 866, K, 0.36, 2)
        g.subtitle(k, t, K)


def last(g, k, t, f):
    if k == "credit":
        y = 821
        g.text("6.3", 531, 736, 804, "narrow", WHITE, h=686, sp=-5, slant=-0.1)
        g.text("astra", 555, 1207, 710, "roman", FIRE, sp=-4, ang=-8)
        g.image(
            gem(428, 2, 0.2 * m.cos(t), 0.67 * m.sin(t * 1.3), 0.1 - t * 0.81, t),
            552 + 347 * m.cos(t * 1.28),
            y + 232 * m.sin(t * 1.28),
            w=275 + 92 * m.sin(t * 1.28),
        )
        g.subtitle(k, t)
    if k == "git":
        p = step(1.02, 2.6, t)
        # Original shots from this very film recede into the edit.
        for j in range(15, -1, -1):
            w = 400 - j * 12
            u = j / 15
            theta = t * 1.23 + u * 2.3
            x = 540 + p * (355 * m.sin(theta))
            y = 807 + j * 7 + p * (267 * m.cos(theta))
            a = (j - 8) * 1.83 + p * 12
            if j % 3 == 1:
                img = tile((j * 11 + f) % 60, j % 2 == 1)
            else:
                img = small([48, 36, 120, 222, 342, 468][(j // 2) % 6])
            frame(g, img, x, y, w, a, 0xFF666666)
        g.rect(0, 707, 1080, 321, BLACK, 0.97)
        g.text("video-shell", 540, 817, 819, "bold", WHITE, sp=-5)
        g.text("github.com/LIghtJUNction/video-shell", 540, 965, 891, "mb", FIRE, sp=-2)
        if t >= 3.12:
            g.rect(0, 1186, 1080, 148, K, 0.95)
            g.code("write film video-shell.mp4", 1253, 882, x=540)
        g.subtitle(k, t)
    if k == "wait":
        g.text("等一下。", 557, 891, 689, "song", WHITE, slant=-0.12)
    if k == "redo":
        g.image(badge(f, False, 602), 540, 723)
        g.code("redo", 1271, 284, x=540)
        if t > 1.4:
            g.rect(726, 1234, 16, 76, FIRE)
        g.subtitle(k, t)
    if k == "out":
        q = step(2.4, 2.83, t)
        g.image(badge(f, True, 610), 540, 691)
        g.text("video-shell", 540, 1133, 853, "bold", sp=-5)
        g.text(
            "github.com/LIghtJUNction/video-shell", 540, 1321, 886, "mb", FIRE, sp=-2
        )
        g.rect(0, 0, W, H, BLACK, q)


def draw(k, f):
    t = f / 30
    g = Art()
    if k in ["rewind", "wish", "read", "count"]:
        request(g, k, t, f)
    elif k == "pipe":
        pipe(g, t, f)
    elif k == "pixels":
        pixels(g, t, f)
    elif k in ["blush", "undo", "ask", "zero", "ram"]:
        turn(g, k, t, f)
    elif k in ["budget", "spill"]:
        memory(g, k, t, f)
    else:
        last(g, k, t, f)
    return g.a


rolls = {
    "take": ["rewind", "wish", "read", "count", "pipe", "pixels"],
    "reaction": ["blush", "undo", "ask", "zero", "ram", "budget", "spill"],
    "release": ["credit", "git", "wait", "redo"],
    "sign": ["out"],
}


def reel(keys):
    for k in keys:
        print(k, flush=True)
        for i in range(duration[k]):
            yield draw(k, i)


def preview():
    for j, keys in enumerate(
        [
            ["rewind", "wish", "read", "count", "pipe", "pixels"],
            ["blush", "undo", "ask", "zero", "ram", "budget"],
            ["spill", "credit", "git", "wait", "redo", "out"],
        ]
    ):
        for h in [0.28, 0.77]:
            row = []
            for k in keys:
                img = draw(k, int(duration[k] * h))
                row.append(cv2.resize(img, (200, 356), interpolation=3))
            cv2.imwrite(f"board{j}-{h}.jpg", np.hstack(row), [1, 94])


if __name__ == "__main__":
    for arg in sys.argv[1:]:
        if arg == "prep":
            prep()
        elif arg == "preview":
            preview()
        else:
            stream(temp / (arg + ".mkv"), reel(rolls[arg]))
