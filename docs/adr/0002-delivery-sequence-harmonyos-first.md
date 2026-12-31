# ADR-0002：交付顺序——Rust 核心与 HarmonyOS 优先，Android 随后复用

- **状态**：已采纳（2026-12-31）
- **决策者**：用户 & Gemini Helium (XHigh)

## 背景

- 本机同时具备 HarmonyOS API `26.0.1` `command-line-tools` 与 Android SDK/NDK `30.0.16248370`。
- 当前环境已安装大量 `hmos-*` 专业技能，可降低 HarmonyOS 原生开发（ArkTS/ArkUI/MVVM/深浅色/沉浸式/N-API 副作用检查/测试）的踩坑率；Android 生态更为成熟，后续复用同一份 `agent_ffi.h` 迁移成本很低。

## 决策

按以下里程碑推进：
1. **M0（当前）**：项目宪法（`AGENTS.md`）、ADR 体系、Rust workspace + `agent-proto` + `agent-ffi` 骨架、验证 `libagent_ffi.a` → `libmobileagent_napi.so` 在 Windows 上交叉编译与符号检查通过。
2. **M1**：纯 Rust 核心闭环（`agent-store`、`agent-llm-anthropic`、`agent-tools`、`agent-core`、`agent-cli`），用 Fake `DeviceDriver` 和 Anthropic SSE fixture 快速验证多会话、Append-Only、Prompt Caching、沙箱 FS 与 HITL。
3. **M2**：HarmonyOS 原生 MVP（ArkTS/ArkUI 多会话界面、HUKS 安全存储 API Key、接入 `libmobileagent_napi.so`、优先打通无线调试驱动 `hdc` / `uitest` / `uinput` / `screencap` 与无障碍节点桥）。
4. **M3**：Android 原生 MVP（Kotlin/Jetpack Compose 壳 + C++ JNI 复用 `agent_ffi.h` + `AccessibilityService` + Wireless ADB/Shizuku）。
5. **M4**：双端无障碍标签主路径收敛、显式 `CompactionEpoch`、端到端评测回放集。

## 影响

- M0 阶段先不锁死 HarmonyOS `compatibleSdkVersion`，待 M2 初始化 Hvigor 工程时结合 `hmos-*` 技能与目标设备版本确认（默认基线建议 API 12+，编译 SDK 使用本地 API 26，高版本 API 做 `canIUse` 门控）。
- Android 目标最低版本默认定为 API 30+（支持 `AccessibilityService.takeScreenshot()` 免录屏弹窗），可在 M3 前由用户调整。
