# Lanes and priority

A `Lane` is a named group of threads that loads run on. A `Priority`
orders the loads waiting on a lane. Together they decide which image
loads next.

## Lanes

Each load runs on the lane its loader names. Loads never run on the
caller's thread.

| Lane | Threads | Used by |
| --- | --- | --- |
| `Lane::IO` | 4 | `FileLoader`, `BytesLoader`, and any loader that names no lane |
| `http` | 4 | `UrlLoader` |

A lane starts its threads at its first load. To start one when the
pipeline is built, pass it to `PipelineBuilder::lane`.

Give work a lane of its own when it shouldn't crowd out reading, or when
it must stay on one thread. A renderer that owns one GPU context takes a
lane of width 1 and keeps the context in a `thread_local`:

```rust,ignore
const RENDER: Lane = Lane::new("room-render", 1);

impl Loader<RoomRender> for Renders {
    fn lane(&self, _: &RoomRender) -> Lane {
        RENDER
    }

    fn revision(&self, render: &RoomRender) -> Revision {
        Revision::version(RECIPE).and(Revision::file(&render.scene_file))
    }

    fn load(&self, render: &RoomRender, cx: &LoadContext) -> Result<Loaded, BoxError> {
        VIEWPORT.with(|viewport| viewport.render(&render.room, cx.target))
    }
}

thread_local! {
    static VIEWPORT: Viewport = Viewport::new();
}
```

Lanes are told apart by name. Two lanes with the same name are one lane,
whatever their widths.

## Priority

Within a lane, a load with higher `Priority` goes first: `High`, then
`Normal`, then `Low`. Among loads of the same priority, the oldest goes
first, so they run in the order they were asked for.

That is the order a grid or a list wants. A view draws its rows top to
bottom and asks for their images in that order, so the images appear top
to bottom too. Scrolling doesn't need newest first: the rows scrolled
past drop their tasks, and their loads are skipped when their turn comes,
so they don't hold up the rows on screen. See
[Cancellation](cancellation.md).

```rust,ignore
pipeline.request(url).priority(Priority::High).start()
```

`prefetch()` asks at `Low`, so prefetched images wait for everything the
screen needs. A load that has started runs to its end; priority only
picks what starts next.

## On the app's executor

`PipelineBuilder::executor` runs loads on an executor the app gives
instead of peko's threads. peko then starts no threads, and the lane's
width is left to the executor. Each piece of work runs the most urgent
load waiting on its lane, so priority still holds.

```rust,ignore
let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
let pipeline = Pipeline::builder().executor(move |work| pool.spawn(work)).build();
```

In the browser, where threads don't start, this is how loads run. See
[In the browser](browser.md).
