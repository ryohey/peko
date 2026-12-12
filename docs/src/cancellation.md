# Cancellation and prefetching

A load runs while a task waits for it. When the last `Task` of a load is
dropped, the load is cancelled. A prefetch loads an image nobody waits
for yet, and runs to its end.

## Cancel by dropping

There's nothing to call. Drop the task, or call `task.cancel()`, which
does the same and reads better.

```rust,ignore
let task = pipeline.request(url).start();
// The row scrolled away.
drop(task);
```

Tasks of the same key share one load, so dropping one doesn't stop the
load while others wait. When none is left:

- **A load that hasn't started** is skipped.
- **A load that has started** keeps going unless its loader checks
  `LoadContext::is_cancelled`. `UrlLoader` checks between chunks of the
  body and stops the download.
- **A cancelled load** is neither cached nor kept as a failure, and the
  callbacks given to `on_done` are dropped without a call.
- **What a loader has already given** is still decoded and cached. A row
  that leaves the screen for a moment doesn't throw away a finished
  download.

## In GPUI

Each image element holds its task in its element state, and GPUI drops
the state of an element that isn't drawn in a frame. So a load follows
what is drawn: a row scrolled out of a `uniform_list`, a closed view, or
an `img` now showing another source lets go of its load. An image that
scrolls back in starts its load again, and joins it if it's still
running. See [GPUI](gpui.md).

## Make your loader stop early

A loader that takes a while, such as a download or a render, can check
`cx.is_cancelled()` between steps and return any error.

```rust,ignore
fn load(&self, render: &RoomRender, cx: &LoadContext) -> Result<Loaded, BoxError> {
    let scene = load_scene(&render.scene_file)?;
    if cx.is_cancelled() {
        return Err("cancelled".into());
    }
    Ok(Loaded::Image(scene.render(cx.target)?))
}
```

The error isn't kept as a failure, so the next request for the image
loads it again.

## Keep a load going

`task.detach()` lets the load finish and be cached without a task.
`is_cancelled` is never true for it.

## Prefetch

`prefetch()` starts a request at low priority and detaches it, so the
image is in memory when it's asked for.

```rust,ignore
for url in next_page {
    pipeline.request(url).resize(Resize::cover(192, 192)).prefetch();
}
```

Prefetch with the same steps the view will ask for, or the key differs
and the view loads again. A prefetch is never cancelled, so prefetch what
the user is likely to see, such as the next page of a feed.
