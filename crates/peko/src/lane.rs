//! Lanes: named groups of threads that run loads, the most urgent first.

use std::sync::{Arc, Condvar, Mutex};

/// A named group of `width` threads. A load runs on its loader's lane: a
/// renderer that owns one GPU context takes a lane of width 1 and can keep
/// it in a `thread_local`.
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

/// Within a lane, higher priority first, then the newest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

type Work = Box<dyn FnOnce() + Send>;

/// The work waiting on one lane and its threads.
pub(crate) struct LaneQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
}

#[derive(Default)]
struct QueueState {
    waiting: Vec<(Priority, u64, Work)>,
    serial: u64,
    closed: bool,
}

impl LaneQueue {
    /// A lane with its threads started.
    pub(crate) fn start(lane: Lane) -> Arc<Self> {
        let queue = Arc::new(Self {
            state: Mutex::default(),
            ready: Condvar::new(),
        });
        for i in 0..lane.width.max(1) {
            let worker = queue.clone();
            std::thread::Builder::new()
                .name(format!("peko-{}-{i}", lane.name))
                .spawn(move || worker.serve())
                .expect("spawn a peko lane thread");
        }
        queue
    }

    pub(crate) fn push(&self, priority: Priority, work: Work) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.serial += 1;
        let serial = state.serial;
        state.waiting.push((priority, serial, work));
        drop(state);
        self.ready.notify_one();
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
            let next = (0..state.waiting.len())
                .max_by_key(|&i| (state.waiting[i].0, state.waiting[i].1))
                .expect("a waiting load");
            let (_, _, work) = state.waiting.swap_remove(next);
            drop(state);
            work();
        }
    }
}
