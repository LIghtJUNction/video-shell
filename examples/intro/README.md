# 一条用 video-shell 剪出来的介绍片

片头有一颗橙色星星。画面倒带，读出这颗星所在的两秒，把它换成一颗跳动的红心。配音说「怎么有点像表白啊？撤回！」，星星回来了。结尾又悄悄执行了一次 `redo`。

## 看剪辑过程

完整脚本是 [edit.vsh](edit.vsh)。运行前由绘图程序和合成器生成各段素材、混音。

```text
read a open.mkv 30 90
pipe a python3 heart.py
undo
frame a 21 undo.png
redo
frame a 21 redo.png
```

30 fps 下的区间是 [1, 3) 秒。[heart.py](heart.py) 接收连续的 RGB24 帧，只重绘第 302 到 1127 行，保留下方的原始文字。每帧从标准输入进来，从标准输出返回。命名片段 `a` 和它的副本 `replay` 指向同一批处理过的画面。

```text
cut replay a 0 60
join film beginning demonstration replay joke credits a ending
audio film mix.wav
write film video-shell.mp4
```

## 复现

下面的依赖只用于制作这条片子。通过 Debian/Ubuntu 的系统字体、FluidSynth 和软件光栅器渲染，无需 GPU。需有带 libx264、libx264rgb 和 AAC 的 FFmpeg。

```sh
# 在仓库根目录执行
sudo apt-get install g++ ffmpeg python3-venv libfluidsynth3 timgm6mb-soundfont \
  fonts-noto-cjk fonts-urw-base35 fonts-dejavu-core
python3 -m venv .venv
. .venv/bin/activate
python3 -m pip install -r examples/intro/requirements.txt
bash examples/intro/build.sh
```

输出在 `examples/intro/out/`。包含成片、SRT、音乐、音效、混音、原始画面、撤销与恢复的两张 PNG 和逐条命令记录。脚本拒绝复用已有目录。再次渲染可指定 `REELS=/tmp/vsh-second` 等新路径。若使用内存文件系统，可另外用 `VSH_SPILL_DIR` 指向已有的磁盘目录做低预算实验。默认在示例目录下创建实验用临时目录，会话结束时自动清理。

公开版默认保留配乐、音效和画面字幕。配音录音、音色模型、字体、音源与成片没有放进 Git。自带配音时，把每句单声道 Opus 文件放在 `examples/intro/voice/vNN.opus`，按 [clock.py](clock.py) 中每行第三项的数字补足两位。第四项是句子相对本镜头的延迟帧数。例如开头用 `v23.opus`，标为 `None` 的镜头无台词。运行以下命令即可混入配音。

```sh
VSH_VOICE=1 REELS=/tmp/vsh-voiced bash examples/intro/build.sh
```

## 数据从哪里来

[proof.py](proof.py) 预跑 60 帧，生成分镜所需的缩略图，并验证撤销、恢复与原始像素的关系。[scenes.py](scenes.py) 用这些数据绘制讲解画面。示意动画用于解释操作，实际命令和会话结果在 [render.jsonl](measurements/render.jsonl)。

| 本次实测 | 压缩缓存预算 | 驻留块数 | 累计写出缓存块 |
| --- | ---: | ---: | ---: |
| 读片头 60 帧 | 256 MiB | 60 | 0 |
| 处理完保留两个版本 | 256 MiB | 120 | 0 |
| 用新会话重新读原片 60 帧 | 8 MiB | 22 | 38 |
| 拼接与导出全片 | 1536 MiB | 4628 | 0 |

数据来自 [proof.json](measurements/proof.json) 和导出日志。低预算实验记录的是读取完成时的状态，之后还会回读画面验证一致性。数值随素材和压缩库变化。预算只约束压缩缓存，统计不包含绘图程序生成的素材、显式导出的 PNG、混音、最终 MP4 或操作系统换页。

[verify.py](verify.py) 检查 2314 帧、音画时长、剪辑命令、RGB 摘要和 MP4 第 51、1133、2189 帧与对应参考图的像素误差。H.264 采用有损编码，参考图使用无损 PNG。

## 修改这条片子

- [cast.cpp](cast.cpp) 与 [enamel.py](enamel.py) 控制星形和心形的网格、材质、三维旋转和心跳。
- [openers.py](openers.py) 与 [gfx.py](gfx.py) 绘制黑底片头、字体和图形。
- [score.py](score.py) 编排乐器、心跳、提示音和配音的混音。
- [clock.py](clock.py) 管理时长和字幕。调整片头长度后，同步修改剪辑脚本中 `cut beginning` 的结束帧和验证用帧号。
