//! Shared core primitives for the xtool toolbox:
//! - Language definitions
//! - Atomic persistence and workspace storage
//! - Global configuration (LLM providers, Cloud ASR providers, persisted UI preferences)
//! - Unified multi-protocol LLM client
//! - Shared HTTP error, security, and SSE event bus utilities

pub mod config;
pub mod http;
pub mod language;
pub mod llm;
pub mod persist;
pub mod subtitle_format;
pub mod workspace;
