# peko

[![crates.io](https://img.shields.io/crates/v/peko.svg)](https://crates.io/crates/peko)
[![docs.rs](https://img.shields.io/docsrs/peko)](https://docs.rs/peko)
[![CI](https://github.com/ryohey/peko/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ryohey/peko/actions/workflows/ci.yml)

Images for GPUI apps, by URL, path, or a type from your app. peko shares
in-flight loads and keeps decoded images in memory, with an optional disk
cache. An image scrolled out of view stops its load.

Inspired by Kingfisher, SDWebImage, and Nuke.

[Open the live demo](https://ryohey.github.io/peko/demo/) to scroll through
10,000 images in your browser.

## Use it in GPUI

```toml
[dependencies]
peko = { version = "0.1", features = ["http"] }
peko-gpui = "0.1"
```

peko-gpui builds on Zed's [`gpui`](https://crates.io/crates/gpui) 0.3, the
same crate gpui-kit 1.0 uses, so it works in gpui-kit apps too.

Call `init` once when the app starts, then use peko's `img` in place of
GPUI's.

```rust,ignore
use gpui::*;
use peko_gpui::img; // in place of gpui's img

peko_gpui::init(cx, peko::Pipeline::new());

img("https://example.com/cover.png")
    .id("cover")
    .size(px(96.))
    .object_fit(ObjectFit::Cover)
```

`img` returns GPUI's own `Img`, so sizing, fit, `with_loading`, and
`with_fallback` work as with `gpui::img`. Give each image an `.id(..)`.
In a gpui-kit app, `use gpui_kit::*;` takes the place of `use gpui::*;`. See
[Coming from gpui-kit's img](https://ryohey.github.io/peko/from-gpui-img.html).
To ask for a size or a priority, use `img_with`:

```rust,ignore
peko_gpui::img_with(url, |request| request.resize(Resize::cover(96, 96))).id(("avatar", i))
```

To show images of your app's own, such as a picture inside an archive,
give them a source type and a loader. See
[Sources and loaders](https://ryohey.github.io/peko/loaders.html).

## Features

Each image format is a feature, so you can leave out the ones you don't
need.

| Feature | Adds |
| --- | --- |
| `png`, `jpeg`, `webp`, `gif` (default) | Decoding of each format. An animated image shows its first frame |
| `bmp`, `ico` | Decoding of BMP and ICO |
| `http` | HTTP and HTTPS URLs with `UrlLoader`. Not in the browser |

To pick formats yourself, turn the defaults off:

```toml
peko = { version = "0.1", default-features = false, features = ["jpeg", "webp"] }
```

## Guides

- [Pipeline](https://ryohey.github.io/peko/pipeline.html), [Requests and tasks](https://ryohey.github.io/peko/requests.html)
- [Image processing](https://ryohey.github.io/peko/processing.html), including processors of your own
- [Image formats](https://ryohey.github.io/peko/formats.html), [Caching](https://ryohey.github.io/peko/caching.html)
- [Coming from gpui-kit's img](https://ryohey.github.io/peko/from-gpui-img.html)
- [Coming from expo-image](https://ryohey.github.io/peko/from-expo-image.html)
- [Coming from Kingfisher](https://ryohey.github.io/peko/from-kingfisher.html)
- [In the browser](https://ryohey.github.io/peko/browser.html)
- [Design notes](https://github.com/ryohey/peko/blob/main/DESIGN.md)

## Crates

| Crate | Use it for |
| --- | --- |
| [`peko-gpui`](https://github.com/ryohey/peko/tree/main/crates/peko-gpui) | GPUI's `Img`, backed by a peko pipeline |
| [`peko`](https://github.com/ryohey/peko/tree/main/crates/peko) | Sources, loaders, processing, and memory and disk caches |

`peko` doesn't depend on GPUI, so tests and background jobs can use the
same pipeline. For typed data queries, see
[cx-query](https://github.com/ryohey/cx-query).

## Development

Linux is the primary CI platform. CI also tests the workspace on Windows.
See [Contributing](https://github.com/ryohey/peko/blob/main/CONTRIBUTING.md) for local checks and
[GitHub Actions](https://github.com/ryohey/peko/actions) for CI runs.

## License

Available under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE).
