# peko

peko loads images by URL, path, or a type from your app. It shares
in-flight loads, keeps decoded images in memory, and can keep them on disk.

```rust,ignore
peko_gpui::img(RoomThumbnail { room }).id(("room", i)).size(px(64.))
```

The view names the image and keeps no loading state. Where the picture
comes from, how it's cached, which thread loads it, and what to fall back
on all live behind that value.

Inspired by Kingfisher, SDWebImage, and Nuke.

[Try the live demo](demo/index.html) in your browser. It scrolls through
10,000 images drawn with `peko-gpui` on GPUI's web platform.

## Crates

| Crate | Use it for |
| --- | --- |
| `peko` | Typed image requests, loaders, resizing, and memory and disk caches |
| `peko-gpui` | A GPUI `Img` backed by the same pipeline |

`peko` doesn't depend on GPUI. Command-line tools, background jobs, and
tests use the same pipeline as the app.

## Features

| Feature | Adds | Size in wasm, alone |
| --- | --- | --- |
| `png` (default) | PNG decoding, and PNG for stored images | 131 KB (62 KB gzipped) |
| `jpeg` (default) | JPEG decoding | 205 KB (67 KB) |
| `webp` (default) | WebP decoding, lossy and lossless | 194 KB (72 KB) |
| `gif` (default) | GIF decoding | 78 KB (30 KB) |
| `bmp` | BMP decoding | 79 KB (28 KB) |
| `ico` | ICO decoding, such as favicons | 202 KB (88 KB) |
| `http` | URLs over HTTP and HTTPS with `UrlLoader`, using ureq. Not in the browser | |

The four default formats add 483 KB together (182 KB gzipped) to a
release build for the browser, measured with `opt-level = "z"` and LTO;
formats share code, so the sizes overlap. To pick formats yourself, turn
the defaults off and list the ones you want:

```toml
peko = { version = "0.1", default-features = false, features = ["jpeg", "webp"] }
```

`peko-gpui` decodes whatever its `peko` dependency enables. An animated
GIF, WebP, or PNG shows its first frame. AVIF isn't offered: the `image`
crate decodes it only through the native dav1d library. To read it
anyway, or any other format, add your own `Decoder` with
`PipelineBuilder::decoder`.

For other data, see [cx-query](https://github.com/ryohey/cx-query).
