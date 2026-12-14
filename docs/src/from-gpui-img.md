# Coming from gpui-kit's img

gpui-kit's `img` is GPUI's own: `use gpui_kit::*` brings in GPUI. It
loads a URL, a file, or an app asset and draws it. `peko_gpui::img`
takes the same arguments for URLs and files and returns the same `Img`,
so switching is mostly one `use` line.

## Which GPUI

gpui-kit 1.0 and peko-gpui both build on [`gpui`](https://crates.io/crates/gpui)
0.3, the crate Zed publishes. In a gpui-kit app with the default features,
peko-gpui drops in as it is.

gpui-kit's `gpui-fast` feature builds on GPUI Fast instead. Its types
don't mix with `gpui`'s, so peko-gpui can't be used in those apps.

## Switching

Add peko next to gpui-kit:

```toml
[dependencies]
gpui-kit = "1"
peko = { version = "0.1", features = ["http"] }
peko-gpui = "0.1"
```

Call `init` once when the app starts, then import peko's `img` after
gpui-kit's glob, so it takes the place of GPUI's:

```rust,ignore
use gpui_kit::*;
use peko_gpui::img; // in place of gpui's img

peko_gpui::init(cx, peko::Pipeline::new());

img("https://example.com/cover.png")
    .id("cover")
    .size(px(96.))
    .object_fit(ObjectFit::Cover)
    .with_fallback(|| div().child("No cover").into_any_element())
```

In an app that uses `gpui` without gpui-kit, write `use gpui::*;` instead.

Sizing, `object_fit`, rounding, `with_loading`, and `with_fallback` are
GPUI's, so the code after `img(..)` stays as it is. URLs need peko's
`http` feature.

## What changes when you switch

| | GPUI's `img` | `peko_gpui::img` |
| --- | --- | --- |
| The same image in several views | Loaded once | Loaded once |
| Memory | Every image stays until the app removes it, or until its `image_cache(..)` element goes | Up to a byte limit, least recently drawn out first |
| Disk cache | None | With `FileCache` |
| Size in memory | As large as the file | The size you ask for, with `Resize` |
| An image scrolled out of a list | Keeps loading | Its load is skipped, or its download stops |
| Priority | None | Per image, with `Priority` |
| Your own sources | A closure that returns pixels | A source type and a loader, cached like a URL |

## What stays with GPUI's img

- **Strings that aren't URLs.** GPUI reads such a string from the app's
  assets. peko takes every string as a URL. Keep `gpui::img` for bundled
  assets; the two work side by side.
- **SVG.** GPUI draws SVG files. peko doesn't decode them, so keep
  `gpui::img` for icons.
- **Animation.** GPUI plays animated GIF and WebP. peko draws the first
  frame.
- **Pixels you already have.** `Arc<Image>`, `Arc<RenderImage>`, and
  closures stay with `gpui::img`. For encoded bytes, peko has a `Bytes`
  source.
- **HTTP.** GPUI fetches through the app's HTTP client. peko fetches with
  ureq, so the app's proxy and headers don't apply. To use your own
  client, register a `Loader<Url>`.
- **The id.** GPUI's `img` redraws without an id. peko-gpui keeps its
  load in element state, so each image needs an `.id(..)`.
