//! Translation workbench crate:
//! - Text file / folder & timed subtitle (SRT / VTT / ASS) translation projects
//! - Single-writer Actor state machine with atomic `.trans` persistence
//! - Sliding-window concurrent LLM translation engine with retry/backoff/pause/cancel
//! - Multi-mode & multi-format exporter (TXT / ZIP / SRT / VTT / ASS)
//! - Axum HTTP API router

pub mod actor;
pub mod engine;
pub mod export;
pub mod http;
pub mod manager;
pub mod model;

pub use manager::{TranslateError, TranslateManager};
pub use model::{
    CreateFromCuesRequest, ItemCounts, ItemPage, ItemStatus, ItemView, Project, ProjectConfig,
    ProjectKind, ProjectSummary, RunStatus,
};
