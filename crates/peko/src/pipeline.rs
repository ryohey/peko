//! The pipeline, its typed handles, and requests.

use crate::lane::{Executor, LaneQueue};
use crate::run::Run;
use crate::task::Job;
use crate::{
    Alternative, CacheKey, Decoder, DiskCache, Encoder, Error, IntoSource, Lane, Loader,
    MemoryCache, Outcome, Priority, Processor, Raw, Resize, Source, Step, Task,
};
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
use std::time::Instant;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
use web_time::Instant;

/// Pipeline: loads, decodes, processes and caches images.
///
/// It holds the memory and disk caches, the decoders and the encoder, the
/// lanes loads run on, and the [`Loader`] of each [`Source`] type. Clones
/// share all of it. Ask it for an image with [`Pipeline::request`] or
/// through the typed handle [`Images`].
#[derive(Clone)]
pub struct Pipeline(Arc<Shared>);

pub(crate) struct Shared {
    pub(crate) memory: Arc<dyn MemoryCache>,
    pub(crate) disk: Option<Arc<dyn DiskCache>>,
    /// Asked first to last.
    pub(crate) decoders: Vec<Arc<dyn Decoder>>,
    pub(crate) encoder: Arc<dyn Encoder>,
    executor: Option<Executor>,
    lanes: Mutex<HashMap<&'static str, Arc<LaneQueue>>>,
    /// Each source type's loader (an `Arc<dyn Loader<S>>`).
    loaders: Mutex<HashMap<TypeId, Box<dyn Any + Send + Sync>>>,
    /// The load of each key in flight.
    pub(crate) flights: Mutex<HashMap<CacheKey, Arc<Job>>>,
    /// Failed keys and when they fail no more.
    failures: Mutex<HashMap<CacheKey, (Arc<Error>, Instant)>>,
    retry_after: Duration,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// What memory holds for `key`: its image or a recent failure.
    pub(crate) fn cached(&self, key: &CacheKey) -> Option<Outcome> {
        if let Some(image) = self.memory.get(key) {
            return Some(Ok(image));
        }
        let failures = lock(&self.failures);
        let (error, until) = failures.get(key)?;
        (Instant::now() < *until).then(|| Err(error.clone()))
    }

    pub(crate) fn flights(&self) -> MutexGuard<'_, HashMap<CacheKey, Arc<Job>>> {
        lock(&self.flights)
    }

    pub(crate) fn failed(&self, key: CacheKey, error: Arc<Error>) {
        let mut failures = lock(&self.failures);
        let now = Instant::now();
        if failures.len() >= 4096 {
            failures.retain(|_, (_, until)| *until > now);
        }
        failures.insert(key, (error, now + self.retry_after));
    }

    fn lane(&self, lane: Lane) -> Arc<LaneQueue> {
        lock(&self.lanes)
            .entry(lane.name())
            .or_insert_with(|| LaneQueue::start(lane, self.executor.clone()))
            .clone()
    }

    fn loader<S: Source>(&self) -> Option<Arc<dyn Loader<S>>> {
        lock(&self.loaders)
            .get(&TypeId::of::<S>())?
            .downcast_ref::<Arc<dyn Loader<S>>>()
            .cloned()
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        for queue in lock(&self.lanes).values() {
            queue.close();
        }
    }
}

impl Pipeline {
    /// A pipeline with [`PipelineBuilder`]'s defaults.
    pub fn new() -> Self {
        Self::builder().build()
    }

    pub fn builder() -> PipelineBuilder {
        PipelineBuilder::default()
    }

    /// Make `loader` the loader of its source type, replacing any before.
    /// [`FileLoader`](crate::FileLoader), [`BytesLoader`](crate::BytesLoader)
    /// and, with the `http` feature, `UrlLoader` are
    /// registered when the pipeline is built.
    /// A source type names one set of images; a different loader serves a
    /// different type.
    pub fn register<S: Source>(&self, loader: impl Loader<S>) -> Images<S> {
        let loader: Arc<dyn Loader<S>> = Arc::new(loader);
        lock(&self.0.loaders).insert(TypeId::of::<S>(), Box::new(loader.clone()));
        Images {
            shared: self.0.clone(),
            loader,
        }
    }

    /// The handle of source type `S`, once its loader is registered.
    pub fn images<S: Source>(&self) -> Option<Images<S>> {
        Some(Images {
            loader: self.0.loader()?,
            shared: self.0.clone(),
        })
    }

    /// A request for the image `source` names, by source alone; without a
    /// registered loader the request fails when started.
    pub fn request<I: IntoSource>(&self, source: I) -> Request<I::Source> {
        Request::new(self.0.clone(), self.0.loader(), source.into_source())
    }
}

/// How a pipeline is made.
#[must_use]
pub struct PipelineBuilder {
    memory: Arc<dyn MemoryCache>,
    disk: Option<Arc<dyn DiskCache>>,
    decoders: Vec<Arc<dyn Decoder>>,
    encoder: Arc<dyn Encoder>,
    executor: Option<Executor>,
    lanes: Vec<Lane>,
    retry_after: Duration,
}

impl Default for PipelineBuilder {
    /// 128 MiB of memory, no disk, a decoder for each format feature
    /// enabled, PNG (with the `png` feature) or raw pixels on disk, a
    /// failure retried after 5 s.
    fn default() -> Self {
        #[cfg(feature = "png")]
        let encoder: Arc<dyn Encoder> = Arc::new(crate::Png);
        #[cfg(not(feature = "png"))]
        let encoder: Arc<dyn Encoder> = Arc::new(Raw);
        Self {
            #[cfg(not(target_family = "wasm"))]
            memory: Arc::new(crate::MokaCache::new(128 << 20)),
            #[cfg(target_family = "wasm")]
            memory: Arc::new(crate::LruCache::new(128 << 20)),
            disk: None,
            decoders: vec![
                #[cfg(feature = "png")]
                Arc::new(crate::Png),
                #[cfg(feature = "jpeg")]
                Arc::new(crate::Jpeg),
                #[cfg(feature = "webp")]
                Arc::new(crate::WebP),
                #[cfg(feature = "gif")]
                Arc::new(crate::Gif),
                #[cfg(feature = "bmp")]
                Arc::new(crate::Bmp),
                #[cfg(feature = "ico")]
                Arc::new(crate::Ico),
                Arc::new(Raw),
            ],
            encoder,
            executor: None,
            lanes: Vec::new(),
            retry_after: Duration::from_secs(5),
        }
    }
}

impl PipelineBuilder {
    pub fn memory(mut self, memory: impl MemoryCache) -> Self {
        self.memory = Arc::new(memory);
        self
    }

    pub fn disk(mut self, disk: impl DiskCache) -> Self {
        self.disk = Some(Arc::new(disk));
        self
    }

    /// A decoder asked before the ones already added.
    pub fn decoder(mut self, decoder: impl Decoder) -> Self {
        self.decoders.insert(0, Arc::new(decoder));
        self
    }

    /// The format of images stored on disk.
    pub fn encoder(mut self, encoder: impl Encoder) -> Self {
        self.encoder = Arc::new(encoder);
        self
    }

    /// Run loads on the host's executor instead of peko's lane threads.
    /// `run` is given each piece of work to run once, on any thread; the
    /// work picks the most urgent load waiting on its lane when it runs.
    ///
    /// In the browser, where threads don't start, pass one that spawns onto
    /// the page's event loop, such as GPUI's background executor or
    /// `wasm_bindgen_futures::spawn_local`. Without one, loads there run on
    /// the thread that starts them, before `start` returns. Don't call
    /// [`Task::wait`] on the executor's only thread: await the task.
    pub fn executor(
        mut self,
        run: impl Fn(Box<dyn FnOnce() + Send>) + Send + Sync + 'static,
    ) -> Self {
        self.executor = Some(Arc::new(run));
        self
    }

    /// Start a lane now (others start at their first load).
    pub fn lane(mut self, lane: Lane) -> Self {
        self.lanes.push(lane);
        self
    }

    pub fn retry_after(mut self, after: Duration) -> Self {
        self.retry_after = after;
        self
    }

    pub fn build(self) -> Pipeline {
        let shared = Shared {
            memory: self.memory,
            disk: self.disk,
            decoders: self.decoders,
            encoder: self.encoder,
            executor: self.executor,
            lanes: Mutex::default(),
            loaders: Mutex::default(),
            flights: Mutex::default(),
            failures: Mutex::default(),
            retry_after: self.retry_after,
        };
        for lane in self.lanes {
            shared.lane(lane);
        }
        let pipeline = Pipeline(Arc::new(shared));
        pipeline.register(crate::FileLoader);
        pipeline.register(crate::BytesLoader);
        #[cfg(feature = "http")]
        pipeline.register(crate::UrlLoader::default());
        pipeline
    }
}

/// Images: the images of one source type, with its loader in hand.
///
/// [`Pipeline::register`] gives it. Requests made through it skip the
/// lookup of the loader.
pub struct Images<S: Source> {
    shared: Arc<Shared>,
    loader: Arc<dyn Loader<S>>,
}

impl<S: Source> Clone for Images<S> {
    fn clone(&self) -> Self {
        Self {
            shared: self.shared.clone(),
            loader: self.loader.clone(),
        }
    }
}

impl<S: Source> Images<S> {
    /// A request for the image `source` names.
    pub fn request(&self, source: S) -> Request<S> {
        Request::new(self.shared.clone(), Some(self.loader.clone()), source)
    }

    /// `source` as a fallback of another kind's load, processed as that
    /// load's request is.
    pub fn alternative(&self, source: S) -> Alternative {
        let images = self.clone();
        Alternative(Box::new(move |steps, priority| {
            let mut request = images.request(source).priority(priority);
            request.steps = steps.to_vec();
            request.start()
        }))
    }

    /// Forget the images in memory (and failures) of the sources `matches`.
    pub fn invalidate(&self, matches: impl Fn(&S) -> bool + Send + Sync + 'static) {
        let matches = Arc::new(move |key: &CacheKey| key.source::<S>().is_some_and(&matches));
        lock(&self.shared.failures).retain(|key, _| !matches(key));
        self.shared.memory.invalidate(matches);
    }
}

/// Request: what to load, how to process it, and how urgently.
///
/// It names a [`Source`], the [`Step`]s that process the image, and a
/// [`Priority`]. The source and steps make its [`CacheKey`]. Nothing loads
/// until [`start`](Request::start) turns it into a [`Task`].
#[must_use = "a request loads nothing until it is started"]
pub struct Request<S: Source> {
    shared: Arc<Shared>,
    loader: Option<Arc<dyn Loader<S>>>,
    source: S,
    steps: Vec<Step>,
    priority: Priority,
}

impl<S: Source> Request<S> {
    fn new(shared: Arc<Shared>, loader: Option<Arc<dyn Loader<S>>>, source: S) -> Self {
        Self {
            shared,
            loader,
            source,
            steps: Vec::new(),
            priority: Priority::Normal,
        }
    }

    /// Resize the image; see [`Resize`].
    pub fn resize(self, resize: Resize) -> Self {
        self.step(Step::Resize(resize))
    }

    /// Run a [`Processor`] of your own after the steps before.
    pub fn process(self, processor: impl Processor) -> Self {
        self.step(Step::custom(processor))
    }

    /// Add a step after the steps before.
    pub fn step(mut self, step: Step) -> Self {
        self.steps.push(step);
        self
    }

    /// How soon to load among the loads waiting on its lane.
    pub fn priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }

    /// The key the image is cached under: the source and the steps.
    pub fn key(&self) -> CacheKey {
        CacheKey::new(self.source.clone(), self.steps.clone().into())
    }

    /// What memory holds, without loading.
    pub fn cached(&self) -> Option<Outcome> {
        self.shared.cached(&self.key())
    }

    /// Load unless memory has it or the same load is in flight.
    pub fn start(self) -> Task {
        let Some(loader) = self.loader else {
            let error = Error::new(S::KIND, missing_loader(S::KIND));
            return Task::ready(Err(Arc::new(error)));
        };
        let shared = self.shared;
        let steps: Arc<[Step]> = self.steps.into();
        let key = CacheKey::new(self.source.clone(), steps.clone());
        let mut flights = shared.flights();
        if let Some(outcome) = shared.cached(&key) {
            return Task::ready(outcome);
        }
        if let Some(job) = flights.get(&key) {
            return Task::join(job.clone());
        }
        let job = Job::new();
        flights.insert(key.clone(), job.clone());
        let task = Task::join(job.clone());
        drop(flights);
        let lane = shared.lane(loader.lane(&self.source));
        let run = Run {
            shared,
            loader,
            source: self.source,
            steps,
            priority: self.priority,
            key,
            job,
        };
        lane.push(self.priority, Box::new(move || run.run()));
        task
    }

    /// Load and block until done.
    pub fn wait(self) -> Outcome {
        self.start().wait()
    }

    /// Load at low priority to have it cached.
    pub fn prefetch(self) {
        self.priority(Priority::Low).start().detach();
    }
}

impl Default for Pipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipeline")
            .field("disk", &self.0.disk.is_some())
            .field("decoders", &self.0.decoders.len())
            .field("loaders", &lock(&self.0.loaders).len())
            .field("in_flight", &lock(&self.0.flights).len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PipelineBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineBuilder")
            .field("disk", &self.disk.is_some())
            .field("decoders", &self.decoders.len())
            .field("executor", &self.executor.is_some())
            .field("lanes", &self.lanes)
            .field("retry_after", &self.retry_after)
            .finish_non_exhaustive()
    }
}

impl<S: Source> std::fmt::Debug for Images<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Images")
            .field("kind", &S::KIND)
            .finish_non_exhaustive()
    }
}

impl<S: Source> std::fmt::Debug for Request<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("key", &self.key())
            .field("priority", &self.priority)
            .finish_non_exhaustive()
    }
}

/// Why a source has no loader, and what to do about it.
fn missing_loader(kind: &str) -> String {
    match kind {
        "peko/url" => "no loader for URLs: enable peko's `http` feature, or register a \
                       `Loader<Url>` over your own HTTP client"
            .to_owned(),
        _ => format!("no loader registered for `{kind}`: register one with `Pipeline::register`"),
    }
}
