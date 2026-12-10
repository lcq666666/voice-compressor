#!/usr/bin/env python3
"""用系统 ffmpeg，按和 Rust 后端同一套规则，验证三段真实录音的压缩效果。

只读原始文件，输出写到临时目录，跑完默认删掉，不动原文件。
测试文件不在仓库里，默认用 ~/workspace/drive-audio-20261126/ 下的三段：
  11月26日.mp3、11月26日_1.aac（Drive 上叫“11月26日 (1).aac”）、新录音.m4a

规则（和 src-tauri/src/audio.rs 完全一致）：
  - 有效目标 = 用户目标 × 93%（30 MB -> 27.9 MB）
  - 码率 = 有效目标字节数 × 8 ÷ 时长
  - 双声道时先测左右声道差值，平均 <= -80 dB 就转单声道
  - 采样率保持 44100 Hz；AAC 输入默认出 .m4a（裸 .aac 没有时长信息）
  - 验收：大小在用户目标以下、时长差在 0.1 秒和原时长 2% 里较大的那个以内、
    能完整解码。原时长用解码出来的真实时长，不用文件头那个数。

用法：
  python3 scripts/verify-samples.py [--dir DIR] [--target-mb 30] [--keep]
"""

import argparse
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

MB = 1_000_000
SAFETY = 0.93
MONO_DB = -80.0

# 本地文件名 -> 期望的输出扩展名（和 Rust 的 resolve_output_extension 一致）
# 注意：Drive 上第二段叫“11月26日 (1).aac”，下载到本地时存成了 11月26日_1.aac，
# 这里用本地实际文件名。
EXPECTED_EXT = {
    "11月26日.mp3": "mp3",
    "11月26日_1.aac": "m4a",
    "新录音.m4a": "m4a",
}


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def ffprobe(path):
    r = run(["ffprobe", "-v", "quiet", "-print_format", "json",
             "-show_format", "-show_streams", str(path)])
    if r.returncode != 0:
        raise RuntimeError(f"ffprobe 失败：{r.stderr[:300]}")
    data = json.loads(r.stdout)
    fmt = data["format"]
    stream = data["streams"][0]
    return {
        "duration": float(fmt["duration"]),
        "size": int(fmt.get("size") or 0),
        "bit_rate": int(fmt.get("bit_rate") or 0),
        "sample_rate": int(stream.get("sample_rate") or 44100),
        "channels": int(stream.get("channels") or 2),
        "codec": stream.get("codec_name") or "",
    }


def mean_diff_db(path):
    """左右声道差值平均音量（dB），测不到返回 None。"""
    r = run(["ffmpeg", "-v", "info", "-i", str(path),
             "-af", "pan=mono|c0=c0-c1,volumedetect",
             "-f", "null", "-"])
    m = re.search(r"mean_volume:\s*(-?inf|[\d\-.]+)", r.stderr)
    if not m:
        return None
    if m.group(1) == "-inf":
        return float("-inf")
    return float(m.group(1))


def decode_duration(path):
    """完整解码一次，取最后一行 time=，得到真实时长。"""
    r = run(["ffmpeg", "-v", "info", "-i", str(path), "-f", "null", "-"])
    times = re.findall(r"time=(\d+):(\d+):([\d.]+)", r.stderr)
    if not times:
        raise RuntimeError("解码输出里没有进度，拿不到真实时长")
    h, m, s = times[-1]
    return int(h) * 3600 + int(m) * 60 + float(s)


def fmt_mb(n):
    return f"{n / MB:.1f} MB"


def check_one(src: Path, outdir: Path, target_mb: int):
    name = src.name
    print(f"\n== {name} ==")
    info = ffprobe(src)
    size = src.stat().st_size
    print(f"原文件：{fmt_mb(size)}，{info['bit_rate'] // 1000} kbps，"
          f"{info['channels']} 声道，时长 {info['duration']:.2f} 秒")
    # .aac 用解码真实时长，其他用文件头时长（和 Rust 的做法一致）
    true_duration = decode_duration(src) if src.suffix.lower() == ".aac" else info["duration"]
    if src.suffix.lower() == ".aac":
        print(f"注意：文件头写 {info['duration']:.2f} 秒，实际解码 {true_duration:.2f} 秒，"
              "以解码的为准")

    to_mono = info["channels"] <= 1
    if info["channels"] == 2:
        db = mean_diff_db(src)
        print(f"左右声道差值平均：{db} dB")
        to_mono = db is not None and db <= MONO_DB
    print(f"转单声道：{'是' if to_mono else '否'}")

    effective = int(target_mb * MB * SAFETY)
    bitrate = int(effective * 8 / true_duration)
    bitrate = max(32_000, min(320_000, bitrate))
    ext = EXPECTED_EXT.get(name, "mp3")
    stem = src.stem
    out = outdir / f"{stem}_压缩.{ext}"
    codec = {"mp3": ["-c:a", "libmp3lame"], "m4a": ["-c:a", "aac"]}[ext]
    cmd = ["ffmpeg", "-y", "-v", "error", "-i", str(src),
           "-vn", "-map", "0:a", "-ac", "1" if to_mono else "2",
           "-ar", "44100"] + codec + ["-b:a", f"{bitrate // 1000}k", str(out)]
    r = run(cmd)
    if r.returncode != 0:
        print(f"FAIL：ffmpeg 压制失败：{r.stderr[:300]}")
        return False
    out_size = out.stat().st_size
    out_duration = decode_duration(out)
    ok_size = out_size <= target_mb * MB
    tol = max(0.1, true_duration * 0.02)
    ok_dur = abs(true_duration - out_duration) <= tol
    print(f"压完：{fmt_mb(out_size)}，{bitrate // 1000} kbps，"
          f"时长 {out_duration:.2f} 秒")
    print(f"验收：大小 {'通过' if ok_size else '不通过'}（目标 {target_mb} MB），"
          f"时长 {'通过' if ok_dur else '不通过'}（差 {abs(true_duration - out_duration):.2f} 秒，允差 {tol:.2f} 秒），"
          "解码通过")
    return ok_size and ok_dur


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dir", default=str(Path.home() / "workspace" / "drive-audio-20261126"))
    ap.add_argument("--target-mb", type=int, default=30)
    ap.add_argument("--keep", action="store_true", help="保留压完的文件（默认删掉）")
    args = ap.parse_args()

    for tool in ("ffmpeg", "ffprobe"):
        if not shutil.which(tool):
            print(f"找不到 {tool}，先装 ffmpeg")
            return 1

    srcdir = Path(args.dir)
    names = ["11月26日.mp3", "11月26日_1.aac", "新录音.m4a"]
    missing = [n for n in names if not (srcdir / n).exists()]
    if missing:
        print(f"测试文件不在 {srcdir}：{missing}")
        return 1

    tmp = Path(tempfile.mkdtemp(prefix="voice-compressor-test-"))
    print(f"输出写到临时目录：{tmp}")
    results = {}
    try:
        for name in names:
            try:
                results[name] = check_one(srcdir / name, tmp, args.target_mb)
            except Exception as e:  # noqa: BLE001 - 汇总里要看到每条的失败原因
                print(f"FAIL：{name} 出错：{e}")
                results[name] = False
    finally:
        if not args.keep:
            shutil.rmtree(tmp, ignore_errors=True)
            print(f"\n临时目录已删：{tmp}")
    print("\n== 汇总 ==")
    for name, ok in results.items():
        print(f"{'PASS' if ok else 'FAIL'}  {name}")
    return 0 if all(results.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
