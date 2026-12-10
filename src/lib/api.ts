// 前端调用 Rust 命令的薄封装。所有真正干活的逻辑都在 Rust 侧，
// 这里只做调用和参数整理，方便界面调用和以后单测替换。
import { invoke } from "@tauri-apps/api/core";
import type {
  AudioInfo,
  CompressRequest,
  CompressResult,
} from "./types";

/** 读音频信息（ffprobe）。失败时返回错误信息字符串，调用方显示出来。 */
export async function getAudioInfo(path: string): Promise<AudioInfo> {
  return invoke<AudioInfo>("get_audio_info", { path });
}

/** 压一个文件。进度通过 compress-progress 事件上报，不走返回值。 */
export async function compressFile(
  req: CompressRequest,
): Promise<CompressResult> {
  return invoke<CompressResult>("compress_file", { req });
}

/** 取消正在进行的压缩。 */
export async function cancelCompress(): Promise<void> {
  return invoke("cancel_compress");
}

/** 用系统默认程序打开输出文件夹（在文件管理器里显示出来）。 */
export async function openOutputFolder(path: string): Promise<void> {
  return invoke("open_output_folder", { path });
}
