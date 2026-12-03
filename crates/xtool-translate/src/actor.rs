//! Single-writer Actor owning a `Project` instance, exposing lock-free summary snapshots
//! and serialized async commands with EventBus progress emission.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::RwLock;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};
use xtool_core::http::EventBus;
use xtool_core::language::Language;
use xtool_core::llm::LlmUsage;

use crate::manager::TranslateError;
use crate::model::{
    ItemPage, ItemView, Project, ProjectConfig, ProjectKind, ProjectSummary, RunStatus,
};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct RunMeta {
    pub waiting_total: usize,
    pub concurrency: usize,
    pub timeout: Duration,
    pub accumulated_ms: u64,
    pub subtitle_mode: bool,
}

#[derive(Debug, Clone)]
pub struct RetryableItem {
    pub file: String,
    pub line: u64,
    pub source: String,
    pub retry_times: u64,
    pub source_language: Language,
    pub target_language: Language,
}

#[derive(Debug, Clone)]
pub struct RetryableBatch {
    pub items: Vec<RetryableItem>,
    pub backoff_until: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub struct FailureOutcome {
    pub requeued: bool,
}

#[derive(Debug, Serialize)]
struct ProgressEventPayload {
    project_id: String,
    summary: ProjectSummary,
}

enum ProjectMsg {
    PrepareRun {
        reply: oneshot::Sender<Result<Option<RunMeta>, TranslateError>>,
    },
    TakeRetryable {
        now: u64,
        max: usize,
        reply: oneshot::Sender<RetryableBatch>,
    },
    CompleteSuccess {
        file: String,
        line: u64,
        target: String,
        usage: LlmUsage,
        reply: oneshot::Sender<()>,
    },
    CompleteFailure {
        file: String,
        line: u64,
        retry_count: u64,
        reason: String,
        now: u64,
        reply: oneshot::Sender<FailureOutcome>,
    },
    CompletePanic {
        reply: oneshot::Sender<Result<(), TranslateError>>,
    },
    Save {
        running_time_ms: u64,
        reply: oneshot::Sender<Result<(), TranslateError>>,
    },
    FinishRun {
        cancelled: bool,
        running_time_ms: u64,
        reply: oneshot::Sender<Result<(), TranslateError>>,
    },
    QueryItems {
        status: Option<String>,
        file: Option<String>,
        query: Option<String>,
        offset: usize,
        limit: usize,
        reply: oneshot::Sender<ItemPage>,
    },
    UpdateTarget {
        file: String,
        line: u64,
        target: String,
        reply: oneshot::Sender<Result<(), TranslateError>>,
    },
    UpdateConfig {
        config: ProjectConfig,
        source_language: Option<Language>,
        target_language: Option<Language>,
        reply: oneshot::Sender<Result<ProjectSummary, TranslateError>>,
    },
    RetryFailed {
        reply: oneshot::Sender<Result<usize, TranslateError>>,
    },
    SnapshotProject {
        reply: oneshot::Sender<Project>,
    },
}

#[derive(Clone)]
pub struct ProjectHandle {
    tx: mpsc::Sender<ProjectMsg>,
    snapshot: Arc<RwLock<ProjectSummary>>,
}

impl ProjectHandle {
    pub fn spawn(project: Project, events: EventBus) -> Self {
        let (tx, rx) = mpsc::channel(256);
        let snapshot = Arc::new(RwLock::new(project.summary()));
        tokio::spawn(actor_loop(project, rx, events, Arc::clone(&snapshot)));
        Self { tx, snapshot }
    }

    pub fn summary_snapshot(&self) -> ProjectSummary {
        self.snapshot.read().clone()
    }

    async fn call<R>(
        &self,
        build: impl FnOnce(oneshot::Sender<R>) -> ProjectMsg,
    ) -> Result<R, TranslateError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(build(tx))
            .await
            .map_err(|_| TranslateError::ActorClosed)?;
        rx.await.map_err(|_| TranslateError::ActorClosed)
    }

    pub async fn prepare_run(&self) -> Result<Option<RunMeta>, TranslateError> {
        self.call(|reply| ProjectMsg::PrepareRun { reply }).await?
    }

    pub async fn take_retryable(
        &self,
        now: u64,
        max: usize,
    ) -> Result<RetryableBatch, TranslateError> {
        self.call(|reply| ProjectMsg::TakeRetryable { now, max, reply })
            .await
    }

    pub async fn complete_success(
        &self,
        file: &str,
        line: u64,
        target: String,
        usage: LlmUsage,
    ) -> Result<(), TranslateError> {
        self.call(|reply| ProjectMsg::CompleteSuccess {
            file: file.to_string(),
            line,
            target,
            usage,
            reply,
        })
        .await
    }

    pub async fn complete_failure(
        &self,
        file: &str,
        line: u64,
        retry_count: u64,
        reason: String,
        now: u64,
    ) -> Result<FailureOutcome, TranslateError> {
        self.call(|reply| ProjectMsg::CompleteFailure {
            file: file.to_string(),
            line,
            retry_count,
            reason,
            now,
            reply,
        })
        .await
    }

    pub async fn complete_panic(&self) -> Result<(), TranslateError> {
        self.call(|reply| ProjectMsg::CompletePanic { reply })
            .await?
    }

    pub async fn save(&self, running_time_ms: u64) -> Result<(), TranslateError> {
        self.call(|reply| ProjectMsg::Save {
            running_time_ms,
            reply,
        })
        .await?
    }

    pub async fn finish_run(
        &self,
        cancelled: bool,
        running_time_ms: u64,
    ) -> Result<(), TranslateError> {
        self.call(|reply| ProjectMsg::FinishRun {
            cancelled,
            running_time_ms,
            reply,
        })
        .await?
    }

    pub async fn items(
        &self,
        status: Option<String>,
        file: Option<String>,
        query: Option<String>,
        offset: usize,
        limit: usize,
    ) -> Result<ItemPage, TranslateError> {
        self.call(|reply| ProjectMsg::QueryItems {
            status,
            file,
            query,
            offset,
            limit,
            reply,
        })
        .await
    }

    pub async fn update_target(
        &self,
        file: &str,
        line: u64,
        target: String,
    ) -> Result<(), TranslateError> {
        self.call(|reply| ProjectMsg::UpdateTarget {
            file: file.to_string(),
            line,
            target,
            reply,
        })
        .await?
    }

    pub async fn update_config(
        &self,
        config: ProjectConfig,
        source_language: Option<Language>,
        target_language: Option<Language>,
    ) -> Result<ProjectSummary, TranslateError> {
        self.call(|reply| ProjectMsg::UpdateConfig {
            config,
            source_language,
            target_language,
            reply,
        })
        .await?
    }

    pub async fn retry_failed(&self) -> Result<usize, TranslateError> {
        self.call(|reply| ProjectMsg::RetryFailed { reply }).await?
    }

    pub async fn snapshot_project(&self) -> Result<Project, TranslateError> {
        self.call(|reply| ProjectMsg::SnapshotProject { reply })
            .await
    }
}

fn sync_snapshot_and_emit(
    project: &Project,
    snapshot: &Arc<RwLock<ProjectSummary>>,
    events: &EventBus,
    emit_event: bool,
) {
    let summary = project.summary();
    *snapshot.write() = summary.clone();
    if emit_event {
        events.emit(
            "translate",
            "progress",
            ProgressEventPayload {
                project_id: summary.id.clone(),
                summary,
            },
        );
    }
}

async fn actor_loop(
    mut project: Project,
    mut rx: mpsc::Receiver<ProjectMsg>,
    events: EventBus,
    snapshot: Arc<RwLock<ProjectSummary>>,
) {
    while let Some(msg) = rx.recv().await {
        match msg {
            ProjectMsg::PrepareRun { reply } => {
                project.restore_translating_to_waiting();
                let waiting_total: usize = project.waiting_items.values().map(|m| m.len()).sum();
                if waiting_total == 0 {
                    project.info.run_status = RunStatus::Completed;
                    project.info.updated_at_ms = now_ms();
                    let res = project.save().map_err(TranslateError::from).map(|()| None);
                    sync_snapshot_and_emit(&project, &snapshot, &events, true);
                    let _ = reply.send(res);
                    continue;
                }
                project.info.run_status = RunStatus::Running;
                project.info.updated_at_ms = now_ms();
                let meta = RunMeta {
                    waiting_total,
                    concurrency: project.config.task_limit.clamp(1, 32) as usize,
                    timeout: Duration::from_millis(project.config.task_timeout_ms.max(5_000)),
                    accumulated_ms: project.info.running_time_ms,
                    subtitle_mode: project.info.kind == ProjectKind::Subtitle,
                };
                let res = project
                    .save()
                    .map_err(TranslateError::from)
                    .map(|()| Some(meta));
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::TakeRetryable { now, max, reply } => {
                let mut picked = Vec::new();
                let mut earliest_backoff: Option<u64> = None;

                let mut to_take: Vec<(String, u64, u64)> = Vec::new();
                for (file, lines) in &project.waiting_items {
                    for (&line, w) in lines {
                        if w.next_retry_at_ms <= now {
                            to_take.push((file.clone(), line, w.retry_times));
                            if to_take.len() >= max {
                                break;
                            }
                        } else {
                            earliest_backoff = Some(match earliest_backoff {
                                Some(cur) => cur.min(w.next_retry_at_ms),
                                None => w.next_retry_at_ms,
                            });
                        }
                    }
                    if to_take.len() >= max {
                        break;
                    }
                }

                for (file, line, retry_times) in to_take {
                    if let Some(m) = project.waiting_items.get_mut(&file) {
                        m.remove(&line);
                    }
                    let source = project
                        .source_items
                        .get(&file)
                        .and_then(|m| m.get(&line))
                        .cloned()
                        .unwrap_or_default();
                    project.translating_items.insert((file.clone(), line));
                    picked.push(RetryableItem {
                        file,
                        line,
                        source,
                        retry_times,
                        source_language: project.info.source_language,
                        target_language: project.info.target_language,
                    });
                }
                sync_snapshot_and_emit(&project, &snapshot, &events, !picked.is_empty());
                let _ = reply.send(RetryableBatch {
                    items: picked,
                    backoff_until: earliest_backoff,
                });
            }
            ProjectMsg::CompleteSuccess {
                file,
                line,
                target,
                usage,
                reply,
            } => {
                project.mark_success(&file, line, target, usage);
                project.info.updated_at_ms = now_ms();
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(());
            }
            ProjectMsg::CompleteFailure {
                file,
                line,
                retry_count,
                reason,
                now,
                reply,
            } => {
                let requeued =
                    project.mark_failure_or_requeue(&file, line, retry_count, reason, now);
                project.info.updated_at_ms = now_ms();
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(FailureOutcome { requeued });
            }
            ProjectMsg::CompletePanic { reply } => {
                project.restore_translating_to_waiting();
                project.info.run_status = RunStatus::Paused;
                project.info.updated_at_ms = now_ms();
                let res = project.save().map_err(TranslateError::from);
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::Save {
                running_time_ms,
                reply,
            } => {
                project.info.running_time_ms = running_time_ms;
                project.info.updated_at_ms = now_ms();
                let res = project.save().map_err(TranslateError::from);
                sync_snapshot_and_emit(&project, &snapshot, &events, false);
                let _ = reply.send(res);
            }
            ProjectMsg::FinishRun {
                cancelled,
                running_time_ms,
                reply,
            } => {
                project.restore_translating_to_waiting();
                project.info.running_time_ms = running_time_ms;
                project.info.updated_at_ms = now_ms();
                let remaining_waiting: usize =
                    project.waiting_items.values().map(|m| m.len()).sum();
                project.info.run_status = if cancelled || remaining_waiting > 0 {
                    RunStatus::Paused
                } else {
                    RunStatus::Completed
                };
                let res = project.save().map_err(TranslateError::from);
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::QueryItems {
                status,
                file,
                query,
                offset,
                limit,
                reply,
            } => {
                let q_lower = query
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());
                let status_filter = status
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != "all");
                let mut matched = Vec::new();
                for (fname, lines) in &project.source_items {
                    if let Some(ref f) = file {
                        if f != fname {
                            continue;
                        }
                    }
                    for (&line, src) in lines {
                        let st = project.item_status(fname, line);
                        if let Some(sf) = status_filter {
                            if st.as_str() != sf {
                                continue;
                            }
                        }
                        let target = project
                            .success_items
                            .get(fname)
                            .and_then(|m| m.get(&line))
                            .map(|s| s.target.clone());
                        let reason = project
                            .failure_items
                            .get(fname)
                            .and_then(|m| m.get(&line))
                            .map(|f| f.reason.clone());

                        if let Some(ref needle) = q_lower {
                            let in_src = src.to_ascii_lowercase().contains(needle);
                            let in_tgt = target
                                .as_deref()
                                .is_some_and(|t| t.to_ascii_lowercase().contains(needle));
                            if !in_src && !in_tgt {
                                continue;
                            }
                        }

                        let cue_meta = project.cue_meta.get(fname).and_then(|m| m.get(&line));
                        matched.push(ItemView {
                            file: fname.clone(),
                            line,
                            status: st,
                            source: src.clone(),
                            target,
                            reason,
                            start_ms: cue_meta.map(|m| m.start_ms),
                            end_ms: cue_meta.map(|m| m.end_ms),
                            speaker: cue_meta.and_then(|m| m.speaker.clone()),
                        });
                    }
                }
                let total = matched.len();
                let limit = limit.clamp(1, 500);
                let items = matched.into_iter().skip(offset).take(limit).collect();
                let _ = reply.send(ItemPage {
                    total,
                    offset,
                    limit,
                    items,
                });
            }
            ProjectMsg::UpdateTarget {
                file,
                line,
                target,
                reply,
            } => {
                let exists = project
                    .source_items
                    .get(&file)
                    .is_some_and(|m| m.contains_key(&line));
                if !exists {
                    let _ = reply.send(Err(TranslateError::ItemNotFound { file, line }));
                    continue;
                }
                project.mark_success(&file, line, target, LlmUsage::default());
                project.info.updated_at_ms = now_ms();
                let res = project.save().map_err(TranslateError::from);
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::UpdateConfig {
                config,
                source_language,
                target_language,
                reply,
            } => {
                project.config = config;
                if let Some(sl) = source_language {
                    project.info.source_language = sl;
                }
                if let Some(tl) = target_language {
                    project.info.target_language = tl;
                }
                project.info.updated_at_ms = now_ms();
                let res = project
                    .save()
                    .map_err(TranslateError::from)
                    .map(|()| project.summary());
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::RetryFailed { reply } => {
                let count = project.retry_all_failed();
                project.info.updated_at_ms = now_ms();
                let res = project.save().map_err(TranslateError::from).map(|()| count);
                sync_snapshot_and_emit(&project, &snapshot, &events, true);
                let _ = reply.send(res);
            }
            ProjectMsg::SnapshotProject { reply } => {
                let _ = reply.send(project.clone());
            }
        }
    }
}
