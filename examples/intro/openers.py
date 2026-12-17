import math as m
import subprocess as sp

import cv2
import skia as sk
from clock import FPS, clip, duration, ease, step, temp
from enamel import badge
from gfx import FIRE, WHITE, Art, K, layout, paint

BLACK = 0xFF000000


def hero(g, i, heart=False):
    t = i / FPS
    x, y = 540, 718
    for j in range(3):
        a = -21 + 7 * m.sin(t * m.pi) + j * 3
        g.oval(x, y, 909 - j * 43, 222 + j * 58, WHITE, 0.56 - 0.15 * j, 2, a)
        u = t * m.pi + 0.9 * j
        ox = (909 - j * 43) * m.cos(u) / 2
        oy = (222 + j * 58) * m.sin(u) / 2
        u = m.radians(a)
        g.circle(
            x + ox * m.cos(u) - oy * m.sin(u),
            y + ox * m.sin(u) + oy * m.cos(u),
            9 - j * 2,
            WHITE,
        )
    g.image(badge(i, heart, 763), x, y)


def cursor(g, x, y, w, angle):
    g.c.save()
    g.c.translate(x, y)
    g.c.rotate(angle)
    g.c.scale(w / 170, w / 170)
    path = sk.Path()
    path.moveTo(0, 0)
    for p in [(160, 154), (77, 152), (26, 218), (0, 0)]:
        path.lineTo(*p)
    path.close()
    g.c.drawPath(path, paint(K, 1, 13))
    g.c.drawPath(path, paint(FIRE))
    g.c.restore()


def bracket(g, x, y, n, col, a=1):
    path = sk.Path()
    path.moveTo(x - 0.39 * n, y - 0.47 * n)
    path.lineTo(x + 0.15 * n, y)
    path.lineTo(x - 0.39 * n, y + 0.47 * n)
    p = paint(col, a, n * 0.165)
    p.setStrokeCap(sk.Paint.kSquare_Cap)
    g.c.drawPath(path, p)
    g.rect(x + 0.12 * n, y + 0.42 * n, 0.54 * n, 0.155 * n, col, a)


def opening(k, t):
    g = Art(BLACK)
    if k == "intro":
        if t < 1:
            # Independent baselines settle into a single phrase.
            for j, c in enumerate("众所周知，"):
                p = ease((t - j * 0.049 + 0.09) / 0.28)
                g.text(
                    c,
                    152 + 190 * j,
                    909 + 155 * (1 - p) + (69 if j == 4 else 0),
                    ((175 if j != 4 else 40) * (1 + 0.04 * t)),
                    "song",
                    WHITE if j != 4 else FIRE,
                    p,
                    slant=-0.13,
                )
        elif t < 3:
            i = round((t - 1) * 30)
            hero(g, i)
            g.text("6.3 astra", 540, 1280, 844, "bold", sp=-5)
        else:
            v = t - 3
            z = ease(v / 0.29)
            g.text("拥有相当出色的", 524, 844 - z * 251, 560 + 109 * z, "song", sp=4)
            for j, c in enumerate(["代码", "视频", "生成", "能力。"]):
                u = ease((v - 0.22 - 0.15 * j) / 0.41)
                if not u:
                    continue
                x = 315 + 443 * (j % 2)
                y = 836 + (j // 2) * 284
                g.text(
                    c[:2],
                    x,
                    y + 116 * (1 - u),
                    401,
                    "zh",
                    FIRE if j == 0 else WHITE,
                    u,
                    243,
                    sp=-6,
                    slant=-0.13,
                )
                if j == 3:
                    g.text("。", 989, y + 91, 54, "zh", FIRE, u)
            if v > 1:
                u = ease((v - 1) / 0.7)
                g.line(104, 1348, 104 + 836 * u, 1348, FIRE, 1, 7)
                g.rect(104 + 836 * u, 1320, 16, 56, FIRE)
    elif k == "human":
        x = 70
        yy = 745
        z = ease((t - 1.13) / 0.52)
        for j, w in enumerate([[305, 167, 389], [490, 386], [140, 525, 194]]):
            x = 82
            for column, h in enumerate(w):
                a = ease((t - 0.08 * (j + column)) / 0.44)
                y = yy + 64 * j + 200 * z
                g.rect(
                    x - 60 * (1 - a),
                    y,
                    h * a,
                    46,
                    WHITE if (j, column) != (1, 1) else FIRE,
                    1 if (j, column) == (1, 1) else 0.21 + 0.16 * ((j + column) % 3),
                )
                x += h + 15
        g.text("传统剪辑软件", 540, 616 - 92 * z, 885, "song", sp=1)
        g.line(
            122 + 670 * ease(t / 1.24),
            704 + z * 200,
            122 + 670 * ease(t / 1.24),
            966 + z * 200,
            FIRE,
            1,
            5,
        )
        if z > 0:
            g.text("是给", 180, 808, 173, "zh", WHITE, z)
            g.text("人类", 525, 781, 455, "song", FIRE, z, 238, sp=-5, slant=-0.13)
            g.text("设计的。", 888, 810, 269, "zh", WHITE, z)
        cursor(
            g,
            1037 - 463 * ease(t / 1.65) + 45 * z,
            1500 - 657 * ease(t / 1.53) + 32 * m.sin(4 * t),
            170 + 48 * z,
            -4,
        )
    elif k == "ai":
        q = step(1.94, 2.47, t)
        g.text(
            "ai",
            537,
            675 - q * 114,
            368 + 16 * m.sin(t * 2),
            "roman",
            FIRE,
            h=368,
            sp=-9,
        )
        g.text("完全不需要", 540, 1012 - q * 166, 569, "song", sp=2)
        g.text(
            "传统剪辑软件", 540, 1193 - q * 173, 855, "zh", WHITE, 1 - q * 0.68, sp=0
        )
        g.rect(76, 1188 - q * 173, 926 * ease((t - 1.14) / 0.54), 18, FIRE)
        if q:
            g.text("也能剪好一个视频。", 555, 1267, 905, "song", WHITE, q, slant=-0.08)
            g.rect(90, 1380, 880 * q, 6, WHITE, 0.8)
    elif k == "name":
        p = ease((t - 1.28) / 0.32)
        u = clip((t - 1.35) / 1.49)
        g.text("我想做一个名叫", 540, 898 - 416 * p, 618, "song", sp=4)
        if p:
            bracket(g, 500, 794, 223 * p, FIRE)
            # The caret follows the spelling of the command.
            word = "video-shell"
            n = min(len(word), int(ease(u) * 11.4))
            if n:
                _, left, _, right, _ = layout(word[:n], "bold", -5)
                _, L, _, R, _ = layout(word, "bold", -5)
                w = 861 * (right - left) / (R - L)
                g.text(word[:n], 108, 1130, w, "bold", WHITE, sp=-5, align=-1)
                if n < len(word):
                    g.rect(126 + w, 1042, 10, 176, FIRE)
            g.text("的项目。", 555, 1354, 354, "zh", WHITE, ease((t - 2.1) / 0.36))
    return g


def stream(filename, frames):
    p = sp.Popen(
        [
            "ffmpeg",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgra",
            "-s",
            "1080x1920",
            "-r",
            "30",
            "-i",
            "-",
            "-c:v",
            "libx264rgb",
            "-crf",
            "0",
            "-preset",
            "ultrafast",
            "-threads",
            "2",
            "-g",
            "30",
            "-pix_fmt",
            "bgr0",
            str(filename),
        ],
        stdin=sp.PIPE,
    )
    try:
        for frame in frames:
            p.stdin.write(frame)
    finally:
        p.stdin.close()
        if p.wait() != 0:
            raise RuntimeError(f"FFmpeg failed on {filename}")


def shoot():
    for k in ["intro", "human", "ai", "name"]:
        for f in range(duration[k]):
            frame = opening(k, f / 30).a
            if f == duration[k] // 2:
                cv2.imwrite(
                    str(temp / (k + "-thumb.png")),
                    cv2.resize(frame, (270, 480), interpolation=3),
                )
            yield frame


if __name__ == "__main__":
    stream(temp / "open.mkv", shoot())
