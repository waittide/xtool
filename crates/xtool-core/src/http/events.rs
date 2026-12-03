//! Shared server-sent events bus for real-time progress notifications across tools.

use std::convert::Infallible;
use std::time::Duration;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolEvent {
    /// Tool namespace: "system" | "translate" | "subtitle"
    pub topic: String,
    /// Event kind within topic, e.g. "progress", "segment", "status", "model_download"
    pub kind: String,
    pub payload: serde_json::Value,
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<ToolEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(64));
        Self { tx }
    }

    pub fn emit(&self, topic: impl Into<String>, kind: impl Into<String>, payload: impl Serialize) {
        let value = serde_json::to_value(payload).unwrap_or(serde_json::Value::Null);
        let _ = self.tx.send(ToolEvent {
            topic: topic.into(),
            kind: kind.into(),
            payload: value,
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ToolEvent> {
        self.tx.subscribe()
    }

    /// Create an Axum SSE response streaming all events (or filtered by optional topic).
    pub fn sse_response(
        &self,
        topic_filter: Option<String>,
    ) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send + 'static + use<>> {
        let rx = self.subscribe();
        let stream = BroadcastStream::new(rx).filter_map(move |item| {
            let Ok(event) = item else {
                return None;
            };
            if let Some(ref filter) = topic_filter {
                if &event.topic != filter {
                    return None;
                }
            }
            let data = serde_json::to_string(&event).ok()?;
            Some(Ok(Event::default().event(event.topic).data(data)))
        });
        Sse::new(stream).keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(512)
    }
}
