//! One registry per server. Broadcast carries individual messages. A watch
//! channel holds the current state even when there are no connected browsers.
use super::{SseMessage, sse_send};
use axum::response::sse::Event;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{broadcast, watch};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize)]
pub(super) struct ActiveJob {
    id: u64,
    kind: &'static str,
    label: String,
    running: bool,
}

type Active = BTreeMap<u64, ActiveJob>;

/// Read and mark the same version. Never hold the watch lock over a yield.
pub(super) fn snapshot(active: &mut watch::Receiver<Active>) -> Event {
    let jobs = active.borrow_and_update();
    Event::default()
        .event("active_jobs")
        .data(json!(jobs.values().collect::<Vec<_>>()).to_string())
}

#[derive(Clone)]
pub struct Jobs {
    pub(super) events: broadcast::Sender<SseMessage>,
    pub(super) active: watch::Sender<Active>,
}

impl From<broadcast::Sender<SseMessage>> for Jobs {
    fn from(events: broadcast::Sender<SseMessage>) -> Self {
        Self {
            events,
            active: watch::Sender::new(BTreeMap::new()),
        }
    }
}

impl Jobs {
    pub fn queue(&self, kind: &'static str, label: String) -> Job {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        self.active.send_modify(|active| {
            active.insert(
                id,
                ActiveJob {
                    id,
                    kind,
                    label,
                    running: false,
                },
            );
        });
        Job {
            jobs: self.clone(),
            id,
        }
    }
}

/// Owned by the task, including while it waits on the write lock. Consuming
/// the guard finishes it once, even on an early return or an unwinding panic.
pub struct Job {
    jobs: Jobs,
    id: u64,
}

impl Job {
    pub fn running(&self) {
        self.jobs.active.send_modify(|active| {
            if let Some(job) = active.get_mut(&self.id) {
                job.running = true;
            }
        });
    }

    pub fn send(&self, event: &str, mut data: Value) {
        data["job_id"] = json!(self.id);
        sse_send(&self.jobs.events, event, data);
    }

    /// Keep the original result event for library refreshes, action buttons
    /// and older clients. Mark it so the bell only reports the result once.
    pub fn finish(self, event: &str, mut data: Value) {
        let status = if event.ends_with("_error") {
            "failed"
        } else if data["skipped"] == true {
            "skipped"
        } else {
            "completed"
        };
        data["job_result"] = json!(true);
        let message = data["message"].as_str().unwrap_or_default().to_owned();
        let import = data.get("import").cloned();
        self.send(event, data);
        self.end(status, &message, import);
    }

    // One upload can report many per-DAT messages, or none.
    // `up_to_date` and `not_in_library` are the skipped ones, by reason.
    pub fn dat_summary(
        self,
        filename: &str,
        imported: usize,
        up_to_date: usize,
        not_in_library: usize,
        failed: usize,
    ) {
        let skipped = up_to_date + not_in_library;
        let mut message =
            format!("{filename}: {imported} imported, {skipped} skipped, {failed} failed");
        if up_to_date > 0 {
            message.push_str(". Already up to date: import ROMs next, or a newer DAT");
        }
        if not_in_library > 0 {
            message.push_str(". Not in the library: turn Update only off to add new systems");
        }
        let status = if failed != 0 {
            "failed"
        } else if imported == 0 {
            "skipped"
        } else {
            "completed"
        };
        self.end(status, &message, None);
    }

    /// `import` is what became of each file, for a ROM import.
    fn end(&self, status: &str, message: &str, import: Option<Value>) {
        self.jobs.active.send_if_modified(|active| {
            let Some(job) = active.remove(&self.id) else {
                return false;
            };
            sse_send(
                &self.jobs.events,
                "job_finished",
                json!({
                    "id": job.id, "kind": job.kind, "label": job.label,
                    "status": status, "message": message, "import": import,
                }),
            );
            true
        });
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.end("failed", "Job interrupted before returning a result", None);
    }
}
