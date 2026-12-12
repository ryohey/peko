//! Loads in flight and the tasks waiting on them.

use crate::Outcome;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};

type Callback = Box<dyn FnOnce(&Outcome) + Send>;

/// One load for one key, shared by every task waiting on it.
pub(crate) struct Job {
    state: Mutex<JobState>,
    done: Condvar,
}

#[derive(Default)]
struct JobState {
    outcome: Option<Outcome>,
    waiters: usize,
    /// Finish even when nobody waits (prefetches, detached tasks).
    kept: bool,
    callbacks: Vec<Callback>,
}

impl Job {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            done: Condvar::new(),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether anyone still wants the outcome.
    pub(crate) fn wanted(&self) -> bool {
        let state = self.state();
        state.waiters > 0 || state.kept
    }

    pub(crate) fn finish(&self, outcome: Outcome) {
        let mut state = self.state();
        if state.outcome.is_some() {
            return;
        }
        state.outcome = Some(outcome.clone());
        let callbacks = std::mem::take(&mut state.callbacks);
        drop(state);
        self.done.notify_all();
        for callback in callbacks {
            callback(&outcome);
        }
    }
}

/// Task: a started request, waiting for its image.
///
/// Tasks of equal keys share one load. Dropping every task of a load
/// cancels it: a load that has not started is skipped, and a loader that checks
/// [`LoadContext::is_cancelled`](crate::LoadContext::is_cancelled), as
/// `UrlLoader` does between chunks, stops early. A cancelled load is
/// neither cached nor kept as a failure, and the callbacks given to
/// [`Task::on_done`] are dropped without a call. What a loader has already
/// given is still decoded and cached. [`Task::detach`] keeps a load going
/// with no task.
#[must_use = "dropping every task of a load cancels it"]
pub struct Task {
    job: Arc<Job>,
}

impl Task {
    /// A task on `job`; call with the pipeline's flight lock held, so a
    /// load is not skipped while a task joins it.
    pub(crate) fn join(job: Arc<Job>) -> Self {
        job.state().waiters += 1;
        Self { job }
    }

    pub(crate) fn ready(outcome: Outcome) -> Self {
        let job = Job::new();
        job.state().outcome = Some(outcome);
        Self::join(job)
    }

    /// The outcome, if the load has finished.
    pub fn outcome(&self) -> Option<Outcome> {
        self.job.state().outcome.clone()
    }

    /// Block until the load finishes.
    pub fn wait(&self) -> Outcome {
        let mut state = self.job.state();
        loop {
            if let Some(outcome) = &state.outcome {
                return outcome.clone();
            }
            state = self.job.done.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Call `f` with the outcome once the load finishes (at once if it has),
    /// on the thread that finishes it.
    pub fn on_done(&self, f: impl FnOnce(&Outcome) + Send + 'static) {
        let mut state = self.job.state();
        match state.outcome.clone() {
            Some(outcome) => {
                drop(state);
                f(&outcome);
            }
            None => state.callbacks.push(Box::new(f)),
        }
    }

    /// Let the load finish and be cached without waiting for it.
    pub fn detach(self) {
        self.job.state().kept = true;
    }

    /// Stop waiting: the same as dropping the task, named for reading. The
    /// load is cancelled when no other task waits on it.
    pub fn cancel(self) {}
}

impl Drop for Task {
    fn drop(&mut self) {
        self.job.state().waiters -= 1;
    }
}

/// A task awaited in any async runtime: the thread that finishes the load
/// wakes it.
impl IntoFuture for Task {
    type Output = Outcome;
    type IntoFuture = TaskFuture;

    fn into_future(self) -> TaskFuture {
        TaskFuture {
            task: self,
            waker: Arc::default(),
            registered: false,
        }
    }
}

/// A [`Task`] awaited.
#[must_use = "futures do nothing unless polled"]
pub struct TaskFuture {
    task: Task,
    waker: Arc<Mutex<Option<Waker>>>,
    registered: bool,
}

impl Future for TaskFuture {
    type Output = Outcome;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Outcome> {
        if let Some(outcome) = self.task.outcome() {
            return Poll::Ready(outcome);
        }
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
        if !self.registered {
            self.registered = true;
            let waker = self.waker.clone();
            self.task.on_done(move |_| {
                if let Some(waker) = waker.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    waker.wake();
                }
            });
        }
        Poll::Pending
    }
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state();
        f.debug_struct("Job")
            .field("done", &state.outcome.is_some())
            .field("waiters", &state.waiters)
            .field("kept", &state.kept)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Task {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let done = self.job.state().outcome.is_some();
        f.debug_struct("Task").field("done", &done).finish()
    }
}

impl std::fmt::Debug for TaskFuture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskFuture")
            .field("task", &self.task)
            .finish_non_exhaustive()
    }
}
