# video-shell

A memory-first video editor for agents. Read a range, transform RGB frames with an external program, undo, join and export. Every command returns JSON.

给智能体用的剪辑命令行。一个进程保存一组有名字的片段。它只在读入和导出时调用 FFmpeg 做音视频编解码，剪切、拼接和撤销共享缓存中的画面与声音。外部程序可以直接收发像素，无需中间视频文件。

## 这条介绍片由 video-shell 剪出

[实际剪辑脚本](examples/intro/edit.vsh) · [从零渲染 77 秒短片](examples/intro/) · [缓存实测](examples/intro/measurements/proof.json)

从片头取第 30–89 帧，把星星交给 Python 换成跳动的心。撤销后取一张原图，恢复再取一张，最后让这两秒钟在片中出现两次。脚本完成片段读取、特效调用、剪切、拼接、混音轨装配和 MP4 导出。独立的绘图、配乐代码也在示例目录。

## 五秒钟的例子

Rust 版需要 Linux 或 macOS，及自带 libx264 和 AAC 编码器的 FFmpeg 和 ffprobe。编译需要 Rust 1.91 或更新版本。运行 Rust 核心不需要 Python；这里的示例滤镜用 Python 3 编写。

```sh
cargo install --git https://github.com/LIghtJUNction/video-shell --tag v0.2.1 --locked
# 或在源码目录构建并安装
cargo install --path . --locked
```

以下命令从仓库根目录运行，输出文件须不存在。

```sh
mkdir -p examples/out
ffmpeg -n -v error -f lavfi -i testsrc2=size=640x360:rate=30:duration=3 \
  -f lavfi -i sine=frequency=440:duration=3 -c:v ffv1 -c:a pcm_s16le examples/out/source.mkv
video-shell --size 640x360 --fps 30 --ram-mib 64 examples/demo.vsh
```

打开 `examples/out/result.mp4`。先看三秒原片，随后第 1 至 3 秒再次出现，颜色反转，声音跟随剪切。脚本还导出第 100 帧，起始帧编号为 0。

## 给智能体的接口

不带脚本启动 `video-shell`，可以交互输入或保持进程并向 stdin 逐行写入。stdout 每个有效命令返回一行 JSON，空行与注释跳过，诊断输出到 stderr。批处理遇错停止，`--keep-going` 可继续执行并保留非零退出码。文件名含空格时加引号。路径相对启动目录。用 `quit` 或 EOF 结束。

```sh
video-shell --size 1080x1920 --fps 30 --ram-mib 256 <<'VSH'
read intro title.mp4 30 90
pipe intro python3 examples/invert.py
undo
redo
stats
write intro two-seconds.mp4
VSH
```

| 命令 | 行为 |
| --- | --- |
| `read A FILE [START STOP]` | 读入全部或指定范围，缩放并加黑边。指定范围缺帧则失败 |
| `cut B A START STOP` | 从 A 取出一段命名为 B，原片不变 |
| `join C A B ...` | 按顺序拼接画面和声音 |
| `frame A INDEX FILE.png` | 导出一帧 |
| `replace A INDEX IMAGE` | 换一帧，保留原音频 |
| `pipe A PROGRAM [ARGS...]` | 将 A 的画面交给外部程序处理，原声保留 |
| `audio A FILE` | 替换整段音轨，多余截断，不足补静音 |
| `drop A` | 移除命名片段 |
| `undo` / `redo` | 回退或恢复一次修改，默认保留 12 步，`--history 0` 关闭 |
| `clear-history` | 清空撤销/重做历史、释放不再引用的缓存；保留当前片段和所有源文件/导出文件 |
| `stats` | 片段帧数、内存和临时存储计数 |
| `write A NEW.mp4` | H.264 / yuv420p，若有声音则编码 AAC。默认 `--crf 17` |

所有区间均为左闭右开，按会话帧率计数。30 fps 下 `30 90` 对应 [1, 3) 秒，共 60 帧。默认 1280×720、30 fps，尺寸须为正偶数，Rust 版单张未压缩 RGB 工作帧上限为 256 MiB。会话支持能整除 48000 的 1–240 整数帧率，例如 24、25、30、50、60。输入按时间戳转换为固定帧率，指定起始帧时从对应秒数寻址。可变帧率或分数帧率源的原始帧号可能不同。输入取第一条视频、第一条音频流，内部采用 8 位 RGB 与 48 kHz 双声道 16 位 PCM。暂不保留 HDR、字幕流或多音轨。

### 外部程序

`pipe` 直接启动指定的可执行程序，参数按 shlex 拆分，无 shell 展开。只运行可信的本地脚本，程序继承当前用户权限。环境变量有 `VSH_WIDTH`、`VSH_HEIGHT`、`VSH_FPS`、`VSH_FRAMES`、`VSH_FORMAT=rgb24`。stdin 和 stdout 都是紧密排列、从上到下的 RGB，每帧宽 × 高 × 3 字节。须输出相同帧数，日志写 stderr。超时（默认 120 秒）、非零退出、帧数不符或残帧都放弃本次编辑。详见 [流式取反](examples/invert.py)。

### MCP（本地 stdio）

MCP stdio 支持 `2025-11-25` 和 `2025-06-18` 握手协议。需要新版协议的客户端须开启旧版兼容。

在 MCP 客户端的配置中加入下列服务器（把示例目录换成已有的专用项目目录）：

```json
{
  "mcpServers": {
    "video-shell": {
      "command": "video-shell",
      "args": ["--mcp", "--root", "/absolute/path/to/project", "--size", "1280x720", "--fps", "30"]
    }
  }
}
```

生产和测试也可以继续用原来的 `video-shell edit.vsh` 跑脚本，或直接启动 `video-shell` 逐行交互。三种入口共用 Rust 剪辑引擎，**不是**同一个会话；MCP 中的片段和撤销历史保留到该进程退出，重新连接后不会恢复。用 `tools/list` 获取工具参数。

MCP 示例：先调用 `video_read`（`{"name":"src","file":"source.mp4"}`），再调用 `video_cut`（`{"dest":"clip","source":"src","start":30,"stop":90}`），最后调用 `video_write`（`{"name":"clip","file":"result.mp4"}`）。也可以用 `video_frame` 输出预览，再调整后导出。

MCP 文件参数使用相对 `--root` 的路径，不覆盖已有输出。使用专用目录而不是主目录；路径检查不是操作系统沙箱，处理不可信媒体时仍建议隔离运行。MCP 不暴露 `pipe` 或任意命令执行，可信滤镜仍可从本地 CLI 调用。

### 保留的 Python API

原版 Python 模块仍可用（Python 3.10+）；它不是 Rust CLI 的运行依赖。可在虚拟环境执行 `python3 -m pip install .`，或者在源码目录使用 `python3 -m video_shell` 明确调用旧 CLI。

```python
from video_shell import Session

with Session(size=(640, 360), fps=30, ram_mib=64) as editor:
    editor.run(["read", "a", "examples/out/source.mkv", 30, 90])
    pixels = bytearray(editor.rgb("a", 0))
    pixels[:3] = bytes([255, 0, 0])
    editor.put_rgb("a", 0, pixels)
    print(editor.stats())
```

### 内存预算

每帧的画面和音频各自按 zlib 无损压缩。剪辑表和历史版本共享不可变块。修改只提交完整的新版本。默认压缩块预算 256 MiB，可用 `--ram-mib` 改动。超过预算时，按最近最少使用顺序移出旧块，单块过大则直接写入临时目录。再次访问可调回内存并复用已有磁盘副本。最后一个历史引用消失时清理块，空缓存与正常关闭会话会立即清理临时目录。用 `--temp-dir` 选择存储位置，临时目录也可能位于 tmpfs。

默认保留最多 12 步撤销/重做，且仅由历史引用的额外压缩块最多占用 1024 MiB（`--history-mib` 可调整，设为 0 则禁用历史）。超限自动丢弃最远的历史；当前片段与历史共享的块仅计一次，不会为了满足历史预算丢弃当前片段。用 CLI 的 `clear-history` 或 MCP 的 `video_clear_history` 随时清空历史。当前素材本身可能超过该预算，请按片段剪辑。

Rust 版使用有独占租约的专用临时工作区：下一次启动会回收同一临时目录下已退出或被强杀的会话；下次向同一输出目录导出时回收之前的中断导出工作区。活跃会话、未知文件、旧版不带租约的目录、源素材和正式输出不会被自动删除。保留的 Python API 会在最后一个磁盘缓存块被清理或正常关闭会话时释放临时目录，但不自动清扫旧会话崩溃后遗留的目录。

- `resident_bytes` 和 `peak_bytes` 统计驻留压缩数据。解码器、外部程序、管道缓冲、索引和工作帧另占内存。
- `spill_writes` 累计记录本会话写出的缓存块数，`backed_blocks` 是仍有临时副本的块数，`backed_bytes` 是这些副本的压缩字节数；`history_bytes` / `history_limit_bytes` 是额外历史占用和预算。源文件读取、用户指定的输出、操作系统交换和外部程序自身的 I/O 不在统计内。
- 重复修改无需反复编码中间 MP4。最终的 H.264/AAC 导出有损。长片宜分段读入，避免一次解码整部影片。异常退出后暂时残留的新版工作区会在相应目录下次使用时回收；不会覆盖已导出的文件。

## 测试

```sh
cargo test --locked
cargo fmt --check
# 原有 Python 模块测试
python3 -m unittest discover -s tests -v
```

MIT · [License](LICENSE)
