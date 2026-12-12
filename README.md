# peko

[![crates.io](https://img.shields.io/crates/v/peko.svg)](https://crates.io/crates/peko)
[![docs.rs](https://img.shields.io/docsrs/peko)](https://docs.rs/peko)
[![CI](https://github.com/ryohey/peko/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ryohey/peko/actions/workflows/ci.yml)

Load images by URL, path, or a type from your app. peko shares in-flight
loads and keeps decoded images in memory, with an optional disk cache.

Inspired by Kingfisher, SDWebImage, and Nuke. The view names the image.
The pipeline handles loading, resizing, caching, and retry timing.

## Try it

From this repository, fetch a PNG and print its dimensions.

```sh
cargo run --locked -p peko --features http --example load_url -- https://httpbin.org/image/png
```

To use the pipeline in Rust, pass it a request. File paths and bytes load
without setup, and URLs too with the `http` feature. The same pipeline
also works in command-line tools and background tasks.

```rust,no_run
use peko::{Pipeline, Resize};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::new();
    let image = pipeline
        .request(Path::new("photo.png"))
        .resize(Resize::contain(192, 128))
        .wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

Enable `http` to load HTTP and HTTPS URLs. PNG, JPEG, WebP, and GIF
decode by default, and BMP and ICO with their features. Each format is a
feature, so you can leave out the ones you don't need. If you know expo-image or Kingfisher,
[Coming from expo-image and Kingfisher](https://ryohey.github.io/peko/from-mobile.html)
maps their names to the ones here.

## Crates

| Crate | Use it for |
| --- | --- |
| [`peko`](https://github.com/ryohey/peko/tree/main/crates/peko) | Typed image requests, loaders, resizing, and memory and disk caches |
| [`peko-gpui`](https://github.com/ryohey/peko/tree/main/crates/peko-gpui) | A GPUI `Img` backed by the same pipeline |

In GPUI, call `peko_gpui::init(cx, pipeline)` once. With the `http`
feature, a view can render `peko_gpui::img(url).id("cover")`.

See [the design notes](https://github.com/ryohey/peko/blob/main/DESIGN.md) for custom loaders, disk storage, and
why peko grew out of a thumbnail grid. For typed data queries, see
[cx-query](https://github.com/ryohey/cx-query).

## Development

Linux is the primary CI platform. CI also tests the workspace on Windows.
See [Contributing](https://github.com/ryohey/peko/blob/main/CONTRIBUTING.md) for local checks and
[GitHub Actions](https://github.com/ryohey/peko/actions) for CI runs.

## License

Available under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE).
