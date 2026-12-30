//! The types of VA-API that are used to encode H.264, as `va.h` and `va_enc_h264.h` have them.

use std::ffi::c_void;

pub(super) type Status = i32;
pub(super) type Id = u32;

/// No surface, buffer or anything else.
pub(super) const NONE: Id = u32::MAX;

/// Profiles.
pub(super) const HIGH: i32 = 7;
pub(super) const CONSTRAINED_BASELINE: i32 = 13;

/// Ways to encode. The second one is all that newer cards of Intel have.
pub(super) const ENCODE: i32 = 6;
pub(super) const ENCODE_LOW_POWER: i32 = 8;

/// What a way to encode can be asked about, and what it says.
pub(super) const RT_FORMAT: i32 = 0;
pub(super) const RATE_CONTROL: i32 = 5;
pub(super) const PACKED_HEADERS: i32 = 10;
pub(super) const NOT_SUPPORTED: u32 = 0x8000_0000;
pub(super) const YUV420: u32 = 1;
pub(super) const CONSTANT_BITRATE: u32 = 2;
pub(super) const VARIABLE_BITRATE: u32 = 4;
/// Headers that the program writes instead of the driver.
pub(super) const PACKED_SEQUENCE: u32 = 1;
pub(super) const PACKED_PICTURE: u32 = 2;
pub(super) const PACKED_SLICE: u32 = 4;

/// Kinds of buffers.
pub(super) const CODED: i32 = 21;
pub(super) const SEQUENCE: i32 = 22;
pub(super) const PICTURE: i32 = 23;
pub(super) const SLICE: i32 = 24;
pub(super) const PACKED_ABOUT: i32 = 25;
pub(super) const PACKED_DATA: i32 = 26;
pub(super) const MISC: i32 = 27;

/// Kinds of [`Misc`].
pub(super) const MISC_FRAME_RATE: u32 = 0;
pub(super) const MISC_RATE_CONTROL: u32 = 1;
pub(super) const MISC_HRD: u32 = 5;

/// Kinds of [`PackedAbout`].
pub(super) const HEADER_SEQUENCE: u32 = 1;
pub(super) const HEADER_PICTURE: u32 = 2;
pub(super) const HEADER_SLICE: u32 = 3;

pub(super) const PROGRESSIVE: i32 = 1;
/// Brightness, and then colour.
pub(super) const NV12: u32 = u32::from_le_bytes(*b"NV12");
pub(super) const LEAST_FIRST: u32 = 1;

/// Flags of a [`Reference`].
pub(super) const INVALID: u32 = 1;
pub(super) const SHORT_TERM: u32 = 8;

type Reserved = [u32; 4];

/// `VAConfigAttrib`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Attribute {
    pub(super) kind: i32,
    pub(super) value: u32,
}

/// `VAImageFormat`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ImageFormat {
    pub(super) fourcc: u32,
    pub(super) byte_order: u32,
    pub(super) bits_per_pixel: u32,
    pub(super) depth: u32,
    pub(super) masks: [u32; 4],
    pub(super) reserved: Reserved,
}

/// `VAImage`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Image {
    pub(super) id: Id,
    pub(super) format: ImageFormat,
    pub(super) buffer: Id,
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) length: u32,
    planes: u32,
    pub(super) strides: [u32; 3],
    pub(super) offsets: [u32; 3],
    palette_entries: i32,
    entry_bytes: i32,
    component_order: [i8; 4],
    pub(super) reserved: Reserved,
}

/// `VACodedBufferSegment`: a part of what was encoded.
#[repr(C)]
pub(super) struct Segment {
    pub(super) length: u32,
    pub(super) bit_offset: u32,
    pub(super) status: u32,
    reserved_first: u32,
    pub(super) bytes: *const u8,
    pub(super) next: *const Segment,
    pub(super) reserved: Reserved,
}

/// `VAPictureH264`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Reference {
    pub(super) surface: Id,
    pub(super) frame: u32,
    pub(super) flags: u32,
    pub(super) top_order: i32,
    pub(super) bottom_order: i32,
    pub(super) reserved: Reserved,
}

impl Reference {
    pub(super) const NONE: Self = Self {
        surface: NONE,
        frame: 0,
        flags: INVALID,
        top_order: 0,
        bottom_order: 0,
        reserved: [0; 4],
    };

    pub(super) fn new(surface: Id, frame: u16, order: i32) -> Self {
        Self {
            surface,
            frame: frame.into(),
            flags: SHORT_TERM,
            top_order: order,
            bottom_order: order,
            ..Self::NONE
        }
    }
}

/// `VAEncSequenceParameterBufferH264`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Sequence {
    pub(super) id: u8,
    pub(super) level: u8,
    pub(super) intra_period: u32,
    pub(super) idr_period: u32,
    pub(super) reference_period: u32,
    pub(super) bitrate: u32,
    pub(super) references: u32,
    pub(super) width_in_blocks: u16,
    pub(super) height_in_blocks: u16,
    pub(super) fields: u32,
    pub(super) bit_depth_luma: u8,
    pub(super) bit_depth_chroma: u8,
    pub(super) references_in_cycle: u8,
    pub(super) offset_for_non_reference: i32,
    pub(super) offset_for_bottom: i32,
    pub(super) offsets: [i32; 256],
    pub(super) is_cropped: u8,
    /// Left, right, top and bottom, in pixels of colour.
    pub(super) crop: [u32; 4],
    pub(super) has_vui: u8,
    pub(super) vui_fields: u32,
    pub(super) aspect: u8,
    pub(super) aspect_size: [u32; 2],
    pub(super) units_in_tick: u32,
    pub(super) time_scale: u32,
    pub(super) reserved: Reserved,
}

/// Bits of [`Sequence::fields`].
pub(super) const CHROMA_420: u32 = 1;
pub(super) const ONLY_WHOLE_FRAMES: u32 = 1 << 2;
pub(super) const DIRECT_8X8: u32 = 1 << 5;
pub(super) const FRAME_BITS_AT: u32 = 6;
pub(super) const ORDER_BITS_AT: u32 = 12;

/// `VAEncPictureParameterBufferH264`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Picture {
    pub(super) current: Reference,
    pub(super) references: [Reference; 16],
    pub(super) coded: Id,
    pub(super) id: u8,
    pub(super) sequence: u8,
    pub(super) last: u8,
    pub(super) frame: u16,
    pub(super) first_quantizer: u8,
    pub(super) more_references: [u8; 2],
    pub(super) colour_offsets: [i8; 2],
    pub(super) fields: u32,
    pub(super) reserved: Reserved,
}

/// Bits of [`Picture::fields`].
pub(super) const IS_IDR: u32 = 1;
pub(super) const IS_REFERENCE: u32 = 1 << 1;
pub(super) const CABAC: u32 = 1 << 3;
pub(super) const TRANSFORM_8X8: u32 = 1 << 8;
pub(super) const DEBLOCKING_CONTROL: u32 = 1 << 9;

/// How much one picture counts in another, which is not used.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct Weights {
    has_luma: u8,
    luma: [[i16; 32]; 2],
    has_chroma: u8,
    chroma: [[[i16; 2]; 32]; 2],
}

/// `VAEncSliceParameterBufferH264`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Slice {
    pub(super) first_block: u32,
    pub(super) blocks: u32,
    pub(super) block_info: Id,
    pub(super) kind: u8,
    pub(super) picture: u8,
    pub(super) idr: u16,
    pub(super) order: u16,
    delta_bottom: i32,
    delta_order: [i32; 2],
    direct_spatial: u8,
    has_own_references: u8,
    more_references: [u8; 2],
    pub(super) references: [[Reference; 32]; 2],
    weight_denominators: [u8; 2],
    weights: [Weights; 2],
    cabac_init: u8,
    quantizer_delta: i8,
    no_deblocking: u8,
    deblocking_offsets: [i8; 2],
    pub(super) reserved: Reserved,
}

impl Slice {
    /// A whole picture that needs no other one.
    pub(super) fn new(blocks: u32) -> Self {
        Self {
            first_block: 0,
            blocks,
            block_info: NONE,
            kind: 2,
            picture: 0,
            idr: 0,
            order: 0,
            delta_bottom: 0,
            delta_order: [0; 2],
            direct_spatial: 0,
            has_own_references: 0,
            more_references: [0; 2],
            references: [[Reference::NONE; 32]; 2],
            weight_denominators: [0; 2],
            weights: [Weights::default(); 2],
            cabac_init: 0,
            quantizer_delta: 0,
            no_deblocking: 0,
            deblocking_offsets: [0; 2],
            reserved: [0; 4],
        }
    }
}

/// `VAEncPackedHeaderParameterBuffer`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct PackedAbout {
    pub(super) kind: u32,
    pub(super) bits: u32,
    /// Whether what could be taken for a start code was already changed.
    pub(super) is_escaped: u8,
    pub(super) reserved: Reserved,
}

/// `VAEncMiscParameterBuffer` with what follows it.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Misc<T> {
    pub(super) kind: u32,
    pub(super) about: T,
}

/// `VAEncMiscParameterRateControl`. What is 0 is chosen by the driver.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct RateControl {
    pub(super) bitrate: u32,
    /// How much of it is the middle, in hundredths.
    pub(super) percentage: u32,
    /// For how long it can be more, in milliseconds.
    pub(super) window: u32,
    pub(super) quantizers: [u32; 3],
    pub(super) flags: u32,
    pub(super) rest: [u32; 4],
    pub(super) reserved: Reserved,
}

/// Bits of [`RateControl::flags`].
pub(super) const NO_SKIPPING: u32 = 1 << 1;
pub(super) const NO_STUFFING: u32 = 1 << 2;

/// `VAEncMiscParameterHRD`: how much a decoder keeps, in bits.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Hrd {
    pub(super) fullness: u32,
    pub(super) size: u32,
    pub(super) reserved: Reserved,
}

/// `VAEncMiscParameterFrameRate`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct FrameRate {
    pub(super) rate: u32,
    pub(super) flags: u32,
    pub(super) reserved: Reserved,
}

pub(super) type Display = *mut c_void;

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// As a C compiler says it for the headers of version 1.14 on a computer of 64 bits.
    #[test]
    fn everything_is_where_the_driver_looks_for_it() {
        assert_eq!(size_of::<ImageFormat>(), 48);
        assert_eq!(size_of::<Image>(), 120);
        assert_eq!(offset_of!(Image, strides), 68);
        assert_eq!(size_of::<Segment>(), 48);
        assert_eq!(size_of::<Reference>(), 36);
        assert_eq!(size_of::<Sequence>(), 1132);
        assert_eq!(offset_of!(Sequence, fields), 28);
        assert_eq!(offset_of!(Sequence, crop), 1072);
        assert_eq!(offset_of!(Sequence, vui_fields), 1092);
        assert_eq!(offset_of!(Sequence, time_scale), 1112);
        assert_eq!(size_of::<Picture>(), 648);
        assert_eq!(offset_of!(Picture, fields), 628);
        assert_eq!(size_of::<Slice>(), 3140);
        assert_eq!(offset_of!(Slice, references), 36);
        assert_eq!(offset_of!(Slice, cabac_init), 3118);
        assert_eq!(size_of::<PackedAbout>(), 28);
        assert_eq!(size_of::<RateControl>(), 60);
        assert_eq!(size_of::<Hrd>(), 24);
        assert_eq!(size_of::<FrameRate>(), 24);
    }
}
