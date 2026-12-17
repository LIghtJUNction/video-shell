"""Run the real pipe, save small RGB references and record statistics for the film."""

import hashlib
import json
import os
import sys
from pathlib import Path

import cv2
import numpy as np
from clock import H, W, temp

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from video_shell import Session


def save(s, k):
    for i in range(60):
        img = np.frombuffer(s.rgb("a", i), np.uint8).reshape(1920, 1080, 3)
        small = cv2.resize(img, (324, 576), interpolation=3)
        cv2.imwrite(
            str(temp / f"{k}{i:02}.png"), cv2.cvtColor(small, cv2.COLOR_RGB2BGR)
        )


def trial():
    stats = {}
    cwd = Path.cwd()
    os.chdir(temp)
    try:
        with Session((W, H), ram_mib=256) as s:
            stats["original"] = s.run("read a open.mkv 30 90")
            save(s, "star")
            src = s.rgb("a", 21)
            stats["edited"] = s.run(
                [
                    "pipe",
                    "a",
                    "python3",
                    str(Path(__file__).resolve().with_name("heart.py")),
                ]
            )
            save(s, "heart")
            out = s.rgb("a", 21)
            assert src != out and src[1150 * W * 3 :] == out[1150 * W * 3 :]
            s.run("undo")
            assert s.rgb("a", 21) == src
            s.run("redo")
            assert s.rgb("a", 21) == out
            stats["source_sha256"] = hashlib.sha256(src).hexdigest()
            stats["filtered_sha256"] = hashlib.sha256(out).hexdigest()
        with Session((W, H), ram_mib=8, temp_dir=os.environ.get("VSH_SPILL_DIR")) as s:
            stats["low"] = s.run("read a open.mkv 30 90")
            assert s.rgb("a", 21) == src
        print(stats, flush=True)
        (temp / "proof.json").write_text(json.dumps(stats, indent=2))
    finally:
        os.chdir(cwd)


if __name__ == "__main__":
    trial()
