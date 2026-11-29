//! Long-running backend jobs started by modules (v0.4).
//!
//! Work that takes longer than a call should (walking the watched folders,
//! later batch tag saves and sync) runs as a job on its own thread. The call
//! that starts it returns the job's [`JobInfo`] at once; progress and the end
//! (with the result, the error, or "cancelled") arrive as `module:job` events,
//! which the frontend turns into the module's job handles and the
//! `jobs.changed` event. A job keeps running when the view that started it
//! closes; it is cancelled when its module is turned off. Cancelling is
//! cooperative: the job checks [`JobContext::cancelled`] between steps.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::error::{AppError, AppResult};

/// Finished jobs remembered (all modules together), for `jobs.list`.
const KEEP_FINISHED: usize = 50;
/// Progress events are sent at most this often per job.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    Finished,
    Failed,
    Cancelled,
}

/// A job as modules see it (also the `module:job` event payload).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: u64,
    pub module_id: String,
    /// The API method that started it ("library.findLeftoverFiles").
    pub kind: String,
    /// What it is doing, for a status line.
    pub label: String,
    pub state: JobState,
    /// Steps done so far, and the total when known.
    pub done: u64,
    pub total: Option<u64>,
    /// The step in progress ("D:\Music\Album").
    pub message: Option<String>,
    /// Set when the state is `finished`.
    pub result: Option<Value>,
    /// Set when the state is `failed`.
    pub error: Option<String>,
    /// Unix ms.
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

struct Entry {
    info: JobInfo,
    cancel: Arc<AtomicBool>,
}

/// Every job of this session.
#[derive(Clone, Default)]
pub struct JobRegistry {
    jobs: Arc<Mutex<BTreeMap<u64, Entry>>>,
    next_id: Arc<AtomicU64>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Handed to a job's work function.
pub struct JobContext {
    app: AppHandle,
    registry: JobRegistry,
    id: u64,
    cancel: Arc<AtomicBool>,
    last_emit: Option<Instant>,
}

impl JobContext {
    /// The module (or Pulsar) asked the job to stop; return soon.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Report progress (sent to the module at most every 150 ms).
    pub fn progress(&mut self, done: u64, total: Option<u64>, message: Option<String>) {
        let info = self.registry.update(self.id, |info| {
            info.done = done;
            info.total = total;
            info.message = message;
        });
        let due = self.last_emit.map_or(true, |t| t.elapsed() >= PROGRESS_INTERVAL);
        if let (Some(info), true) = (info, due) {
            self.last_emit = Some(Instant::now());
            let _ = self.app.emit("module:job", &info);
        }
    }
}

impl JobRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Entry>> {
        self.jobs.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut JobInfo)) -> Option<JobInfo> {
        let mut jobs = self.lock();
        let entry = jobs.get_mut(&id)?;
        change(&mut entry.info);
        Some(entry.info.clone())
    }

    /// Start `work` on its own thread. Returns the running job.
    pub fn start(
        &self,
        app: &AppHandle,
        module_id: &str,
        kind: &str,
        label: String,
        work: impl FnOnce(&mut JobContext) -> AppResult<Value> + Send + 'static,
    ) -> AppResult<JobInfo> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo {
            id,
            module_id: module_id.to_string(),
            kind: kind.to_string(),
            label,
            state: JobState::Running,
            done: 0,
            total: None,
            message: None,
            result: None,
            error: None,
            started_at: now_ms(),
            finished_at: None,
        };
        self.lock().insert(id, Entry { info: info.clone(), cancel: cancel.clone() });
        log::info!("module \"{module_id}\" started job {id} ({kind})");

        let mut ctx = JobContext { app: app.clone(), registry: self.clone(), id, cancel, last_emit: None };
        let registry = self.clone();
        std::thread::Builder::new()
            .name(format!("pulsar-job-{id}"))
            .spawn(move || {
                let outcome = work(&mut ctx);
                let cancelled = ctx.cancelled();
                let finished = registry.update(id, |info| {
                    info.finished_at = Some(now_ms());
                    match outcome {
                        // A cancelled job's partial result (e.g. the files
                        // written before it stopped) is kept.
                        Ok(value) if cancelled => {
                            info.state = JobState::Cancelled;
                            info.result = Some(value);
                        }
                        Err(_) if cancelled => info.state = JobState::Cancelled,
                        Ok(value) => {
                            info.state = JobState::Finished;
                            info.result = Some(value);
                        }
                        Err(e) => {
                            info.state = JobState::Failed;
                            info.error = Some(e.to_string());
                        }
                    }
                });
                if let Some(info) = finished {
                    log::info!("job {id} ({}) of module \"{}\": {:?}", info.kind, info.module_id, info.state);
                    let _ = ctx.app.emit("module:job", &info);
                }
                registry.prune();
            })
            .map_err(|e| AppError::Other(format!("could not start the job: {e}")))?;
        let _ = app.emit("module:job", &info);
        Ok(info)
    }

    /// Forget the oldest finished jobs beyond [`KEEP_FINISHED`].
    fn prune(&self) {
        let mut jobs = self.lock();
        let finished: Vec<u64> = jobs
            .iter()
            .filter(|(_, e)| e.info.state != JobState::Running)
            .map(|(&id, _)| id)
            .collect();
        for id in finished.iter().take(finished.len().saturating_sub(KEEP_FINISHED)) {
            jobs.remove(id);
        }
    }

    /// This module's jobs (running and recently finished), oldest first.
    pub fn list(&self, module_id: &str) -> Vec<JobInfo> {
        self.lock()
            .values()
            .filter(|e| e.info.module_id == module_id)
            .map(|e| e.info.clone())
            .collect()
    }

    pub fn get(&self, module_id: &str, id: u64) -> AppResult<JobInfo> {
        self.lock()
            .get(&id)
            .filter(|e| e.info.module_id == module_id)
            .map(|e| e.info.clone())
            .ok_or_else(|| AppError::Other(format!("there is no job {id}")))
    }

    /// Ask a job to stop. Resolves false when it had already ended.
    pub fn cancel(&self, module_id: &str, id: u64) -> AppResult<bool> {
        let jobs = self.lock();
        let entry = jobs
            .get(&id)
            .filter(|e| e.info.module_id == module_id)
            .ok_or_else(|| AppError::Other(format!("there is no job {id}")))?;
        if entry.info.state != JobState::Running {
            return Ok(false);
        }
        entry.cancel.store(true, Ordering::Relaxed);
        log::info!("module \"{module_id}\" cancelled job {id}");
        Ok(true)
    }

    /// Cancel every running job of a module (it was turned off).
    pub fn cancel_module(&self, module_id: &str) {
        for entry in self.lock().values() {
            if entry.info.module_id == module_id && entry.info.state == JobState::Running {
                entry.cancel.store(true, Ordering::Relaxed);
                log::info!("job {} cancelled: module \"{module_id}\" was turned off", entry.info.id);
            }
        }
    }
}
