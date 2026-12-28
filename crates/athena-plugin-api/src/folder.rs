//! The file of an extension, put together from what its author has in a folder:
//!
//! ```text
//! extension.toml       the manifest
//! languages/ro.po      its sentences in Romanian, and so on; there may be none
//! picture.png          64 × 64 pixels, eight bits a colour; there may be none
//! ```
use crate::file::{PICTURE_SIDE, Refusal, pack};
use std::{fs, io, path::Path};

/// Puts `module` together with what is in `folder`. The error is for the author.
pub fn file_of(folder: &Path, module: &[u8]) -> Result<Vec<u8>, String> {
    let at = |path: &Path, why: &dyn std::fmt::Display| format!("{}: {why}", path.display());
    let manifest = folder.join("extension.toml");
    let text = fs::read_to_string(&manifest).map_err(|error| at(&manifest, &error))?;
    let mut languages = Vec::new();
    let place = folder.join("languages");
    match fs::read_dir(&place) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(at(&place, &error)),
        Ok(entries) => {
            for entry in entries {
                let path = entry.map_err(|error| at(&place, &error))?.path();
                if path.extension().is_some_and(|ending| ending == "po") {
                    let tag = path.file_stem().unwrap_or_default().to_string_lossy();
                    let text = fs::read_to_string(&path).map_err(|error| at(&path, &error))?;
                    languages.push((tag.into_owned(), text));
                }
            }
        }
    }
    // The same folder gives the same file.
    languages.sort();
    let drawn = folder.join("picture.png");
    let picture = match fs::read(&drawn) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(at(&drawn, &error)),
        Ok(file) => Some(pixels(&file).map_err(|error| at(&drawn, &error))?),
    };
    pack(module, &text, &languages, picture.as_deref()).map_err(|refusal| match refusal {
        Refusal::Manifest(refused) => at(&manifest, &refused),
        other => other.to_string(),
    })
}

/// The pixels of a picture as an extension has them.
fn pixels(file: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = png::Decoder::new(io::Cursor::new(file));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let (width, height) = (reader.info().width, reader.info().height);
    if (width, height) != (PICTURE_SIDE, PICTURE_SIDE) {
        return Err(format!(
            "it is {width} × {height} pixels, not {PICTURE_SIDE} × {PICTURE_SIDE}"
        ));
    }
    let mut data = vec![0; (PICTURE_SIDE * PICTURE_SIDE * 4) as usize];
    let frame = reader
        .next_frame(&mut data)
        .map_err(|error| error.to_string())?;
    match frame.color_type {
        png::ColorType::Rgba => Ok(data),
        // Two bytes each, in the first half.
        png::ColorType::GrayscaleAlpha => {
            let (grey, _) = data[..frame.buffer_size()].as_chunks::<2>();
            Ok(grey
                .iter()
                .flat_map(|&[grey, solid]| [grey, grey, grey, solid])
                .collect())
        }
        other => Err(format!("its colours are {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::Extension;

    const MANIFEST: &str = "extension = 1\nid = \"com.example.a\"\nname = \"A\"\nversion = \"1.0.0\"\nsummary = \"A.\"\n\
        author = \"A\"\n\
        [licence]\nname = \"MIT\"\nlink = \"https://example.com\"\nexplains = \"a\"\nchanges = \"b\"\n\
        [notice]\nexplains = \"a\"\nchanges = \"b\"\n[[page]]\nid = \"a\"\ntitle = \"A\"\n";

    fn drawn(side: u32, colour: png::ColorType, pixel: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, side, side);
        encoder.set_color(colour);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&pixel.repeat((side * side) as usize))
            .unwrap();
        drop(writer);
        file
    }

    #[test]
    fn a_folder_becomes_a_file_and_what_is_wrong_in_it_is_said_with_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| fs::write(folder.path().join(name), bytes).unwrap();
        let module = b"\0asm\x01\0\0\0";
        let wrong = || file_of(folder.path(), module).unwrap_err();
        assert!(wrong().contains("extension.toml"));
        write("extension.toml", MANIFEST.as_bytes());
        assert_eq!(
            Extension::read(&file_of(folder.path(), module).unwrap())
                .unwrap()
                .picture,
            None
        );

        fs::create_dir(folder.path().join("languages")).unwrap();
        write(
            "languages/ro.po",
            b"msgid \"\"\nmsgstr \"\"\n\"Language: ro\\n\"\n\nmsgid \"A\"\nmsgstr \"B\"\n",
        );
        write("languages/messages.pot", b"not one");
        write("picture.png", &drawn(64, png::ColorType::Grayscale, &[7]));
        let extension = Extension::read(&file_of(folder.path(), module).unwrap()).unwrap();
        assert_eq!(
            extension.picture.unwrap()[..8],
            [7, 7, 7, 255, 7, 7, 7, 255]
        );

        write("picture.png", &drawn(32, png::ColorType::Rgb, &[1, 2, 3]));
        assert!(wrong().contains("picture.png: it is 32 × 32"));
        write("picture.png", &drawn(64, png::ColorType::Rgb, &[1, 2, 3]));
        write(
            "languages/fr.po",
            b"msgid \"\"\nmsgstr \"\"\n\"Language: ro\\n\"\n",
        );
        assert!(wrong().contains("fr"));
        write(
            "extension.toml",
            MANIFEST.replace("1.0.0", "one").as_bytes(),
        );
        assert!(wrong().contains("extension.toml: "));
    }
}
