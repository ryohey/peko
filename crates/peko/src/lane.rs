//! Lanes: named groups of threads that run loads, the most urgent first.

use std::cmp::Reverse;
use std::sync::{Arc, Condvar, Mutex};

/// Lane: a named group of `width` threads that loads run on.
///
/// A load runs on its loader's lane: a
/// renderer that owns one GPU context takes a lane of width 1 and can keep
/// it in a `thread_local`. A pipeline given an executor
/// ([`PipelineBuilder::executor`](crate::PipelineBuilder::executor)) starts
/// no threads, and the width is left to the executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lane {
    name: &'static str,
    width: usize,
}

impl Lane {
    /// Reading and decoding.
    pub const IO: Lane = Lane::new("io", 4);

    pub const fn new(name: &'static str, width: usize) -> Self {
        Self { name, width }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn width(&self) -> usize {
        self.width
    }
}

/// Priority: within a lane, higher priority first, then the oldest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

pub(crate) type Work = Box<dyn FnOnce() + Send>;

/// Runs work given to it once, anywhere: the host's executor.
pub(crate) type Executor = Arc<dyn Fn(Work) + Send + Sync>;

/// The work waiting on one lane, and what runs it.
pub(crate) struct LaneQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
    runner: Runner,
}

enum Runner {
    /// The lane's own threads.
    Threads,
    /// The host's executor, asked to run the most urgent work once per push.
    Executor(Executor),
    /// The thread that pushes, where threads cannot start (the browser
    /// without an executor).
    Inline,
}

#[derive(Default)]
struct QueueState {
    waiting: Vec<(Priority, u64, Work)>,
    serial: u64,
    closed: bool,
}

impl LaneQueue {
    /// A lane run by `executor`, or by threads of its own started now.
    pub(crate) fn start(lane: Lane, executor: Option<Executor>) -> Arc<Self> {
        let queue = |runner| {
            Arc::new(Self {
                state: Mutex::default(),
                ready: Condvar::new(),
                runner,
            })
        };
        if let Some(executor) = executor {
            return queue(Runner::Executor(executor));
        }
        if !threads_start() {
            return queue(Runner::Inline);
        }
        let queue = queue(Runner::Threads);
        for i in 0..lane.width.max(1) {
            let worker = queue.clone();
            std::thread::Builder::new()
                .name(format!("peko-{}-{i}", lane.name))
                .spawn(move || worker.serve())
                .expect("spawn a peko lane thread");
        }
        queue
    }

    pub(crate) fn push(self: &Arc<Self>, priority: Priority, work: Work) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.serial += 1;
        let serial = state.serial;
        state.waiting.push((priority, serial, work));
        drop(state);
        match &self.runner {
            Runner::Threads => self.ready.notify_one(),
            Runner::Executor(executor) => {
                let queue = self.clone();
                executor(Box::new(move || queue.run_next()));
            }
            Runner::Inline => self.run_next(),
        }
    }

    /// Run the most urgent work waiting, if any, on this thread.
    fn run_next(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.closed {
            return;
        }
        let Some(work) = next(&mut state) else {
            return;
        };
        drop(state);
        work();
    }

    pub(crate) fn close(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        self.ready.notify_all();
    }

    fn serve(&self) {
        loop {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            while state.waiting.is_empty() && !state.closed {
                state = self.ready.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            if state.closed {
                return;
            }
            let work = next(&mut state).expect("a waiting load");
            drop(state);
            work();
        }
    }
}

/// The most urgent work waiting: higher priority, then the oldest, so
/// loads of one priority run in the order they were asked for.
fn next(state: &mut QueueState) -> Option<Work> {
    let next = (0..state.waiting.len())
        .max_by_key(|&i| (state.waiting[i].0, Reverse(state.waiting[i].1)))?;
    Some(state.waiting.swap_remove(next).2)
}

/// Whether this target starts threads: not the browser's WebAssembly
/// without shared memory.
fn threads_start() -> bool {
    !cfg!(all(target_family = "wasm", not(target_feature = "atomics")))
}
