# ADR-0006：依赖策略 (`rc == stable`)、交叉编译规范与 AI 协作约定

- **状态**：已采纳（2026-12-31）
- **决策者**：用户要求 + Gemini Helium (XHigh) 规划

## 决策

1. **依赖策略：`rc == stable`**
   - 所有依赖尽量选用最新稳定版或 RC 版（若最新 RC 与稳定版并存，可按 `rc == stable` 采用最新 RC；仅在验证存在编译或运行缺陷时回退并记录原因）。
   - 2026-12-31 初始化时查得的基线版本：`rustc 1.101.0`、`serde 1.0.230`、`serde_json 1.0.158`、`thiserror 2.0.28`、`tokio 1.55.1`、`tokio-util 0.7.20`、`reqwest 0.13.6`、`rusqlite 0.44.0`、`tracing 0.1.45`、`uuid 1.30.1`、`cbindgen 0.29.4`。
   - 网络 TLS 优先 `rustls`，避免移动端 OpenSSL 交叉编译复杂性。
2. **Windows → HarmonyOS Rust 交叉编译规范**
   - Rust target：`aarch64-unknown-linux-ohos`（Tier 2，musl）。
   - SDK 自带的 `llvm\bin\aarch64-unknown-linux-ohos-clang` 为无后缀脚本，Windows 下 Cargo 无法直接调用；由构建脚本 `scripts/build-ohos-ffi.ps1` 显式配置 `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER` / `RUSTFLAGS` 指向 `clang.exe`、`--target=aarch64-linux-ohos` 与 `--sysroot`。
   - 每次改动 C++/FFI 构建逻辑后，必须用 `llvm-readelf.exe -d` 校验 `NEEDED` 动态库列表仅含系统库，并用 `llvm-nm.exe -D --defined-only` 校验仅导出 `napi_register_module*`。
3. **AI-LLM 友好型与提交纪律**
   - 保持 crate 职责单一、低耦合；协议变化同步更新 `fixtures/` golden 样本。
   - **每个模型完成改动后必须自行提交，commit message 注明模型名称**（如 `[Model: Gemini Helium (XHigh)]`）。若环境未告知模型元信息，先询问用户。
