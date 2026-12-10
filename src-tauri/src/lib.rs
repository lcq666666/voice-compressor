//! 语音压缩助手：Rust 后端。
//!
//! 分工：
//! - `audio.rs`：纯逻辑（码率、文件名、跳过、单声道判定、时长验收），可单测。
//! - `ffmpeg.rs`：调 ffmpeg / ffprobe 的唯一入口（sidecar 优先）。
//! - `verify.rs`：压完验收三项。
//! - 这个文件：Tauri 命令和编排（读信息、压制、取消、打开文件夹）。
//!
//! 稳定性总原则：原文件永远不动。压的时候写临时文件，验完才改名；
//! 任何一步失败都删临时文件，保留原文件，界面只显示这一条失败的原因。

pub mod audio;
pub mod ffmpeg;
pub mod verify;

use audio::{
    clamp_target_mb, effective_target_bytes, file_extension, is_dual_mono,
    resolve_output_extension, should_skip, target_bitrate_bps,
};
use ffmpeg::{detect_mono_db, ffprobe_json, parse_ffprobe_json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

/// 跨命令共享的状态：取消标志。压制循环每次读进度时检查一次。
/// 用 Arc 包起来，这样压制任务和取消命令拿的是同一个标志。
pub struct AppState {
    pub cancel: Arc<AtomicBool>,
}

/// 音频信息，前端 `AudioInfo` 类型要和这里的字段名保持一致。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub duration_secs: f64,
    pub bit_rate_bps: u64,
    pub sample_rate: u32,
    pub channels: u32,
    pub codec_name: String,
    pub is_mono: bool,
    pub channel_diff_db: Option<f64>,
    pub probe_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressRequest {
    pub input_path: String,
    pub target_mb: i64,
    pub output_format: String,
    pub output_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressResult {
    pub input_path: String,
    pub output_path: String,
    pub output_bytes: u64,
    pub output_duration_secs: f64,
    pub used_bit_rate_bps: u64,
    pub converted_to_mono: bool,
    pub verified: bool,
    pub verify_note: String,
    pub ffmpeg_source: String,
}

/// 读音频信息：文件大小走文件系统，时长/码率/声道走 ffprobe。
/// 双声道时再测一次左右声道差值，判断是不是双声道存的单声道内容。
/// 测单声道失败时不报错，按“不是单声道内容”处理，宁可不转。
#[tauri::command]
async fn get_audio_info(app: AppHandle, path: String) -> Result<AudioInfo, String> {
    let path = PathBuf::from(&path);
    let info = read_audio_info(&app, &path).await?;
    Ok(info)
}

async fn read_audio_info(app: &AppHandle, path: &Path) -> Result<AudioInfo, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("找不到这个文件：{}", e))?;
    if !meta.is_file() {
        return Err("选的不是文件".to_string());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let (json, source) = ffprobe_json(app, path).await?;
    let probed = parse_ffprobe_json(&json)?;
    // 文件大小以文件系统为准，比 ffprobe 的 size 字段可靠
    let size_bytes = meta.len();

    // 单声道判定：本身就是单声道，直接算；双声道才去测差值
    let (is_mono, channel_diff_db) = if probed.channels <= 1 {
        (true, None)
    } else {
        match detect_mono_db(app, path).await {
            Ok((db, _)) => (is_dual_mono(db), db),
            Err(e) => {
                eprintln!("[voice-compressor] 单声道检测失败，按双声道处理：{}", e);
                (false, None)
            }
        }
    };

    Ok(AudioInfo {
        path: path.to_string_lossy().to_string(),
        name,
        size_bytes,
        duration_secs: probed.duration_secs,
        bit_rate_bps: probed.bit_rate_bps,
        sample_rate: probed.sample_rate,
        channels: probed.channels,
        codec_name: probed.codec_name,
        is_mono,
        channel_diff_db,
        probe_source: source.as_str().to_string(),
    })
}

/// 压一个文件。完整流程：
/// 1. 读信息；已小于目标直接返回错误（前端已过滤，这里再拦一道）。
/// 2. `.aac` 输入先解一次拿真实时长（文件头时长不可信），其他格式用
///    ffprobe 的时长。
/// 3. 按目标算码率；输出写临时文件；流式跑 ffmpeg 上报进度。
/// 4. 验收三项都过才改名成正式文件；任何一步失败删临时文件，报中文原因。
#[tauri::command]
async fn compress_file(
    app: AppHandle,
    state: State<'_, AppState>,
    req: CompressRequest,
) -> Result<CompressResult, String> {
    state.cancel.store(false, Ordering::SeqCst);
    let input = PathBuf::from(&req.input_path);
    let target_mb = clamp_target_mb(req.target_mb);
    let user_target_bytes = target_mb * audio::MB_BYTES;

    let info = read_audio_info(&app, &input).await?;
    if should_skip(info.size_bytes, target_mb) {
        return Err(format!(
            "已经只有 {:.1} MB，小于目标 {} MB，不用压",
            info.size_bytes as f64 / 1_000_000.0,
            target_mb
        ));
    }
    if info.duration_secs <= 0.0 {
        return Err("读不到这个文件的时长".to_string());
    }

    // 原时长：.aac 先解一次拿真实时长，其他格式用 ffprobe 的时长
    let original_duration = resolve_original_duration(&app, &input, &info).await?;

    // 转单声道：本身单声道就不用转；双声道但内容一样就转
    let to_mono = info.is_mono;
    let effective = effective_target_bytes(target_mb);
    let bitrate = target_bitrate_bps(effective, original_duration);
    if bitrate == 0 {
        return Err("时长无效，算不出码率".to_string());
    }

    // 输出路径：默认和输入同目录，名字加 _压缩；不覆盖已存在的文件
    let out_dir = if req.output_dir.trim().is_empty() {
        input
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(&req.output_dir)
    };
    let ext_in = file_extension(&info.name);
    let ext_out = resolve_output_extension(&ext_in, &req.output_format);
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "录音".to_string());
    let final_name = format!("{}_压缩.{}", stem, ext_out);
    let final_path = out_dir.join(&final_name);
    if final_path.exists() {
        return Err(format!(
            "输出文件已存在：{}，先删掉或换个文件夹，别覆盖",
            final_name
        ));
    }
    let tmp_path = ffmpeg::temp_output_path(&final_path);

    // 拼 ffmpeg 参数。-map 0:a 只取音频，-vn 丢掉封面和视频轨。
    let bitrate_k = bitrate / 1000;
    let mut codec_args: Vec<String> = vec![
        "-vn".to_string(),
        "-map".to_string(),
        "0:a".to_string(),
        "-ac".to_string(),
        if to_mono { "1".to_string() } else { "2".to_string() },
    ];
    match ext_out {
        "mp3" => {
            codec_args.extend([
                "-ar".to_string(),
                "44100".to_string(),
                "-c:a".to_string(),
                "libmp3lame".to_string(),
                "-b:a".to_string(),
                format!("{}k", bitrate_k),
            ]);
        }
        "m4a" => {
            codec_args.extend([
                "-ar".to_string(),
                "44100".to_string(),
                "-c:a".to_string(),
                "aac".to_string(),
                "-b:a".to_string(),
                format!("{}k", bitrate_k),
            ]);
        }
        _ => {
            // opus：内部固定 48 kHz，写 48000 免得 ffmpeg 警告
            codec_args.extend([
                "-ar".to_string(),
                "48000".to_string(),
                "-c:a".to_string(),
                "libopus".to_string(),
                "-b:a".to_string(),
                format!("{}k", bitrate_k),
            ]);
        }
    }

    let cancel = state.cancel.clone();
    let source = match ffmpeg::compress_streaming(
        &app,
        &input,
        &tmp_path,
        &codec_args,
        original_duration,
        cancel,
    )
    .await
    {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            if e.contains("取消") {
                return Err(e);
            }
            return Err(format!("压制失败：{}。原文件没动。", e));
        }
    };

    // 验收：三项都过才改名
    match verify::verify_compressed(&app, &tmp_path, original_duration, user_target_bytes).await {
        Ok(note) => {
            let out_meta = std::fs::metadata(&tmp_path)
                .map_err(|e| format!("压完找不到临时文件：{}", e))?;
            let out_bytes = out_meta.len();
            let (out_json, _) = ffprobe_json(&app, &tmp_path).await?;
            let out_probed = parse_ffprobe_json(&out_json)?;
            std::fs::rename(&tmp_path, &final_path).map_err(|e| {
                let _ = std::fs::remove_file(&tmp_path);
                format!("验收通过了，但改名失败：{}。原文件没动。", e)
            })?;
            Ok(CompressResult {
                input_path: input.to_string_lossy().to_string(),
                output_path: final_path.to_string_lossy().to_string(),
                output_bytes: out_bytes,
                output_duration_secs: out_probed.duration_secs,
                used_bit_rate_bps: bitrate,
                converted_to_mono: to_mono,
                verified: true,
                verify_note: note,
                ffmpeg_source: source.as_str().to_string(),
            })
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            Err(format!("验收没通过：{}。原文件没动，临时文件已删。", e))
        }
    }
}

/// .aac 输入先解一次拿真实时长；其他格式直接用 ffprobe 的时长。
async fn resolve_original_duration(
    app: &AppHandle,
    input: &Path,
    info: &AudioInfo,
) -> Result<f64, String> {
    let ext = file_extension(&info.name);
    if ext == "aac" {
        match ffmpeg::decode_duration(app, input).await {
            Ok((secs, _)) => {
                if secs > 0.0 {
                    return Ok(secs);
                }
                Ok(info.duration_secs)
            }
            Err(e) => {
                eprintln!(
                    "[voice-compressor] .aac 真实时长解不出来（{}），退回文件头时长",
                    e
                );
                Ok(info.duration_secs)
            }
        }
    } else {
        Ok(info.duration_secs)
    }
}

/// 取消正在进行的压缩。正在压的那条会在下一次读进度时停下来，
/// 临时文件会被删掉，原文件不受影响。
#[tauri::command]
fn cancel_compress(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// 在文件管理器里打开输出文件所在的文件夹。
#[tauri::command]
async fn open_output_folder(app: AppHandle, path: String) -> Result<(), String> {
    let path = PathBuf::from(&path);
    let dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| format!("打不开文件夹：{}", e))?;
    Ok(())
}

/// 供界面调试用的验收入口：对一个已压好的文件单独跑一次验收三项。
#[tauri::command]
async fn verify_output(
    app: AppHandle,
    path: String,
    original_duration_secs: f64,
    target_mb: i64,
) -> Result<String, String> {
    let target_mb = clamp_target_mb(target_mb);
    verify::verify_compressed(
        &app,
        Path::new(&path),
        original_duration_secs,
        target_mb * audio::MB_BYTES,
    )
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            cancel: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            get_audio_info,
            compress_file,
            cancel_compress,
            open_output_folder,
            verify_output
        ])
        .run(tauri::generate_context!())
        .expect("启动语音压缩助手失败");
}
