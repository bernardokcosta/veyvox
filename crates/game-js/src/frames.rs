//! Messages: how long each one is, as four bytes, then its text.

use std::io::{self, ErrorKind, Read, Write};

/// The longest message in both directions, in bytes. The sandbox has the same limit.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

/// Where messages come from and go to.
pub(crate) struct Channel {
    input: Box<dyn Read>,
    output: Box<dyn Write>,
}

impl Channel {
    pub(crate) fn new(input: impl Read + 'static, output: impl Write + 'static) -> Self {
        Self {
            input: Box::new(input),
            output: Box::new(output),
        }
    }

    /// The next message. `None` once there are no more.
    pub(crate) fn read(&mut self) -> io::Result<Option<String>> {
        let mut length = [0; 4];
        match self.input.read_exact(&mut length) {
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            read => read?,
        }
        let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
        if length > MAX_FRAME {
            return Err(ErrorKind::InvalidData.into());
        }

        let mut text = vec![0; length];
        self.input.read_exact(&mut text)?;
        String::from_utf8(text)
            .map(Some)
            .map_err(|_| ErrorKind::InvalidData.into())
    }

    pub(crate) fn write(&mut self, text: &str) -> io::Result<()> {
        let length = u32::try_from(text.len()).map_err(|_| ErrorKind::InvalidData)?;
        self.output.write_all(&length.to_le_bytes())?;
        self.output.write_all(text.as_bytes())?;
        self.output.flush()
    }
}
