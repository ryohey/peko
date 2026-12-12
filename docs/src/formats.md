# Image formats

A `Decoder` turns the bytes of one format into an `Image`. An `Encoder`
writes images for the disk cache. Each format is a cargo feature, so an
app builds only the decoders it uses.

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
release build for the browser, measured with `opt-level = "z"` and LTO.
Formats share code, so the sizes overlap. To pick formats yourself, turn
the defaults off and list the ones you want:

```toml
peko = { version = "0.1", default-features = false, features = ["jpeg", "webp"] }
```

`peko-gpui` decodes whatever its `peko` dependency enables.

## How a format is found

Each decoder looks at the first bytes and says whether they're its
format. The pipeline asks its decoders in turn and the first that knows
the bytes decodes them. Bytes no decoder knows fail with an error that
lists the formats this build reads and the features that add the others.

| Decoder | Feature | Reads |
| --- | --- | --- |
| `Png` | `png` | Any PNG, as RGBA8. An animated PNG gives its first frame |
| `Jpeg` | `jpeg` | JPEG |
| `WebP` | `webp` | Lossy and lossless WebP. An animated WebP gives its first frame |
| `Gif` | `gif` | GIF. An animated GIF gives its first frame |
| `Bmp` | `bmp` | BMP |
| `Ico` | `ico` | The largest image in an ICO file |
| `Raw` | Always | peko's own uncompressed format |

## Add a decoder

For a format peko doesn't read, write a `Decoder` and add it with
`PipelineBuilder::decoder`. Decoders you add are asked before the ones
already there, so one can also take over a format peko reads.

```rust,ignore
use peko::{BoxError, Decoder, Image};

struct Qoi;

impl Decoder for Qoi {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, BoxError>> {
        if !bytes.starts_with(b"qoif") {
            return None;
        }
        Some(decode_qoi(bytes))
    }
}

let pipeline = Pipeline::builder().decoder(Qoi).build();
```

Return `None` when the bytes aren't yours, and `Some(Err(..))` when they
are but are broken. A decoder runs on the lane of the loader that gave
the bytes.

A loader can also give `Loaded::Image` with pixels it decoded itself.
That suits a format only one source type has.

## The format on disk

With `DiskPolicy::Processed`, the processed image is written by the
pipeline's encoder.

| Encoder | Writes | Choose it for |
| --- | --- | --- |
| `Png` (default with `png`) | PNG with fast compression | Small files |
| `Raw` (default without `png`) | Uncompressed RGBA8 | The fastest reads, at four bytes a pixel |

```rust,ignore
let pipeline = Pipeline::builder().encoder(peko::Raw).disk(disk).build();
```

An `Encoder` of your own can write any format a decoder of the pipeline
reads back. Changing the encoder doesn't invalidate the disk: older files
are still read as long as a decoder knows them.

## Not offered

- **AVIF.** The `image` crate decodes it only through the native dav1d
  library. Add your own `Decoder` to read it anyway.
- **Animation.** GIF, WebP, and PNG animations show their first frame.
- **SVG.** Write a loader that renders it, using `cx.target` for the
  size. See [Sources and loaders](loaders.md).
