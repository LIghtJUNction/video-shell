from functools import lru_cache

import cv2
import numpy as np
import skia as sk
from clock import H, W, cap, clip, ease

K = 0xFF050505
WHITE = 0xFFF6F3EB
FIRE = 0xFFFF4A17
GRAY = 0xFF999892
PINK = 0xFFFF314C
font_dir = "/usr/share/fonts/opentype/"
types = {
    "zh": ("noto/NotoSansCJK-Bold.ttc", 2),
    "song": ("noto/NotoSerifCJK-Bold.ttc", 2),
    "light": ("noto/NotoSansCJK-Regular.ttc", 2),
    "roman": ("urw-base35/NimbusRoman-Italic.otf", 0),
    "bold": ("urw-base35/NimbusSans-Bold.otf", 0),
    "narrow": ("urw-base35/NimbusSansNarrow-Bold.otf", 0),
    "round": ("urw-base35/URWGothic-Demi.otf", 0),
    "italic": ("urw-base35/NimbusSans-BoldItalic.otf", 0),
    "mono": ("../truetype/dejavu/DejaVuSansMono.ttf", 0),
    "mb": ("../truetype/dejavu/DejaVuSansMono-Bold.ttf", 0),
}
faces = {k: sk.Typeface.MakeFromFile(font_dir + p, i) for k, (p, i) in types.items()}
assert all(faces.values())


def col(c, a=1):
    return int(clip(a) * 255 + 0.5) << 24 | (c & 0xFFFFFF)


def paint(c, a=1, sw=0):
    p = sk.Paint(Color=col(c, a), AntiAlias=True)
    if sw:
        p.setStyle(sk.Paint.kStroke_Style)
        p.setStrokeWidth(sw)
    return p


@lru_cache(1500)
def layout(s, f, spacing):
    font = sk.Font(faces[f], 100)
    font.setSubpixel(True)
    font.setHinting(sk.FontHinting.kNone)
    font.setLinearMetrics(True)
    ids = font.textToGlyphs(s)
    advances = font.getWidths(ids)
    bounds = font.getBounds(ids)
    x = 0
    xx = []
    L, T, R, B = 1e5, 1e5, -1e5, -1e5
    for j, (r, w) in enumerate(zip(bounds, advances)):
        xx.append(x)
        if not r.isEmpty():
            L = min(L, x + r.left())
            R = max(R, x + r.right())
            T = min(T, r.top())
            B = max(B, r.bottom())
        x += w + spacing
    builder = sk.TextBlobBuilder()
    builder.allocRunPosH(font, ids, xx, 0)
    return builder.make(), L, T, R, B


sample = sk.SamplingOptions(sk.FilterMode.kLinear)


class Art:
    def __init__(self, bg=K):
        self.a = np.zeros((H, W, 4), np.uint8)
        self.s = sk.Surface.MakeRasterDirect(
            sk.ImageInfo.MakeN32Premul(W, H), self.a, W * 4
        )
        self.c = self.s.getCanvas()
        self.c.clear(bg)

    def text(
        self,
        s,
        x,
        y,
        w,
        f="zh",
        c=WHITE,
        a=1,
        h=None,
        sp=0,
        ang=0,
        align=0,
        stroke=0,
        slant=0,
    ):
        if not s or w < 0.1 or a <= 0:
            return
        blob, L, T, R, B = layout(str(s), f, sp)
        if R <= L:
            return
        sx = w / (R - L)
        sy = h / (B - T) if h else sx
        p = paint(c, a, stroke / sx)
        self.c.save()
        self.c.translate(x, y)
        self.c.rotate(ang)
        self.c.skew(slant, 0)
        self.c.scale(sx, sy)
        self.c.drawTextBlob(blob, -(L + (align + 1) * (R - L) / 2), -(T + B) / 2, p)
        self.c.restore()

    def rect(self, x, y, w, h, c=WHITE, a=1, sw=0):
        self.c.drawRect(sk.Rect.MakeXYWH(x, y, w, h), paint(c, a, sw))

    def line(self, x, y, X, Y, c=WHITE, a=1, sw=2):
        self.c.drawLine(x, y, X, Y, paint(c, a, sw))

    def circle(self, x, y, r, c=WHITE, a=1, sw=0):
        if r > 0:
            self.c.drawCircle(x, y, r, paint(c, a, sw))

    def oval(self, x, y, w, h, c=WHITE, a=1, sw=0, ang=0):
        self.c.save()
        self.c.translate(x, y)
        self.c.rotate(ang)
        self.c.drawOval(sk.Rect.MakeXYWH(-w / 2, -h / 2, w, h), paint(c, a, sw))
        self.c.restore()

    def image(self, img, x, y, w=None, h=None, ang=0, a=1):
        if img is None or a <= 0:
            return
        H0, W0 = img.shape[:2]
        w = W0 if w is None else w
        h = w * H0 / W0 if h is None else h
        if w < 1 or h < 1:
            return
        self.c.save()
        self.c.translate(x, y)
        self.c.rotate(ang)
        img = np.ascontiguousarray(img)
        im = sk.Image.fromarray(
            img,
            colorType=sk.ColorType.kBGRA_8888_ColorType,
            alphaType=sk.AlphaType.kPremul_AlphaType,
            copy=False,
        )
        self.c.drawImageRect(
            im, sk.Rect.MakeXYWH(-w / 2, -h / 2, w, h), sample, paint=paint(WHITE, a)
        )
        self.c.restore()

    def focus(self, x, y, w, h, c=FIRE, d=37, a=1, sw=4):
        for i in [-1, 1]:
            for j in [-1, 1]:
                X = x + i * w / 2
                Y = y + j * h / 2
                self.line(X, Y, X - i * d, Y, c, a, sw)
                self.line(X, Y, X, Y - j * d, c, a, sw)

    def subtitle(self, k, t, c=WHITE):
        s, dt = cap(k, t)
        if not s:
            return
        w = sum(0.59 if ord(z) < 128 else 1 for z in s) * 57
        self.text(s, 528, 1524 + 12 * (1 - ease(dt * 6)), min(866, w), "zh", c, sp=1)

    def code(self, s, y, w=844, c=WHITE, lead=FIRE, x=516):
        self.text(">", x - w / 2 - 2, y, 35, "mb", lead, align=-1)
        self.text(s, x - w / 2 + 70, y, w - 70, "mono", c, align=-1)

    def rgb(self):
        return cv2.cvtColor(self.a, cv2.COLOR_BGRA2RGB)
