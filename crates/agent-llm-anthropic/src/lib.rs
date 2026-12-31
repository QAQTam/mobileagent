//! Anthropic Messages compatible HTTP + SSE streaming client (ADR-0005).
//!
//! Strictly targets `/v1/messages` semantics:
//! - Preserves `tools -> system -> messages` ordering for prompt cache prefix stability.
//! - Preserves `thinking`, `redacted_thinking`, `signature`, `tool_use`, and `tool_result`.
//! - Tracks `cache_creation_input_tokens` and `cache_read_input_tokens`.

pub mod sse;

use agent_proto::{AuthMode, ProviderConfig, TokenUsage};
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::sse::SseMessageAssembler;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("api error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("stream cancelled")]
    Cancelled,
    #[error("invalid header value: {0}")]
    InvalidHeader(String),
    #[error("protocol error: {0}")]
    Protocol(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheControl {
    #[serde(rename = "type")]
    pub kind: String,
}

impl CacheControl {
    pub fn ephemeral() -> Self {
        Self {
            kind: "ephemeral".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemBlock {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<CacheControl>,
}

impl SystemBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            kind: "text".to_owned(),
            text: text.into(),
            cache_control: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub kind: String,
    pub media_type: String,
    pub data: String,
}

impl ImageSource {
    pub fn base64(media_type: impl Into<String>, data: String) -> Self {
        Self {
            kind: "base64".to_owned(),
            media_type: media_type.into(),
            data,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolResultContent {
    Text { text: String },
    Image { source: ImageSource },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
    Image {
        source: ImageSource,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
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
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: Vec<ToolResultContent>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
}

impl ContentBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            cache_control: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<CacheControl>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingConfig {
    #[serde(rename = "type")]
    pub kind: String,
    pub budget_tokens: u32,
}

/// Request body sent to `POST /v1/messages`. Field order preserves `tools -> system -> messages`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagesRequest {
    pub model: String,
    pub max_tokens: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDefinition>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub system: Vec<SystemBlock>,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingConfig>,
    pub stream: bool,
}

impl MessagesRequest {
    /// Applies ephemeral prompt caching breakpoints at the tail of `tools` and `system`
    /// (and optionally the latest message block) without reordering any prefix.
    pub fn apply_cache_breakpoints(&mut self, cache_last_message: bool) {
        if let Some(last_tool) = self.tools.last_mut() {
            last_tool.cache_control = Some(CacheControl::ephemeral());
        }
        if let Some(last_sys) = self.system.last_mut() {
            last_sys.cache_control = Some(CacheControl::ephemeral());
        }
        if cache_last_message
            && let Some(last_msg) = self.messages.last_mut()
            && let Some(last_block) = last_msg.content.last_mut()
        {
            match last_block {
                ContentBlock::Text { cache_control, .. }
                | ContentBlock::Image { cache_control, .. }
                | ContentBlock::ToolResult { cache_control, .. } => {
                    *cache_control = Some(CacheControl::ephemeral());
                }
                _ => {}
            }
        }
    }
}

/// Real-time deltas emitted while consuming an Anthropic Messages SSE stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamDelta {
    Text(String),
    Thinking(String),
    Usage(TokenUsage),
}

/// Completed assistant turn reconstructed from SSE events.
#[derive(Debug, Clone, PartialEq)]
pub struct MessagesResponse {
    pub id: String,
    pub model: String,
    pub content: Vec<ContentBlock>,
    pub stop_reason: Option<String>,
    pub usage: TokenUsage,
}

#[derive(Clone)]
pub struct AnthropicClient {
    http: reqwest::Client,
    config: ProviderConfig,
}

impl AnthropicClient {
    pub fn new(config: ProviderConfig) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder().build()?;
        Ok(Self { http, config })
    }

    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    fn endpoint_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        if base.ends_with("/v1/messages") {
            base.to_owned()
        } else if base.ends_with("/v1") {
            format!("{base}/messages")
        } else {
            format!("{base}/v1/messages")
        }
    }

    fn build_headers(&self) -> Result<HeaderMap, LlmError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let ver = HeaderValue::from_str(&self.config.anthropic_version)
            .map_err(|e| LlmError::InvalidHeader(e.to_string()))?;
        headers.insert("anthropic-version", ver);

        match self.config.auth_mode {
            AuthMode::XApiKey => {
                let key = HeaderValue::from_str(&self.config.api_key)
                    .map_err(|e| LlmError::InvalidHeader(e.to_string()))?;
                headers.insert("x-api-key", key);
            }
            AuthMode::Bearer => {
                let val = HeaderValue::from_str(&format!("Bearer {}", self.config.api_key))
                    .map_err(|e| LlmError::InvalidHeader(e.to_string()))?;
                headers.insert(AUTHORIZATION, val);
            }
        }

        if !self.config.anthropic_beta.is_empty() {
            let joined = self.config.anthropic_beta.join(",");
            let val = HeaderValue::from_str(&joined)
                .map_err(|e| LlmError::InvalidHeader(e.to_string()))?;
            headers.insert("anthropic-beta", val);
        }

        Ok(headers)
    }

    /// Streams a `/v1/messages` request, forwarding incremental deltas and returning the
    /// complete assistant message with full thinking signatures, tool calls, and cache usage.
    pub async fn stream_message<F>(
        &self,
        request: &MessagesRequest,
        cancel: &CancellationToken,
        mut on_delta: F,
    ) -> Result<MessagesResponse, LlmError>
    where
        F: FnMut(StreamDelta) + Send,
    {
        let headers = self.build_headers()?;
        let url = self.endpoint_url();

        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(LlmError::Cancelled),
            res = self.http.post(&url).headers(headers).json(request).send() => res?,
        };

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(LlmError::Api {
                status: status.as_u16(),
                message: body,
            });
        }

        let mut assembler = SseMessageAssembler::new();
        let mut byte_stream = resp.bytes_stream();

        while let Some(next_item) = tokio::select! {
            _ = cancel.cancelled() => return Err(LlmError::Cancelled),
            item = byte_stream.next() => item,
        } {
            let chunk = next_item?;
            assembler.push_bytes(&chunk, &mut on_delta)?;
        }

        assembler.finish(&mut on_delta)
    }
}
