# 准备 ffmpeg / ffprobe sidecar（Windows 打包前跑一次）
#
# 做法：
#  1. 从 gyan.dev 下 ffmpeg 精简版（release-essentials，含 ffmpeg.exe 和 ffprobe.exe）
#  2. 解压后把 bin\ffmpeg.exe、bin\ffprobe.exe 拷到 src-tauri\binaries\
#  3. 按 Tauri 的规矩改名，带上目标系统后缀：
#       ffmpeg-x86_64-pc-windows-msvc.exe
#       ffprobe-x86_64-pc-windows-msvc.exe
#  4. 跑 `ffmpeg -version` 验一下，确认能用
#
# 注意：
#  - 二进制文件不要提交进仓库（.gitignore 已排除），每次打包前跑一次就行
#  - 已存在同名文件时默认跳过下载，加 -Force 重新下
#  - gyan.dev 的下载地址如果变了，用 -FfmpegZipUrl 换一个
#
# 用法（在项目根目录，用 PowerShell）：
#   .\scripts\prepare-sidecar.ps1
#   .\scripts\prepare-sidecar.ps1 -Force

param(
    [string]$FfmpegZipUrl = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
    [switch]$Force
)

$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$binDir = Join-Path $projectRoot "src-tauri\binaries"
$ffmpegTarget = Join-Path $binDir "ffmpeg-x86_64-pc-windows-msvc.exe"
$ffprobeTarget = Join-Path $binDir "ffprobe-x86_64-pc-windows-msvc.exe"

New-Item -ItemType Directory -Force -Path $binDir | Out-Null

if ((Test-Path $ffmpegTarget) -and (Test-Path $ffprobeTarget) -and (-not $Force)) {
    Write-Host "sidecar 已存在，跳过下载："
    Write-Host "  $ffmpegTarget"
    Write-Host "  $ffprobeTarget"
    & $ffmpegTarget -version | Select-Object -First 1
    exit 0
}

$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("voice-compressor-ffmpeg-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
try {
    $zipPath = Join-Path $tmpDir "ffmpeg.zip"
    Write-Host "正在下载 ffmpeg 精简版：$FfmpegZipUrl"
    Invoke-WebRequest -Uri $FfmpegZipUrl -OutFile $zipPath
    Write-Host "正在解压…"
    Expand-Archive -Path $zipPath -DestinationPath $tmpDir -Force
    $ffmpegExe = Get-ChildItem -Path $tmpDir -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
    $ffprobeExe = Get-ChildItem -Path $tmpDir -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
    if (-not $ffmpegExe -or -not $ffprobeExe) {
        throw "解压后没找到 ffmpeg.exe 或 ffprobe.exe，下载地址可能变了，请用 -FfmpegZipUrl 换一个。"
    }
    Copy-Item $ffmpegExe.FullName $ffmpegTarget -Force
    Copy-Item $ffprobeExe.FullName $ffprobeTarget -Force
    Write-Host "已准备好："
    Write-Host "  $ffmpegTarget"
    Write-Host "  $ffprobeTarget"
    & $ffmpegTarget -version | Select-Object -First 1
    & $ffprobeTarget -version | Select-Object -First 1
    Write-Host "注意：这两个文件不要提交进仓库（.gitignore 已排除）。"
} finally {
    Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue
}
