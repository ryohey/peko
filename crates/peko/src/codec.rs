//! Turning images into bytes for the disk and back.

use crate::{Image, LoadError};

/// Reads one format.
pub trait Decoder: Send + Sync + 'static {
    /// None when `bytes` are not this decoder's format.
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, LoadError>>;
}

/// Writes images stored on disk.
pub trait Encoder: Send + Sync + 'static {
    fn encode(&self, image: &Image) -> Result<Vec<u8>, LoadError>;
}

/// Uncompressed pixels: `PEKO_RAW`, width and height (u32 little-endian),
/// then RGBA8. Fast and large; always available.
#[derive(Debug, Clone, Copy, Default)]
pub struct Raw;

const RAW_MAGIC: &[u8; 8] = b"PEKO_RAW";

impl Decoder for Raw {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, LoadError>> {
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
    fn encode(&self, image: &Image) -> Result<Vec<u8>, LoadError> {
        let mut out = Vec::with_capacity(16 + image.rgba().len());
        out.extend_from_slice(RAW_MAGIC);
        out.extend_from_slice(&image.width().to_le_bytes());
        out.extend_from_slice(&image.height().to_le_bytes());
        out.extend_from_slice(image.rgba());
        Ok(out)
    }
}

/// JPEG decoded to RGBA8.
#[cfg(feature = "jpeg")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Jpeg;

#[cfg(feature = "jpeg")]
impl Decoder for Jpeg {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, LoadError>> {
        bytes.starts_with(&[0xff, 0xd8, 0xff]).then(|| {
            let pixels =
                image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)?.into_rgba8();
            Image::new(pixels.width(), pixels.height(), pixels.into_raw())
                .ok_or_else(|| "JPEG size mismatch".into())
        })
    }
}

/// PNG: any PNG read as RGBA8, written as RGBA8 with fast compression.
#[cfg(feature = "png")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Png;

#[cfg(feature = "png")]
impl Decoder for Png {
    fn decode(&self, bytes: &[u8]) -> Option<Result<Image, LoadError>> {
        const SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.starts_with(SIGNATURE).then(|| decode_png(bytes))
    }
}

#[cfg(feature = "png")]
fn decode_png(bytes: &[u8]) -> Result<Image, LoadError> {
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
    fn encode(&self, image: &Image) -> Result<Vec<u8>, LoadError> {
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
