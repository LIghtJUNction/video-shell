"""Check the encoded edit against its timeline, title frames and session log."""

import hashlib
import json
import subprocess

import cv2
from clock import FPS, H, N, W, start, temp


def check():
    output = temp / "video-shell.mp4"
    spec = json.loads(
        subprocess.check_output(
            ["ffprobe", "-v", "error", "-show_streams", "-of", "json", str(output)]
        )
    )["streams"]
    video = next(s for s in spec if s["codec_type"] == "video")
    audio = next(s for s in spec if s["codec_type"] == "audio")
    assert int(video["nb_frames"]) == N
    assert (video["width"], video["height"]) == (W, H)
    assert video["r_frame_rate"] == f"{FPS}/1"
    assert int(audio["sample_rate"]) == 48000 and int(audio["channels"]) == 2
    assert abs(float(audio["duration"]) - N / FPS) < 1 / FPS
    events = [
        json.loads(row) for row in (temp / "render.jsonl").read_text().splitlines()
    ]
    assert all(e["ok"] for e in events) and events[-1]["clips"]["film"] == N
    proof = json.loads((temp / "proof.json").read_text())
    assert proof["source_sha256"] != proof["filtered_sha256"]
    assert proof["edited"]["spill_writes"] == 0 and proof["low"]["spill_writes"] > 0
    cap = cv2.VideoCapture(str(output))
    try:
        for i, name, phase in [
            (51, "undo", "source"),
            (start["firstheart"] + 21, "redo", "filtered"),
            (start["return"] + 21, "redo", "filtered"),
        ]:
            gold = cv2.imread(str(temp / (name + ".png")))
            assert (
                hashlib.sha256(
                    cv2.cvtColor(gold, cv2.COLOR_BGR2RGB).tobytes()
                ).hexdigest()
                == proof[phase + "_sha256"]
            )
            cap.set(cv2.CAP_PROP_POS_FRAMES, i)
            ok, frame = cap.read()
            assert ok
            err = cv2.absdiff(frame, gold).mean()
            assert err < 3, (name, i, err)
            print(f"{name} at frame {i}: mean absolute error {err:.3f} / 255")
    finally:
        cap.release()
    print(
        f"{N} frames, {len(events)} commands, peak {events[-1]['peak_bytes']} cached bytes, {events[-1]['spill_writes']} spill writes"
    )


if __name__ == "__main__":
    check()
