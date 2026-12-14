# GPUI

`peko_gpui::img` draws peko's images in GPUI. It returns GPUI's own
`Img`, so the rest of the element is written as with `gpui::img`.
`peko-gpui` builds on [`gpui`](https://crates.io/crates/gpui) 0.3, the crate
Zed publishes, and so does gpui-kit 1.0, so the two work in the same app.
See [Coming from gpui-kit's img](from-gpui-img.md).

## Set up

```rust,ignore
peko_gpui::init(cx, pipeline);
```

`init` keeps up to 128 MiB of drawn images. To change that, pass a
`Config`:

```rust,ignore
let config = peko_gpui::Config::new().drawn_image_limit(64 << 20);
peko_gpui::init_with_config(cx, pipeline, config);
```

`peko_gpui::pipeline(cx)` gives the pipeline back, to register a loader or
prefetch from anywhere with the app.

## Render an image

```rust,ignore
use gpui::*;
use peko_gpui::img; // Shadows gpui::img

img(RoomThumbnail { room }).id(("room", i)).size(px(64.))
img("https://example.com/a.png").id("avatar")
peko_gpui::img_with(room, |request| request.resize(Resize::cover(192, 128))).id(("tile", i))
```

`img` returns GPUI's own `Img`. Sizing, `object_fit`, rounding,
`with_loading`, and `with_fallback` work as they do with `gpui::img`.
peko only decides where the pixels come from.

A frame reads memory only. On a miss, the load starts once per key, and
every view that drew the image is notified when it's ready. Views hold no
entity, handle, or subscription.

## Loads follow what is drawn

Each image element holds its load in its element state. GPUI drops the
state of an element that isn't drawn in a frame: a row scrolled out of a
`uniform_list`, a closed view, an `img` now showing another source. When
no element and no other `Task` waits for a load, it's cancelled: it's
skipped if it hasn't started, and a download stops between chunks. An
image that scrolls back in starts its load again, and joins it if it's
still running.

To keep loading what isn't on screen, such as the next page of a feed,
call `prefetch()`. A prefetch is never cancelled. See
[Cancellation and prefetching](cancellation.md).

## Give every image an id

GPUI keeps an `Img`'s loading state in element state, which needs an id.
Without one, `with_loading` never shows and nothing waits for the image.
UI tests that wait until nothing is loading then finish before the image
arrives. Make the id unique among its siblings.

## Memory

Decoded RGBA images stay in the pipeline's memory cache. The BGRA frames
GPUI uploads are kept per key, up to the limit in `Config`, and are
released from the GPU when evicted.

A source type with no loader registered fails with an error naming its
kind. GPUI's embedded assets and decoded images don't go through peko.
