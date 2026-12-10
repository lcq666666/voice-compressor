// 前后端共用的类型。Rust 侧用 serde 序列化成同样的字段名（camelCase），
// 这里的类型要和 src-tauri/src/lib.rs 里的 struct 保持一致。

/** 一条音频文件的信息，由 ffprobe 读出。 */
export interface AudioInfo {
  /** 完整路径 */
  path: string;
  /** 文件名（含扩展名） */
  name: string;
  /** 原始大小（字节） */
  sizeBytes: number;
  /** 时长（秒）。注意：.aac 裸格式的文件头时长是按码率估的，可能偏大，见 README。 */
  durationSecs: number;
  /** 平均码率（bps），ffprobe 给的估算值 */
  bitRateBps: number;
  /** 采样率（Hz），如 44100 */
  sampleRate: number;
  /** 声道数：1 单声道，2 双声道 */
  channels: number;
  /** 编码名，如 mp3、aac */
  codecName: string;
  /** 是否是单声道来源（channels == 1，或双声道但左右完全一样） */
  isMono: boolean;
  /** 左右声道差值平均音量（dB），双声道时才有；小于等于 -80 即视为单声道内容 */
  channelDiffDb: number | null;
  /** 这次信息是从 sidecar 的 ffprobe 读的，还是回落到系统 ffprobe 读的 */
  probeSource: string;
}

/** 输出格式。auto 表示跟输入格式走。 */
export type OutputFormat = "auto" | "mp3" | "m4a" | "opus";

/** 压缩请求。 */
export interface CompressRequest {
  /** 输入文件完整路径 */
  inputPath: string;
  /** 目标大小（MB，用户填的数，如 30） */
  targetMb: number;
  /** 输出格式 */
  outputFormat: OutputFormat;
  /** 输出目录；空字符串表示和输入文件同目录 */
  outputDir: string;
}

/** 压缩结果。 */
export interface CompressResult {
  inputPath: string;
  outputPath: string;
  /** 输出大小（字节） */
  outputBytes: number;
  /** 输出时长（秒，ffprobe 读出） */
  outputDurationSecs: number;
  /** 实际使用的码率（bps） */
  usedBitRateBps: number;
  /** 是否转了单声道 */
  convertedToMono: boolean;
  /** 验收三项是否都通过 */
  verified: boolean;
  /** 验收说明 */
  verifyNote: string;
  /** 是否来自 sidecar 的 ffmpeg，还是回落到系统 ffmpeg */
  ffmpegSource: string;
}

/** 进度事件（Rust 侧通过 app.emit 发出）。 */
export interface CompressProgress {
  /** 正在压的文件路径 */
  inputPath: string;
  /** 0 到 100 */
  percent: number;
  /** 已压到的时间点（秒） */
  currentSecs: number;
  /** 总时长（秒） */
  totalSecs: number;
}

/** 列表里一条文件的状态。 */
export type FileStatus =
  | "waiting" // 等待开始
  | "probing" // 正在读音频信息
  | "ready" // 已就绪，等压
  | "skipped" // 已小于目标，跳过
  | "compressing" // 正在压
  | "done" // 压完且验收通过
  | "failed" // 失败，原文件不受影响
  | "cancelled"; // 用户取消

export interface FileItem {
  id: string;
  info: AudioInfo | null;
  status: FileStatus;
  progress: number;
  /** 跳过或失败的原因（中文） */
  note: string;
  result: CompressResult | null;
  /** 预估的输出大小（字节），按目标算出，供界面显示 */
  estimatedBytes: number | null;
}
