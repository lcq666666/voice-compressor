//! 验收：压完必须过的三项检查，缺一不可。
//!
//! 1. 大小：在用户填的目标以下（不是留余量之后那个数，是用户填的数本身）。
//! 2. 时长：解码出来的真实时长，和原文件的真实时长差在容差内
//!    （0.1 秒和原时长 2% 里较大的那个，见 audio.rs）。
//! 3. 能完整解码：整个文件从头解到尾，ffmpeg 不报错。
//!
//! 注意：这里的“原时长”必须是解码出来的真实时长，不能拿文件头那个数。
//! `.aac` 裸格式的文件头时长是按码率估的，能比真实时长大 3% 以上，
//! 拿它验收会把明明压好的文件判成失败。lib.rs 里会在压之前，
//! 对 .aac 输入先解一次拿到真实时长。

use crate::audio::duration_within_tolerance;
use crate::ffmpeg::{decode_duration, ffprobe_json, parse_ffprobe_json};
use std::path::Path;
use tauri::AppHandle;

/// 压完验一遍。通过返回验收说明（中文），不通过返回失败原因（中文）。
/// 任何一步失败，调用方都要删掉临时文件，保留原文件。
pub async fn verify_compressed(
    app: &AppHandle,
    output_path: &Path,
    original_duration_secs: f64,
    user_target_bytes: u64,
) -> Result<String, String> {
    let meta = std::fs::metadata(output_path)
        .map_err(|e| format!("压完找不到输出文件：{}", e))?;
    let size = meta.len();
    if size == 0 {
        return Err("压完输出文件是空的".to_string());
    }
    if size > user_target_bytes {
        return Err(format!(
            "压完还是 {} MB，超过目标 {} MB",
            size as f64 / 1_000_000.0,
            user_target_bytes as f64 / 1_000_000.0
        ));
    }

    // ffprobe 读输出文件：时长必须大于 0
    let (json, _) = ffprobe_json(app, output_path).await?;
    let probed = parse_ffprobe_json(&json)?;
    if probed.duration_secs <= 0.0 {
        return Err("压完输出文件的时长读不到".to_string());
    }

    // 完整解码一次：既验“能解码”，也拿到真实时长
    let (decoded_secs, _) = decode_duration(app, output_path).await?;
    if !duration_within_tolerance(original_duration_secs, decoded_secs) {
        return Err(format!(
            "时长对不上：原来 {} 秒，压完 {} 秒",
            original_duration_secs, decoded_secs
        ));
    }

    Ok(format!(
        "验收通过：{} MB，时长 {} 秒，能完整解码",
        size as f64 / 1_000_000.0,
        decoded_secs
    ))
}
