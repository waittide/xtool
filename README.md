# XTool

Web 与桌面客户端统一的 AI 工具箱：集成并发 LLM 文本/字幕翻译工作台与本地/云端 AI 语音转字幕工作台。

## 架构概览

参考 `xmedia` 的双端统一网关架构：**单一 Rust Axum 后端 + 内嵌 Vue 3 SPA 前端 + Tauri v2 桌面壳**：

```text
xtool/
├── crates/
│   ├── xtool-core/          # 配置持久化、多协议 LLM 客户端、字幕解析/四模式导出(SRT/VTT/ASS/TXT)、工作区、SSE、安全策略
│   ├── xtool-translate/     # 翻译工作台（重构自 translate，支持 TXT/目录 + SRT/VTT/ASS 字幕翻译）
│   ├── xtool-subtitle/      # 字幕与语音转写（媒体流、云端 ASR、本地模型清单与下载、编辑与翻译联动）
│   ├── xtool-asr-engine/    # 纯 Rust 本地离线 ONNX ASR 多引擎（SenseVoice / Parakeet / Canary / Moonshine / OmniASR + Silero VAD，零 cmake）
│   ├── xtool-diarize/       # 纯 Rust 说话人分离（Sortformer / Pyannote + 纯 Rust realfft Kaldi fbank，零 cmake）
│   ├── xtool-server/        # 统一 Axum 网关库 + rust-embed 内嵌前端（供 CLI 与桌面端共用）
│   └── xtool/               # 命令行入口（`xtool serve` 启动网关服务）
├── apps/
│   └── xtool-app/           # Tauri v2 桌面客户端（127.0.0.1:0 本地网关 + 升级自动清 WebView 缓存 + 原生文件选择器）
└── web/                     # Vue 3 + TypeScript + Vite + Tailwind CSS v4 + shadcn-vue (Reka UI) + Pinia + vue-i18n
```

### 核心特性

1. **翻译工作台（`xtool-translate`）**
   - 支持 Anthropic Messages、OpenAI Responses、OpenAI Chat Completions 三种 LLM 协议。
   - 支持 TXT / 文件夹以及 SRT / VTT / ASS 字幕文件并发翻译（滑动窗口调度、指数退避重试、暂停/恢复、人工校对）。
2. **字幕与语音转写（`xtool-subtitle`）**
   - 支持 **云端 ASR**（OpenAI `/v1/audio/transcriptions` 兼容接口，长视频自动分段）与 **本地离线 ASR + 说话人分离**（`--features local-asr`）。
   - 内置 HTTP `206 Range` 音视频同步播放校对、说话人标签管理、一键发送至翻译工作台并同步译文回字幕。
   - **字幕导出**：支持 **SRT / VTT / ASS / TXT** 4 种格式 × 4 种内容模式：
     - `source_only`（仅原文）
     - `target_only`（仅译文）
     - `source_then_target`（先原文一行、后译文一行）
     - `target_then_source`（先译文一行、后原文一行）
3. **客户端启动缓存失效保障**
   - HTML 入口强制 `Cache-Control: no-store, no-cache, must-revalidate` + `Pragma: no-cache` + `Expires: 0` + 构建指纹 `X-XTool-Build`。
   - 桌面端启动时比对 `<app_data_dir>/.last_build_id`，版本变化时自动调用 `clear_all_browsing_data()` 清理陈旧 WebView 缓存，并附带 `?v=<build_id>&boot=<nonce>`。
   - 主题、语言、默认 Provider、导出格式与模式等所有用户偏好持久化于后端 `config.toml`，避免随机本地端口切换导致 `localStorage` 丢失。

---

## 构建与运行

### 1. 构建前端资源

```bash
pnpm --dir web install
pnpm --dir web run build
```

### 2. 运行 Web 网关服务（`xtool serve`）

```bash
# 默认监听 127.0.0.1:8092（数据目录 ./data，已开启纯 Rust 本地 ONNX ASR + OCR）
cargo run -p xtool -- serve

# 指定监听地址
cargo run -p xtool -- serve --bind 127.0.0.1:8092

# 监听非回环地址前，需在 ./data/config.toml 中配置 [server] password = "your-secret"
cargo run -p xtool -- serve --bind 0.0.0.0:8092

# 精简 Web 模式（关闭本地 ONNX 推理，仅保留云端 ASR + 翻译）
cargo build --release -p xtool --no-default-features

# 平台硬件加速预设: --features mac-aarch | mac-x86_64 | windows | linux | cuda
cargo build --release -p xtool --features mac-aarch
```

> 可选的服务端扩展配置（如 `password`、`ffmpeg_bin`、`web_dir`、`cors_allow_origins`）均在 `./data/config.toml` 的 `[server]` 段中配置。

### 3. 构建 / 运行桌面客户端（`apps/xtool-app`）

```bash
# 直接运行桌面客户端
cargo run --manifest-path apps/xtool-app/Cargo.toml

# 无头网关模式（用于自动化 E2E 验证）
cargo run --manifest-path apps/xtool-app/Cargo.toml -- --headless-gateway 127.0.0.1:8092

# 打包安装包（需安装 cargo-tauri）
cd apps/xtool-app && cargo tauri build
```

### 4. 开发验证

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo clippy --manifest-path apps/xtool-app/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path apps/xtool-app/Cargo.toml
pnpm --dir web run build
```
