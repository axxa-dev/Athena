use crate::{light, pack};

/// A colour by lightness, colourfulness and hue, so that moving one changes only what it names (OKLCH).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Oklch {
    /// 0 black, 1 white.
    pub light: f64,
    /// 0 grey; about 0.3 is the most a screen shows.
    pub colourful: f64,
    /// Degrees around the circle of colours, 0 to 360.
    pub hue: f64,
}

impl Oklch {
    /// From `0xRRGGBB`.
    pub fn of(colour: u32) -> Self {
        let [r, g, b] = light(colour);
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
        let b = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
        Self {
            light: 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
            colourful: a.hypot(b),
            hue: b.atan2(a).to_degrees().rem_euclid(360.),
        }
    }

    /// The nearest `0xRRGGBB` a screen shows.
    pub fn colour(self) -> u32 {
        let (sin, cos) = self.hue.to_radians().sin_cos();
        let (a, b) = (self.colourful * cos, self.colourful * sin);
        let l = (self.light + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m = (self.light - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s = (self.light - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        let channels = [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
        ];
        pack(channels.map(|c| 255. * if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1. / 2.4) - 0.055 }))
    }
}

#[test]
fn a_colour_comes_back_from_the_circle_as_it_went_in() {
    for colour in [0x000000, 0xffffff, 0x808080, 0xff0000, 0x00ff00, 0x0000ff, 0x7ccf6b, 0x123456, 0xc0271c] {
        assert_eq!(Oklch::of(colour).colour(), colour, "{colour:06x}");
    }
}
