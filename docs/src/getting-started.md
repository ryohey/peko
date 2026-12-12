# Getting started

## Install

```toml
[dependencies]
peko = { version = "0.1", features = ["http"] }
peko-gpui = "0.1"
```

`http` lets peko load URLs. PNG, JPEG, WebP, and GIF decode by default;
see [Image formats](formats.md) to add BMP and ICO or to leave formats
out.

## Show an image in GPUI

Call `init` once with a pipeline when the app starts, then render images
by URL, path, or a source of your own.

```rust,ignore
use gpui::*;
use peko_gpui::img; // in place of gpui's img

peko_gpui::init(cx, peko::Pipeline::new());

img("https://example.com/avatar.png").id("avatar").size(px(48.))
```

Give every image an `.id(..)`. See [GPUI](gpui.md) for why. To ask for
a size, use `img_with`:

```rust,ignore
peko_gpui::img_with(url, |request| request.resize(Resize::cover(96, 96))).id(("avatar", i))
```

## Without GPUI

The pipeline works on its own too, in tests or background jobs. Make a
pipeline and ask for an image. URLs (with `http`), file paths,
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

A string becomes a `Url` source and a path becomes a `FilePath`.

### Resize and cache on disk

```rust,no_run
use peko::{FileCache, Pipeline, Resize};
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::builder()
        .disk(FileCache::new(PathBuf::from("image-cache"), 512 << 20))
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

## Next

If you use GPUI's `img` today, see
[Coming from gpui-kit's img](from-gpui-img.md). If you know expo-image or
Kingfisher, see [Coming from expo-image](from-expo-image.md) or
[Coming from Kingfisher](from-kingfisher.md).

To load images from your own data, such as an archive or a renderer,
write a [source and a loader](loaders.md). To see how the parts fit,
read [Pipeline](pipeline.md) and [Requests and tasks](requests.md).
