//! One load on its lane: disk, the loader, processing, storing.

use crate::pipeline::Shared;
use crate::process::apply;
use crate::task::Job;
use crate::{
    Alternative, CacheKey, DiskKey, DiskPolicy, Error, Image, Load, LoadContext, Loaded, Outcome,
    Priority, Request, Step,
};
use std::collections::VecDeque;
use std::sync::Arc;

pub(crate) struct Run<R: Request> {
    pub(crate) shared: Arc<Shared>,
    pub(crate) loader: Arc<dyn Load<R>>,
    pub(crate) request: R,
    pub(crate) steps: Arc<[Step]>,
    pub(crate) priority: Priority,
    pub(crate) key: CacheKey,
    pub(crate) job: Arc<Job>,
}

/// What a load came to.
enum Produced {
    Image(Image),
    /// Other requests to try, and where the winner is stored for this one.
    Alternatives(Vec<Alternative>, Option<DiskKey>),
    /// Nobody waits any more; the flight is gone.
    Cancelled,
}

impl<R: Request> Run<R> {
    pub(crate) fn run(self) {
        let finish = Finish {
            shared: self.shared.clone(),
            key: self.key.clone(),
            job: self.job.clone(),
        };
        if self.cancelled() {
            return;
        }
        match self.produce() {
            Ok(Produced::Cancelled) => {}
            Ok(Produced::Image(image)) => finish.complete(Ok(Arc::new(image))),
            Ok(Produced::Alternatives(list, store)) => finish.next(
                list.into(),
                self.steps.clone(),
                self.priority,
                store,
                Vec::new(),
            ),
            Err(message) => finish.complete(Err(Arc::new(Error::new(R::KIND, message)))),
        }
    }

    /// Whether nobody waits for the load any more, in which case it is
    /// taken out of flight. Joiners hold the same lock, so none joins a
    /// load being dropped.
    fn cancelled(&self) -> bool {
        self.shared.cancelled(&self.key, &self.job)
    }

    fn produce(&self) -> Result<Produced, String> {
        let revision = self.loader.revision(&self.request);
        let policy = match self.shared.disk {
            Some(_) => self.loader.disk_policy(&self.request),
            None => DiskPolicy::Skip,
        };
        let processed = (policy == DiskPolicy::Processed)
            .then(|| self.key.disk(&revision, true))
            .flatten();
        let original = (policy == DiskPolicy::Original)
            .then(|| self.key.disk(&revision, false))
            .flatten();
        if let Some(image) = processed.as_ref().and_then(|key| self.shared.read(key)) {
            return Ok(Produced::Image(image));
        }
        if let Some(image) = original.as_ref().and_then(|key| self.shared.read(key)) {
            return Ok(Produced::Image(apply(&self.steps, image)));
        }
        let cx = LoadContext {
            target: self.steps.first().and_then(Step::target),
            job: Some(self.job.clone()),
        };
        // What a loader gives is finished and cached even if nobody waits
        // any more; a loader that saw the cancel failed for it.
        let loaded = match self.loader.load(&self.request, &cx) {
            Err(_) if self.cancelled() => return Ok(Produced::Cancelled),
            loaded => loaded,
        };
        let image = match loaded.map_err(|e| e.to_string())? {
            Loaded::Image(image) => image,
            Loaded::Bytes(bytes) => {
                let image = self.shared.decode(&bytes)?;
                if let (Some(key), Some(disk)) = (&original, &self.shared.disk) {
                    disk.put(key, &bytes).ok();
                }
                image
            }
            Loaded::Alternatives(list) => return Ok(Produced::Alternatives(list, processed)),
        };
        let image = apply(&self.steps, image);
        if let Some(key) = &processed {
            self.shared.store(key, &image);
        }
        Ok(Produced::Image(image))
    }
}

impl Shared {
    /// A decoded image from disk; any failure is a miss.
    fn read(&self, key: &DiskKey) -> Option<Image> {
        let bytes = self.disk.as_ref()?.get(key).ok()??;
        self.decode(&bytes).ok()
    }

    /// Whether nobody waits for `job` any more, in which case it is taken
    /// out of flight.
    pub(crate) fn cancelled(&self, key: &CacheKey, job: &Arc<Job>) -> bool {
        let mut flights = self.flights();
        if job.wanted() {
            return false;
        }
        if flights.get(key).is_some_and(|j| Arc::ptr_eq(j, job)) {
            flights.remove(key);
        }
        true
    }

    fn decode(&self, bytes: &[u8]) -> Result<Image, String> {
        match self.decoders.iter().find_map(|d| d.decode(bytes)) {
            Some(decoded) => decoded.map_err(|e| e.to_string()),
            None => Err(crate::codec::unknown_format()),
        }
    }

    fn store(&self, key: &DiskKey, image: &Image) {
        if let (Some(disk), Ok(bytes)) = (&self.disk, self.encoder.encode(image)) {
            disk.put(key, &bytes).ok();
        }
    }
}

/// The end of one key's load, wherever it finishes.
struct Finish {
    shared: Arc<Shared>,
    key: CacheKey,
    job: Arc<Job>,
}

impl Finish {
    fn complete(self, outcome: Outcome) {
        match &outcome {
            Ok(image) => self.shared.memory.put(self.key.clone(), image.clone()),
            Err(error) => self.shared.failed(self.key.clone(), error.clone()),
        }
        {
            let mut flights = self.shared.flights();
            if flights
                .get(&self.key)
                .is_some_and(|job| Arc::ptr_eq(job, &self.job))
            {
                flights.remove(&self.key);
            }
        }
        self.job.finish(outcome);
    }

    /// Try the next alternative; its image is this load's.
    fn next(
        self,
        mut list: VecDeque<Alternative>,
        steps: Arc<[Step]>,
        priority: Priority,
        store: Option<DiskKey>,
        mut errors: Vec<String>,
    ) {
        if self.shared.cancelled(&self.key, &self.job) {
            return;
        }
        let Some(alternative) = list.pop_front() else {
            let message = match errors.is_empty() {
                true => "no alternatives".to_owned(),
                false => errors.join("; "),
            };
            let error = Error::new(self.key.request_kind(), message);
            return self.complete(Err(Arc::new(error)));
        };
        let task = (alternative.0)(&steps, priority);
        // The task lives in its own callback until the alternative is done.
        let held = Arc::new(std::sync::Mutex::new(None));
        let keep = held.clone();
        task.on_done(move |outcome| {
            let _task = keep.lock().ok().and_then(|mut t| t.take());
            match outcome {
                Ok(image) => {
                    if let Some(key) = &store {
                        self.shared.store(key, image);
                    }
                    self.complete(Ok(image.clone()));
                }
                Err(error) => {
                    errors.push(error.to_string());
                    self.next(list, steps, priority, store, errors);
                }
            }
        });
        if let Ok(mut slot) = held.lock() {
            *slot = Some(task);
        }
    }
}
