//! A [`Face`] as the image the toolkit draws. The toolkit draws encoded pictures, so the raw pixels are written into a PNG
//! here: writing a picture needs no trust in it, unlike reading one. Each face is written once and kept, by its pixels, for
//! as long as the window lives; the few faces a person deals with make that small, and [`KEPT`] bounds it anyway.
use crate::Face;
use bytes::Bytes;
use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

/// The most faces kept written.
const KEPT: usize = 128;

thread_local! {
    static WRITTEN: RefCell<HashMap<u64, Bytes>> = RefCell::new(HashMap::new());
}

/// The key and PNG bytes the toolkit's image viewer takes for `face`.
pub(crate) fn source(face: &Face) -> (String, Bytes) {
    let mut hasher = DefaultHasher::new();
    face.side.hash(&mut hasher);
    face.rgba.hash(&mut hasher);
    let id = hasher.finish();
    let bytes = WRITTEN.with(|written| {
        let mut written = written.borrow_mut();
        if let Some(bytes) = written.get(&id) {
            return bytes.clone();
        }
        if written.len() >= KEPT {
            written.clear();
        }
        let bytes = Bytes::from(png(face));
        written.insert(id, bytes.clone());
        bytes
    });
    (format!("face-{id:016x}"), bytes)
}

/// `face` as a PNG file's bytes; empty if it could not be written, which draws nothing.
pub fn png(face: &Face) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, face.side, face.side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&face.rgba));
    if written.is_err() {
        return Vec::new();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_written_as_a_png_once() {
        let face = Face::new(2, vec![255; 16]).unwrap();
        let (key, bytes) = source(&face);
        assert!(bytes.starts_with(b"\x89PNG"));
        assert_eq!(source(&face).0, key);
        assert!(Face::new(2, vec![0; 15]).is_none());
    }
}
