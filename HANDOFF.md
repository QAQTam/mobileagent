# HANDOFF.md — MobileAgent 交接文档

> 更新时间：`2026-12-31`（Asia/Shanghai）  
> 当前分支：`dev`  
> 交接模型：`grok-4.7-build-fast`（承接 Gemini Helium 的 M2 清单）

本文档用于让下一个 Agent 或开发者**零上下文丢失**直接接续 **M2（HarmonyOS 平板原生成型与真机验证）**。修改代码前先读 [`AGENTS.md`](AGENTS.md) 与 [`docs/adr/`](docs/adr/)。

---

## 1. 当前进度总览

| 里程碑 | 状态 | 关键提交 | 说明 |
| :--- | :--- | :--- | :--- |
| **M0：宪法 / ADR / C ABI / OHOS N-API 冒烟** | ✅ 完成 | `fd82a98` | `AGENTS.md`、ADR-0001~0006、`agent-proto`、`agent-ffi` (`cbindgen`)、`napi_bridge.cpp`、`scripts/build-ohos-ffi.ps1` |
| **M1：纯 Rust 核心 + 接入 FFI + OHOS 交叉编译** | ✅ 完成 | `986e90f` | `agent-store`、`agent-tools`、`agent-llm-anthropic`、`agent-core`、`agent-cli`、接入 `agent-ffi`；`15/15` 单测通过；`libmobileagent_napi.so` 交叉编通 |
| **平板硬件与工具链摸底** | ✅ 完成 | — | USB 平板 `TGR-W00` 已授权，非 root `uitest` / `snapshot_display` / `uinput` 实测可用；`devecocli.exe` 已登录 |
| **M2a：uitest 解析 / ListEvents / PC hdc 驱动** | ✅ 完成 | `7adbffe` | `parse_ohos_uitest_json`、`Query::ListEvents`、`agent-cli --hdc` / `--hdc-probe` |
| **M2b/L1：平板壳 + 真机持久化** | ✅ 完成 | 本交接提交 | 包名 `io.mobileagent.ohos`。真机 `pong v1 0.1.0`、新建 `Session 1`、`aa force-stop` 后会话仍在 |
| **M2 L2：真机流式** | ✅ 明文 HTTP 已通 | 本交接之后的提交 | 平板访问 `http://192.168.31.102:3425`，模型 `workbuddy/hy4.1-flash`。Session 6 收到 `pong`，usage `in 816 out 59`。尚未测 HTTPS / 系统 CA |
| **M2 L4：设备动作闭环** | 部分 | `7adbffe` | `--hdc-probe` 已解析 80 个标签并缩放截图。壳内不执行 uitest；语义点击失败仍回退 `tap` |
| **M3：Android 壳（复用同一份 `agent_ffi.h`）** | 未开始 | — | 本机 Android SDK/NDK `30.0.16248370` 已就绪 |

---

## 2. 已验证的构建与运行结果

1. **宿主机 Rust 测试**：`cargo test --workspace` → **15/15 通过**
   - `agent-store`: 3（含 SQLite `BEFORE UPDATE`/`BEFORE DELETE` 触发器锁死 Append-Only、重启持久化、SHA-256 Artifact 去重）
   - `agent-tools`: 5（沙箱 FS 防 `..`/绝对路径/盘符越界、大小限制、`image` 缩放转 JPEG、无障碍树归一化 `@e1`）
   - `agent-llm-anthropic`: 2（流式 SSE fixture 分块解析保留 `thinking`+`signature`+`tool_use`+`cache_*` usage、`cache_control` 断点）
   - `agent-proto`: 2（JSON roundtrip、`fixtures/protocol-smoke.json`）
   - `agent-core`: 1（`fs_write` + `mobile_observe` + `click_node` 失败自动回退中心点 `tap`）
   - `agent-ffi`: 2（`agent_create` / `ping` / `create_session` 异步回调 / `list_sessions` / `agent_destroy` / 空指针防护）
2. **CLI Demo 冒烟**：`cargo run -p agent-cli -- --demo --data-dir "$env:TEMP\mobileagent-demo"` → 跑通 `DumpUiTree → fs_write → ClickNode("@e1") → cache_read=950`。
3. **HarmonyOS 交叉编译**：`pwsh -File scripts/build-ohos-ffi.ps1` → 成功产出 `build/ohos-napi-arm64-release/libmobileagent_napi.so`
   - 包含完整 `tokio 1.55.1`、`rusqlite 0.44.0`（`bundled` SQLite）、`image 0.25.10`（无 `rayon`，`png`/`jpeg`/`webp`）、`reqwest 0.13.6`（`rustls` + `aws-lc-rs` / `aws-lc-sys 0.48.0`）、`agent-core`、`c++_static`
   - **Strip 后大小**：`8373.3 KB`
   - **`NEEDED` 动态库（仅 3 个系统库）**：`libace_napi.z.so`、`libhilog_ndk.z.so`、`libc.so`
   - **导出符号**：零泄露全局符号，`.init_array`（size `0x18`）保留 `RegisterMobileAgentNapiModule` 构造注册函数

---

## 3. 已核实的本地环境与真机情报

### 工具链
- **Rust**：`rustc 1.101.0` / `cargo 1.101.0`；已装 targets：`x86_64-pc-windows-msvc`、`aarch64-linux-android`、`aarch64-unknown-linux-ohos`
- **HarmonyOS `command-line-tools`**（未入 `PATH`）：`C:\Users\QAQTam\Downloads\command-line-tools`
  - OpenHarmony Native SDK：`apiVersion: 26` / `platformVersion: 26.0.1` Release（`26.0.1.130`）
  - Clang `15.0.4`、CMake `3.28.2`、Ninja `1.13.2`、`ohos.toolchain.cmake`、`hdc.exe`、`hvigorw.bat`、`ohpm.bat`、`hap-sign-tool.jar`
- **DevEco CLI**：`devecocli.exe` 在 `PATH` 中，**已登录**（`auth status` → `Current user: QAQ****`），支持 `create`、`signature generate`、`build`、`run`、`log`、`ui`、`check`、`testing`
- **未安装 / 无需混淆**：`connect-api-cli` 未安装；`~/.ohos` 目前为空（尚无本地签名证书/Profile）；**不要输出或提交任何 token / 密码 / `.env` / `.p12` / `.p7b` / `.cer`**
- **Android SDK**（供 M3）：`C:\Android\Sdk`（NDK `30.0.16248370`，platforms `35`/`36`/`37.2`），`JDK 27.0.1.1`，`Gradle 9.9.4`

### 已连接的 HarmonyOS 平板（USB）
- **序列号（hdc target）**：`37XUN24628G01233`（执行 `hdc` 需带 `-t 37XUN24628G01233`）
- **型号**：`TGR-W00`
- **系统版本**：`TGR-W00 7.0.0.130(SP6C00E130R2P2)`（**API 26**）
- **ABI**：`arm64-v8a`
- **分辨率**：`2800×1840`
- **UDID**：`9FE8BC6C21632722FADB36456675C816A0889CF972A0EC6A27BB60676DF4BF80`
- **非 root shell 自动化实测**：
  - `/bin/uitest` ✅：`uitest dumpLayout -p /data/local/tmp/x.json` 返回 **242 KB** 完整 JSON 节点树
  - `/bin/snapshot_display` ✅：`snapshot_display -f /data/local/tmp/x.jpeg` 截出 **236 KB** `2800×1840` JPEG（**注意：设备没有 `screencap`，截屏必须用 `snapshot_display`**）
  - `/bin/uinput` ✅：存在可用
- **已观察到的 `uitest dumpLayout` JSON 节点格式片段**：
  ```json
  {
    "attributes": {
      "accessibilityId": "",
      "bounds": "[0,0][2800,1840]",
      "checkable": "",
      "checked": "",
      "clickable": "",
      "description": "",
      "enabled": "",
      "focused": "",
      "id": "",
      "key": "",
      "longClickable": "",
      "scrollable": "",
      "selected": "",
      "text": "",
      "type": ""
    },
    "children": []
  }
  ```

---

## 4. 关键文件地图

- 宪法与决策：[`AGENTS.md`](AGENTS.md)、[`docs/adr/0001~0006`](docs/adr/)
- Rust workspace：[`Cargo.toml`](Cargo.toml)
  - `crates/agent-proto/src/lib.rs` — 零 IO 契约类型（`InitConfig`、`Command`、`Query`、`AgentEvent`、`DeviceAction`、`UiNode`、`ArtifactRef`）
  - `crates/agent-store/src/lib.rs` — SQLite WAL Append-Only + SHA-256 Artifact
  - `crates/agent-tools/src/{sandbox,media,ui_tree}.rs` — 沙箱 FS、JPEG 缩放、`@eN` 归一化
  - `crates/agent-llm-anthropic/src/{lib,sse}.rs` — Anthropic Messages + SSE + Prompt Cache
  - `crates/agent-core/src/lib.rs` — 多会话 `SessionManager`、`device_lease`、固定工具前缀、HITL、语义点击失败中心点回退、`CompactionEpoch` 重建
  - `crates/agent-cli/src/main.rs` — 桌面调试/回放壳
  - `crates/agent-ffi/src/lib.rs` + `crates/agent-ffi/include/agent_ffi.h` — 5 函数 C ABI (`staticlib`) + `FfiHostBridge`
- HarmonyOS 预置原生桥（**⚠️ 创建工程时勿覆盖删除！**）：
  - `apps/harmonyos/entry/src/main/cpp/CMakeLists.txt`
  - `apps/harmonyos/entry/src/main/cpp/exports.map`
  - `apps/harmonyos/entry/src/main/cpp/napi_bridge.cpp`
  - `apps/harmonyos/entry/src/main/cpp/types/libmobileagent_napi/Index.d.ts`
- 脚本与样本：
  - `scripts/build-ohos-ffi.ps1`
  - `fixtures/protocol-smoke.json`
  - `fixtures/anthropic-sse-sample.txt`

---

## 5. 下一步行动清单

包名已定为 `io.mobileagent.ohos`。脚手架在临时目录生成后合入 `apps/harmonyos/`，原有 `entry/src/main/cpp/` 保留。L1 使用预编译 `libmobileagent_napi.so`（`scripts/build-ohos-ffi.ps1` 会复制到 `entry/libs/arm64-v8a/`，该 so 不入库）。

1. **L2**：向用户要 Anthropic 兼容 `base_url` / model / `x-api-key` 或 `Bearer`。在设置页保存（HUKS AES-GCM）后重启引擎再发一条消息。若 rustls 证书失败，再切 `webpki-roots` 并补 ADR。
2. **签名**：材料在 `~/.ohos/config/`，不入库。`apps/harmonyos/build-profile.json5` 的提交副本不含口令；本机执行 `devecocli signature generate` 前设置 `DEVECO_CLI_CLT_PATH` 为 command-line-tools 根目录。生成后的 `build-profile.json5` 不要提交。
3. **L4 点击**：`cargo run -p agent-cli -- --hdc --hdc-target 37XUN24628G01233` 会走真机。`--hdc-probe` 只观察，不点击。壳上的 “Mark unsupported” 只用于没有 PC 驱动时解开挂起的 `HostToolRequested`。

已完成且不要重做：临时目录脚手架、双栏 V1 MVVM 壳、`ListEvents`、uitest 解析、`snapshot_display` 观察、L1 强杀持久化。L3 仍要等一次真实模型回合才会在真机沙箱里走到 `fs_*`。

---

## 6. 必记踩坑与协作铁律

1. **`aws-lc-sys` 在 Windows 交叉编译 OHOS 时**：必须设置 `CMAKE_GENERATOR=Ninja`、`CMAKE_MAKE_PROGRAM`、`CMAKE_TOOLCHAIN_FILE`、`CXX_aarch64_unknown_linux_ohos`（已在 `scripts/build-ohos-ffi.ps1` 配好）。切勿去掉，否则会误调 VS `cl.exe`。
2. **`CMakeLists.txt` 路径深度**：`apps/harmonyos/entry/src/main/cpp` 距仓库根目录是 **6 级 `..`**（`../../../../../../`）。
3. **N-API 生命周期**：`napi_register_module` 阶段禁止重初始化；回调 `ptr` 必须先拷贝再 `napi_call_threadsafe_function`；销毁必须**先 `agent_destroy` 再 `napi_release_threadsafe_function`**。
4. **严格 Append-Only + 固定工具表**：禁止修改/删除 `session_events` 行，禁止动态重排/增删 `tools` 数组。
5. **依赖策略**：`rc == stable`（仅明确兼容性故障时回退并记录原因）。
6. **Git 提交规范**：每个模型完成改动后自行提交，commit message 注明 `[Model: <模型名>]`。
7. **不依赖 `ohos-rs` 或 `uniffi-bindgen-arkts`**，也不适配 OpenAI `/v1/chat/completions` 或 `/v1/responses`。

---

## 7. 接手即用校验命令

```powershell
# 1. Rust 宿主机全量单测
cargo test --workspace

# 2. CLI 回放冒烟
cargo run -p agent-cli -- --demo --data-dir "$env:TEMP\mobileagent-demo"

# 3. 交叉编译并校验 libmobileagent_napi.so
pwsh -File scripts/build-ohos-ffi.ps1

# 4. 检查平板连接与 DevEco CLI 登录
$hdc = "C:\Users\QAQTam\Downloads\command-line-tools\sdk\default\openharmony\toolchains\hdc.exe"
& $hdc list targets
devecocli.exe auth status
```
