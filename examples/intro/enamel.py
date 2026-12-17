import math as m
from ctypes import CDLL, c_float, c_int, c_void_p

import cv2
import numpy as np
from clock import temp

cv2.setNumThreads(1)
lib = CDLL(str((temp / "cast.so").resolve()))
lib.render.argtypes = [c_void_p, c_int, c_int] + [c_float] * 4
lib.render.restype = None


def gem(n, mat, x, y, z, t, sup=1.35):
    N = int(n * sup)
    a = np.zeros((N, N, 4), np.uint8)
    lib.render(a.ctypes.data, N, mat, x, y, z, t)
    return cv2.resize(a, (n, n), interpolation=cv2.INTER_AREA)


def throb(t):
    k = (t + 0.1) % 1
    return (
        1
        + 0.156 * m.exp(-(((k - 0.10) / 0.064) ** 2))
        + 0.077 * m.exp(-(((k - 0.289) / 0.078) ** 2))
        - 0.02 * m.sin(2 * m.pi * k)
    )


def badge(i, heart=False, sz=640):
    t = i / 30
    if heart:
        n = round(sz * 0.81 * throb(t))
        return gem(
            n,
            1,
            -0.14 + 0.11 * m.sin(t * 6.28),
            0.42 * m.sin(t * m.pi + 0.4),
            -0.1 + 0.06 * m.cos(t * 3.14),
            t * 2,
        )
    return gem(
        sz,
        0,
        0.26 * m.cos(t * 3.14159),
        0.46 * m.sin(t * 3.14159),
        -0.05 - t * 2 * m.pi / 5,
        t * 2,
    )


if __name__ == "__main__":
    a = [gem(460, k, 0.1, 0.38, -0.14, 2) for k in (0, 1, 2)]
    cv2.imwrite("test.png", np.hstack(a)[:, :, :3])
