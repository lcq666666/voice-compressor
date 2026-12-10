<template>
  <div class="min-h-full p-5">
    <div class="mx-auto max-w-4xl">
      <!-- 标题 -->
      <header class="mb-4">
        <h1 class="text-2xl font-bold">语音压缩助手</h1>
        <p class="mt-1 text-sm text-gray-500">
          把语音录音压到目标大小以下。原文件永远不动，压坏了也不会丢。
          全程离线，不上传任何文件。
        </p>
      </header>

      <!-- 设置区 -->
      <section class="mb-4 rounded-xl bg-white p-4 shadow-sm">
        <div class="flex flex-wrap items-end gap-4">
          <label class="flex flex-col gap-1">
            <span class="text-sm text-gray-600">目标大小（MB）</span>
            <input
              v-model.number="targetMb"
              type="number"
              min="5"
              max="100"
              step="1"
              class="w-28 rounded-lg border border-gray-300 px-3 py-2"
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-sm text-gray-600">输出格式</span>
            <select
              v-model="outputFormat"
              class="rounded-lg border border-gray-300 px-3 py-2"
            >
              <option value="auto">跟输入格式走</option>
              <option value="mp3">MP3</option>
              <option value="m4a">M4A</option>
              <option value="opus">Opus</option>
            </select>
          </label>
          <label class="flex items-center gap-2 pb-2">
            <input v-model="rememberSettings" type="checkbox" class="h-4 w-4" />
            <span class="text-sm text-gray-600">记住这次的设置</span>
          </label>
          <div class="ml-auto flex gap-2">
            <button
              class="rounded-lg bg-gray-100 px-4 py-2 text-sm hover:bg-gray-200"
              :disabled="running"
              @click="pickFiles"
            >
              选择文件
            </button>
            <button
              class="rounded-lg bg-blue-600 px-4 py-2 text-sm text-white hover:bg-blue-700 disabled:opacity-40"
              :disabled="running || readyFiles.length === 0"
              @click="startCompress"
            >
              开始压缩
            </button>
            <button
              v-if="running"
              class="rounded-lg bg-red-600 px-4 py-2 text-sm text-white hover:bg-red-700"
              @click="cancel"
            >
              取消
            </button>
          </div>
        </div>
        <p class="mt-2 text-xs text-gray-400">
          实际按目标大小的约 93%
          来算码率，留出容器本身占的空间，免得刚好卡在 30 MB 上。
          已小于目标的文件会自动跳过。输出在原文件旁边，名字后面加 _压缩。
        </p>
      </section>

      <!-- 拖放区 -->
      <section
        class="mb-4 rounded-xl border-2 border-dashed p-8 text-center transition-colors"
        :class="dragging ? 'border-blue-500 bg-blue-50' : 'border-gray-300 bg-white'"
        @dragover.prevent="dragging = true"
        @dragleave.prevent="dragging = false"
        @drop.prevent="onDrop"
      >
        <p class="text-base">把录音文件拖到这里</p>
        <p class="mt-1 text-sm text-gray-500">
          支持 MP3、M4A、AAC、WAV、FLAC、Opus、OGG，可多选、可批量
        </p>
      </section>

      <!-- 全局提示 -->
      <p v-if="globalNote" class="mb-4 rounded-lg bg-amber-50 px-4 py-2 text-sm text-amber-800">
        {{ globalNote }}
      </p>

      <!-- 文件列表 -->
      <section v-if="files.length > 0" class="rounded-xl bg-white shadow-sm">
        <div class="flex items-center justify-between border-b px-4 py-3">
          <h2 class="font-semibold">文件列表（{{ files.length }} 个）</h2>
          <button
            class="text-sm text-gray-500 hover:text-gray-800"
            :disabled="running"
            @click="clearFinished"
          >
            清除已完成
          </button>
        </div>
        <ul>
          <li
            v-for="f in files"
            :key="f.id"
            class="border-b px-4 py-3 last:border-b-0"
          >
            <div class="flex items-start justify-between gap-3">
              <div class="min-w-0">
                <p class="truncate font-medium" :title="f.info?.path ?? ''">
                  {{ f.info?.name ?? "正在读取…" }}
                </p>
                <p class="mt-0.5 text-xs text-gray-500">
                  <span v-if="f.info">
                    {{ formatDuration(f.info.durationSecs) }} ·
                    {{ formatBytes(f.info.sizeBytes) }} ·
                    {{ Math.round(f.info.bitRateBps / 1000) }} kbps ·
                    {{ f.info.channels === 1 ? "单声道" : "双声道" }}
                    <span v-if="f.info.isMono && f.info.channels === 2">
                      （左右声道一样，会转单声道）
                    </span>
                    <span v-if="f.estimatedBytes">
                      · 预计压到 {{ formatBytes(f.estimatedBytes) }}
                    </span>
                  </span>
                  <span v-else>正在读取文件信息…</span>
                </p>
                <p v-if="f.note" class="mt-1 text-xs" :class="f.status === 'failed' ? 'text-red-600' : 'text-gray-500'">
                  {{ f.note }}
                </p>
                <p v-if="f.result" class="mt-1 text-xs text-green-700">
                  压完 {{ formatBytes(f.result.outputBytes) }}，省了
                  {{ formatBytes((f.info?.sizeBytes ?? 0) - f.result.outputBytes) }}，
                  时长 {{ formatDuration(f.result.outputDurationSecs) }}，
                  {{ f.result.verified ? "已验收通过" : "验收未通过：" + f.result.verifyNote }}
                  <button
                    class="ml-2 text-blue-600 underline"
                    @click="openFolder(f.result.outputPath)"
                  >
                    打开所在文件夹
                  </button>
                </p>
              </div>
              <span
                class="shrink-0 rounded-full px-2.5 py-1 text-xs"
                :class="statusClass(f.status)"
              >
                {{ statusText(f.status) }}
              </span>
            </div>
            <div
              v-if="f.status === 'compressing'"
              class="mt-2 h-2 overflow-hidden rounded-full bg-gray-100"
            >
              <div
                class="h-full bg-blue-600 transition-all"
                :style="{ width: f.progress + '%' }"
              ></div>
            </div>
            <p v-if="f.status === 'compressing'" class="mt-1 text-xs text-gray-500">
              正在压…{{ Math.round(f.progress) }}%
            </p>
          </li>
        </ul>
      </section>

      <footer class="mt-4 text-center text-xs text-gray-400">
        v0.1.0 · 压之前先写临时文件，验完才改名，原文件不会被覆盖
      </footer>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  cancelCompress,
  compressFile,
  getAudioInfo,
  openOutputFolder,
} from "./lib/api";
import type {
  CompressProgress,
  FileItem,
  FileStatus,
  OutputFormat,
} from "./lib/types";

// ---------- 设置：默认值就是 v0.1 定下来的，打开就能用 ----------
const targetMb = ref(30);
const outputFormat = ref<OutputFormat>("auto");
const rememberSettings = ref(true);
const SETTINGS_KEY = "voice-compressor-settings-v1";

// ---------- 状态 ----------
const files = ref<FileItem[]>([]);
const running = ref(false);
const dragging = ref(false);
const globalNote = ref("");
let cancelRequested = false;
let unlistenProgress: (() => void) | null = null;
let unlistenDrop: (() => void) | null = null;

const readyFiles = computed(() =>
  files.value.filter((f) => f.status === "ready"),
);

function formatBytes(n: number): string {
  if (n < 1000) return `${n} B`;
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)} KB`;
  return `${(n / 1_000_000).toFixed(1)} MB`;
}

function formatDuration(secs: number): string {
  const total = Math.max(0, Math.round(secs));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m} 分 ${s.toString().padStart(2, "0")} 秒`;
}

function statusText(s: FileStatus): string {
  return {
    waiting: "等待",
    probing: "读取中",
    ready: "就绪",
    skipped: "已跳过",
    compressing: "压缩中",
    done: "已完成",
    failed: "失败",
    cancelled: "已取消",
  }[s];
}

function statusClass(s: FileStatus): string {
  return {
    waiting: "bg-gray-100 text-gray-600",
    probing: "bg-gray-100 text-gray-600",
    ready: "bg-blue-50 text-blue-700",
    skipped: "bg-gray-100 text-gray-500",
    compressing: "bg-blue-600 text-white",
    done: "bg-green-100 text-green-700",
    failed: "bg-red-100 text-red-700",
    cancelled: "bg-amber-100 text-amber-700",
  }[s];
}

function newId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

/** 目标大小的 93% 是真正用来算码率的数，留出容器开销。 */
function effectiveTargetBytes(): number {
  return Math.floor(targetMb.value * 1_000_000 * 0.93);
}

function clampTarget(): void {
  if (!Number.isFinite(targetMb.value) || targetMb.value < 5) targetMb.value = 5;
  if (targetMb.value > 100) targetMb.value = 100;
  targetMb.value = Math.round(targetMb.value);
}

async function addPaths(paths: string[]): Promise<void> {
  globalNote.value = "";
  for (const path of paths) {
    // 同一个文件不重复加
    if (files.value.some((f) => f.info?.path === path)) continue;
    const item: FileItem = {
      id: newId(),
      info: null,
      status: "probing",
      progress: 0,
      note: "",
      result: null,
      estimatedBytes: null,
    };
    files.value.push(item);
    try {
      const info = await getAudioInfo(path);
      item.info = info;
      // 已小于目标：直接跳过并写明原因，不压也不报错
      if (info.sizeBytes <= targetMb.value * 1_000_000) {
        item.status = "skipped";
        item.note = `已经只有 ${formatBytes(info.sizeBytes)}，小于目标 ${targetMb.value} MB，不用压。`;
      } else {
        item.status = "ready";
        // 预估：码率 = 有效目标字节数 × 8 ÷ 时长，输出大小约等于有效目标
        item.estimatedBytes = effectiveTargetBytes();
        if (info.channels === 2 && info.isMono) {
          item.note = "检测到左右声道内容一样，压的时候会转单声道，音质基本不掉。";
        }
      }
    } catch (e) {
      item.status = "failed";
      item.note = `读不到这个文件：${e instanceof Error ? e.message : String(e)}。原文件没动。`;
    }
  }
}

async function pickFiles(): Promise<void> {
  try {
    const selected = await open({
      multiple: true,
      filters: [
        {
          name: "音频文件",
          extensions: ["mp3", "m4a", "aac", "wav", "flac", "opus", "ogg"],
        },
      ],
    });
    if (selected) {
      await addPaths(Array.isArray(selected) ? selected : [selected]);
    }
  } catch (e) {
    globalNote.value = `选文件失败：${e instanceof Error ? e.message : String(e)}`;
  }
}

function onDrop(e: DragEvent): void {
  dragging.value = false;
  const dropped = e.dataTransfer?.files;
  if (!dropped || dropped.length === 0) return;
  // 浏览器环境的 File 没有完整路径，Tauri 里走窗口拖放事件补路径；
  // 这里只处理能拿到路径的情况，拿不到就提示用“选择文件”。
  const paths: string[] = [];
  for (const f of Array.from(dropped)) {
    const p = (f as unknown as { path?: string }).path;
    if (p) paths.push(p);
  }
  if (paths.length === 0) {
    globalNote.value = "这次拖放没拿到文件路径，请用上面的“选择文件”按钮。";
    return;
  }
  void addPaths(paths);
}

async function startCompress(): Promise<void> {
  clampTarget();
  saveSettings();
  running.value = true;
  cancelRequested = false;
  globalNote.value = "";
  try {
    for (const item of files.value) {
      if (item.status !== "ready" || !item.info) continue;
      if (cancelRequested) {
        item.status = "cancelled";
        item.note = "你点了取消，这条没压，原文件没动。";
        continue;
      }
      item.status = "compressing";
      item.progress = 0;
      try {
        const result = await compressFile({
          inputPath: item.info.path,
          targetMb: targetMb.value,
          outputFormat: outputFormat.value,
          outputDir: "",
        });
        item.result = result;
        item.progress = 100;
        item.status = result.verified ? "done" : "failed";
        item.note = result.verified
          ? ""
          : `验收没通过：${result.verifyNote}。原文件没动。`;
      } catch (e) {
        item.status = "failed";
        item.note = `压失败了：${e instanceof Error ? e.message : String(e)}。原文件没动。`;
      }
    }
    const done = files.value.filter((f) => f.status === "done").length;
    const failed = files.value.filter((f) => f.status === "failed").length;
    globalNote.value = `这轮完了：成功 ${done} 个，失败 ${failed} 个。失败的只是没压出来，原文件都在。`;
  } finally {
    running.value = false;
  }
}

async function cancel(): Promise<void> {
  cancelRequested = true;
  try {
    await cancelCompress();
  } catch {
    // 取消本身失败也不影响，正在压的那条会在验收入口被拦下
  }
  globalNote.value = "正在取消，当前这一条压完手头这步就停。";
}

function clearFinished(): void {
  files.value = files.value.filter(
    (f) => f.status !== "done" && f.status !== "skipped" && f.status !== "cancelled",
  );
}

async function openFolder(outputPath: string): Promise<void> {
  try {
    await openOutputFolder(outputPath);
  } catch (e) {
    globalNote.value = `打不开文件夹：${e instanceof Error ? e.message : String(e)}`;
  }
}

function saveSettings(): void {
  if (!rememberSettings.value) return;
  try {
    localStorage.setItem(
      SETTINGS_KEY,
      JSON.stringify({ targetMb: targetMb.value, outputFormat: outputFormat.value }),
    );
  } catch {
    // 记不住设置不是大问题，静默跳过，下次用默认值
  }
}

function loadSettings(): void {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (!raw) return;
    const saved = JSON.parse(raw) as { targetMb?: number; outputFormat?: OutputFormat };
    if (typeof saved.targetMb === "number") targetMb.value = saved.targetMb;
    if (saved.outputFormat) outputFormat.value = saved.outputFormat;
    clampTarget();
  } catch {
    // 设置坏了就用默认值
  }
}

watch([targetMb, outputFormat], () => {
  // 目标改了，重新算一次每条的跳过和预估
  clampTarget();
  saveSettings();
  for (const f of files.value) {
    if (!f.info || f.status === "compressing") continue;
    if (f.info.sizeBytes <= targetMb.value * 1_000_000) {
      if (f.status === "ready") {
        f.status = "skipped";
        f.note = `已经只有 ${formatBytes(f.info.sizeBytes)}，小于目标 ${targetMb.value} MB，不用压。`;
      }
    } else if (f.status === "skipped") {
      f.status = "ready";
      f.note = "";
    }
    if (f.status === "ready") f.estimatedBytes = effectiveTargetBytes();
  }
});

onMounted(async () => {
  loadSettings();
  // 进度事件：Rust 侧压的时候实时发过来
  unlistenProgress = await listen<CompressProgress>(
    "compress-progress",
    (event) => {
      const item = files.value.find((f) => f.info?.path === event.payload.inputPath);
      if (item && item.status === "compressing") {
        item.progress = event.payload.percent;
      }
    },
  );
  // Tauri 窗口级拖放：能拿到完整路径，比浏览器拖放更可靠
  try {
    const webview = getCurrentWebview();
    unlistenDrop = await webview.onDragDropEvent((event) => {
      if (event.payload.type === "drop") {
        void addPaths(event.payload.paths);
      }
    });
  } catch {
    // 不在 Tauri 里跑时（比如纯浏览器预览）没有窗口拖放，走 HTML 拖放
  }
});

onUnmounted(() => {
  unlistenProgress?.();
  unlistenDrop?.();
});
</script>
