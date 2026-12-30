//! A camera as the kernel has it, through V4L2.
//!
//! The types are those of `linux/videodev2.h` on computers of 64 bits.

use std::{
    fs::File,
    io,
    os::fd::{AsFd, BorrowedFd},
    path::Path,
};

use rustix::{
    fs::{Mode as Access, OFlags, open},
    io::Errno,
    ioctl::{Opcode, Setter, Updater, ioctl, opcode},
};

/// Whoever gives pictures.
pub(super) const CAPTURE: u32 = 1;
/// The pictures are in memory of the kernel that is opened.
const MAPPED: u32 = 1;
/// Each picture has all lines.
const ALL_LINES: u32 = 1;

/// What a device can do.
const CAN_CAPTURE: u32 = 1;
const CAN_STREAM: u32 = 0x0400_0000;
/// What it can do is said for this device alone, not for all of the same camera.
const SAYS_ITS_OWN: u32 = 0x8000_0000;

/// How sizes and rates are said: each one, or from where to where.
const EACH: u32 = 1;

/// `struct v4l2_capability`.
#[repr(C)]
#[derive(Default)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [[u8; 16]; 2],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

/// `struct v4l2_fmtdesc`.
#[repr(C)]
#[derive(Default)]
struct FormatAbout {
    index: u32,
    kind: u32,
    flags: u32,
    description: [u8; 32],
    format: [u8; 4],
    mbus_code: u32,
    reserved: [u32; 3],
}

/// `struct v4l2_frmsizeenum`.
#[repr(C)]
#[derive(Default)]
struct SizeAbout {
    index: u32,
    format: [u8; 4],
    kind: u32,
    /// The two sides, or the least, the most and the step of each.
    sides: [u32; 6],
    reserved: [u32; 2],
}

/// `struct v4l2_fract`: seconds for a picture.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pause {
    pub(super) seconds: u32,
    pub(super) pictures: u32,
}

/// `struct v4l2_frmivalenum`.
#[repr(C)]
#[derive(Default)]
struct PauseAbout {
    index: u32,
    format: [u8; 4],
    width: u32,
    height: u32,
    kind: u32,
    /// One, or the least, the most and the step.
    pauses: [Pause; 3],
    reserved: [u32; 2],
}

/// `struct v4l2_pix_format`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PixelFormat {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: [u8; 4],
    field: u32,
    /// Bytes from one line to the next.
    pub(super) stride: u32,
    pub(super) length: u32,
    colorspace: u32,
    private: u32,
    flags: u32,
    ycbcr_enc: u32,
    /// Which numbers black and white have.
    pub(super) quantization: u32,
    xfer_func: u32,
}

/// `struct v4l2_format`. The rest is for other kinds of devices.
#[repr(C, align(8))]
struct Format {
    kind: u32,
    padding: u32,
    pixels: PixelFormat,
    rest: [[u32; 2]; 19],
}

/// `struct v4l2_streamparm`.
#[repr(C)]
struct Parameters {
    kind: u32,
    capability: u32,
    mode: u32,
    pause: Pause,
    extended: u32,
    read_buffers: u32,
    rest: [[u32; 4]; 11],
}

/// `struct v4l2_requestbuffers`.
#[repr(C)]
#[derive(Default)]
struct Request {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: [u8; 4],
}

/// `struct v4l2_buffer`.
#[repr(C)]
#[derive(Debug, Default)]
pub(super) struct Buffer {
    pub(super) index: u32,
    kind: u32,
    pub(super) used: u32,
    pub(super) flags: u32,
    field: u32,
    time: [u64; 2],
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    /// Where in the device its memory begins.
    pub(super) offset: u64,
    pub(super) length: u32,
    reserved: u32,
    request: u32,
}

/// The camera says itself that what is in a buffer is not whole.
pub(super) const BROKEN: u32 = 0x40;

const GROUP: u8 = b'V';
const QUERY_CAPABILITY: Opcode = opcode::read::<Capability>(GROUP, 0);
const ENUM_FORMATS: Opcode = opcode::read_write::<FormatAbout>(GROUP, 2);
const SET_FORMAT: Opcode = opcode::read_write::<Format>(GROUP, 5);
const REQUEST_BUFFERS: Opcode = opcode::read_write::<Request>(GROUP, 8);
const QUERY_BUFFER: Opcode = opcode::read_write::<Buffer>(GROUP, 9);
const QUEUE: Opcode = opcode::read_write::<Buffer>(GROUP, 15);
const DEQUEUE: Opcode = opcode::read_write::<Buffer>(GROUP, 17);
const STREAM_ON: Opcode = opcode::write::<i32>(GROUP, 18);
const STREAM_OFF: Opcode = opcode::write::<i32>(GROUP, 19);
const SET_PARAMETERS: Opcode = opcode::read_write::<Parameters>(GROUP, 22);
const ENUM_SIZES: Opcode = opcode::read_write::<SizeAbout>(GROUP, 74);
const ENUM_PAUSES: Opcode = opcode::read_write::<PauseAbout>(GROUP, 75);

/// An open device.
#[derive(Debug)]
pub(super) struct Device(File);

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Which sizes a camera has for a format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Sides {
    One(u32, u32),
    /// The least and the most, and what they grow by.
    Between {
        least: (u32, u32),
        most: (u32, u32),
        step: (u32, u32),
    },
}

impl Device {
    /// Opens a device. This does not turn a camera on.
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let flags = OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC;
        Ok(Self(open(path, flags, Access::empty())?.into()))
    }

    fn ask<const CODE: Opcode, T>(&self, about: &mut T) -> rustix::io::Result<()> {
        loop {
            // SAFETY: the kernel reads and writes a value of this type for this number, and
            // each number is made with its type.
            match unsafe { ioctl(self, Updater::<CODE, T>::new(about)) } {
                Err(Errno::INTR) => {}
                done => return done,
            }
        }
    }

    /// What it is called. `None` if it gives no pictures.
    pub(super) fn name(&self) -> Option<String> {
        let mut about = Capability::default();
        self.ask::<QUERY_CAPABILITY, _>(&mut about).ok()?;
        let can = if about.capabilities & SAYS_ITS_OWN == 0 {
            about.capabilities
        } else {
            about.device_caps
        };
        let gives_pictures = can & CAN_CAPTURE != 0 && can & CAN_STREAM != 0;
        gives_pictures.then(|| {
            let end = about.card.iter().position(|&byte| byte == 0);
            let name = &about.card[..end.unwrap_or(about.card.len())];
            String::from_utf8_lossy(name).trim().to_owned()
        })
    }

    pub(super) fn formats(&self) -> Vec<[u8; 4]> {
        (0..)
            .map_while(|index| {
                let mut about = FormatAbout {
                    index,
                    kind: CAPTURE,
                    ..FormatAbout::default()
                };
                self.ask::<ENUM_FORMATS, _>(&mut about).ok()?;
                Some(about.format)
            })
            .collect()
    }

    pub(super) fn sizes(&self, format: [u8; 4]) -> Vec<Sides> {
        let mut found = Vec::new();
        for index in 0.. {
            let mut about = SizeAbout {
                index,
                format,
                ..SizeAbout::default()
            };
            if self.ask::<ENUM_SIZES, _>(&mut about).is_err() {
                break;
            }
            let sides = about.sides;
            if about.kind != EACH {
                // Then this is all there is.
                return vec![Sides::Between {
                    least: (sides[0], sides[3]),
                    most: (sides[1], sides[4]),
                    step: (sides[2], sides[5]),
                }];
            }
            found.push(Sides::One(sides[0], sides[1]));
        }
        found
    }

    /// How long a picture takes in this size. The shortest one, where it can be any.
    pub(super) fn pauses(&self, format: [u8; 4], width: u32, height: u32) -> Vec<Pause> {
        let mut found = Vec::new();
        for index in 0.. {
            let mut about = PauseAbout {
                index,
                format,
                width,
                height,
                ..PauseAbout::default()
            };
            if self.ask::<ENUM_PAUSES, _>(&mut about).is_err() {
                break;
            }
            found.push(about.pauses[0]);
            if about.kind != EACH {
                break;
            }
        }
        found
    }

    /// Asks for pictures like this, and says what there will be.
    pub(super) fn set_format(
        &self,
        format: [u8; 4],
        width: u32,
        height: u32,
    ) -> io::Result<PixelFormat> {
        let mut about = Format {
            kind: CAPTURE,
            padding: 0,
            pixels: PixelFormat {
                width,
                height,
                format,
                field: ALL_LINES,
                ..PixelFormat::default()
            },
            rest: [[0; 2]; 19],
        };
        self.ask::<SET_FORMAT, _>(&mut about)?;
        Ok(about.pixels)
    }

    /// Asks for so many pictures. Not every camera can choose.
    pub(super) fn set_pause(&self, pause: Pause) -> io::Result<()> {
        let mut about = Parameters {
            kind: CAPTURE,
            capability: 0,
            mode: 0,
            pause,
            extended: 0,
            read_buffers: 0,
            rest: [[0; 4]; 11],
        };
        Ok(self.ask::<SET_PARAMETERS, _>(&mut about)?)
    }

    /// Asks for memory for so many pictures. The camera may take more or fewer.
    pub(super) fn request(&self, count: u32) -> io::Result<u32> {
        let mut about = Request {
            count,
            kind: CAPTURE,
            memory: MAPPED,
            ..Request::default()
        };
        self.ask::<REQUEST_BUFFERS, _>(&mut about)?;
        Ok(about.count)
    }

    fn buffer(index: u32) -> Buffer {
        Buffer {
            index,
            kind: CAPTURE,
            memory: MAPPED,
            ..Buffer::default()
        }
    }

    /// Where the memory for a picture is.
    pub(super) fn place(&self, index: u32) -> io::Result<Buffer> {
        let mut buffer = Self::buffer(index);
        self.ask::<QUERY_BUFFER, _>(&mut buffer)?;
        Ok(buffer)
    }

    /// Lets the camera write to this memory.
    pub(super) fn give(&self, index: u32) -> io::Result<()> {
        Ok(self.ask::<QUEUE, _>(&mut Self::buffer(index))?)
    }

    /// Takes a picture. `None` if there is none yet.
    pub(super) fn take(&self) -> io::Result<Option<Buffer>> {
        let mut buffer = Self::buffer(0);
        match self.ask::<DEQUEUE, _>(&mut buffer) {
            Ok(()) => Ok(Some(buffer)),
            Err(Errno::AGAIN) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Turns the camera on or off.
    pub(super) fn run(&self, is_on: bool) -> io::Result<()> {
        let kind = CAPTURE.cast_signed();
        // SAFETY: the kernel reads one number for these.
        unsafe {
            if is_on {
                ioctl(self, Setter::<STREAM_ON, i32>::new(kind))?;
            } else {
                ioctl(self, Setter::<STREAM_OFF, i32>::new(kind))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// As a C compiler says it for the numbers of the header, which count the size.
    #[test]
    fn the_kernel_knows_the_numbers() {
        assert_eq!(QUERY_CAPABILITY, 0x8068_5600);
        assert_eq!(ENUM_FORMATS, 0xc040_5602);
        assert_eq!(SET_FORMAT, 0xc0d0_5605);
        assert_eq!(REQUEST_BUFFERS, 0xc014_5608);
        assert_eq!(QUERY_BUFFER, 0xc058_5609);
        assert_eq!(QUEUE, 0xc058_560f);
        assert_eq!(DEQUEUE, 0xc058_5611);
        assert_eq!(STREAM_ON, 0x4004_5612);
        assert_eq!(STREAM_OFF, 0x4004_5613);
        assert_eq!(SET_PARAMETERS, 0xc0cc_5616);
        assert_eq!(ENUM_SIZES, 0xc02c_564a);
        assert_eq!(ENUM_PAUSES, 0xc034_564b);
    }

    #[test]
    fn what_is_read_is_where_the_kernel_writes_it() {
        assert_eq!(offset_of!(Capability, device_caps), 88);
        assert_eq!(offset_of!(Format, pixels), 8);
        assert_eq!(offset_of!(Parameters, pause), 12);
        assert_eq!(offset_of!(Buffer, time), 24);
        assert_eq!(offset_of!(Buffer, offset), 64);
        assert_eq!(offset_of!(Buffer, length), 72);
    }
}
