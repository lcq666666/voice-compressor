# 语音压缩助手 v0.1.0

把语音录音压到目标大小以下的小工具，Windows exe，只给自己用。
拖文件进来，填一个目标大小（默认 30 MB），点开始就行。
原文件永远不动，全程离线，不上传任何文件。

## v0.1 能做什么（已确认的 11 条）

1. 名字：语音压缩助手，v0.1.0
2. 界面：中文，拖文件进来，支持批量
3. 输入：MP3、M4A、AAC、WAV、FLAC、Opus、OGG
4. 输出：MP3、M4A、Opus，默认跟输入格式走，可手动改
5. 目标大小：默认 30 MB，可改 5–100 MB，实际按约 28 MB 算留余量；
   已小于目标的直接跳过并提示
6. 压法：自动检测双声道单声道，转单声道，采样率保持 44.1 kHz，按目标算码率
7. 输出位置：原文件同目录，名字加 `_压缩`，不覆盖原文件
8. 进度结果：逐个压，有进度条，可取消，压完显示原大小、新大小、省了多少、时长
9. 离线：全程离线，ffmpeg 跟着安装包走
10. 打包：NSIS 安装包和便携 exe 两种都出，未签名，Windows 首次打开会有安全提示，先不管
11. 验收：用下面三个真实录音做测试，都要压到 30 MB 以下，时长不变，能正常播放

## 怎么压的

核心是 ffmpeg。先用 ffprobe 读时长、码率、声道，再测左右声道是不是一样，
转单声道，采样率保持 44.1 kHz，最后按目标大小算码率：

> 码率 = 目标字节数 × 8 ÷ 时长（秒）

用户填 30 MB 时，实际按 30 MB 的 93%（27.9 MB）算，留出容器本身的开销，
免得刚好卡在 30 MB 上。

三个真实录音的验证结果：2026-11-26 人工压过一次，2026-12-10 用
`scripts/verify-samples.py` 按工具里同一套规则又验了一遍，三段全过：

| 文件 | 原来 | 压完 | 做法 |
| --- | --- | --- | --- |
| 11月26日.mp3 | 45.4 MB，192 kbps，双声道，31:31 | 单声道 MP3 约 112 kbps，26.5 MB | 左右声道一样，转单声道 |
| 11月26日 (1).aac | 52.1 MB，约 188 kbps，双声道，文件头 36:53 | 单声道 AAC 约 104 kbps，28.3 MB，存为 .m4a | 左右声道一样，转单声道；按解码真实时长 35:38 算码率；裸 .aac 没有时长信息，改存 .m4a |
| 新录音.m4a | 62.7 MB，225 kbps，单声道，38:41 | 单声道 AAC 约 96 kbps，28.5 MB | 本来就是单声道，直接降码率 |

注意第二段：`.aac` 裸格式的文件头时长是按码率估的，比实际解码时长大 3% 以上
（文件头写 36:53，实际解码只有 35:38），所以验收拿的是解码出来的真实时长，
不能拿文件头那个数。这一点写进了代码（`src-tauri/src/lib.rs` 的
`resolve_original_duration`）和单测。

严格意义上的无损压不到 30 MB 以下，因为原文件本身已经是有损的 MP3 / AAC，
硬转成 FLAC 只会更大。所以这里的“尽量不损音质”是：单声道内容转单声道不丢信息，
再用够用的码率压，采样率不变。

## 稳定性做法（硬要求）

- **原文件永远不动**：先写临时文件，压完验三样（时长差在 0.1 秒和原时长 2%
  里较大的那个以内、大小在目标以下、能完整解码），都过了才改名成正式文件。
  任何一步失败都删临时文件，保留原文件，界面显示该条失败的原因。
- **批量逐个压**：一个失败不影响其他，不闪退；点取消后当前这条停下来，
  临时文件删掉。
- **只用成熟版本**：Tauri 2 稳定版、ffmpeg 稳定版，版本号用 lockfile 锁死。
- **输出文件已存在不覆盖**：直接报错，提示先删掉或换个文件夹。
- 测试覆盖：中文文件名、带空格和括号的文件名、损坏文件、1 小时以上长录音、
  中途取消、磁盘快满，见 `docs/TEST_PLAN.md`。

## 技术栈

- Tauri 2.x（Rust 后端）+ Vue 3 + Vite + TypeScript + Tailwind CSS（前端）
- ffmpeg / ffprobe：打包时作为 sidecar 跟着走，不依赖系统 PATH
- 前端只负责界面，所有压制逻辑都在 Rust 侧（`src-tauri/src/`）

## 前置要求（Windows）

- Windows 10 / 11，64 位
- Rust 稳定版（MSVC 工具链，装 Rust 时默认就是）
- Node.js 20 以上
- Visual Studio Build Tools 2022，勾上 C++ 生成工具那一项
- WebView2：Win10 / Win11 一般自带，没装的话安装包会帮你下

## 本地开发

```powershell
# 1. 装依赖
npm install

# 2. 准备 ffmpeg sidecar（打包前必须跑一次，二进制不进仓库）
.\scripts\prepare-sidecar.ps1

# 3. 开发模式（热更新）
npm run tauri dev

# 4. 打包（在 Windows 上）
npm run tauri build
```

打包产物在 `src-tauri/target/release/bundle/` 下面：
NSIS 安装包（`nsis/*-setup.exe`）、MSI（`msi/*.msi`），
便携 exe 在 `src-tauri/target/release/voice-compressor.exe`。

Linux 上只能做检查，不能打包 Windows exe：

```bash
npm ci
npm run build          # 前端构建
cargo test --manifest-path src-tauri/Cargo.toml   # Rust 单测
cargo check --manifest-path src-tauri/Cargo.toml  # Rust 检查
python3 scripts/verify-samples.py  # 用三段真实录音验压缩效果（只读原文件）
```

## 构建的实话

**Windows 的 exe 必须在 Windows 上打，Linux 打不出来。**
这个仓库里没有任何“在 Linux 上打出的 Windows exe”，以后也不会有。
两条正式的打包路：

1. 在自己的 Windows 电脑上跑 `npm run tauri build`；
2. 打 `v*` 标签推到 GitHub，`.github/workflows/build-windows.yml`
   会在 `windows-latest` 上打好，把 NSIS 安装包、MSI 和便携 exe
   当构建产物传上来。

## ffmpeg sidecar 怎么准备

打包时 ffmpeg / ffprobe 跟着安装包走，做法在 `scripts/prepare-sidecar.ps1`
里写死了：从 [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)
下精简版（release-essentials），解压后把 `bin\ffmpeg.exe` 和
`bin\ffprobe.exe` 拷到 `src-tauri\binaries\`，改名成 Tauri 要的格式：

```
ffmpeg-x86_64-pc-windows-msvc.exe
ffprobe-x86_64-pc-windows-msvc.exe
```

`tauri.conf.json` 的 `bundle.externalBin` 里声明过这两个名字，
程序里所有调 ffmpeg 的地方只走 sidecar（`app.shell().sidecar("ffmpeg")`），
不依赖系统 PATH。开发机上还没放 sidecar 时，会回落到系统 ffmpeg，
并在界面和日志里写明用的是系统 ffmpeg。

二进制文件不要提交进仓库（`.gitignore` 已排除），每次打包前跑一次脚本就行。

## 项目结构

```
voice-compressor/
├── package.json                  # 前端依赖和脚本
├── vite.config.ts                # Vite 配置（开发端口 1420）
├── index.html                    # 入口页面
├── src/
│   ├── main.ts                   # Vue 入口
│   ├── App.vue                   # 界面：拖放区、文件列表、设置、进度、结果
│   ├── styles.css                # Tailwind 样式
│   └── lib/
│       ├── types.ts              # 前后端共用的类型
│       └── api.ts                # 调用 Rust 命令的封装
├── src-tauri/
│   ├── Cargo.toml                # Rust 依赖（Tauri 2、shell/dialog/opener 插件）
│   ├── tauri.conf.json           # 应用名、窗口、打包、externalBin
│   ├── capabilities/default.json # 权限：窗口、选文件、打开文件夹、跑 sidecar
│   ├── build.rs                  # Tauri 构建入口
│   ├── icons/                    # 应用图标
│   ├── binaries/                 # ffmpeg/ffprobe sidecar（不进仓库，见 .gitkeep）
│   └── src/
│       ├── main.rs               # 入口，只调 lib::run
│       ├── lib.rs                # Tauri 命令：读信息、压制、取消、打开文件夹
│       ├── audio.rs              # 纯逻辑：码率、文件名、跳过、单声道判定、时长验收 + 单测
│       ├── ffmpeg.rs             # 调 ffmpeg/ffprobe 的唯一入口（sidecar 优先）
│       └── verify.rs             # 验收三项
├── scripts/
│   ├── prepare-sidecar.ps1       # Windows：下载 ffmpeg 精简版并改名
│   ├── prepare-sidecar.sh        # Linux 开发机：用系统 ffmpeg 做 sidecar 调试
│   └── verify-samples.py         # 用三段真实录音验压缩效果（只读，不进仓库）
├── docs/
│   └── TEST_PLAN.md              # 测试计划
└── .github/workflows/
    ├── build-windows.yml         # 打 v* 标签时在 Windows 上打包
    └── check-linux.yml           # Linux 上跑前端构建、Rust 单测和检查
```

## 测试

先看 `docs/TEST_PLAN.md`。最关键的两条：

- `cargo test`：码率、文件名、跳过判断、单声道判定、时长验收的单测。
- `python3 scripts/verify-samples.py`：用三段真实录音按同一套规则压一遍，
  验收大小、时长、解码。测试文件在 `~/workspace/drive-audio-20261126/`，
  只在本地测，不提交进仓库。

## 已知限制

- 没签名：Windows 首次打开安装包或 exe 会有安全提示，先不管。
- `.aac` 裸格式的文件头时长不可信，程序里已按解码真实时长处理。
- Opus 输出内部固定 48 kHz，采样率会从 44.1 kHz 重采样到 48 kHz。
- 磁盘空间不足时 ffmpeg 会失败，程序会报错并删临时文件，但不会提前预检剩余空间。
