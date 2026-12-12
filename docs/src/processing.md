# Image processing

A request's steps change the image after it's decoded and before it's
cached. The most common step is a resize:

```rust,ignore
pipeline.request(url).resize(Resize::cover(192, 128))
```

```rust,ignore
peko_gpui::img_with(url, |request| request.resize(Resize::cover(192, 128)))
```

Steps run in the order they're added, each on the image the one before
made. They're part of the cache key, so the same picture at 192×128 and
at 64×64 are two entries, each kept already processed. A thumbnail grid
then reads small images from disk instead of shrinking large ones every
launch.

## Resizing

`Resize` scales an image to a size in pixels.

| Make it with | The image |
| --- | --- |
| `Resize::contain(w, h)` | Fits inside the size, whole. One side may be shorter |
| `Resize::cover(w, h)` | Fills the size exactly. The overflow is cut off evenly on both sides |
| `Resize::new(w, h, fit)` | Either, by `Fit::Contain` or `Fit::Cover` |

An image smaller than the size keeps its size. To let it grow, add
`.upscale(true)`:

```rust,ignore
request.resize(Resize::contain(512, 512).upscale(true))
```

Ask for the size you draw, in pixels: a 96-point avatar on a 2× display
is `Resize::cover(192, 192)`.

Each output pixel is the average of the source pixels it covers, weighed
by alpha, so clear pixels don't darken the edges. Shrinking a photo to a
thumbnail keeps its detail without the shimmer of nearest-neighbour
scaling.

## Custom processors

For anything else, such as a blur, a tint, rounded corners, or a crop,
write a `Processor`. It has an id and a function from image to image.

```rust
use peko::{Image, Processor};

/// Gray, by the average of red, green and blue.
struct Grayscale;

impl Processor for Grayscale {
    fn id(&self) -> &str {
        "grayscale"
    }

    fn process(&self, image: Image) -> Image {
        let (width, height) = (image.width(), image.height());
        let mut rgba = image.into_rgba();
        for pixel in rgba.chunks_exact_mut(4) {
            let gray = ((pixel[0] as u16 + pixel[1] as u16 + pixel[2] as u16) / 3) as u8;
            pixel[..3].fill(gray);
        }
        Image::new(width, height, rgba).expect("same size")
    }
}
```

Add it to a request with `process`:

```rust,ignore
pipeline.request(url).resize(Resize::cover(192, 128)).process(Grayscale)
```

`Image` is RGBA8 with straight alpha, top row first. `into_rgba` gives
the pixels to change in place, and `Image::new` checks that their length
matches the size.

### The id

The id names the processing in cache keys. Two steps with the same id are
taken to make the same image, so:

- **Put each setting in the id.** A blur of radius 4 is `"blur/4"`, and a
  blur of radius 8 is `"blur/8"`. A processor with settings builds its id
  when it's made and keeps it in a field.
- **Change the id when the output changes.** After a fix to the blur,
  `"blur/4"` becomes `"blur-v2/4"`, and images made before are made again.
- **Don't reuse an id** for different processing in another part of the
  app.

### Processors from closures

`Step::from_fn` makes a step from an id and a closure, for processing that
needs no type of its own:

```rust,ignore
let tint = Step::from_fn("tint/red", |image| tint(image, [255, 0, 0]));
pipeline.request(url).step(tint)
```

## Where processing runs

Steps run on the lane of the source's loader, right after the load,
never on the caller's thread. With `DiskPolicy::Processed`, the default,
the processed image is what's kept on disk, so the steps run once per key.
With `DiskPolicy::Original`, as for URLs, the bytes as downloaded are
kept, and the steps run again each time they're read from disk.

Processing that's slow or that holds a GPU context belongs on a lane of
its own. Give the source a loader whose `lane` names it. See
[Lanes and priority](lanes.md).

## Letting the source help

When the first step is a resize, the loader sees its size as `cx.target`.
A source that can make a small image cheaply, such as a texture with
mips, a PDF page, or a 3D render, can make it near that size and save the
work of decoding at full size. The resize still runs, so the result is
the same either way.

## Steps peko has

| Step | Made by | Does |
| --- | --- | --- |
| `Step::Resize` | `request.resize(Resize)` | Scales to a size, to contain or to cover |
| `Step::Custom` | `request.process(processor)`, `Step::custom`, `Step::from_fn` | Runs a `Processor` of yours |

`Step` is `#[non_exhaustive]`, so steps added later arrive in a minor
release.
