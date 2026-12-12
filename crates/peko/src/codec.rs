//! Turning images into bytes for the disk and back.

use crate::{BoxError, Image};

/// Decoder: turns the bytes of one format into an [`Image`].
pub trait Decoder: Send + Sync + 'static {
    /// None when `bytes` are not this decoder's format.
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, BoxError>>;
}

/// Encoder: the format images are written in on disk.
pub trait Encoder: Send + Sync + 'static {
    fn encode(&self, image: &Image) -> Result<Vec<u8>, BoxError>;
}

/// Uncompressed pixels: `PEKO_RAW`, width and height (u32 little-endian),
/// then RGBA8. Fast and large; always available.
#[derive(Debug, Clone, Copy, Default)]
pub struct Raw;

const RAW_MAGIC: &[u8; 8] = b"PEKO_RAW";

impl Decoder for Raw {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, BoxError>> {
        let rest = bytes.strip_prefix(RAW_MAGIC)?;
        let size = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(rest.get(at..at + 4)?.try_into().ok()?))
        };
        let image = size(0)
            .zip(size(4))
            .and_then(|(w, h)| Image::new(w, h, rest.get(8..)?.to_vec()));
        Some(image.ok_or_else(|| "truncated raw image".into()))
    }
}

impl Encoder for Raw {
    fn encode(&self, image: &Image) -> Result<Vec<u8>, BoxError> {
        let mut out = Vec::with_capacity(16 + image.rgba().len());
        out.extend_from_slice(RAW_MAGIC);
        out.extend_from_slice(&image.width().to_le_bytes());
        out.extend_from_slice(&image.height().to_le_bytes());
        out.extend_from_slice(image.rgba());
        Ok(out)
    }
}

/// Decoders for the formats read through the `image` crate, each behind
/// its own feature. A format is told by its first bytes.
macro_rules! image_decoder {
    ($(#[$doc:meta])* $name:ident, $feature:literal, $format:ident, $matches:expr) => {
        $(#[$doc])*
        #[cfg(feature = $feature)]
        #[derive(Debug, Clone, Copy, Default)]
        pub struct $name;

        #[cfg(feature = $feature)]
        impl Decoder for $name {
            fn decode(&self, bytes: &[u8]) -> Option<Result<Image, BoxError>> {
                let matches: fn(&[u8]) -> bool = $matches;
                matches(bytes).then(|| decode_image(bytes, image::ImageFormat::$format))
            }
        }
    };
}

image_decoder!(
    /// JPEG (feature `jpeg`, on by default).
    Jpeg,
    "jpeg",
    Jpeg,
    |b| b.starts_with(&[0xff, 0xd8, 0xff])
);
image_decoder!(
    /// WebP, lossy or lossless (feature `webp`, on by default). An
    /// animated WebP gives its first frame.
    WebP,
    "webp",
    WebP,
    |b| b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP"
);
image_decoder!(
    /// GIF (feature `gif`, on by default). An animated GIF gives its
    /// first frame.
    Gif,
    "gif",
    Gif,
    |b| b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")
);
image_decoder!(
    /// BMP (feature `bmp`).
    Bmp,
    "bmp",
    Bmp,
    |b| b.starts_with(b"BM")
);
image_decoder!(
    /// ICO, the largest image in the file (feature `ico`).
    Ico,
    "ico",
    Ico,
    |b| b.starts_with(&[0, 0, 1, 0])
);

#[cfg(any(
    feature = "jpeg",
    feature = "webp",
    feature = "gif",
    feature = "bmp",
    feature = "ico"
))]
fn decode_image(bytes: &[u8], format: image::ImageFormat) -> Result<Image, BoxError> {
    let pixels = image::load_from_memory_with_format(bytes, format)?.into_rgba8();
    Image::new(pixels.width(), pixels.height(), pixels.into_raw())
        .ok_or_else(|| format!("{format:?} size mismatch").into())
}

/// The formats peko can decode, with the feature of each and whether this
/// build has it.
pub(crate) const FORMATS: &[(&str, &str, bool)] = &[
    ("PNG", "png", cfg!(feature = "png")),
    ("JPEG", "jpeg", cfg!(feature = "jpeg")),
    ("WebP", "webp", cfg!(feature = "webp")),
    ("GIF", "gif", cfg!(feature = "gif")),
    ("BMP", "bmp", cfg!(feature = "bmp")),
    ("ICO", "ico", cfg!(feature = "ico")),
];

/// The error for bytes no decoder reads: what this build reads, and the
/// features that add the rest.
pub(crate) fn unknown_format() -> String {
    let list = |on: bool, f: fn(&(&str, &str, bool)) -> String| {
        FORMATS
            .iter()
            .filter(|format| format.2 == on)
            .map(f)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let reads = list(true, |format| format.0.to_owned());
    let missing = list(false, |format| format!("`{}`", format.1));
    match (reads.is_empty(), missing.is_empty()) {
        (false, true) => format!("unknown image format (this build reads {reads})"),
        (false, false) => format!(
            "unknown image format (this build reads {reads}; peko's features {missing} add more)"
        ),
        _ => format!(
            "unknown image format (this build reads none; enable peko's features {missing})"
        ),
    }
}

/// PNG (feature `png`, on by default): any PNG read as RGBA8, written as
/// RGBA8 with fast compression. An animated PNG gives its first frame.
#[cfg(feature = "png")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Png;

#[cfg(feature = "png")]
impl Decoder for Png {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, BoxError>> {
        const SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.starts_with(SIGNATURE).then(|| decode_png(bytes))
    }
}

#[cfg(feature = "png")]
fn decode_png(bytes: &[u8]) -> Result<Image, BoxError> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buffer)?;
    buffer.truncate(frame.buffer_size());
    let rgba = match frame.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("indexed PNG left unexpanded".into()),
    };
    Image::new(frame.width, frame.height, rgba).ok_or_else(|| "PNG size mismatch".into())
}

#[cfg(feature = "png")]
impl Encoder for Png {
    fn encode(&self, image: &Image) -> Result<Vec<u8>, BoxError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(image.rgba())?;
        writer.finish()?;
        Ok(out)
    }
}
