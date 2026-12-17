#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
root="$PWD"
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1
export VSH_SPILL_DIR="${VSH_SPILL_DIR:-$root}"
export PYTHONPATH="$root/../..:$root"
# The output directory must be new. A failed build remains available to inspect.
mkdir -- "${REELS:-out}"
export REELS="$(cd "${REELS:-out}" && pwd)"
g++ -std=c++17 -O3 -ffast-math -fPIC -shared cast.cpp -o "$REELS/cast.so"
python3 clock.py
python3 score.py
python3 openers.py
python3 proof.py
python3 scenes.py prep take reaction release sign
cd "$REELS"
ln -s "$root/heart.py" heart.py
python3 -m video_shell --size 1080x1920 --fps 30 --ram-mib 1536 --crf 15 "$root/edit.vsh" >render.jsonl
python3 "$root/verify.py"
echo "$REELS/video-shell.mp4"
