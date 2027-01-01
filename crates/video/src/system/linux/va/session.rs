//! Encodes one picture after the other.
//!
//! The program decides about everything but the bits: which picture is a key frame, and which
//! one the next is made of. That is always the one before, so that nothing waits.

use std::sync::Arc;

use super::{
    abi::{self, FrameRate, Hrd, Misc, PackedAbout, RateControl, Reference, Sequence, Slice},
    display::{Coded, Context, Display, Refused, Surfaces, Told, Way},
    headers::{self, FRAME_BITS, Frame, ORDER_BITS, QUANTIZER, REFERENCES, blocks, whole},
    upload::Uploader,
};
use crate::{EncoderSetup, Picture, Profile, annex_b};

/// Seconds between key frames nobody asked for. There are none: the driver only wants to
/// know how to share out the bits.
const KEY_FRAME_PAUSE: u32 = 60;
/// How much of a second a decoder keeps. Less makes each picture worse, more makes them late.
const WINDOW: u32 = 500;
/// The most bytes that a block of a picture can take.
const LARGEST_BLOCK: usize = 400;
/// Room for what is before the blocks.
const HEADERS: usize = 16 * 1024;

/// What an encoder made.
pub(super) struct Made {
    pub(super) bytes: Vec<u8>,
    pub(super) is_key: bool,
}

/// An open encoder.
pub(super) struct Session {
    way: Way,
    setup: EncoderSetup,
    uploader: Uploader,
    // They go before what they were made with.
    coded: Coded,
    given: Surfaces<1>,
    /// What decoders have by now, and room for the next.
    seen: Surfaces<2>,
    context: Context,
    /// The number of the next picture. `None` if it has to be a key frame.
    next: Option<u16>,
    /// How many key frames there were.
    keys: u16,
    last: Reference,
    /// What comes before a key frame. Some drivers only write it before the first one.
    common: Vec<u8>,
    /// The driver has to hear again how many bits there are.
    is_new_rate: bool,
}

impl Session {
    pub(super) fn open(setup: &EncoderSetup) -> Result<Self, Refused> {
        let (display, way) = Display::find(setup.profile)?;
        let whole = whole(setup.size);
        let blocks = blocks(setup.size);
        let context = display.context(way, whole)?;
        let room = blocks.width as usize * blocks.height as usize * LARGEST_BLOCK + HEADERS;
        Ok(Self {
            way,
            setup: *setup,
            uploader: Uploader::new(&display, setup.size),
            coded: context.coded(room)?,
            given: display.surfaces(whole)?,
            seen: display.surfaces(whole)?,
            context,
            next: None,
            keys: 0,
            last: Reference::NONE,
            common: Vec::new(),
            is_new_rate: true,
        })
    }

    pub(super) fn set_rate(&mut self, bitrate: u32) {
        self.is_new_rate |= bitrate != self.setup.bitrate;
        self.setup.bitrate = bitrate;
    }

    /// Encodes a picture. `None` if the driver left it out.
    pub(super) fn encode(
        &mut self,
        picture: &Arc<dyn Picture>,
        is_key: bool,
    ) -> Result<Option<Made>, Refused> {
        let [surface] = self.given.ids;
        self.uploader.upload(picture, surface)?;

        let number = self.next.filter(|_| !is_key);
        let frame = Frame {
            is_key: number.is_none(),
            number: number.unwrap_or_default(),
            // It counts half pictures.
            order: number.unwrap_or_default().wrapping_mul(2),
            key: self.keys % 2,
        };
        let place = self.seen.ids[usize::from(frame.number % 2)];
        let current = Reference::new(place, frame.number, frame.order.into());
        self.submit(surface, frame, current)?;

        let bytes = self.coded.read()?;
        if bytes.is_empty() {
            // Whatever the driver did with it, decoders go on with a picture they can read.
            self.next = None;
            return Ok(None);
        }
        self.last = current;
        self.is_new_rate = false;
        self.next = Some(frame.number.wrapping_add(1));
        self.keys = self.keys.wrapping_add(frame.is_key.into());
        Ok(Some(Made {
            bytes: if frame.is_key {
                self.complete(bytes)
            } else {
                bytes
            },
            is_key: frame.is_key,
        }))
    }

    /// A key frame with everything that a decoder has to know before it.
    fn complete(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        if !annex_b::has_sequence(self.setup.profile, &bytes) {
            if self.common.is_empty() {
                let picture = headers::picture(self.setup.profile);
                self.common = [headers::sequence(&self.setup), picture].concat();
            }
            return [&self.common[..], &bytes].concat();
        }
        if self.writes(abi::PACKED_SEQUENCE) {
            return bytes;
        }
        let bytes = headers::described(&bytes);
        self.common = headers::common(&bytes);
        bytes
    }

    /// Whether the program writes a header instead of the driver.
    fn writes(&self, header: u32) -> bool {
        self.way.packed & header != 0
    }

    fn submit(&self, surface: abi::Id, frame: Frame, current: Reference) -> Result<(), Refused> {
        let setup = &self.setup;
        let sequence = sequence(setup);
        let rate = Misc {
            kind: abi::MISC_RATE_CONTROL,
            about: RateControl {
                bitrate: setup.bitrate,
                percentage: 100,
                window: WINDOW,
                flags: abi::NO_SKIPPING | abi::NO_STUFFING,
                ..RateControl::default()
            },
        };
        let kept = u32::try_from(u64::from(setup.bitrate) * u64::from(WINDOW) / 1000);
        let kept = kept.unwrap_or(u32::MAX);
        let decoder = Misc {
            kind: abi::MISC_HRD,
            about: Hrd {
                fullness: kept / 2,
                size: kept,
                ..Hrd::default()
            },
        };
        let pictures = Misc {
            kind: abi::MISC_FRAME_RATE,
            about: FrameRate {
                rate: setup.rate,
                ..FrameRate::default()
            },
        };
        let picture = self.picture(frame, current);
        let slice = self.slice(frame);
        let written = self.written(frame);

        let mut told = Vec::new();
        if frame.is_key || self.is_new_rate {
            told.push(Told::new(abi::SEQUENCE, &sequence));
            told.push(Told::new(abi::MISC, &rate));
            told.push(Told::new(abi::MISC, &decoder));
            told.push(Told::new(abi::MISC, &pictures));
        }
        told.push(Told::new(abi::PICTURE, &picture));
        for (about, bytes) in &written {
            told.push(Told::new(abi::PACKED_ABOUT, about));
            told.push(Told::bytes(abi::PACKED_DATA, bytes));
        }
        told.push(Told::new(abi::SLICE, &slice));
        self.context.encode(surface, &told)
    }

    /// The headers that this driver wants from the program.
    fn written(&self, frame: Frame) -> Vec<(PackedAbout, Vec<u8>)> {
        let profile = self.setup.profile;
        let whole = |bytes: Vec<u8>| {
            let bits = bytes.len() * 8;
            (bytes, bits)
        };
        let mut all = Vec::new();
        if frame.is_key && self.writes(abi::PACKED_SEQUENCE) {
            let sequence = whole(headers::sequence(&self.setup));
            all.push((abi::HEADER_SEQUENCE, sequence));
        }
        if frame.is_key && self.writes(abi::PACKED_PICTURE) {
            all.push((abi::HEADER_PICTURE, whole(headers::picture(profile))));
        }
        if self.writes(abi::PACKED_SLICE) {
            all.push((abi::HEADER_SLICE, headers::slice(frame, profile)));
        }
        all.into_iter()
            .map(|(kind, (bytes, bits))| {
                let about = PackedAbout {
                    kind,
                    bits: u32::try_from(bits).unwrap_or(u32::MAX),
                    is_escaped: 1,
                    reserved: [0; 4],
                };
                (about, bytes)
            })
            .collect()
    }

    fn picture(&self, frame: Frame, current: Reference) -> abi::Picture {
        let mut references = [Reference::NONE; 16];
        if !frame.is_key {
            references[0] = self.last;
        }
        let mut fields = abi::IS_REFERENCE | abi::DEBLOCKING_CONTROL;
        if frame.is_key {
            fields |= abi::IS_IDR;
        }
        if self.setup.profile == Profile::High {
            fields |= abi::CABAC | abi::TRANSFORM_8X8;
        }
        abi::Picture {
            current,
            references,
            coded: self.coded.id,
            id: 0,
            sequence: 0,
            last: 0,
            frame: frame.number,
            first_quantizer: QUANTIZER,
            more_references: [0; 2],
            colour_offsets: [0; 2],
            fields,
            reserved: [0; 4],
        }
    }

    fn slice(&self, frame: Frame) -> Slice {
        let blocks = blocks(self.setup.size);
        let mut slice = Slice::new(blocks.width * blocks.height);
        slice.order = frame.order;
        if frame.is_key {
            slice.idr = frame.key;
        } else {
            slice.kind = 0;
            slice.references[0][0] = self.last;
        }
        slice
    }
}

/// What is common to all pictures, for the driver.
fn sequence(setup: &EncoderSetup) -> Sequence {
    let (blocks, whole) = (blocks(setup.size), whole(setup.size));
    let side = |blocks: u32| u16::try_from(blocks).unwrap_or(u16::MAX);
    let period = setup.rate.saturating_mul(KEY_FRAME_PAUSE);
    Sequence {
        id: 0,
        level: headers::level(setup),
        intra_period: period,
        idr_period: period,
        reference_period: 1,
        bitrate: setup.bitrate,
        references: REFERENCES,
        width_in_blocks: side(blocks.width),
        height_in_blocks: side(blocks.height),
        fields: abi::CHROMA_420
            | abi::ONLY_WHOLE_FRAMES
            | abi::DIRECT_8X8
            | (FRAME_BITS - 4) << abi::FRAME_BITS_AT
            | (ORDER_BITS - 4) << abi::ORDER_BITS_AT,
        bit_depth_luma: 0,
        bit_depth_chroma: 0,
        references_in_cycle: 0,
        offset_for_non_reference: 0,
        offset_for_bottom: 0,
        offsets: [0; 256],
        is_cropped: u8::from(whole != setup.size),
        crop: [
            0,
            (whole.width - setup.size.width) / 2,
            0,
            (whole.height - setup.size.height) / 2,
        ],
        has_vui: 0,
        vui_fields: 0,
        aspect: 0,
        aspect_size: [0; 2],
        units_in_tick: 1,
        time_scale: setup.rate.saturating_mul(2),
        reserved: [0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;

    #[test]
    fn the_driver_hears_what_the_headers_say() {
        let setup = EncoderSetup {
            size: Size::new(1920, 1080),
            rate: 30,
            bitrate: 4_000_000,
            is_screen: true,
            profile: Profile::High,
        };
        let told = sequence(&setup);

        assert_eq!((told.width_in_blocks, told.height_in_blocks), (120, 68));
        assert_eq!((told.is_cropped, told.crop), (1, [0, 0, 0, 4]));
        assert_eq!(told.fields >> abi::FRAME_BITS_AT & 0xf, FRAME_BITS - 4);
        assert_eq!(told.fields >> abi::ORDER_BITS_AT & 0xf, ORDER_BITS - 4);
    }
}
