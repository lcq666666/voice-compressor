#!/usr/bin/env bash
# 准备 ffmpeg / ffprobe sidecar（只给 Linux 开发机用，Windows 打包用 .ps1 版）
#
# 做法：把系统里现成的 ffmpeg / ffprobe 拷到 src-tauri/binaries/，
# 改名成 Tauri 要的格式（带 Linux 目标后缀），只供本地 `cargo tauri dev`
# 和 `cargo test` 时调试用。不要提交进仓库（.gitignore 已排除）。
#
# 用法（在项目根目录）：
#   bash scripts/prepare-sidecar.sh
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="$PROJECT_ROOT/src-tauri/binaries"
TRIPLE="$(rustc -vV 2>/dev/null | awk '/^host:/{print $2}')"
TRIPLE="${TRIPLE:-x86_64-unknown-linux-gnu}"

mkdir -p "$BIN_DIR"

for tool in ffmpeg ffprobe; do
  src="$(command -v "$tool" || true)"
  if [ -z "$src" ]; then
    echo "系统里找不到 $tool，先装 ffmpeg（Ubuntu: sudo apt install ffmpeg）" >&2
    exit 1
  fi
  dest="$BIN_DIR/$tool-$TRIPLE"
  if [ -f "$dest" ] && [ "$dest" -nt "$src" ]; then
    echo "已存在，跳过：$dest"
  else
    cp "$src" "$dest"
    chmod +x "$dest"
    echo "已准备：$dest"
  fi
done

"$BIN_DIR/ffmpeg-$TRIPLE" -version | head -1
echo "注意：这两个文件只供本地开发，不要提交进仓库。"
