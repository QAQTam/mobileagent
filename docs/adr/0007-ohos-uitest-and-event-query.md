# ADR-0007：鸿蒙 uitest 树解析、只读事件查询与 PC 侧 hdc 驱动

- **状态**：已接受（2026-12-31）
- **决策者**：M2 推进（包名 `io.mobileagent.ohos`）

## 背景

M1 的 `HostToolRequested` 已能把 `DeviceAction` 交给宿主，但真机 `uitest dumpLayout` 的 JSON 不是 `RawUiNode`（`attributes.bounds` 为 `"[l,t][r,b]"`，布尔值是字符串，`opacity: 0` 仍可能标 `visible: true`）。`Query` 只有 `Ping` / `ListSessions`，强杀重启后 UI 无法从 append-only 日志还原消息。平板上没有 `screencap`，截屏命令是 `snapshot_display`。普通 HAP 进程读不到 `/data/local/tmp` 里的 shell 产物，也不能执行 `uitest` / `uinput`。

## 决策

1. **解析放在 Rust。** `agent-tools` 提供 `parse_ohos_uitest_json` 与 `coerce_host_ui_tree`。`mobile_observe` 先接受已归一的 `RawUiNode`，再接受鸿蒙 dump（含 `tree` / `layout` / `uitest` 包装或 JSON 字符串）。`opacity <= 0` 视为不可见并丢弃整棵子树。不把资源 id 当作文案。
2. **新增只读查询** `Query::ListEvents { session_id, after_seq, limit }`，返回 `session_events` 的不可变行。默认 200 条，上限 500。不修改、不删除历史行。`PROTOCOL_VERSION` 保持 1（只增查询变体，旧命令不变）。
3. **L4 第一实现是 PC 侧 hdc 驱动**（`agent-cli --hdc`），不在 HAP 内执行 shell：
   - 布局：`uitest dumpLayout`
   - 截屏：`snapshot_display -f …jpeg`（不用 ADR-0004 里假设的 `screencap`）
   - 点击 / 滑动 / 按键：`uitest uiInput`
   - 语义 `click_node` 仍由核心在失败后回退到中心点 `tap`
4. Provider 仍只在 `agent_create` 注入。设置变更通过销毁并重建引擎生效，API Key 不写入 `session_events`。

## 影响

- 壳侧 `HostToolResult` 可直接回传 uitest JSON。
- 真机 L1 持久化验收必须同时看 `ListSessions` 与 `ListEvents`。
- 若以后把驱动移进设备侧特权通道，动作契约不变，只替换宿主实现。
