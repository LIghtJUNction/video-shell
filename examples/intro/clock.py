"""Shot lengths, voice cues and subtitles share a single frame clock."""

import os
from pathlib import Path

W, H, FPS = 1080, 1920, 30
temp = Path(os.environ.get("REELS", "out")).resolve()
temp.mkdir(exist_ok=True, parents=True)
# id, duration in frames, local voice take and offset, spoken caption cue-points
timeline = [
    (
        "intro",
        165,
        23,
        0,
        [
            (0, "众所周知，"),
            (1.03, "6.3 astra"),
            (2.62, "拥有相当出色的"),
            (3.65, "代码视频生成能力。"),
        ],
    ),
    ("human", 93, 1, 0, [(0, "传统剪辑软件"), (1.38, "是给人类设计的。")]),
    ("ai", 123, 2, 0, [(0, "ai完全不需要传统剪辑软件"), (2.37, "也能剪好一个视频。")]),
    ("name", 108, 3, 0, [(0, "我想做一个名叫"), (1.52, "video-shell的项目。")]),
    ("rewind", 61, 4, 6, [(0, "还记得开头那颗星吗？")]),
    ("wish", 88, 5, 0, [(0, "我要把它"), (1.12, "换成一颗会跳的心。")]),
    ("read", 87, 6, 0, [(0, "先把第 1 秒到第 3 秒"), (1.8, "读出来。")]),
    ("count", 80, 30, 0, [(0, "每秒 30 帧"), (1.28, "正好 60 帧。")]),
    (
        "pipe",
        163,
        34,
        0,
        [
            (0, "智能体只需要写一行命令"),
            (2.04, "就能把这 60 帧"),
            (3.4, "交给外面的 Python 脚本。"),
        ],
    ),
    (
        "pixels",
        144,
        39,
        0,
        [(0, "它从标准输入读进像素"), (1.99, "改完"), (2.78, "再从标准输出送回来。")],
    ),
    ("firstheart", 60, None, 0, []),
    ("blush", 69, 28, 0, [(0, "诶？"), (0.54, "怎么有点像表白啊？")]),
    ("undo", 32, 12, 0, [(0, "撤回！")]),
    (
        "ask",
        146,
        13,
        0,
        [(0, "猜猜看"), (0.95, "刚才这一来一回"), (2.34, "往硬盘里写了几个临时文件？")],
    ),
    ("zero", 40, 14, 2, [(0, "零个。")]),
    ("ram", 84, 15, 0, [(0, "因为新旧画面"), (1.35, "都还在内存里。")]),
    ("budget", 83, 36, 0, [(0, "把上限调到 8 MiB"), (1.5, "再读一次。")]),
    (
        "spill",
        126,
        37,
        0,
        [(0, "你看"), (0.73, "最近没用到的画面"), (2.32, "这才写进了磁盘。")],
    ),
    (
        "credit",
        148,
        25,
        0,
        [(0, "程序由 6.3 astra 设计"), (2.38, "毕竟，也是给 6.3 用的。")],
    ),
    (
        "git",
        166,
        18,
        0,
        [
            (0, "代码已经开源了。"),
            (1.57, "你正在看的这条视频"),
            (3.31, "就是它自己剪的。"),
        ],
    ),
    ("wait", 34, 19, 0, [(0, "等一下。")]),
    ("redo", 68, 20, 0, [(0, "那颗心"), (0.92, "还是留着吧。")]),
    ("return", 60, None, 0, []),
    ("out", 86, None, 0, []),
]
duration = {k: n for k, n, *_ in timeline}
start = {}
N = 0
for k, n, *_ in timeline:
    start[k] = N
    N += n


def clip(x, a=0, b=1):
    return min(b, max(a, x))


def step(a, b, x):
    z = clip((x - a) / (b - a))
    return z * z * (3 - 2 * z)


def ease(x):
    return 1 - (1 - clip(x)) ** 4


def cap(k, t):
    v = next(q[-1] for q in timeline if q[0] == k)
    return next(((s, t - a) for a, s in v[::-1] if t >= a), ("", 0))


def srt(t):
    u = round(1000 * t)
    return f"{u // 3600000:02}:{u // 60000 % 60:02}:{u // 1000 % 60:02},{u % 1000:03}"


def subtitles(path):
    cues = []
    for k, n, a, o, items in timeline:
        for j, (t, s) in enumerate(items):
            b = items[j + 1][0] if j + 1 < len(items) else n / FPS
            cues.append(
                f"{len(cues) + 1}\n{srt(start[k] / FPS + t)} --> {srt(start[k] / FPS + b)}\n{s}\n"
            )
    Path(path).write_text("\n".join(cues), encoding="utf8")


if __name__ == "__main__":
    print(N, N / 30)
    for k, s in start.items():
        print(k, s, round(s / 30, 3))
    subtitles(temp / "video-shell.srt")
