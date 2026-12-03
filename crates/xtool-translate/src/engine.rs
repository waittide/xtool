//! Sliding-window concurrent LLM translation engine with cancellation and throttled saving.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use xtool_core::llm::LlmClient;

use crate::actor::{ProjectHandle, now_ms};
use crate::manager::TranslateError;

const SAVE_EVERY: usize = 10;
const SAVE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TranslateReport {
    pub attempts: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: bool,
}

pub(crate) async fn run(
    client: Arc<LlmClient>,
    project: ProjectHandle,
    cancel: CancellationToken,
) -> Result<TranslateReport, TranslateError> {
    let Some(meta) = project.prepare_run().await? else {
        return Ok(TranslateReport {
            attempts: 0,
            succeeded: 0,
            failed: 0,
            cancelled: false,
        });
    };

    let mut waiting_total = meta.waiting_total;
    let concurrency = meta.concurrency;
    let timeout = meta.timeout;
    let accumulated_ms = meta.accumulated_ms;
    let subtitle_mode = meta.subtitle_mode;

    let started = Instant::now();
    let mut tasks = JoinSet::new();
    let mut in_flight = 0usize;
    let mut completed = 0usize;
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut last_save = Instant::now();

    loop {
        let mut backoff_until: Option<u64> = None;
        if in_flight < concurrency && waiting_total > 0 && !cancel.is_cancelled() {
            let max = concurrency - in_flight;
            let batch = project.take_retryable(now_ms(), max).await?;
            backoff_until = batch.backoff_until;
            for item in batch.items {
                waiting_total -= 1;
                in_flight += 1;
                let segments = BTreeMap::from([(item.line, item.source)]);
                let client = Arc::clone(&client);
                let file = item.file;
                let line = item.line;
                let retry_count = item.retry_times;
                let source_lang = item.source_language;
                let target_lang = item.target_language;
                tasks.spawn(async move {
                    let out = client
                        .translate_with_mode(
                            source_lang,
                            target_lang,
                            segments,
                            subtitle_mode,
                            Some(timeout),
                        )
                        .await;
                    (file, line, retry_count, out)
                });
            }
        }

        if in_flight == 0 {
            if let Some(until) = backoff_until {
                let dur = Duration::from_millis(until.saturating_sub(now_ms()));
                tokio::select! {
                    _ = tokio::time::sleep(dur) => continue,
                    _ = cancel.cancelled() => break,
                }
            }
            break;
        }

        let Some(joined) = tasks.join_next().await else {
            break;
        };
        match joined {
            Ok((file, line, retry_count, out)) => {
                in_flight -= 1;
                completed += 1;
                match out {
                    Ok(resp) => {
                        if let Some(target) = resp.segments.get(&line) {
                            project
                                .complete_success(&file, line, target.clone(), resp.usage)
                                .await?;
                            succeeded += 1;
                        } else {
                            let outcome = project
                                .complete_failure(
                                    &file,
                                    line,
                                    retry_count,
                                    "model omitted segment id".to_string(),
                                    now_ms(),
                                )
                                .await?;
                            if outcome.requeued {
                                waiting_total += 1;
                            } else {
                                failed += 1;
                            }
                        }
                    }
                    Err(err) => {
                        let outcome = project
                            .complete_failure(&file, line, retry_count, err.to_string(), now_ms())
                            .await?;
                        if outcome.requeued {
                            waiting_total += 1;
                        } else {
                            failed += 1;
                        }
                    }
                }
                if completed.is_multiple_of(SAVE_EVERY) || last_save.elapsed() >= SAVE_INTERVAL {
                    project
                        .save(accumulated_ms + started.elapsed().as_millis() as u64)
                        .await?;
                    last_save = Instant::now();
                }
            }
            Err(err) => {
                project.complete_panic().await?;
                return Err(TranslateError::TaskPanic(err.to_string()));
            }
        }
    }

    let cancelled = cancel.is_cancelled();
    project
        .finish_run(
            cancelled,
            accumulated_ms + started.elapsed().as_millis() as u64,
        )
        .await?;

    Ok(TranslateReport {
        attempts: completed,
        succeeded,
        failed,
        cancelled,
    })
}
