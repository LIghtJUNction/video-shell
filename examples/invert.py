"""A streaming video-shell filter. Diagnostics go to stderr."""
import os
import sys

w = int(os.environ["VSH_WIDTH"])
h = int(os.environ["VSH_HEIGHT"])
size = w * h * 3
invert = bytes(range(255, -1, -1))

for _ in range(int(os.environ["VSH_FRAMES"])):
    rgb = sys.stdin.buffer.read(size)
    if len(rgb) != size:
        sys.exit("short input")
    sys.stdout.buffer.write(rgb.translate(invert))
