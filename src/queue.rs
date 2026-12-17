use crate::{
    arguments, engine,
    models::*,
    process::{Canceled, Cancellation, ToolLocator},
    store::StateStore,
};
use anyhow::{Result, ensure};
use chrono::Utc;
use std::{
    path::Path,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};
use uuid::Uuid;

struct Inner {
    state: SavedState,
    paused: bool,
    closing: bool,
    active: Option<Cancellation>,
    error: Option<String>,
}

struct Shared {
    // ponytail: one lock serializes state edits; split persistence from snapshots only if large histories cause UI lag.
    inner: Mutex<Inner>,
    wake: Condvar,
    store: StateStore,
    bundled: std::path::PathBuf,
}

pub struct Queue {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub state: SavedState,
    pub paused: bool,
    pub active: bool,
    pub error: Option<String>,
}

impl Queue {
    pub fn open(store: StateStore, tools: ToolLocator) -> Result<Self> {
        let mut state = store.load()?;
        recover(&mut state);
        store.save(&state)?;
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                state,
                paused: true,
                closing: false,
                active: None,
                error: None,
            }),
            wake: Condvar::new(),
            store,
            bundled: tools.bundled,
        });
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || work(worker_shared));
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }
    pub fn snapshot(&self) -> Snapshot {
        let inner = self.shared.inner.lock().unwrap();
        Snapshot {
            state: inner.state.clone(),
            paused: inner.paused,
            active: inner.active.is_some(),
            error: inner.error.clone(),
        }
    }
    pub fn data_folder(&self) -> &Path {
        &self.shared.store.folder
    }
    fn change(&self, edit: impl FnOnce(&mut SavedState) -> Result<()>) -> Result<()> {
        let mut inner = self.shared.inner.lock().unwrap();
        ensure!(!inner.closing, "The app is closing.");
        let mut next = inner.state.clone();
        edit(&mut next)?;
        self.shared.store.save(&next)?;
        inner.state = next;
        self.shared.wake.notify_one();
        Ok(())
    }
    pub fn enqueue(&self, jobs: Vec<ConversionJob>) -> Result<()> {
        self.change(|state| {
            let mut outputs: Vec<_> = state
                .jobs
                .iter()
                .filter(|j| !j.status.terminal())
                .map(|j| j.output.clone())
                .collect();
            let mut ids: std::collections::HashSet<_> = state.jobs.iter().map(|j| j.id).collect();
            for job in &jobs {
                arguments::validate(&job.options, None)?;
                if job.options.kind == MediaKind::Download {
                    arguments::validate_url(&job.input)?;
                }
                ensure!(
                    job.status == JobStatus::Queued && ids.insert(job.id),
                    "Only new, uniquely identified jobs can be queued."
                );
                ensure!(
                    job.output.is_absolute()
                        && !outputs
                            .iter()
                            .any(|p| arguments::path_key(p) == arguments::path_key(&job.output)),
                    "Two queued jobs cannot write to the same output."
                );
                outputs.push(job.output.clone());
            }
            state.jobs.extend(jobs);
            Ok(())
        })
    }
    pub fn settings(&self, settings: AppSettings) -> Result<()> {
        self.change(|state| {
            state.settings = settings;
            Ok(())
        })
    }
    pub fn start(&self) {
        let mut i = self.shared.inner.lock().unwrap();
        if !i.closing {
            i.paused = false;
            self.shared.wake.notify_one();
        }
    }
    pub fn pause(&self) {
        self.shared.inner.lock().unwrap().paused = true;
    }
    pub fn cancel(&self, id: Uuid) -> Result<()> {
        let mut i = self.shared.inner.lock().unwrap();
        let index = i
            .state
            .jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or_else(|| anyhow::anyhow!("Job not found."))?;
        if i.state.jobs[index].status == JobStatus::Running {
            if let Some(cancel) = &i.active {
                cancel.cancel();
            }
            return Ok(());
        }
        if i.state.jobs[index].status == JobStatus::Queued {
            let mut next = i.state.clone();
            next.jobs[index].status = JobStatus::Canceled;
            next.jobs[index].finished_at = Some(Utc::now());
            self.shared.store.save(&next)?;
            i.state = next;
        }
        Ok(())
    }
    pub fn retry(&self, id: Uuid) -> Result<()> {
        self.change(|state| {
            let old = state
                .jobs
                .iter()
                .find(|j| j.id == id)
                .ok_or_else(|| anyhow::anyhow!("Job not found."))?;
            ensure!(old.status.terminal(), "This job is still in the queue.");
            let input = if old.options.kind == MediaKind::Download {
                old.output.parent().unwrap().join("download")
            } else {
                old.input.clone().into()
            };
            let output = arguments::output_path(
                &input,
                old.output.parent(),
                &old.options.format,
                &state
                    .jobs
                    .iter()
                    .map(|j| j.output.clone())
                    .collect::<Vec<_>>(),
            )?;
            state.jobs.push(ConversionJob::new(
                old.input.clone(),
                old.name.clone(),
                output,
                old.options.clone(),
                old.duration,
            ));
            Ok(())
        })
    }
    pub fn clear_history(&self) -> Result<()> {
        self.change(|state| {
            state.jobs.retain(|j| !j.status.terminal());
            Ok(())
        })
    }
    pub fn import(&self, path: &Path) -> Result<()> {
        let mut imported = StateStore::read(path)?;
        recover(&mut imported);
        self.pause();
        self.change(|state| {
            ensure!(
                state.jobs.is_empty(),
                "Clear history and finish or cancel all queue jobs before importing."
            );
            *state = imported;
            Ok(())
        })
    }
    pub fn close(&mut self) -> Result<()> {
        {
            let mut i = self.shared.inner.lock().unwrap();
            i.closing = true;
            i.paused = true;
            if let Some(cancel) = &i.active {
                cancel.cancel();
            }
            self.shared.wake.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("Queue worker stopped unexpectedly."))?;
        }
        self.shared
            .store
            .save(&self.shared.inner.lock().unwrap().state)
    }
}
impl Drop for Queue {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn recover(state: &mut SavedState) {
    for job in &mut state.jobs {
        if job.status == JobStatus::Running {
            job.status = JobStatus::Interrupted;
            job.error = Some(
                "The app stopped before this job finished. Retry to start a new conversion.".into(),
            );
            job.finished_at = Some(Utc::now());
        }
    }
}

fn record_error(shared: &Shared, i: &mut Inner, message: String) {
    i.error = Some(match shared.store.log(&message) {
        Ok(()) => message,
        Err(e) => format!("{message}\nCould not write error log: {e}"),
    });
}

fn work(shared: Arc<Shared>) {
    loop {
        let (mut job, tools, cancel) = {
            let mut i = shared.inner.lock().unwrap();
            while !i.closing
                && (i.paused || !i.state.jobs.iter().any(|j| j.status == JobStatus::Queued))
            {
                if !i.state.jobs.iter().any(|j| j.status == JobStatus::Queued) {
                    i.paused = true;
                }
                i = shared.wake.wait(i).unwrap();
            }
            if i.closing {
                return;
            }
            let index = i
                .state
                .jobs
                .iter()
                .position(|j| j.status == JobStatus::Queued)
                .unwrap();
            let mut next = i.state.clone();
            next.jobs[index].status = JobStatus::Running;
            if let Err(e) = shared.store.save(&next) {
                i.paused = true;
                record_error(
                    &shared,
                    &mut i,
                    format!("The queue could not save its state: {e:#}"),
                );
                continue;
            }
            i.state = next;
            let cancel = Cancellation::default();
            i.active = Some(cancel.clone());
            let tools = ToolLocator {
                bundled: shared.bundled.clone(),
                override_folder: i.state.settings.tools_folder.clone(),
            };
            (i.state.jobs[index].clone(), tools, cancel)
        };
        let result = engine::execute(&job, &tools, &cancel, &mut |progress| {
            let mut i = shared.inner.lock().unwrap();
            if let Some(j) = i.state.jobs.iter_mut().find(|j| j.id == job.id) {
                j.progress = if progress.is_finite() {
                    progress.clamp(0.0, 100.0)
                } else {
                    0.0
                };
            }
        });
        let mut i = shared.inner.lock().unwrap();
        job.finished_at = Some(Utc::now());
        match result {
            Ok(()) => {
                job.status = JobStatus::Completed;
                job.progress = 100.0;
            }
            Err(e) if e.is::<Canceled>() => {
                job.status = if i.closing {
                    JobStatus::Interrupted
                } else {
                    JobStatus::Canceled
                };
                job.error = i
                    .closing
                    .then(|| "The app closed during this job. Retry to start again.".into());
            }
            Err(e) => {
                job.status = JobStatus::Failed;
                job.error = Some(format!("{e:#}"));
                record_error(&shared, &mut i, format!("{}\n{e:#}", job.name));
            }
        }
        let index = i.state.jobs.iter().position(|j| j.id == job.id).unwrap();
        i.state.jobs[index] = job;
        i.active = None;
        if let Err(e) = shared.store.save(&i.state) {
            i.paused = true;
            record_error(
                &shared,
                &mut i,
                format!("The queue stopped because it could not save its state: {e:#}"),
            );
        }
    }
}
