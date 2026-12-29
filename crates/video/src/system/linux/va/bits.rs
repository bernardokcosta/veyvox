//! Numbers as H.264 writes them, which do not end at whole bytes.

/// Writes numbers one after the other.
#[derive(Debug, Default)]
pub(super) struct Writer {
    bytes: Vec<u8>,
    /// How many bits there are.
    count: usize,
}

impl Writer {
    pub(super) fn bit(&mut self, bit: bool) {
        let place = self.count % 8;
        if place == 0 {
            self.bytes.push(0);
        }
        if let Some(last) = self.bytes.last_mut() {
            *last |= u8::from(bit) << (7 - place);
        }
        self.count += 1;
    }

    /// The last so many bits of a number.
    pub(super) fn bits(&mut self, value: u32, count: u32) {
        for place in (0..count).rev() {
            self.bit(value >> place & 1 == 1);
        }
    }

    /// A number that is short if it is small.
    pub(super) fn number(&mut self, value: u32) {
        let value = u64::from(value) + 1;
        let zeros = value.ilog2();
        for _ in 0..zeros {
            self.bit(false);
        }
        for place in (0..=zeros).rev() {
            self.bit(value >> place & 1 == 1);
        }
    }

    /// Marks the end, up to a whole byte.
    pub(super) fn end(&mut self) {
        self.bit(true);
        while !self.count.is_multiple_of(8) {
            self.bit(false);
        }
    }

    /// The bytes, the last one of which may have fewer bits than are there.
    pub(super) fn finish(self) -> (Vec<u8>, usize) {
        (self.bytes, self.count)
    }
}

/// Reads numbers one after the other.
#[derive(Debug, Clone)]
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    /// How many bits were read.
    pub(super) at: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub(super) fn bit(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1 == 1;
        self.at += 1;
        Some(bit)
    }

    pub(super) fn bits(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0, |value, _| Some(value << 1 | u32::from(self.bit()?)))
    }

    /// The opposite of [`Writer::number`].
    pub(super) fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.bit()? {
            zeros += 1;
        }
        // Longer ones do not fit into what H.264 has numbers for.
        let rest = (zeros < u32::BITS).then(|| self.bits(zeros))??;
        ((1 << zeros) - 1_u32).checked_add(rest)
    }
}

/// Puts something between zeros that could be taken for a start code.
pub(super) fn escape(bytes: &[u8]) -> Vec<u8> {
    let mut escaped = Vec::with_capacity(bytes.len() + 4);
    let mut zeros = 0;
    for &byte in bytes {
        if zeros >= 2 && byte <= 3 {
            escaped.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        escaped.push(byte);
    }
    escaped
}

/// Takes that out again.
pub(super) fn unescape(bytes: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(bytes.len());
    let mut zeros = 0;
    for &byte in bytes {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        plain.push(byte);
    }
    plain
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(0, "1")]
    #[case(1, "010")]
    #[case(2, "011")]
    #[case(3, "00100")]
    #[case(7, "0001000")]
    fn a_number_is_as_long_as_it_is_large(#[case] value: u32, #[case] expected: &str) {
        let mut writer = Writer::default();
        writer.number(value);
        let (bytes, count) = writer.finish();

        let mut reader = Reader::new(&bytes);
        let written: String = (0..count)
            .map(|_| if reader.bit().unwrap() { '1' } else { '0' })
            .collect();
        assert_eq!(written, expected);
        assert_eq!(Reader::new(&bytes).number(), Some(value));
    }

    #[test]
    fn the_end_fills_a_byte() {
        let mut writer = Writer::default();
        writer.bits(0b101, 3);
        writer.end();

        assert_eq!(writer.finish(), (vec![0b1011_0000], 8));
    }

    #[test]
    fn a_number_that_does_not_end_is_none() {
        assert_eq!(Reader::new(&[0; 9]).number(), None);
        assert_eq!(Reader::new(&[0, 1]).number(), None);
    }

    #[test]
    fn nothing_looks_like_a_start_code() {
        let bytes = [0, 0, 1, 0, 0, 0, 0, 3, 0, 0, 9];
        let escaped = escape(&bytes);

        assert_eq!(escaped, [0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 3, 0, 0, 9]);
        assert_eq!(unescape(&escaped), bytes);
    }
}
