# ADR-0003：原生多会话与移动端沙箱 FS

- **状态**：已采纳（2026-12-31，细节可随 M1 演进补充）
- **决策者**：用户要求 + Gemini Helium (XHigh) 规划

## 决策

1. **V1 原生多会话**
   - 每个会话由全局唯一 `session_id`（UUID）标识，在 Rust `SessionManager` 中拥有独立状态机、`CancellationToken`、事件广播通道及工作区目录。
   - 多会话并发运行，但对同一台物理设备的 UI 控制权（`DeviceDriver` 执行）必须经过全局设备互斥锁/租约仲裁，防止两个会话同时点击屏幕相互干扰。
2. **移动端沙箱 FS 工具**
   - 沙箱根目录由上层壳在 `agent_create` 时注入（对应 HarmonyOS 应用沙箱 `context.filesDir` / Android `context.filesDir`）。
   - 每会话隔离目录：`<app_data>/workspaces/<session_id>/`。
   - `fs_read` / `fs_write` / `fs_edit` / `fs_list` / `fs_search` 直接在 Rust 内执行（双端零重复）。
   - 强制路径安全校验：拒绝绝对路径与 `..` 逃逸；对已存在路径 `canonicalize` 后校验前缀仍在会话根目录内；限制单次读写字节数与搜索深度/超时。
3. **外置 Artifact 存储**
   - 截图、导出的 UI 树 dump、大工具输出落盘至 `<app_data>/artifacts/<session_id>/<sha256>.<ext>`，消息事件与 FFI 载荷只引用路径/哈希/MIME/宽高元数据。
