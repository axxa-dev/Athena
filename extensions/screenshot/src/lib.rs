//! A picture of a phone's screen. The phone gives it as a PNG file: that is what is saved, and what is looked at is made of it
//! here, smaller.
use athena::{Button, Call, Does, Kind, Page, Part, Said, Screen, Tone, sentence};
use png::{ColorType, Decoder, Transformations};
use std::io::Cursor;

/// The most pixels that are shown: more than there is room for on a page would only take time.
const MOST_SHOWN: usize = 1 << 20;

struct Screenshot {
    /// The file and the picture to look at. The error is why there is none.
    taken: Result<(Vec<u8>, Small), Said>,
}

/// A picture made smaller.
#[derive(Debug, PartialEq)]
struct Small {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

athena::extension!(Screenshot);

impl Page for Screenshot {
    fn open(_: &str, _: Option<Kind>) -> Self {
        Self { taken: take() }
    }

    fn heard(&mut self, _: Call) {
        self.taken = take();
    }

    fn screen(&self) -> Screen {
        let mut screen = Screen::default();
        let again = Button::new(sentence!("Take another"), Does::Tell("again".into()));
        match &self.taken {
            Ok((file, small)) => {
                let file = screen.put(file);
                let rgba = screen.put(&small.rgba);
                let save = Does::Save {
                    name: "screenshot.png".into(),
                    file,
                };
                screen.parts = vec![
                    Part::Buttons(vec![Button::new(sentence!("Save"), save).main(), again]),
                    Part::Picture {
                        width: small.width as u32,
                        height: small.height as u32,
                        rgba,
                        title: sentence!("The screen of the phone").into(),
                    },
                ];
            }
            Err(why) => {
                screen.parts = vec![
                    Part::Note {
                        tone: Tone::Bad,
                        text: why.clone(),
                    },
                    Part::Buttons(vec![again.main()]),
                ];
            }
        }
        screen
    }
}

fn take() -> Result<(Vec<u8>, Small), Said> {
    let ran = athena::run("screencap", &["-p"]).map_err(athena::why)?;
    if ran.cut {
        return Err(sentence!("The picture is larger than Athena carries.").into());
    }
    match smaller(&ran.output, MOST_SHOWN) {
        Ok(small) => Ok((ran.output, small)),
        Err(_) if !ran.went_well() || ran.output.is_empty() => {
            Err(match ran.complaint().as_str() {
                "" => sentence!("The phone took no picture. An app can forbid it.").into(),
                why => sentence!("The phone says: {reason}", reason = why).into(),
            })
        }
        Err(error) => Err(sentence!(
            "What the phone gave is no picture: {reason}",
            reason = error.to_string()
        )
        .into()),
    }
}

/// A PNG as a picture of at most `most` pixels, each the average of a square of its own. A row at a time: all of a large
/// screen is more than there has to be room for.
fn smaller(file: &[u8], most: usize) -> Result<Small, png::DecodingError> {
    let mut decoder = Decoder::new(Cursor::new(file));
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let (across, down) = (reader.info().width as usize, reader.info().height as usize);
    let step = (1..)
        .find(|step| (across / step).max(1) * (down / step).max(1) <= most)
        .unwrap_or(1);
    let (width, height) = ((across / step).max(1), (down / step).max(1));
    let channels = match reader.output_color_type().0 {
        ColorType::GrayscaleAlpha => 2,
        _ => 4,
    };
    let mut rgba = Vec::with_capacity(width * height * 4);
    let mut sums = vec![[0u32; 4]; width];
    for line in 0..height * step.min(down) {
        let Some(row) = reader.next_row()? else { break };
        for (square, sum) in row.data().chunks(channels * step).zip(&mut sums) {
            for pixel in square.chunks_exact(channels) {
                // Of a grey one the three are the same.
                let [red, green, blue] = if channels == 2 {
                    [pixel[0]; 3]
                } else {
                    [pixel[0], pixel[1], pixel[2]]
                };
                for (sum, value) in sum.iter_mut().zip([red, green, blue, pixel[channels - 1]]) {
                    *sum += u32::from(value);
                }
            }
        }
        if (line + 1) % step == 0 {
            let count = (step * step.min(across)) as u32;
            rgba.extend(sums.iter().flatten().map(|sum| (sum / count) as u8));
            sums.fill([0; 4]);
        }
    }
    rgba.resize(width * height * 4, 0);
    Ok(Small {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena::{Ran, trial};

    fn file(width: u32, height: u32, colour: ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
        file
    }

    #[test]
    fn a_picture_is_made_smaller_square_by_square() {
        // Four squares of two by two: red, green, blue, and one half black and half white. The fifth column is left over.
        let (red, green, blue) = ([200, 0, 0], [0, 200, 0], [0, 0, 200]);
        let (black, white, over) = ([0; 3], [254; 3], [9; 3]);
        let rows = [
            [red, red, green, green, over],
            [red, red, green, green, over],
            [blue, blue, black, white, over],
            [blue, blue, white, black, over],
        ];
        let file = file(5, 4, ColorType::Rgb, rows.as_flattened().as_flattened());
        let small = smaller(&file, 4).unwrap();
        assert_eq!((small.width, small.height), (2, 2));
        assert_eq!(
            small.rgba,
            [
                200, 0, 0, 255, 0, 200, 0, 255, 0, 0, 200, 255, 127, 127, 127, 255
            ]
        );
        assert_eq!(smaller(&file, 20).unwrap().rgba.len(), 5 * 4 * 4);
        assert!(smaller(b"Error: no display", 4).is_err());
    }

    #[test]
    fn a_grey_one_and_a_thin_one_are_whole_too() {
        let grey = smaller(&file(2, 1, ColorType::Grayscale, &[7, 9]), 100).unwrap();
        assert_eq!(grey.rgba, [7, 7, 7, 255, 9, 9, 9, 255]);
        let thin = smaller(&file(1, 6, ColorType::Grayscale, &[1, 3, 5, 7, 9, 11]), 3).unwrap();
        assert_eq!((thin.width, thin.height, thin.rgba.len()), (1, 3, 12));
        assert_eq!([thin.rgba[0], thin.rgba[4], thin.rgba[8]], [2, 6, 10]);
    }

    #[test]
    fn what_is_saved_is_the_file_of_the_phone_and_no_picture_is_told_of() {
        let taken = file(2, 2, ColorType::Rgb, &[5; 12]);
        let output = taken.clone();
        let page: Screenshot = trial::open(
            "screenshot",
            Some(Kind::Phone),
            move |program, arguments| {
                assert_eq!((program, arguments), ("screencap", &["-p".to_owned()][..]));
                Ran {
                    code: Some(0),
                    output: output.clone(),
                    error: "[Warning] two screens".into(),
                    cut: false,
                }
            },
        );
        let screen = page.screen();
        assert_eq!(screen.check(), Ok(()));
        let Part::Buttons(buttons) = &screen.parts[0] else {
            panic!()
        };
        let Does::Save { file, .. } = &buttons[0].does else {
            panic!()
        };
        assert_eq!(screen.piece(*file), Some(taken.as_slice()));
        let refused: Screenshot = trial::open("screenshot", Some(Kind::Phone), |_, _| Ran {
            code: Some(1),
            error: "Failed to take screenshot. Status: -1".into(),
            ..Ran::default()
        });
        let Part::Note { text, .. } = &refused.screen().parts[0] else {
            panic!()
        };
        assert_eq!(
            text.to_string(),
            "The phone says: Failed to take screenshot. Status: -1"
        );
    }
}
