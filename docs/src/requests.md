# Requests and tasks

A `Request` says which image to load, how to process it, and how soon. A
`Task` is a request in progress. An `Outcome` is how it ended: the image,
or an error.

```rust,ignore
let request = pipeline.request(url).resize(Resize::cover(96, 96)).priority(Priority::High);
let task = request.start();
let image = task.await?;
```

## Make a request

Ask the pipeline, or the typed handle a loader's registration gave:

```rust,ignore
pipeline.request("https://example.com/a.png") // Url
pipeline.request(Path::new("a.png"))          // FilePath
pipeline.request(RoomThumbnail { room })      // your own source type
pictures.request(picture)                     // through Images<ArchivePicture>
```

`pipeline.request` takes anything that is `IntoSource`:

| You pass | The source |
| --- | --- |
| `&str`, `String` | `Url` |
| `&Path`, `PathBuf` | `FilePath` |
| Any `Source` type | Itself |

In GPUI, `img` and `img_with` take the same values.

## Say how

A request is a builder. Each method returns it changed.

| Method | Does |
| --- | --- |
| `resize(Resize)` | Adds a resize step. See [Image processing](processing.md) |
| `process(processor)` | Adds a step of your own |
| `step(Step)` | Adds any step |
| `priority(Priority)` | How soon to load among the loads on its lane |

The source and the steps make the request's `CacheKey`, which
`request.key()` returns. Priority isn't part of the key: the same image
asked for at two priorities is one load.

In GPUI, `img_with` gives you the request to configure:

```rust,ignore
peko_gpui::img_with(url, |request| request.resize(Resize::cover(96, 96)).priority(Priority::High))
```

## Start it

A request loads nothing until it's started.

| Method | Does | Returns |
| --- | --- | --- |
| `cached()` | Reads memory only, on this thread | `Option<Outcome>` |
| `start()` | Loads unless memory has it or the load is in flight | `Task` |
| `wait()` | Starts, then blocks until done | `Outcome` |
| `prefetch()` | Starts at low priority and lets it finish | Nothing |

`cached()` is what a frame calls: it never touches the disk or starts a
load. A recent failure counts as cached, so a broken image doesn't load
again every frame.

## Wait for a task

| On a `Task` | Does |
| --- | --- |
| `.await` | Waits in any async runtime |
| `wait()` | Blocks the thread |
| `outcome()` | The outcome if it's done, without waiting |
| `on_done(f)` | Calls `f` once, on the thread that finishes the load |
| `detach()` | Lets the load finish and be cached, without waiting |
| `cancel()` | Stops waiting, the same as dropping the task |

Don't call `wait()` on a UI thread or on the only thread of an executor
that loads run on. Await the task, or use `on_done`.

## Tasks share loads

Tasks for the same key share one load. Five tasks for the same thumbnail
start one load and end together. Dropping one of them doesn't stop the
load while others wait. When the last one is dropped, the load is
cancelled. See [Cancellation and prefetching](cancellation.md).

## Outcome

`Outcome` is `Result<Arc<Image>, Arc<Error>>`. Both sides are shared,
since every task of a load gets the same one.

An `Image` is RGBA8 pixels, straight alpha, top row first. `Error` gives
`source_kind()`, such as `peko/file`, and `message()`.
