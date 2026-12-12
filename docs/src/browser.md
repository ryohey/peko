# In the browser

peko builds for `wasm32-unknown-unknown`, and `peko-gpui` runs there on
GPUI's web platform.

**[Open the live demo](demo/index.html).** It draws a grid of 10,000
images in PNG, JPEG, WebP, and GIF with `peko_gpui::img`. Each image
waits 120 ms before loading, in place of the network. Scroll fast and the
counter shows the images that were skipped because they left the screen
before their turn. The images on screen load first. The demo needs a
browser with WebGPU or WebGL2.

## Run loads on the app's executor

A page in the browser has one thread, so a lane can't start threads of
its own. Give the pipeline an executor, and each load runs when the
executor takes it up:

```rust,ignore
let (send, mut works) = futures::channel::mpsc::unbounded();
let pipeline = Pipeline::builder()
    .executor(move |work| {
        let _ = send.unbounded_send(work);
    })
    .build();

cx.spawn(async move |_| {
    while let Some(work) = works.next().await {
        work();
    }
})
.detach();
```

Each call to the executor runs one load: the lane's newest load of the
highest priority at the time it runs, so a load that nobody waits for any
more is skipped. Without an executor, a build without threads runs each
load as soon as it's asked for. Don't call `Task::wait` on the
executor's only thread, because the load it waits for runs on that thread.

## What changes

- **Memory.** In the browser, memory is `LruMemory`, which keeps the most
  recently used images within a byte limit. On other targets it's
  `MokaMemory`. Both are `MemoryStorage`, so `PipelineBuilder::memory`
  takes either.
- **Disk.** There's no disk in the browser. Leave `disk` unset.
- **URLs.** Loaders are synchronous, and the browser fetches
  asynchronously, so `UrlLoader` and the `http` feature don't build for
  the browser. Fetch the bytes yourself, then give them to the pipeline as
  `Loaded::Bytes` from a loader of your own.

## Build the demo

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130 # the version in Cargo.lock
crates/peko-demo/build-web.sh target/demo
python3 -m http.server --directory target/demo
```

Then open <http://localhost:8000>. The build is about 10 MB of
WebAssembly, 3.4 MB gzipped. Nearly all of it is GPUI and its renderer;
peko with the four default formats is about 0.5 MB of it.
