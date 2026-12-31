# ADR-0001：纯 Rust 核心 + 单一 C ABI (`staticlib`) + 薄 C++ N-API / JNI

- **状态**：已采纳（2026-12-31）
- **决策者**：用户 & Gemini Helium (XHigh)

## 背景

项目需要同时支持 HarmonyOS（ArkTS/ArkUI）与 Android（Kotlin/Jetpack Compose），并要求遵循 `rc == stable` 尽可能使用最新依赖。

调研结果（2026-12-31 实测）：
- `ohos-rs/ohos-rs`（`napi-ohos 1.2.0`，2026-05-12 发布，最新提交 `bd359d5` 于 2026-08-14）仍在活跃维护，并非废弃。
- `ohos-rs/uniffi-bindgen-arkts` 最新仅 `0.0.1-beta.2`（2026-07-06），且基线钉在 `uniffi 0.31.x`，落后于上游 `uniffi 0.33.0`。
- 本机已安装完整的 OpenHarmony API `26.0.1` `command-line-tools`（含 `clang 15.0.4`、`cmake 3.28.2`、`ninja 1.13.2`、`ohos.toolchain.cmake`、`libace_napi.z.so`、`libhilog_ndk.z.so`）。
- AI Agent 的跨语言边界很窄，本质是命令/事件总线而非数百个同步对象方法。

## 决策

1. **核心零 FFI**：所有通用 Agent 逻辑放在纯 Rust crate 中，不依赖 `napi-ohos`、`jni` 或 `uniffi`。
2. **单一 C ABI (`crates/agent-ffi`)**：编译为 `staticlib`（`libagent_ffi.a`），使用 `cbindgen` 自动生成 `agent_ffi.h`。初期仅暴露 5 个导出函数：`agent_create`、`agent_destroy`、`agent_dispatch`、`agent_query`、`agent_bytes_free`。
3. **HarmonyOS 侧**：手写极薄 C++ N-API 桥（`napi_bridge.cpp`），由 OHOS `CMake` + `ohos.toolchain.cmake` 静态链入 `libagent_ffi.a`，产出单一 `.so`（`libmobileagent_napi.so`）。使用 `OHOS_STL=c++_static`（避免运行时缺 `libc++_shared.so`），并通过 linker version script 仅导出 `napi_register_module*`。
4. **Android 侧**：后续直接复用同一份 `agent_ffi.h` 与 `libagent_ffi.a`，配极薄 C++ JNI 桥（`jni_bridge.cpp`）。
5. **载荷格式**：V1 使用 UTF-8 JSON；大二进制（截图、文件）通过沙箱路径 artifact 传递，禁止内联进 JSON。后续如需要强类型校验，从 `agent-proto` 派生 JSON Schema / `.d.ts`。

## 安全与生命周期约束

- `extern "C"` 入口全部包裹 `std::panic::catch_unwind`，禁止 panic 跨边界。
- 不在 `napi_register_module` 阶段初始化 Tokio runtime 或 SQLite（零加载副作用，实例通过显式 `createEngine` 创建）。
- 回调 `AgentEventCb(user_data, ptr, len)` 中的 `ptr` 仅同步期间有效；C++ 侧必须拷贝到堆内存再通过 `napi_call_threadsafe_function(..., napi_tsfn_nonblocking)` 投递到 ArkTS 主线程。
- 销毁顺序固定为：先 `agent_destroy(engine)`（等待后台线程退出）→ 再 `napi_release_threadsafe_function(tsfn, napi_tsfn_abort)`；注册 `napi_add_env_cleanup_hook` 防泄漏。

## 放弃的备选方案

- **`ohos-rs` (`napi-ohos`)**：虽然可用且维护活跃，但用户偏好直接基于官方 C/C++ N-API 保持零第三方绑定依赖，且双端共用同一份 C ABI 更简洁。
- **`uniffi-bindgen-arkts`**：处于 `0.0.1-beta.2` 且锁死 `uniffi 0.31.x`，与 `rc == stable` 原则冲突。
- **Rust `cdylib` + C++ 动态加载**：多一个 `.so`，易引入 `SONAME`/`RPATH`/`dlopen` 顺序与重复 runtime 问题。
