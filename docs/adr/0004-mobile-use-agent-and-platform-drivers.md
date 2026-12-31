# ADR-0004：Mobile-Use Agent 路线与平台驱动抽象

- **状态**：暂定默认方案（2026-12-31，待真机定位最终确认）
- **决策者**：用户要求 + Gemini Helium (XHigh) 规划（开放点已标注）

## 背景

HarmonyOS NEXT 星盾安全架构对普通三方应用的 `AccessibilityExtensionAbility`（跨应用节点读取/点击）、全局输入注入（签名级权限如 `INPUT_MONITORING`）及 `AVScreenCapture`（强制弹窗 + 隐私窗口黑屏）管控严格；而 Android `AccessibilityService`（API 30+）支持节点树、`dispatchGesture` 和 `takeScreenshot()`。

## 决策

1. **统一 `DeviceDriver` 契约**（在 Rust `agent-proto` 定义，实际 OS 调用经事件/RPC 转发至平台壳或伴随通道）：
   - `capture_screen`（截屏，输出 artifact 文件路径）
   - `dump_ui_tree`（采集平台原始无障碍/UI 树）
   - `execute_action`（语义动作 `click_node` / `set_text` / `scroll_node`；坐标动作 `tap` / `swipe` / `long_press` / `input_text`；全局按键 `back` / `home` / `recents`）
   - `exec_debug_shell`（仅在显式开启无线调试且通过策略/HITL 校验时可用）
2. **两阶段演进**：
   - **Phase 1**：截图 + 坐标动作作为通用兜底，同时尝试采集节点树。
   - **Phase 2（目标主路径）**：Rust 将双端原始树统一归一化为紧凑 `UiNode` 并分配会话/帧内短标签 `@e1`, `@e2`, ...；模型优先按标签操作，自绘/WebView/Canvas 或缺失标签时回退视觉坐标 / Set-of-Mark。
3. **四类后端**：
   - HarmonyOS 无线调试：`hdc tconn` + `uitest` / `uinput` / `screencap`（V1 自用/开发调试首选）。
   - HarmonyOS `AccessibilityExtensionAbility`（保留接口，待 ACL/合规审批或受限设备可用时启用）。
   - Android `AccessibilityService`（API 30+ 主路径）。
   - Android 无线调试：ADB / Shizuku（高阶能力）。
4. **HITL 风险门控**：涉及支付、发送消息、删除数据、修改系统设置或高危调试命令时，Rust Agent Loop 暂停并向 UI 发送确认请求，获批后才下发动作。

## 待用户后续拍板的开放点

- HarmonyOS 首发定位：**默认按自用/开发调试设备设计**（若需公开上架 AppGallery Connect，需另行评估无障碍 ACL 审批边界）。
- 无线调试拓扑：**默认接口抽象兼容 `Loopback` 与 `LanRelay`（伴随服务）两种传输**，具体首发模式待 M2 真机联调确定。
