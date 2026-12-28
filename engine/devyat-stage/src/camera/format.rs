//! Which of the formats of a camera to ask for: up to 1080p at 30, as the presets of the Mac.

const WIDEST: u32 = 1_920;
const TALLEST: u32 = 1_080;
/// Under this it does not look alive. Some cameras give 1080p at 5 when it is not compressed.
const SMOOTH: f64 = 23.9;
const WANTED: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Format {
    /// Its place in the list of the camera.
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub frames_per_second: f64,
    /// It does not have to be decompressed.
    pub is_raw: bool,
}

impl Format {
    fn fits(&self) -> bool {
        self.width <= WIDEST && self.height <= TALLEST
    }

    fn is_smooth(&self) -> bool {
        self.frames_per_second >= SMOOTH
    }

    fn area(&self) -> i64 {
        i64::from(self.width) * i64::from(self.height)
    }

    /// The larger, the better. In order: it fits, it moves, it is large, its rate is close to 30, it is not
    /// compressed.
    fn rank(&self) -> (bool, bool, i64, i64, bool) {
        let area = if self.fits() {
            self.area()
        } else {
            -self.area()
        };
        let distance = ((self.frames_per_second - WANTED).abs() * 100.0).round() as i64;
        (self.fits(), self.is_smooth(), area, -distance, self.is_raw)
    }
}

pub(super) fn choose(formats: &[Format]) -> Option<Format> {
    formats
        .iter()
        .copied()
        .filter(|format| format.width > 0 && format.height > 0)
        .max_by_key(Format::rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(index: u32, width: u32, height: u32, rate: f64, is_raw: bool) -> Format {
        Format {
            index,
            width,
            height,
            frames_per_second: rate,
            is_raw,
        }
    }

    fn chosen(formats: &[Format]) -> Option<u32> {
        choose(formats).map(|format| format.index)
    }

    #[test]
    fn full_hd_at_30_is_the_first_choice() {
        let formats = [
            format(0, 640, 480, 30.0, true),
            format(1, 1_920, 1_080, 5.0, true),
            format(2, 1_920, 1_080, 30.0, false),
            format(3, 1_920, 1_080, 60.0, false),
            format(4, 3_840, 2_160, 30.0, false),
            format(5, 1_280, 720, 30.0, true),
        ];
        assert_eq!(chosen(&formats), Some(2));
    }

    #[test]
    fn a_smaller_one_that_moves_beats_a_slow_one() {
        let formats = [
            format(0, 1_920, 1_080, 5.0, true),
            format(1, 1_280, 720, 29.97, true),
        ];
        assert_eq!(chosen(&formats), Some(1));
    }

    #[test]
    fn between_equals_the_one_that_is_not_compressed() {
        let formats = [
            format(0, 1_280, 720, 30.0, false),
            format(1, 1_280, 720, 30.0, true),
        ];
        assert_eq!(chosen(&formats), Some(1));
    }

    #[test]
    fn a_camera_that_only_has_large_ones_gives_its_smallest() {
        let formats = [
            format(0, 4_096, 2_160, 30.0, false),
            format(1, 2_592, 1_944, 30.0, false),
        ];
        assert_eq!(chosen(&formats), Some(1));
        assert_eq!(chosen(&[]), None);
        assert_eq!(chosen(&[format(0, 0, 0, 30.0, true)]), None);
    }
}
