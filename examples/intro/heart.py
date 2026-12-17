"""Filter the two seconds of the original title that contain the star.
Retain the actual source typography and replace only the illustration region.
"""

import os
import sys

import numpy as np
from gfx import Art
from openers import BLACK, hero

width, height, count = (
    int(os.environ["VSH_" + key]) for key in ("WIDTH", "HEIGHT", "FRAMES")
)
if (width, height) != (1080, 1920):
    raise ValueError("The intro filter expects 1080x1920 RGB frames")
for i in range(count):
    buf = bytearray(sys.stdin.buffer.read(width * height * 3))
    rgb = np.frombuffer(buf, np.uint8).reshape(height, width, 3)
    g = Art(BLACK)
    hero(g, i, True)
    rgb[302:1128] = g.rgb()[302:1128]
    sys.stdout.buffer.write(buf)
