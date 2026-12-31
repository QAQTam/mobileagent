//! Lightweight Anthropic Messages SSE frame parser and message block assembler.

use std::collections::BTreeMap;

use agent_proto::TokenUsage;
use serde::Deserialize;

use crate::{ContentBlock, LlmError, MessagesResponse, StreamDelta};

enum PartialBlock {
    Text(String),
    Thinking {
        thinking: String,
        signature: String,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        json_buf: String,
        initial_input: serde_json::Value,
    },
}

#[derive(Default)]
pub struct SseMessageAssembler {
    raw_buf: Vec<u8>,
    event_name: Option<String>,
    data_lines: Vec<String>,
    message_id: String,
    model: String,
    stop_reason: Option<String>,
    usage: TokenUsage,
    open_blocks: BTreeMap<usize, PartialBlock>,
    finished_blocks: BTreeMap<usize, ContentBlock>,
}

impl SseMessageAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_bytes<F>(&mut self, chunk: &[u8], on_delta: &mut F) -> Result<(), LlmError>
    where
        F: FnMut(StreamDelta),
    {
        self.raw_buf.extend_from_slice(chunk);

        while let Some(pos) = self.raw_buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes = self.raw_buf.drain(..=pos).collect::<Vec<u8>>();
            line_bytes.pop(); // drop '\n'
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8(line_bytes)
                .map_err(|e| LlmError::Protocol(format!("non-UTF-8 SSE line: {e}")))?;
            self.handle_line(&line, on_delta)?;
        }
        Ok(())
    }

    pub fn finish<F>(mut self, on_delta: &mut F) -> Result<MessagesResponse, LlmError>
    where
        F: FnMut(StreamDelta),
    {
        if !self.raw_buf.is_empty() {
            let trailing = String::from_utf8(std::mem::take(&mut self.raw_buf))
                .map_err(|e| LlmError::Protocol(format!("non-UTF-8 SSE tail: {e}")))?;
            self.handle_line(trailing.trim_end_matches('\r'), on_delta)?;
        }
        self.flush_frame(on_delta)?;

        // Finalize any blocks whose stop frame was omitted by a proxy.
        let open_indices: Vec<usize> = self.open_blocks.keys().copied().collect();
        for idx in open_indices {
            self.close_block(idx)?;
        }

        let content = self.finished_blocks.into_values().collect();
        Ok(MessagesResponse {
            id: self.message_id,
            model: self.model,
            content,
            stop_reason: self.stop_reason,
            usage: self.usage,
        })
    }

    fn handle_line<F>(&mut self, line: &str, on_delta: &mut F) -> Result<(), LlmError>
    where
        F: FnMut(StreamDelta),
    {
        if line.is_empty() {
            return self.flush_frame(on_delta);
        }
        if line.starts_with(':') {
            return Ok(());
        }
        if let Some(ev) = line.strip_prefix("event:") {
            self.event_name = Some(ev.trim().to_owned());
        } else if let Some(data) = line.strip_prefix("data:") {
            self.data_lines.push(data.trim_start().to_owned());
        }
        Ok(())
    }

    fn flush_frame<F>(&mut self, on_delta: &mut F) -> Result<(), LlmError>
    where
        F: FnMut(StreamDelta),
    {
        if self.data_lines.is_empty() {
            self.event_name = None;
            return Ok(());
        }
        let event_name = self.event_name.take();
        let data = self.data_lines.join("\n");
        self.data_lines.clear();

        if data == "[DONE]" {
            return Ok(());
        }

        let value: serde_json::Value = serde_json::from_str(&data)?;
        let kind = value
            .get("type")
            .and_then(serde_json::Value::as_str)
            .or(event_name.as_deref())
            .unwrap_or("");

        match kind {
            "message_start" => {
                if let Some(msg) = value.get("message") {
                    if let Some(id) = msg.get("id").and_then(serde_json::Value::as_str) {
                        self.message_id = id.to_owned();
                    }
                    if let Some(model) = msg.get("model").and_then(serde_json::Value::as_str) {
                        self.model = model.to_owned();
                    }
                    if let Some(u) = msg.get("usage") {
                        self.merge_usage(u);
                        on_delta(StreamDelta::Usage(self.usage));
                    }
                }
            }
            "content_block_start" => {
                let idx = value
                    .get("index")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as usize;
                let block = value.get("content_block").cloned().unwrap_or_default();
                let btype = block
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                match btype {
                    "text" => {
                        let initial = block
                            .get("text")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("");
                        if !initial.is_empty() {
                            on_delta(StreamDelta::Text(initial.to_owned()));
                        }
                        self.open_blocks
                            .insert(idx, PartialBlock::Text(initial.to_owned()));
                    }
                    "thinking" => {
                        let initial = block
                            .get("thinking")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("");
                        let sig = block
                            .get("signature")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("");
                        if !initial.is_empty() {
                            on_delta(StreamDelta::Thinking(initial.to_owned()));
                        }
                        self.open_blocks.insert(
                            idx,
                            PartialBlock::Thinking {
                                thinking: initial.to_owned(),
                                signature: sig.to_owned(),
                            },
                        );
                    }
                    "redacted_thinking" => {
                        let data = block
                            .get("data")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        self.open_blocks
                            .insert(idx, PartialBlock::RedactedThinking { data });
                    }
                    "tool_use" => {
                        let id = block
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let name = block
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let initial_input = block
                            .get("input")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        self.open_blocks.insert(
                            idx,
                            PartialBlock::ToolUse {
                                id,
                                name,
                                json_buf: String::new(),
                                initial_input,
                            },
                        );
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                let idx = value
                    .get("index")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as usize;
                let Some(delta) = value.get("delta") else {
                    return Ok(());
                };
                let dtype = delta
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                if let Some(block) = self.open_blocks.get_mut(&idx) {
                    match (dtype, block) {
                        ("text_delta", PartialBlock::Text(buf)) => {
                            if let Some(t) = delta.get("text").and_then(serde_json::Value::as_str) {
                                buf.push_str(t);
                                on_delta(StreamDelta::Text(t.to_owned()));
                            }
                        }
                        ("thinking_delta", PartialBlock::Thinking { thinking, .. }) => {
                            if let Some(t) =
                                delta.get("thinking").and_then(serde_json::Value::as_str)
                            {
                                thinking.push_str(t);
                                on_delta(StreamDelta::Thinking(t.to_owned()));
                            }
                        }
                        ("signature_delta", PartialBlock::Thinking { signature, .. }) => {
                            if let Some(s) =
                                delta.get("signature").and_then(serde_json::Value::as_str)
                            {
                                signature.push_str(s);
                            }
                        }
                        ("input_json_delta", PartialBlock::ToolUse { json_buf, .. }) => {
                            if let Some(p) = delta
                                .get("partial_json")
                                .and_then(serde_json::Value::as_str)
                            {
                                json_buf.push_str(p);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                let idx = value
                    .get("index")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as usize;
                self.close_block(idx)?;
            }
            "message_delta" => {
                if let Some(reason) = value
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(serde_json::Value::as_str)
                {
                    self.stop_reason = Some(reason.to_owned());
                }
                if let Some(u) = value.get("usage") {
                    self.merge_usage(u);
                    on_delta(StreamDelta::Usage(self.usage));
                }
            }
            "error" => {
                let msg = value
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown SSE error")
                    .to_owned();
                return Err(LlmError::Api {
                    status: 500,
                    message: msg,
                });
            }
            "ping" | "message_stop" | _ => {}
        }

        Ok(())
    }

    fn close_block(&mut self, idx: usize) -> Result<(), LlmError> {
        let Some(partial) = self.open_blocks.remove(&idx) else {
            return Ok(());
        };
        let completed = match partial {
            PartialBlock::Text(text) => ContentBlock::Text {
                text,
                cache_control: None,
            },
            PartialBlock::Thinking {
                thinking,
                signature,
            } => ContentBlock::Thinking {
                thinking,
                signature,
            },
            PartialBlock::RedactedThinking { data } => ContentBlock::RedactedThinking { data },
            PartialBlock::ToolUse {
                id,
                name,
                json_buf,
                initial_input,
            } => {
                let input = if json_buf.trim().is_empty() {
                    initial_input
                } else {
                    serde_json::from_str(&json_buf)?
                };
                ContentBlock::ToolUse { id, name, input }
            }
        };
        self.finished_blocks.insert(idx, completed);
        Ok(())
    }

    fn merge_usage(&mut self, raw: &serde_json::Value) {
        #[derive(Deserialize, Default)]
        struct UsagePatch {
            input_tokens: Option<u64>,
            output_tokens: Option<u64>,
            cache_creation_input_tokens: Option<u64>,
            cache_read_input_tokens: Option<u64>,
        }
        if let Ok(patch) = serde_json::from_value::<UsagePatch>(raw.clone()) {
            if let Some(v) = patch.input_tokens {
                self.usage.input_tokens = v;
            }
            if let Some(v) = patch.output_tokens {
                self.usage.output_tokens = v;
            }
            if let Some(v) = patch.cache_creation_input_tokens {
                self.usage.cache_creation_input_tokens = v;
            }
            if let Some(v) = patch.cache_read_input_tokens {
                self.usage.cache_read_input_tokens = v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MessagesRequest, Role, SystemBlock, ToolDefinition};

    #[test]
    fn parses_sample_sse_preserving_thinking_signature_tool_use_and_cache_usage() {
        let fixture = include_str!("../../../fixtures/anthropic-sse-sample.txt");
        let mut assembler = SseMessageAssembler::new();
        let mut deltas = Vec::new();

        // Feed in small odd chunks to verify line/UTF-8 buffering across boundaries.
        for chunk in fixture.as_bytes().chunks(17) {
            assembler
                .push_bytes(chunk, &mut |d| deltas.push(d))
                .unwrap();
        }
        let resp = assembler.finish(&mut |d| deltas.push(d)).unwrap();

        assert_eq!(resp.id, "msg_01abc");
        assert_eq!(resp.model, "claude-sonnet-4-5");
        assert_eq!(resp.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(resp.usage.input_tokens, 1200);
        assert_eq!(resp.usage.output_tokens, 42);
        assert_eq!(resp.usage.cache_creation_input_tokens, 800);
        assert_eq!(resp.usage.cache_read_input_tokens, 400);
        assert_eq!(resp.content.len(), 3);

        assert_eq!(
            resp.content[0],
            ContentBlock::Thinking {
                thinking: "Check UI labels first.".to_owned(),
                signature: "sig_xyz_123".to_owned(),
            }
        );
        assert_eq!(
            resp.content[1],
            ContentBlock::Text {
                text: "I'll click the sign-in button.".to_owned(),
                cache_control: None,
            }
        );
        assert_eq!(
            resp.content[2],
            ContentBlock::ToolUse {
                id: "toolu_01".to_owned(),
                name: "mobile_action".to_owned(),
                input: serde_json::json!({"action": "click_node", "node_id": "@e1"}),
            }
        );
    }

    #[test]
    fn cache_breakpoints_preserve_prefix_order() {
        let mut req = MessagesRequest {
            model: "claude-sonnet-4-5".to_owned(),
            max_tokens: 1024,
            tools: vec![
                ToolDefinition {
                    name: "a".to_owned(),
                    description: "first".to_owned(),
                    input_schema: serde_json::json!({"type": "object"}),
                    cache_control: None,
                },
                ToolDefinition {
                    name: "b".to_owned(),
                    description: "second".to_owned(),
                    input_schema: serde_json::json!({"type": "object"}),
                    cache_control: None,
                },
            ],
            system: vec![SystemBlock::text("You are MobileAgent.")],
            messages: vec![crate::Message {
                role: Role::User,
                content: vec![ContentBlock::text("Open settings")],
            }],
            thinking: None,
            stream: true,
        };
        req.apply_cache_breakpoints(false);
        assert!(req.tools[0].cache_control.is_none());
        assert!(req.tools[1].cache_control.is_some());
        assert!(req.system[0].cache_control.is_some());
    }
}
