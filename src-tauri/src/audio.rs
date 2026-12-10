//! 纯逻辑：码率计算、文件名、跳过判断、单声道判定、时长验收。
//!
//! 这个文件不依赖 Tauri，也不调 ffmpeg，所以 `cargo test` 在任何系统上
//! 都能跑。所有数字都按 2026-11-26 三次真实压缩的结果校准过：
//! - 11月26日.mp3：45.4 MB、192 kbps、双声道、31:31（1890.85 秒）
//! - 11月26日 (1).aac：52.1 MB、约 188 kbps、双声道，文件头写 36:53，
//!   实际解码只有 35:38（2138.7 秒）
//! - 新录音.m4a：62.7 MB、225 kbps、单声道、38:41（2320.67 秒）

/// 1 MB 按多少字节算：用户填的 MB 是十进制 MB，1 MB = 1_000_000 字节。
/// 界面显示也用十进制，和 Windows 资源管理器里看到的 MB 是一致的口径。
pub const MB_BYTES: u64 = 1_000_000;

/// 安全余量：用户填 30 MB，实际按 30 MB 的 93%（27.9 MB）算码率。
/// 多出来的 7% 留给容器本身的开销和编码波动，免得刚好卡在 30 MB 上。
pub const SAFETY_NUMERATOR: u64 = 93;
pub const SAFETY_DENOMINATOR: u64 = 100;

/// 目标大小允许用户填的范围（MB）。
pub const MIN_TARGET_MB: u64 = 5;
pub const MAX_TARGET_MB: u64 = 100;

/// 单声道判定阈值（dB）：左右声道差值平均音量小于等于这个值，
/// 就认为左右声道内容一样。真实录音测出来约 -90 dB，阈值取 -80 dB
/// 留了 10 dB 的余量。
pub const MONO_DIFF_DB: f64 = -80.0;

/// 码率上下限（bps）。太低听不清，太高没必要；
/// 超过上限的按上限压，反正只会更小，不会超目标。
pub const MIN_BITRATE_BPS: u64 = 32_000;
pub const MAX_BITRATE_BPS: u64 = 320_000;

/// 用户填的目标大小换算成真正用来算码率的字节数（留余量之后）。
///
/// ```
/// use voice_compressor::audio::effective_target_bytes;
/// assert_eq!(effective_target_bytes(30), 27_900_000);
/// ```
pub fn effective_target_bytes(target_mb: u64) -> u64 {
    target_mb * MB_BYTES * SAFETY_NUMERATOR / SAFETY_DENOMINATOR
}

/// 把用户填的目标大小夹到 5..=100 MB 之间。
pub fn clamp_target_mb(value: i64) -> u64 {
    if value < MIN_TARGET_MB as i64 {
        MIN_TARGET_MB
    } else if value > MAX_TARGET_MB as i64 {
        MAX_TARGET_MB
    } else {
        value as u64
    }
}

/// 按目标字节数和时长算码率：码率 = 目标字节数 × 8 ÷ 时长（秒）。
/// 时长小于等于 0 时返回 0，调用方要当成错误处理。
pub fn target_bitrate_bps(effective_bytes: u64, duration_secs: f64) -> u64 {
    if duration_secs <= 0.0 || !duration_secs.is_finite() {
        return 0;
    }
    let raw = effective_bytes as f64 * 8.0 / duration_secs;
    let clamped = raw.clamp(MIN_BITRATE_BPS as f64, MAX_BITRATE_BPS as f64);
    clamped as u64
}

/// 这个文件是不是已经小于目标，不用压。
/// 判断用的是用户填的原始目标（不是留余量之后的数）：
/// 29 MB 的文件、目标 30 MB，就不用压。
pub fn should_skip(file_bytes: u64, target_mb: u64) -> bool {
    file_bytes <= target_mb * MB_BYTES
}

/// 输出文件名：在扩展名前面加 `_压缩`。
/// - `11月26日.mp3` -> `11月26日_压缩.mp3`
/// - `11月26日 (1).aac` -> `11月26日 (1)_压缩.aac`
/// - `新录音.m4a` -> `新录音_压缩.m4a`
/// - `a.b.c.wav` -> `a.b.c_压缩.wav`（只动最后一个点）
/// - 没有扩展名的 `录音` -> `录音_压缩`
/// - 以点开头又没有其他点的 `.hidden`，整个当文件名，不当扩展名。
pub fn output_filename(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(0) => format!("{}_压缩", file_name),
        Some(idx) => {
            let (stem, ext) = file_name.split_at(idx);
            format!("{}_压缩{}", stem, ext)
        }
        None => format!("{}_压缩", file_name),
    }
}

/// 根据输入扩展名和用户选择的输出格式，决定真正的输出扩展名。
/// - 用户选了具体格式，就用那个格式。
/// - 用户选“跟输入走”（auto）：mp3 还是 mp3；aac、m4a 出 m4a
///   （裸 .aac 没有时长信息，播放器会显示错时长，2026-11-26 已验证）；
///   opus 还是 opus；其他的一律出 mp3，最通用。
pub fn resolve_output_extension(input_ext: &str, output_format: &str) -> &'static str {
    match output_format {
        "mp3" => "mp3",
        "m4a" => "m4a",
        "opus" => "opus",
        _ => match input_ext.to_lowercase().as_str() {
            "mp3" => "mp3",
            "m4a" | "aac" => "m4a",
            "opus" => "opus",
            _ => "mp3",
        },
    }
}

/// 根据左右声道差值平均音量，判断是不是双声道存的单声道内容。
/// 输入 None 表示没测出来，这时按“不是”处理，宁可不转单声道，
/// 也不要在没把握的情况下丢声道。
pub fn is_dual_mono(channel_diff_db: Option<f64>) -> bool {
    match channel_diff_db {
        Some(db) => db.is_finite() && db <= MONO_DIFF_DB,
        None => false,
    }
}

/// 时长验收：压完的时长和原时长差多少算通过。
/// 允许误差取 0.1 秒和原时长 2% 里较大的那个。
/// 2% 的由来：.aac 裸格式的文件头时长是按码率估的，和实际解码时长
/// 能差 3% 以上，所以不能拿文件头时长去卡 0.1 秒；验收时拿的是
/// 解码出来的真实时长，2% 是给编码器首尾填充留的余量。
pub fn duration_within_tolerance(original_secs: f64, output_secs: f64) -> bool {
    if !original_secs.is_finite() || !output_secs.is_finite() {
        return false;
    }
    let allowed = 0.1f64.max(original_secs.abs() * 0.02);
    (original_secs - output_secs).abs() <= allowed
}

/// 从文件扩展名取小写后缀，去掉点；没有点返回空字符串。
pub fn file_extension(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(0) => String::new(),
        Some(idx) => file_name[idx + 1..].to_lowercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- 按目标大小算码率 ----

    #[test]
    fn effective_target_30mb_is_27_9mb() {
        // 用户填 30 MB，实际按 27.9 MB 算
        assert_eq!(effective_target_bytes(30), 27_900_000);
        assert_eq!(effective_target_bytes(5), 4_650_000);
        assert_eq!(effective_target_bytes(100), 93_000_000);
    }

    #[test]
    fn bitrate_for_first_recording() {
        // 11月26日.mp3：1890.85 秒，目标 30 MB。
        // 真实压出来是 112 kbps、26.5 MB，和算出来的 118 kbps 在同一档，
        // 差的那一点是编码器按整帧取整、容器开销造成的。
        let bps = target_bitrate_bps(effective_target_bytes(30), 1890.847);
        assert!(
            (118_000..=118_100).contains(&bps),
            "算出来 {} bps，不在预期区间",
            bps
        );
    }

    #[test]
    fn bitrate_for_new_recording() {
        // 新录音.m4a：2320.67 秒，目标 30 MB。真实压出来是 96 kbps、28.5 MB。
        let bps = target_bitrate_bps(effective_target_bytes(30), 2320.672);
        assert!(
            (96_000..=96_500).contains(&bps),
            "算出来 {} bps，不在预期区间",
            bps
        );
    }

    #[test]
    fn bitrate_clamps_to_limits() {
        // 时长极短的文件算出来会超上限，压到上限 320 kbps 为止
        assert_eq!(target_bitrate_bps(27_900_000, 10.0), MAX_BITRATE_BPS);
        // 时长极长的文件算出来会低于下限，压到下限 32 kbps 为止
        assert_eq!(target_bitrate_bps(4_650_000, 100_000.0), MIN_BITRATE_BPS);
        // 时长无效返回 0，调用方必须当成错误
        assert_eq!(target_bitrate_bps(27_900_000, 0.0), 0);
        assert_eq!(target_bitrate_bps(27_900_000, -5.0), 0);
    }

    #[test]
    fn clamp_target_mb_range() {
        assert_eq!(clamp_target_mb(30), 30);
        assert_eq!(clamp_target_mb(1), 5);
        assert_eq!(clamp_target_mb(0), 5);
        assert_eq!(clamp_target_mb(-20), 5);
        assert_eq!(clamp_target_mb(500), 100);
    }

    // ---- 文件名加 _压缩后缀 ----

    #[test]
    fn output_filename_chinese() {
        assert_eq!(output_filename("11月26日.mp3"), "11月26日_压缩.mp3");
        assert_eq!(output_filename("新录音.m4a"), "新录音_压缩.m4a");
    }

    #[test]
    fn output_filename_with_space_and_brackets() {
        // 带空格和括号的文件名最容易在拼命令行时出错，重点覆盖
        assert_eq!(
            output_filename("11月26日 (1).aac"),
            "11月26日 (1)_压缩.aac"
        );
        assert_eq!(
            output_filename("会议 录音 (final) v2.mp3"),
            "会议 录音 (final) v2_压缩.mp3"
        );
    }

    #[test]
    fn output_filename_edge_cases() {
        assert_eq!(output_filename("a.b.c.wav"), "a.b.c_压缩.wav");
        assert_eq!(output_filename("录音"), "录音_压缩");
        assert_eq!(output_filename(".hidden"), ".hidden_压缩");
        assert_eq!(output_filename("a."), "a_压缩.");
    }

    #[test]
    fn file_extension_cases() {
        assert_eq!(file_extension("11月26日.MP3"), "mp3");
        assert_eq!(file_extension("a.b.c.wav"), "wav");
        assert_eq!(file_extension("录音"), "");
        assert_eq!(file_extension(".hidden"), "");
    }

    #[test]
    fn resolve_output_extension_cases() {
        assert_eq!(resolve_output_extension("mp3", "auto"), "mp3");
        // aac 输入默认出 m4a：裸 aac 没有时长信息，播放器会显示错时长
        assert_eq!(resolve_output_extension("aac", "auto"), "m4a");
        assert_eq!(resolve_output_extension("m4a", "auto"), "m4a");
        assert_eq!(resolve_output_extension("opus", "auto"), "opus");
        assert_eq!(resolve_output_extension("wav", "auto"), "mp3");
        assert_eq!(resolve_output_extension("flac", "auto"), "mp3");
        assert_eq!(resolve_output_extension("mp3", "opus"), "opus");
        assert_eq!(resolve_output_extension("m4a", "mp3"), "mp3");
    }

    // ---- 已小于目标跳过的判断 ----

    #[test]
    fn should_skip_when_already_small() {
        // 26.5 MB 的文件，目标 30 MB，不用压
        assert!(should_skip(26_500_000, 30));
        // 正好等于目标，也不用压
        assert!(should_skip(30_000_000, 30));
        // 45.4 MB 的文件，目标 30 MB，必须压
        assert!(!should_skip(45_380_386, 30));
        // 62.7 MB 的文件，目标 100 MB，不用压
        assert!(should_skip(65_775_883, 100));
    }

    // ---- 单声道判定与时长验收 ----

    #[test]
    fn dual_mono_threshold() {
        // 真实录音测出来约 -90 dB，判定为单声道内容
        assert!(is_dual_mono(Some(-91.0)));
        assert!(is_dual_mono(Some(-90.3)));
        assert!(is_dual_mono(Some(-80.0)));
        // 差值 -30 dB 说明左右确实不一样，不能转单声道
        assert!(!is_dual_mono(Some(-30.7)));
        // 没测出来时按“不是”处理，宁可不转
        assert!(!is_dual_mono(None));
    }

    #[test]
    fn duration_tolerance() {
        // 同一个文件，压前后时长几乎不变
        assert!(duration_within_tolerance(1890.847, 1890.847));
        assert!(duration_within_tolerance(1890.847, 1890.900));
        // 2% 以内算通过（编码器首尾填充）
        assert!(duration_within_tolerance(2320.672, 2320.624));
        assert!(duration_within_tolerance(1000.0, 1019.0));
        // .aac 文件头时长 2213 秒、实际解码 2138 秒，差 74 秒，远超 2%，
        // 所以验收绝不能拿文件头时长去卡，必须拿解码出来的真实时长
        assert!(!duration_within_tolerance(2213.447, 2138.697));
        // 时长无效直接不通过
        assert!(!duration_within_tolerance(f64::NAN, 100.0));
    }
}
