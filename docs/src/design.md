# Design notes

## Why it exists

Image loading on mobile settled long ago. Kingfisher, SDWebImage, and Nuke
ended up with the same shape: a request, processing, a memory cache over a
disk cache, one load per key, and failures handled in one place. The view
names the image, and the loader does the rest.

peko started from a design that got this wrong. A list of rooms needed
thumbnails, some read from the app's own pictures and some rendered. The
first cache was fast, but the view built the cache keys, knew the file
paths, scheduled the loads, kept tickets and generation counters, and
decided when to fall back to a render. Moving it onto peko removed that
state from the view.

## Layers

- **A request** is a typed value and its own cache key.
- **A loader**, bound to the request's type, knows where the sources are,
  their revision, which lane to use, and what to try instead.
- **The pipeline** runs the flow: memory, disk, load, process, store, one
  load per key.
- **Storage** keeps decoded images in memory and bytes on disk.
- **The view** names a request and shows the state.

Code that knows a format defines requests and loaders next to the data
they read. The app registers loaders once. Views pass values.

## Decisions

- **Requests are types, not strings.** A key string drifts from the value
  it names and collides when two features build the same one. A typed
  request is checked by the compiler, and invalidation takes a predicate
  over the type.
- **One loader per request type.** A request alone finds its loader, so a
  view never holds a handle or a closure, and a key never means different
  pixels depending on who asked.
- **Processing is part of the key.** A thumbnail grid reads small images
  from disk instead of shrinking large ones every launch.
- **The closed sets can grow.** `Step`, `Fit`, `Loaded`, `DiskPolicy`,
  `Resize` and `LoadContext` are `#[non_exhaustive]`, so a new step, fit
  or field arrives in a minor release. Make a `Resize` with `new`,
  `contain` or `cover`.
- **GPUI support is a separate crate.** GPUI's versions never move peko's,
  and loaders and tests run without a window.

## Compared with the mobile loaders

| Kingfisher / SDWebImage / Nuke | peko |
| --- | --- |
| `Source`, `ImageRequest`, a URL | A typed `Request`, or a string or path |
| Custom data providers | `impl Load<R>`, bound by type |
| Processors | `Step` values in the key, and `LoadContext::target` |
| Memory cache and disk cache | `MemoryStorage` and `DiskStorage` |
| Original or processed on disk | `DiskPolicy::Original` and `DiskPolicy::Processed` |
| Alternative sources | `Loaded::Alternatives`, and GPUI's `with_fallback` |
| Download priority, prefetching | `Priority`, lanes, `prefetch` |
| Task coalescing | One load per key |

## Not yet

- Prefetching a little past a list's visible range
- Playing animated images: GIF, APNG, and animated WebP show their first
  frame
- Decoding large images at the size shown
- Releasing memory when the system asks
- Placeholders such as blurhash or thumbhash
- AVIF, which needs a native decoder
