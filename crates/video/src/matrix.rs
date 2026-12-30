//! The two ways to make brightness and colour out of red, green and blue.
//!
//! Pictures in memory are made as in BT.601, those of graphics cards and what is encoded as in
//! BT.709, which is for high definition. Whoever takes one for the other sees greens and reds
//! that are a little wrong. Films can also be made as in BT.2020, or use every number a byte
//! can be.

use crate::{PlanesMut, Size};

/// How much brightness and colour of one way become in the other: each number is so many
/// parts of [`ONE`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Matrix {
    light_of_u: i32,
    light_of_v: i32,
    u_of_u: i32,
    u_of_v: i32,
    v_of_u: i32,
    v_of_v: i32,
}

const ONE: i32 = 1 << SHIFT;
const SHIFT: i32 = 14;
/// What no colour is.
const MIDDLE: i32 = 128;

/// From BT.601 to BT.709.
#[cfg(target_os = "linux")]
pub(crate) const TO_BT709: Matrix = Matrix {
    light_of_u: -1893,
    light_of_v: -3407,
    u_of_u: 16_689,
    u_of_v: 1878,
    v_of_u: 1230,
    v_of_v: 16_799,
};

/// From BT.709 to BT.601.
pub(crate) const TO_BT601: Matrix = Matrix {
    light_of_u: 1627,
    light_of_v: 3141,
    u_of_u: 16_218,
    u_of_v: -1813,
    v_of_u: -1187,
    v_of_v: 16_112,
};

/// From BT.2020 to BT.601. What was made for screens with more colours is paler for it.
const BT2020_TO_BT601: Matrix = Matrix {
    light_of_u: 1888,
    light_of_v: 1690,
    u_of_u: 16_306,
    u_of_v: -976,
    v_of_u: -1378,
    v_of_v: 15_999,
};

/// How the numbers of a picture were made out of red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// As all [`Planes`](crate::Planes) are.
    Bt601,
    /// For high definition.
    Bt709,
    /// For more than that.
    Bt2020,
}

/// Makes a picture in memory what everybody takes it for. `is_full` if its numbers go from 0
/// to 255, and not from 16 to 235.
pub fn to_usual_colours(planes: &mut PlanesMut<'_>, size: Size, written: Written, is_full: bool) {
    if is_full {
        let light: [u8; 256] = std::array::from_fn(|it| narrowed(it, 0, 16, 219));
        let colour: [u8; 256] = std::array::from_fn(|it| narrowed(it, 128, 128, 224));
        for (plane, table) in [
            (&mut *planes.y, &light),
            (&mut *planes.u, &colour),
            (&mut *planes.v, &colour),
        ] {
            for value in plane {
                *value = table[usize::from(*value)];
            }
        }
    }
    match written {
        Written::Bt601 => {}
        Written::Bt709 => TO_BT601.change(planes, size),
        Written::Bt2020 => BT2020_TO_BT601.change(planes, size),
    }
}

/// A number out of 256 as one out of fewer, which begin elsewhere.
fn narrowed(value: usize, middle: i32, new_middle: i32, count: i32) -> u8 {
    let value = i32::try_from(value).unwrap_or_default() - middle;
    byte((value * count + value.signum() * 127) / 255 + new_middle)
}

fn rounded(value: i32) -> i32 {
    (value + ONE / 2) >> SHIFT
}

fn byte(value: i32) -> u8 {
    // The mask changes nothing after the limits, but says so to the compiler.
    u8::try_from(value.clamp(0, 255) & 0xff).unwrap_or_default()
}

impl Matrix {
    /// The colour of some pixels, and how much brighter they are.
    #[inline]
    pub(crate) fn colour(self, u: u8, v: u8) -> (u8, u8, i16) {
        let (u, v) = (i32::from(u) - MIDDLE, i32::from(v) - MIDDLE);
        let light = rounded(self.light_of_u * u + self.light_of_v * v);
        (
            byte(rounded(self.u_of_u * u + self.u_of_v * v) + MIDDLE),
            byte(rounded(self.v_of_u * u + self.v_of_v * v) + MIDDLE),
            // It is less than 50 either way.
            i16::try_from(light).unwrap_or_default(),
        )
    }

    /// Changes a whole picture.
    pub(crate) fn change(self, planes: &mut PlanesMut<'_>, size: Size) {
        let (width, colours) = (size.width as usize, size.colours());
        let lines = planes.y.chunks_mut((2 * planes.y_stride).max(1));
        let lines = lines
            .zip(planes.u.chunks_mut(planes.uv_stride.max(1)))
            .zip(planes.v.chunks_mut(planes.uv_stride.max(1)));
        for ((light, u), v) in lines.take(colours.height as usize) {
            let own = u.iter_mut().zip(v).take(colours.width as usize);
            for (column, (u, v)) in own.enumerate() {
                let by;
                (*u, *v, by) = self.colour(*u, *v);
                let pixels = 2 * column..(2 * column + 2).min(width);
                for line in light.chunks_mut(planes.y_stride.max(1)) {
                    for pixel in &mut line[pixels.clone()] {
                        *pixel = brighter(*pixel, by);
                    }
                }
            }
        }
    }
}

/// How bright a pixel is that becomes so much brighter.
#[inline]
pub(crate) fn brighter(light: u8, by: i16) -> u8 {
    byte(i32::from(light) + i32::from(by))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{MemoryPicture, Picture as _};

    /// How a colour is written if red and blue count for so much of the brightness.
    fn written([red, green, blue]: [f64; 3], of_red: f64, of_blue: f64) -> [f64; 3] {
        let light = of_red * red + (1.0 - of_red - of_blue) * green + of_blue * blue;
        [
            16.0 + 219.0 * light,
            128.0 + 112.0 * (blue - light) / (1.0 - of_blue),
            128.0 + 112.0 * (red - light) / (1.0 - of_red),
        ]
    }

    fn bt601(colour: [f64; 3]) -> [f64; 3] {
        written(colour, 0.299, 0.114)
    }

    fn bt709(colour: [f64; 3]) -> [f64; 3] {
        written(colour, 0.2126, 0.0722)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "all are between 16 and 240"
    )]
    fn changed(matrix: Matrix, [y, u, v]: [f64; 3]) -> [f64; 3] {
        let (u, v, by) = matrix.colour(u.round() as u8, v.round() as u8);
        [brighter(y.round() as u8, by), u, v].map(f64::from)
    }

    #[rstest]
    #[case::white([1.0, 1.0, 1.0])]
    #[case::black([0.0, 0.0, 0.0])]
    #[case::red([1.0, 0.0, 0.0])]
    #[case::green([0.0, 1.0, 0.0])]
    #[case::blue([0.0, 0.0, 1.0])]
    #[case::something([0.7, 0.4, 0.2])]
    fn a_colour_stays_what_it_is(#[case] colour: [f64; 3]) {
        let bt2020 = written(colour, 0.2627, 0.0593);
        let ways = [
            #[cfg(target_os = "linux")]
            (TO_BT709, bt601(colour), bt709(colour)),
            (TO_BT601, bt709(colour), bt601(colour)),
            (BT2020_TO_BT601, bt2020, bt601(colour)),
        ];
        for (matrix, from, to) in ways {
            for (got, meant) in changed(matrix, from).into_iter().zip(to) {
                assert!((got - meant).abs() < 1.6, "{got} instead of {meant}");
            }
        }
    }

    #[test]
    fn a_picture_that_uses_every_number_uses_fewer_after() {
        let size = Size::new(2, 2);
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        planes.y.copy_from_slice(&[0, 255, 128, 1]);
        planes.u.fill(255);
        planes.v.fill(0);
        to_usual_colours(&mut picture.planes_mut(), size, Written::Bt601, true);

        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [16, 235, 126, 17]);
        assert_eq!((planes.u, planes.v), (&[240][..], &[16][..]));
    }

    #[test]
    fn a_whole_picture_is_changed_up_to_its_odd_edges() {
        let size = Size::new(3, 3);
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        planes.y.fill(100);
        planes.u.fill(90);
        planes.v.fill(160);
        TO_BT601.change(&mut picture.planes_mut(), size);

        let (u, v, by) = TO_BT601.colour(90, 160);
        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [brighter(100, by); 9]);
        assert_eq!((planes.u, planes.v), (&[u; 4][..], &[v; 4][..]));
    }
}
