//! Built-in platform-agnostic tools executed directly in Rust:
//! - `sandbox`: per-session sandboxed filesystem operations preventing escape & symlink traversal.
//! - `media`: screenshot downscaling & JPEG encoding to keep LLM token usage bounded.
//! - `ui_tree`: cross-platform accessibility tree normalization into short `@eN` semantic labels.

pub mod media;
pub mod sandbox;
pub mod shell;
pub mod ui_tree;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("path escapes session sandbox: {0}")]
    SandboxEscape(String),
    #[error("file size limit exceeded ({actual} > {limit} bytes)")]
    SizeLimitExceeded { actual: u64, limit: u64 },
    #[error("text match not found or ambiguous: {0}")]
    EditFailed(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("ui tree parse error: {0}")]
    UiParse(String),
    #[error("shell error: {0}")]
    Shell(String),
}
