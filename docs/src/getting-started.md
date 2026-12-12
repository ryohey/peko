# Getting started

## Try it

From the repository, fetch a PNG and print its size.

```sh
cargo run --locked -p peko --features http --example load_url -- https://httpbin.org/image/png
```

## Install

```toml
[dependencies]
peko = { version = "0.1", features = ["http"] }
```

## Load an image

Make a pipeline and ask for an image. URLs (with `http`), file paths,
and bytes load without any setup.

```rust,no_run
use peko::Pipeline;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::new();
    let image = pipeline.request("https://example.com/photo.png").wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

A string becomes a `Url` request and a path becomes a `FilePath`. PNG,
JPEG, WebP, and GIF decode by default; see
[Features](introduction.md#features) to add BMP and ICO or to leave
formats out.

## Resize and cache on disk

```rust,no_run
use peko::{FileDisk, Pipeline, Resize};
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::builder()
        .disk(FileDisk::new(PathBuf::from("image-cache"), 512 << 20))
        .build();

    let image = pipeline
        .request(Path::new("photo.png"))
        .resize(Resize::contain(192, 128))
        .wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

The resized image is cached under its own key, so the next launch reads a
small image from disk instead of shrinking the large one again.

`wait()` blocks the thread. To wait without blocking, call `start()` to
get a `Task`, then await it or pass a callback to `on_done`.

## Use it in GPUI

```toml
peko-gpui = "0.1"
```

Call `init` once with the pipeline, then render images by request.

```rust,ignore
peko_gpui::init(cx, pipeline);

peko_gpui::img("https://example.com/avatar.png").id("avatar").size(px(48.))
```

Give every image an `.id(..)`. See [In GPUI](gpui.md) for why.

## Next

If you know expo-image or Kingfisher, see
[Coming from expo-image and Kingfisher](from-mobile.md).

To load images from your own data, such as an archive or a renderer,
write a [request and a loader](loaders.md).
