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

/// A tiny version of a picture: drawn large, it is a soft blur (the song's background).
pub fn tiny(bytes: &[u8]) -> Option<Arc<Raw>> {
    let img = image::load_from_memory(bytes).ok()?;
    Some(Arc::new(to_raw(img.thumbnail(10, 10))))
}
