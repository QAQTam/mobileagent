# AGENTS.md — MobileAgent 项目宪法

> 本文件是仓库最高工程约束。任何人类或 AI Agent 在修改代码前必须遵守以下不变量；架构决策理由见 [`docs/adr/`](docs/adr/)。

## 1. 项目定位

以 **Rust** 为通用 AI Agent 核心，上层由 **ArkTS / ArkUI（HarmonyOS）** 与 **Kotlin / Jetpack Compose（Android）** 实现的原生移动端 **Mobile-Use AI Agent**。

- **交付顺序**：先打通 Rust 核心 + HarmonyOS 原生端（复用本地 API 26 `command-line-tools` 与 `hmos-*` 技能），再接 Android 原生端（共用同一套 C ABI）。详见 [ADR-0002](docs/adr/0002-delivery-sequence-harmonyos-first.md)。
- **平台分工**：Rust 承担尽可能多的通用 Agent 逻辑（Agent Loop、Anthropic Messages 客户端、SSE 流、Prompt Cache、多会话调度、SQLite Append-Only 存储、沙箱 FS 工具、图片缩放/摘要、无障碍树归一化与短标签映射、HITL 门控）；ArkTS / Kotlin 仅做薄壳（UI、生命周期/前台保活、安全凭证存储 HUKS/Keystore、原生设备能力桥 `DeviceDriver`）。

## 2. 不可违背的架构不变量

1. **单一窄 C ABI，不引入重型跨语言绑定框架**（[ADR-0001](docs/adr/0001-rust-core-and-c-abi-ffi.md)）
   - Rust 核心（`agent-core`）零 FFI、零平台依赖。
   - `crates/agent-ffi` 编译为 **`staticlib`**（`libagent_ffi.a`），由 `cbindgen` 生成 `agent_ffi.h`。
   - HarmonyOS 使用标准 C++ N-API（`libace_napi.z.so` + `ohos.toolchain.cmake`）静态链入 `libagent_ffi.a`，产出单一 `.so`；Android 复用同一份 `agent_ffi.h` 走薄 C++ JNI。**不使用 `ohos-rs` 或 `uniffi-bindgen-arkts`**。
   - 跨语言载荷为 UTF-8 JSON 命令/事件（大二进制如截图一律外置为沙箱文件 artifact，严禁塞进 JSON 或消息行）。
   - **禁止**在 `napi_register_module` 阶段做重初始化（无全局单例副作用）；**禁止** Rust panic 穿过 `extern "C"`（全部 `catch_unwind`）；**必须**先 `agent_destroy` 再 `napi_release_threadsafe_function`；Rust 回调 `ptr` 仅同步期间有效，C++ 侧必须拷贝后再投递 `tsfn`。
   - 最终 OHOS `.so` 仅允许导出 `napi_register_module*`，且 `NEEDED` 仅允许依赖系统库（`libace_napi.z.so`、`libhilog_ndk.z.so`、`libc.so`、`libm.so`、`libdl.so` 等）。

2. **原生多会话与移动端沙箱安全**（[ADR-0003](docs/adr/0003-multi-session-and-mobile-sandbox.md)）
   - V1 即支持多会话并发、取消、独立持久化与独立沙箱目录 `<app_data>/workspaces/<session_id>/`。
   - Rust 沙箱 FS 工具必须做路径规范化并拒绝 `..`、绝对路径逃逸、符号链接越界，以及超大文件/超时操作。

3. **Mobile-Use 双层执行策略**（[ADR-0004](docs/adr/0004-mobile-use-agent-and-platform-drivers.md)）
   - 统一抽象 `DeviceDriver`：覆盖截屏、节点树抓取、语义点击/输入、坐标手势、全局按键与高阶无线调试通道。
   - 演进方向：早期截屏 + 坐标兜底，逐步转为**无障碍语义标签（`@e1`, `@e2`, ...）为主**、视觉兜底。
   - Android 与 HarmonyOS 均保留**无线调试**（ADB/Shizuku、HDC/`uitest`/`uinput`/`screencap`）作为高阶能力；HarmonyOS 首发按自用/开发调试设备设计，不假设普通三方应用默认拥有跨应用无障碍/全局注入 ACL 权限。

4. **上下文严格 Append-Only + 仅适配 Anthropic Messages**（[ADR-0005](docs/adr/0005-append-only-context-and-anthropic-messages.md)）
   - 会话历史存 SQLite WAL 不可变追加表 `session_events`；**禁止中途修改、删除历史事件或重排 `tools`/`system` 前缀**（最大化 Prompt Caching 命中率）。
   - 唯一例外是显式 `CompactionEpoch` 边界事件（旧事件仍不可变保留）。
   - LLM 协议**仅适配 Anthropic Messages 兼容端点格式**，不适配 `/v1/chat/completions` 或 `/v1/responses`。完整保留 `thinking` / `redacted_thinking` / `signature`、`tool_use` / `tool_result` 与 `cache_control` / `usage` 统计。

5. **依赖策略：`rc == stable`**（[ADR-0006](docs/adr/0006-dependency-policy-and-llm-workflow.md)）
   - 仓库内依赖尽量使用最新可用版本，**RC 版本视同稳定版**（仅在存在明确编译/运行兼容性故障时退回并记录原因）。
   - 优先纯 Rust TLS（`rustls`）以避开移动端 OpenSSL 交叉编译痛点。

## 3. 仓库结构

```text
├── AGENTS.md                 # 项目宪法（本文件）
├── docs/
│   └── adr/                  # 架构决策记录（ADR-0001 起）
├── Cargo.toml                # Rust workspace
├── scripts/                  # OHOS / Android 交叉编译与校验脚本
├── crates/
│   ├── agent-proto/          # 命令/事件/工具/DeviceDriver 契约类型（零 IO）
│   ├── agent-ffi/            # staticlib + extern "C" + cbindgen -> include/agent_ffi.h
│   ├── agent-store/          # (M1) SQLite WAL append-only 事件流 + artifact 存储
│   ├── agent-llm-anthropic/  # (M1) Anthropic Messages 客户端 + SSE + Prompt Cache
│   ├── agent-tools/          # (M1) 沙箱 FS、图片缩放、无障碍树归一化/标签映射
│   ├── agent-core/           # (M1) 多会话调度、Agent Loop、HITL、Compaction 预留
│   └── agent-cli/            # (M1) 桌面调试壳 + Fake DeviceDriver 回放
├── apps/
│   ├── harmonyos/            # ArkTS/ArkUI 壳 + native C++ N-API 桥（优先推进）
│   └── android/              # Kotlin/Compose 壳 + C++ JNI 桥（后续接入）
└── fixtures/                 # 契约 JSON / Anthropic SSE / 无障碍树回放样本
```

## 4. 本地工具链与常用校验命令

本机默认 SDK 位置（未加入 `PATH`）：
- HarmonyOS `command-line-tools`：`C:\Users\QAQTam\Downloads\command-line-tools`（OpenHarmony API `26.0.1` Release，含 `native\llvm\bin\clang.exe`、`native\build-tools\cmake\bin\cmake.exe`、`native\build\cmake\ohos.toolchain.cmake`、`toolchains\hdc.exe`、`bin\hvigorw.bat`、`bin\ohpm.bat`）
- Android SDK：`C:\Android\Sdk`（NDK `30.0.16248370`，platforms `35`/`36`/`37.2`）

常用命令（详见 `scripts/`）：
```powershell
# Rust 宿主机检查与单测
cargo test --workspace

# 交叉编译 Rust staticlib + C++ N-API 产出 libmobileagent_napi.so 并检查导出符号与 NEEDED
pwsh -File scripts/build-ohos-ffi.ps1
```

## 5. AI-LLM 友好协作与 Git 提交规范

- **每次完成改动后必须自行提交**，提交信息**必须注明模型名称**（例如：`feat(ffi): ... [Model: Gemini Helium (XHigh)]`）。若当前运行环境未告知模型元信息，先向用户询问再提交。
- 涉及架构或跨端协议变更时，同步更新 `docs/adr/`（新增 ADR，不静默覆盖旧 ADR）与 `fixtures/` golden 样本。
- 改动保持最小、可验证；提交前必须运行相关测试/构建并确认结果。
- 如需查阅鸿蒙官方 API 或排查 ArkTS/ArkUI/N-API 细节，优先调用已安装的 `hmos-*` 技能。
