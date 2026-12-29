//! WebRTC counts samples in whole numbers, everything else here in parts of one.

const FULL: f32 = 32_768.0;

/// Writes samples as WebRTC takes them. What is too loud is cut off.
pub(crate) fn to_whole(from: &[f32], to: &mut [i16]) {
    for (to, from) in to.iter_mut().zip(from) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a cast stops at the ends, and no number becomes silence"
        )]
        let sample = (from * FULL).round() as i16;
        *to = sample;
    }
}

/// Writes samples as WebRTC gave them.
pub(crate) fn from_whole(from: &[i16], to: &mut [f32]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to = f32::from(*from) / FULL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_come_back_and_stay_within_their_range() {
        let whole = [0, 1, -1, i16::MAX, i16::MIN];
        let (mut parts, mut back) = ([0.0; 5], [0; 5]);
        from_whole(&whole, &mut parts);
        to_whole(&parts, &mut back);
        assert_eq!(back, whole);

        let mut loud = [0; 3];
        to_whole(&[2.0, -2.0, f32::NAN], &mut loud);
        assert_eq!(loud, [i16::MAX, i16::MIN, 0]);
    }
}
