//! 调 ffmpeg / ffprobe 的唯一入口。
//!
//! 规矩只有一条：**所有调用都先走 sidecar**，也就是打包时跟着安装包走的
//! `binaries/ffmpeg-x86_64-pc-windows-msvc.exe` /
//! `binaries/ffprobe-x86_64-pc-windows-msvc.exe`（`tauri.conf.json` 的
//! `bundle.externalBin` 里声明过，Tauri 会按目标系统后缀去找）。
//! 只有在开发机上还没放 sidecar 时，才回落到系统 PATH 里的 ffmpeg，
//! 并且每次回落都会在返回值里写明 `ffmpegSource: "system"`，界面和日志
//! 都能看到，免得开发时测着没问题、发出去却找不到。
//!
//! sidecar 的调用方式按 Tauri 2 的文档：Rust 侧用
//! `app.shell().sidecar("ffmpeg")`，需要 shell 插件和
//! `capabilities/default.json` 里的 `shell:allow-execute`（带 sidecar）。
//! 压制的进度通过 `CommandEvent::Stderr` 里的 `time=HH:MM:SS.xx` 解析。

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tauri_plugin_shell::process::CommandEvent;
use tauri_plugin_shell::ShellExt;

/// 这次用的 ffmpeg 是哪里来的。界面会原样显示，出了问题先看这个。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSource {
    /// 打包时跟着走的 sidecar
    Sidecar,
    /// 开发机上回落到的系统 ffmpeg（PATH 里找的）
    System,
}

impl ToolSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ToolSource::Sidecar => "sidecar",
            ToolSource::System => "system",
        }
    }
}

/// ffprobe 的 JSON 输出里我们要的字段（只取用到的，其余忽略）。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FfprobeJson {
    pub format: Option<FfprobeFormat>,
    pub streams: Option<Vec<FfprobeStream>>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct FfprobeFormat {
    pub duration: Option<String>,
    pub size: Option<String>,
    pub bit_rate: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct FfprobeStream {
    pub codec_name: Option<String>,
    pub sample_rate: Option<String>,
    pub channels: Option<u32>,
    pub bit_rate: Option<String>,
}

/// 对 ffprobe 输出做一次转换：时长、大小、码率都解析成数字。
/// `.aac` 裸格式注意：这里的 duration 是按码率估的，可能比实际解码
/// 时长大 3% 左右（2026-11-26 的 11月26日 (1).aac 就是这样），
/// 只能拿来显示和算码率，不能拿来做严格的时长验收。
pub struct ProbedAudio {
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub bit_rate_bps: u64,
    pub sample_rate: u32,
    pub channels: u32,
    pub codec_name: String,
}

pub fn parse_ffprobe_json(value: &FfprobeJson) -> Result<ProbedAudio, String> {
    let format = value
        .format
        .as_ref()
        .ok_or_else(|| "ffprobe 输出里没有 format".to_string())?;
    let duration_secs: f64 = format
        .duration
        .as_deref()
        .unwrap_or("0")
        .parse()
        .map_err(|_| "ffprobe 给的时长读不懂".to_string())?;
    if duration_secs <= 0.0 {
        return Err("ffprobe 给的时长是 0 或负数".to_string());
    }
    let size_bytes: u64 = format
        .size
        .as_deref()
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    let format_bit_rate: u64 = format
        .bit_rate
        .as_deref()
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    let stream = value
        .streams
        .as_ref()
        .and_then(|s| s.first())
        .ok_or_else(|| "ffprobe 输出里没有音频流".to_string())?;
    let sample_rate: u32 = stream
        .sample_rate
        .as_deref()
        .unwrap_or("44100")
        .parse()
        .unwrap_or(44100);
    let channels = stream.channels.unwrap_or(2);
    let stream_bit_rate: u64 = stream
        .bit_rate
        .as_deref()
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    Ok(ProbedAudio {
        duration_secs,
        size_bytes,
        bit_rate_bps: if stream_bit_rate > 0 {
            stream_bit_rate
        } else {
            format_bit_rate
        },
        sample_rate,
        channels,
        codec_name: stream.codec_name.clone().unwrap_or_default(),
    })
}

/// 用 sidecar 的 ffprobe 读一次，失败就回落到系统 ffprobe。
/// 返回值里同时带上来源，调用方原样记下来。
pub async fn ffprobe_json(
    app: &AppHandle,
    path: &Path,
) -> Result<(FfprobeJson, ToolSource), String> {
    let args: Vec<String> = vec![
        "-v".to_string(),
        "quiet".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path.to_string_lossy().to_string(),
    ];
    match run_sidecar_output(app, "ffprobe", &args).await {
        Ok(stdout) => {
            let value: FfprobeJson =
                serde_json::from_slice(&stdout).map_err(|e| format!("ffprobe 输出解析失败：{}", e))?;
            Ok((value, ToolSource::Sidecar))
        }
        Err(sidecar_err) => {
            eprintln!(
                "[voice-compressor] sidecar ffprobe 不可用（{}），回落到系统 ffprobe",
                sidecar_err
            );
            let out = run_system_output("ffprobe", &args).await?;
            let value: FfprobeJson =
                serde_json::from_slice(&out).map_err(|e| format!("ffprobe 输出解析失败：{}", e))?;
            Ok((value, ToolSource::System))
        }
    }
}

/// 测左右声道差值：`pan=mono|c0=c0-c1` 后看 volumedetect 的 mean_volume。
/// 返回 Some(分贝数)；输入本身就是单声道时返回 Some(f64::NEG_INFINITY)
/// 的等价表示——这里直接返回 None，由调用方按“本来就是单声道”处理。
/// 测不出来返回 Err，调用方按“不是单声道内容”处理，宁可不转。
pub async fn detect_mono_db(
    app: &AppHandle,
    path: &Path,
) -> Result<(Option<f64>, ToolSource), String> {
    let args: Vec<String> = vec![
        "-v".to_string(),
        "info".to_string(),
        "-i".to_string(),
        path.to_string_lossy().to_string(),
        "-af".to_string(),
        "pan=mono|c0=c0-c1,volumedetect".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let stderr = match run_sidecar_output_stderr(app, "ffmpeg", &args).await {
        Ok(s) => (s, ToolSource::Sidecar),
        Err(sidecar_err) => {
            eprintln!(
                "[voice-compressor] sidecar ffmpeg 不可用（{}），回落到系统 ffmpeg",
                sidecar_err
            );
            (run_system_output_stderr("ffmpeg", &args).await?, ToolSource::System)
        }
    };
    Ok((parse_mean_volume(&stderr.0), stderr.1))
}

/// 从 ffmpeg volumedetect 的输出里找 `mean_volume: -91.0 dB`。
/// 找不到返回 None。`-inf`（完全静音的差值）解析成负无穷，调用方
/// 按“差值极小”处理。
pub fn parse_mean_volume(stderr: &str) -> Option<f64> {
    for line in stderr.lines() {
        if let Some(idx) = line.find("mean_volume:") {
            let rest = line[idx + "mean_volume:".len()..].trim();
            let num = rest.split_whitespace().next()?;
            if num == "-inf" {
                return Some(f64::NEG_INFINITY);
            }
            if let Ok(v) = num.parse::<f64>() {
                return Some(v);
            }
        }
    }
    None
}

/// 从 ffmpeg 进度行里解析 `time=HH:MM:SS.xx`，返回秒数。
pub fn parse_ffmpeg_time(line: &str) -> Option<f64> {
    let idx = line.find("time=")?;
    let rest = &line[idx + 5..];
    let token = rest.split_whitespace().next()?;
    let mut parts = token.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// 完整解码一次，只为验证：返回解码出来的真实时长（秒）。
/// 解码失败返回 Err。`.aac` 裸格式的真实时长只能这么拿到，
/// 文件头那个数不可信。
pub async fn decode_duration(
    app: &AppHandle,
    path: &Path,
) -> Result<(f64, ToolSource), String> {
    let args: Vec<String> = vec![
        "-v".to_string(),
        "info".to_string(),
        "-i".to_string(),
        path.to_string_lossy().to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];
    let stderr = match run_sidecar_output_stderr(app, "ffmpeg", &args).await {
        Ok(s) => (s, ToolSource::Sidecar),
        Err(sidecar_err) => {
            eprintln!(
                "[voice-compressor] sidecar ffmpeg 不可用（{}），回落到系统 ffmpeg",
                sidecar_err
            );
            (run_system_output_stderr("ffmpeg", &args).await?, ToolSource::System)
        }
    };
    // 取最后一行 time=，那就是解码到的最末尾
    let mut last: Option<f64> = None;
    for line in stderr.0.lines() {
        if let Some(t) = parse_ffmpeg_time(line) {
            last = Some(t);
        }
    }
    match last {
        Some(t) => Ok((t, stderr.1)),
        None => Err("解码输出里没有进度，无法确认时长".to_string()),
    }
}

// ---------- 底层执行：sidecar 优先，系统 PATH 回落 ----------

/// 一次性跑 sidecar 并拿 stdout。非零退出码当成错误，stderr 原样带回。
async fn run_sidecar_output(
    app: &AppHandle,
    name: &str,
    args: &[String],
) -> Result<Vec<u8>, String> {
    let mut cmd = app
        .shell()
        .sidecar(name)
        .map_err(|e| format!("sidecar {} 找不到：{}", name, e))?;
    for a in args {
        cmd = cmd.arg(a);
    }
    let output = cmd.output().await.map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "{} 退出码非零：{}",
            name,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

/// 一次性跑 sidecar 并拿 stderr（volumedetect、解码进度都在 stderr）。
async fn run_sidecar_output_stderr(
    app: &AppHandle,
    name: &str,
    args: &[String],
) -> Result<String, String> {
    let mut cmd = app
        .shell()
        .sidecar(name)
        .map_err(|e| format!("sidecar {} 找不到：{}", name, e))?;
    for a in args {
        cmd = cmd.arg(a);
    }
    let output = cmd.output().await.map_err(|e| e.to_string())?;
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(stderr)
    } else {
        Err(format!("{} 退出码非零：{}", name, stderr))
    }
}

/// 回落：直接跑系统 PATH 里的同名程序（开发机用）。
async fn run_system_output(name: &str, args: &[String]) -> Result<Vec<u8>, String> {
    let name = name.to_string();
    let args = args.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new(&name)
            .args(&args)
            .output()
            .map_err(|e| format!("系统 {} 找不到或跑不起来：{}", name, e))?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(format!(
                "系统 {} 退出码非零：{}",
                name,
                String::from_utf8_lossy(&out.stderr)
            ))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 回落：直接跑系统 PATH 里的同名程序，拿 stderr。
async fn run_system_output_stderr(name: &str, args: &[String]) -> Result<String, String> {
    let name = name.to_string();
    let args = args.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new(&name)
            .args(&args)
            .output()
            .map_err(|e| format!("系统 {} 找不到或跑不起来：{}", name, e))?;
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if out.status.success() {
            Ok(stderr)
        } else {
            Err(format!("系统 {} 退出码非零：{}", name, stderr))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 压制：流式跑 ffmpeg，解析 stderr 里的 time= 实时发进度。
/// 取消时杀掉子进程并返回取消错误。
/// 成功返回实际用的工具来源；失败返回中文原因。
#[allow(clippy::too_many_arguments)]
pub async fn compress_streaming(
    app: &AppHandle,
    input: &Path,
    output_tmp: &Path,
    codec_args: &[String],
    duration_secs: f64,
    cancel: Arc<AtomicBool>,
) -> Result<ToolSource, String> {
    // 先试 sidecar，找不到再回落到系统 ffmpeg
    match try_sidecar_compress(app, input, output_tmp, codec_args, duration_secs, cancel.clone())
        .await
    {
        Ok(source) => Ok(source),
        Err(SidecarCompressError::NotAvailable(msg)) => {
            eprintln!(
                "[voice-compressor] sidecar ffmpeg 不可用（{}），回落到系统 ffmpeg",
                msg
            );
            try_system_compress(app, input, output_tmp, codec_args, duration_secs, cancel).await
        }
        Err(SidecarCompressError::Failed(msg)) => Err(msg),
    }
}

enum SidecarCompressError {
    /// sidecar 根本不存在（开发机还没放二进制），可以回落
    NotAvailable(String),
    /// sidecar 存在但压制本身失败，不回落，直接报错
    Failed(String),
}

async fn try_sidecar_compress(
    app: &AppHandle,
    input: &Path,
    output_tmp: &Path,
    codec_args: &[String],
    duration_secs: f64,
    cancel: Arc<AtomicBool>,
) -> Result<ToolSource, SidecarCompressError> {
    let mut cmd = match app.shell().sidecar("ffmpeg") {
        Ok(c) => c,
        Err(e) => return Err(SidecarCompressError::NotAvailable(e.to_string())),
    };
    let mut args: Vec<String> = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
    ];
    args.extend(codec_args.iter().cloned());
    args.push(output_tmp.to_string_lossy().to_string());
    for a in &args {
        cmd = cmd.arg(a);
    }
    let (mut rx, child) = cmd
        .spawn()
        .map_err(|e| SidecarCompressError::NotAvailable(e.to_string()))?;
    let mut last_percent = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            return Err(SidecarCompressError::Failed("用户取消了压缩".to_string()));
        }
        match rx.recv().await {
            Some(CommandEvent::Stderr(line)) => {
                let text = String::from_utf8_lossy(&line).to_string();
                if let Some(t) = parse_ffmpeg_time(&text) {
                    if duration_secs > 0.0 {
                        let pct = ((t / duration_secs) * 100.0).clamp(0.0, 100.0) as u64;
                        if pct != last_percent {
                            last_percent = pct;
                            emit_progress(app, input, pct, t, duration_secs);
                        }
                    }
                }
            }
            Some(CommandEvent::Terminated(payload)) => {
                if payload.code == Some(0) {
                    emit_progress(app, input, 100, duration_secs, duration_secs);
                    return Ok(ToolSource::Sidecar);
                }
                let code = payload.code.map(|c| c.to_string()).unwrap_or_default();
                return Err(SidecarCompressError::Failed(format!(
                    "ffmpeg 压制失败，退出码 {}",
                    code
                )));
            }
            Some(_) => {}
            None => {
                return Err(SidecarCompressError::Failed(
                    "ffmpeg 进程意外结束，没有给退出码".to_string(),
                ));
            }
        }
    }
}

async fn try_system_compress(
    app: &AppHandle,
    input: &Path,
    output_tmp: &Path,
    codec_args: &[String],
    duration_secs: f64,
    cancel: Arc<AtomicBool>,
) -> Result<ToolSource, String> {
    // 系统回落用标准库跑子进程，在阻塞线程里读 stderr，避免卡住异步运行时
    let app = app.clone();
    let input = input.to_path_buf();
    let output_tmp = output_tmp.to_path_buf();
    let codec_args = codec_args.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd_args: Vec<String> = vec![
            "-y".to_string(),
            "-i".to_string(),
            input.to_string_lossy().to_string(),
        ];
        cmd_args.extend(codec_args.iter().cloned());
        cmd_args.push(output_tmp.to_string_lossy().to_string());
        let mut child = std::process::Command::new("ffmpeg")
            .args(&cmd_args)
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| format!("系统 ffmpeg 找不到或跑不起来：{}", e))?;
        let stderr = child.stderr.take().ok_or("拿不到 ffmpeg 的输出")?;
        use std::io::{BufRead, BufReader};
        let reader = BufReader::new(stderr);
        let mut last_percent = 0u64;
        for line in reader.lines() {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("用户取消了压缩".to_string());
            }
            let line = match line {
                Ok(l) => l,
                Err(_) => continue,
            };
            if let Some(t) = parse_ffmpeg_time(&line) {
                if duration_secs > 0.0 {
                    let pct = ((t / duration_secs) * 100.0).clamp(0.0, 100.0) as u64;
                    if pct != last_percent {
                        last_percent = pct;
                        emit_progress(&app, &input, pct, t, duration_secs);
                    }
                }
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            emit_progress(&app, &input, 100, duration_secs, duration_secs);
            Ok(ToolSource::System)
        } else {
            Err(format!("系统 ffmpeg 压制失败，退出码 {}", status))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn emit_progress(app: &AppHandle, input: &Path, percent: u64, current: f64, total: f64) {
    let payload = serde_json::json!({
        "inputPath": input.to_string_lossy(),
        "percent": percent,
        "currentSecs": current,
        "totalSecs": total,
    });
    let _ = app.emit("compress-progress", payload);
}

/// 供单测和日志用的小工具：拼出临时输出路径（正式输出名 + .tmp）。
pub fn temp_output_path(final_path: &Path) -> PathBuf {
    let mut s = final_path.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}
