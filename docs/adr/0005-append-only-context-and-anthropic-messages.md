# ADR-0005：严格 Append-Only 上下文与 Anthropic Messages 协议

- **状态**：已采纳（2026-12-31，旧截图压缩触发策略待 M1 前确认）
- **决策者**：用户要求 + Gemini Helium (XHigh) 规划

## 决策

1. **仅适配 Anthropic Messages 兼容端点**
   - 不考虑 `/v1/chat/completions` 或 `/v1/responses`。
   - Rust 侧使用 `reqwest` + `rustls` + 自研轻量 SSE 解析器（不引入面向 OpenAI 的重型 Agent 框架）。
   - 支持 per-provider 配置项：`base_url`、鉴权模式（默认 `x-api-key`，可选 `Authorization: Bearer` 适配兼容代理）、`anthropic-version`、可选 `anthropic-beta`、是否开启 `cache_control`、是否开启 `thinking`。
   - 严格原样保留并回传 `thinking` / `redacted_thinking` / `signature`、`tool_use` / `tool_result` 内容块，并记录 `usage`（含 `cache_creation_input_tokens` 与 `cache_read_input_tokens`）。
2. **严格 Append-Only 存储**
   - SQLite（WAL）维护不可变事件表 `session_events`（单调递增 `seq`）。
   - **禁止**在会话中途修改/删除历史消息、改写 `system`、或重排/增删 `tools` 数组（避免破坏 Anthropic `Tools → System → Messages` 前缀缓存哈希）。
   - 若运行时未启用高阶工具（如无线调试），工具 schema 仍保持稳定，仅在调用时返回明确的工具未启用错误（或仅在新会话/显式 epoch 时切换）。
3. **Compaction 边界预留**
   - 未来引入上下文压缩（尤其是替换超龄截图以控制 Token 成本）时，必须通过追加显式 `CompactionEpoch` 事件实现；旧事件继续不可变保留，便于审计、回放与分支。
   - 默认策略（M1）：入库前先在 Rust 压缩/缩放截图控制单图大小；达到上下文阈值时先显式告警并预留 `CompactionEpoch` 钩子。
