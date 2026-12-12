# peko

Load images by URL, path, or a type from your app. peko shares in-flight
loads and keeps decoded images in memory, with an optional disk cache.

Inspired by Kingfisher, SDWebImage, and Nuke. The view names the image.
The pipeline handles loading, resizing, caching, and retry timing.

## Try it

From this repository, fetch a PNG and print its dimensions.

```sh
cargo run --locked -p peko --features http --example load_url -- https://httpbin.org/image/png
```

To use the pipeline in Rust, register a loader once and pass it a request.
The same pipeline also works in command-line tools and background tasks.

```rust,no_run
use peko::{FileLoader, Pipeline, Resize};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::builder().build();
    pipeline.register(FileLoader);
    let image = pipeline
        .request(Path::new("photo.png"))
        .resize(Resize::contain(192, 128))
        .wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

Use `UrlLoader::default()` for URLs. Enable `http` for HTTP and HTTPS,
and `jpeg` for JPEG decoding. PNG is enabled by default.

## Crates

| Crate | Use it for |
| --- | --- |
| [`peko`](https://github.com/ryohey/peko/tree/main/crates/peko) | Typed image requests, loaders, resizing, and memory and disk caches |
| [`peko-gpui`](https://github.com/ryohey/peko/tree/main/crates/peko-gpui) | A GPUI `Img` backed by the same pipeline |

In GPUI, call `peko_gpui::init(cx, pipeline)` once. With `UrlLoader`
registered, a view can render `peko_gpui::img(url).id("cover")`.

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
