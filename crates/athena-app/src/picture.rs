//! Reading a picture file the person chose on this computer into a square picture of [`SIDE`] pixels.
//!
//! As in Peersus, the file is the person's own, and is still held to bounds, because a small file can announce an
//! enormous picture: its size on disk is bounded before it is read, a link is not followed, the sides it announces are
//! read from its header and refused before a pixel is decoded, and the decoder's own limits stay on behind that. Only PNG
//! and JPEG are read, told by their first bytes and not by the file's name. Pictures from other devices never come here:
//! they travel as pixels (see `athena_api::card`).
use image::{ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};
use std::io::{Cursor, Read};
use std::path::Path;

/// The side of a profile picture as it is kept.
pub const SIDE: u32 = crate::profile::SIDE;
/// Largest file read, in bytes.
pub const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Longest side a picture may announce before it is decoded.
pub const MAX_DECLARED_EDGE: u32 = 12_000;
/// Most bytes the decoded pixels may take: about 25 megapixels.
pub const MAX_DECODED_BYTES: u64 = 100 * 1024 * 1024;

/// Why a file was not made a picture, in words for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Unreadable,
    FileTooLarge,
    NotAPicture,
    PictureTooLarge,
    Damaged,
}

impl Refused {
    pub fn words(self) -> &'static str {
        match self {
            Self::Unreadable => "That file could not be read.",
            Self::FileTooLarge => "That file is too large to be a profile picture.",
            Self::NotAPicture => "Choose a PNG or a JPEG picture.",
            Self::PictureTooLarge => "That picture is too large to use.",
            Self::Damaged => "That picture could not be read.",
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.words())
    }
}

/// The picture in the file at `path`: its middle square, [`SIDE`] pixels across, straight RGBA.
pub fn read(path: &Path) -> Result<Vec<u8>, Refused> {
    decode(&read_bounded(path)?)
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, Refused> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A link is refused, so what is read is the file that was chosen.
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    let file = options.open(path).map_err(|_| Refused::Unreadable)?;
    let meta = file.metadata().map_err(|_| Refused::Unreadable)?;
    if !meta.is_file() {
        return Err(Refused::Unreadable);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(Refused::FileTooLarge);
    }
    let mut bytes = Vec::new();
    // One byte past the limit, so a file that grew since it was measured is still seen to be over.
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Refused::Unreadable)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Refused::FileTooLarge);
    }
    Ok(bytes)
}

fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(ImageFormat::Jpeg),
        _ => None,
    }
}

/// Whether a JPEG holds the end marker of its own picture: segments are stepped over by their lengths up to the
/// compressed data, so a thumbnail inside a segment is not taken for the end. A JPEG cut short is otherwise "decoded"
/// with its missing part grey.
fn holds_jpeg_end(bytes: &[u8]) -> bool {
    let mut at = 2;
    loop {
        if bytes.get(at) != Some(&0xff) {
            return false;
        }
        while bytes.get(at + 1) == Some(&0xff) {
            at += 1;
        }
        let Some(&code) = bytes.get(at + 1) else {
            return false;
        };
        match code {
            0xda => {
                let Some(length) = bytes.get(at + 2..at + 4) else {
                    return false;
                };
                let data = at + 2 + usize::from(u16::from_be_bytes([length[0], length[1]]));
                return bytes
                    .get(data..)
                    .is_some_and(|rest| rest.windows(2).any(|pair| pair == [0xff, 0xd9]));
            }
            0x00 | 0x01 | 0xd0..=0xd8 => at += 2,
            0xd9 => return false,
            _ => {
                let Some(length) = bytes.get(at + 2..at + 4) else {
                    return false;
                };
                at += 2 + usize::from(u16::from_be_bytes([length[0], length[1]]));
            }
        }
    }
}

/// Decode `bytes` into the kept square, having read what they announce first and refused what is too large.
pub fn decode(bytes: &[u8]) -> Result<Vec<u8>, Refused> {
    let format = format_of(bytes).ok_or(Refused::NotAPicture)?;
    if format == ImageFormat::Jpeg && !holds_jpeg_end(bytes) {
        return Err(Refused::Damaged);
    }
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .map_err(|_| Refused::Damaged)?
        .dimensions();
    let announced = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|p| p.checked_mul(4));
    if width == 0
        || height == 0
        || width > MAX_DECLARED_EDGE
        || height > MAX_DECLARED_EDGE
        || announced.is_none_or(|bytes| bytes > MAX_DECODED_BYTES)
    {
        return Err(Refused::PictureTooLarge);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECLARED_EDGE);
    limits.max_image_height = Some(MAX_DECLARED_EDGE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let image = reader.decode().map_err(|error| match error {
        image::ImageError::Limits(_) => Refused::PictureTooLarge,
        _ => Refused::Damaged,
    })?;
    let side = width.min(height);
    let square = image.crop_imm((width - side) / 2, (height - side) / 2, side, side);
    Ok(square
        .resize_exact(SIDE, SIDE, FilterType::Triangle)
        .into_rgba8()
        .into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let mut out = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_wide_picture_keeps_its_middle_square() {
        let pixels = decode(&png(400, 200)).unwrap();
        assert_eq!(pixels.len(), (SIDE * SIDE * 4) as usize);
        // The left edge of the middle square is still red, the right edge blue.
        assert_eq!(&pixels[..3], &[255, 0, 0]);
        let last = pixels.len() - 4;
        assert_eq!(&pixels[last..last + 3], &[0, 0, 255]);
    }

    #[test]
    fn what_is_not_a_picture_or_too_large_is_refused() {
        assert_eq!(decode(b"GIF89a....").unwrap_err(), Refused::NotAPicture);
        let mut cut = png(64, 64);
        cut.truncate(cut.len() / 2);
        assert_eq!(decode(&cut).unwrap_err(), Refused::Damaged);
        assert_eq!(
            decode(&[0xff, 0xd8, 0xff, 0xe0]).unwrap_err(),
            Refused::Damaged
        );
        // A header that announces more than is allowed is refused before any pixel is decoded.
        let mut huge = png(1, 1);
        huge[16..20].copy_from_slice(&(MAX_DECLARED_EDGE + 1).to_be_bytes());
        assert!(decode(&huge).is_err());
    }

    #[test]
    fn a_link_is_not_followed() {
        let directory = tempfile::tempdir().unwrap();
        let real = directory.path().join("real.png");
        std::fs::write(&real, png(8, 8)).unwrap();
        assert!(read(&real).is_ok());
        #[cfg(unix)]
        {
            let link = directory.path().join("link.png");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            assert_eq!(read(&link).unwrap_err(), Refused::Unreadable);
        }
    }
}
