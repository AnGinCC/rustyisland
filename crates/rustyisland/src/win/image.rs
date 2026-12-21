//! Pictures from Windows (a cover, an app's logo or icon) as plain pixel data the view can turn into GPUI images.

use std::sync::Arc;

use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

/// BGRA, premultiplied alpha not applied (GPUI takes straight BGRA like the rest of its images).
#[derive(Debug)]
pub struct Raw {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// All the bytes behind a stream reference (the file a thumbnail is).
pub fn read_stream<T: windows::core::Interface>(r: &T) -> Option<Vec<u8>> {
    let r: IRandomAccessStreamReference = r.cast().ok()?;
    let stream = r.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 16 * 1024 * 1024 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn to_raw(img: image::DynamicImage) -> Raw {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Raw { w, h, bgra }
}

/// A picture file (PNG, JPEG, ...) as pixels, no bigger than `max` px on a side.
pub fn decode(bytes: &[u8], max: u32) -> Option<Arc<Raw>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    Some(Arc::new(to_raw(img)))
}

/// A soft copy of a picture, to be drawn large behind the player: small, then blurred hard, so that stretched over the panel it is a
/// smooth wash of the cover's colours and not blocks.
pub fn tiny(bytes: &[u8]) -> Option<Arc<Raw>> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.thumbnail(64, 64).to_rgba8();
    let blurred = image::imageops::blur(&small, 5.0);
    Some(Arc::new(to_raw(image::DynamicImage::ImageRgba8(blurred))))
}

/// Extracts a luminous accent RGB (`0xRRGGBB`) from encoded album artwork for tinting the seekbar.
pub fn accent(bytes: &[u8]) -> Option<u32> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.thumbnail(32, 32).to_rgba8();
    let (w, h) = small.dimensions();
    island_core::color::accent_from_rgba(w, h, small.as_raw())
}

/// Top-left and top-right RGB colors of a blurred cover `Raw` for seamless concave notch ears.
pub fn edge_colors(blur: &Raw) -> Option<(u32, u32)> {
    island_core::color::top_edge_colors_bgra(blur.w, blur.h, &blur.bgra)
}

/// True when an icon image has non-empty dimensions and at least one visible pixel.
pub fn has_visible_pixels(raw: &Raw) -> bool {
    raw.w > 0 && raw.h > 0 && raw.bgra.chunks_exact(4).any(|px| px[3] > 16)
}
