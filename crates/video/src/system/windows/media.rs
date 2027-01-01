//! What is common to the codecs of Media Foundation.

use std::{mem::ManuallyDrop, ptr, slice};

use windows::{
    Win32::{
        Graphics::Dxgi::IDXGIDevice,
        Media::MediaFoundation::{
            IMFActivate, IMFAttributes, IMFMediaType, IMFSample, IMFTransform, MF_MT_FRAME_RATE,
            MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO,
            MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE,
            MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MFCreateAttributes, MFCreateMediaType,
            MFMediaType_Video, MFNominalRange_16_235, MFT_CATEGORY_VIDEO_DECODER,
            MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG,
            MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
            MFT_FRIENDLY_NAME_Attribute, MFT_OUTPUT_DATA_BUFFER, MFT_REGISTER_TYPE_INFO, MFTEnum2,
            MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoInterlace_Progressive,
            MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709,
        },
        System::Com::CoTaskMemFree,
    },
    core::{Error, GUID, Interface as _, PWSTR, Result},
};

use super::card::{Card, use_media};
use crate::{Profile, Size};

/// What Windows calls a way to make pictures small.
pub(super) const fn format(profile: Profile) -> GUID {
    match profile {
        Profile::Hevc => MFVideoFormat_HEVC,
        Profile::High | Profile::ConstrainedBaseline => MFVideoFormat_H264,
    }
}

/// The encoders that are part of this card, the best first: of AMD, NVIDIA or Intel.
pub(super) fn encoders(card: &Card, profile: Profile) -> Result<Vec<IMFActivate>> {
    // SAFETY: the places live until the calls return.
    let attributes = unsafe {
        let adapter = card.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?;
        let mut attributes = None;
        MFCreateAttributes(&raw mut attributes, 1)?;
        if let Some(attributes) = &attributes {
            let id = adapter.AdapterLuid;
            let mut bytes = [0; 8];
            bytes[..4].copy_from_slice(&id.LowPart.to_ne_bytes());
            bytes[4..].copy_from_slice(&id.HighPart.to_ne_bytes());
            attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, &bytes)?;
        }
        attributes
    };
    let made = of_format(profile);
    find(
        &MFT_CATEGORY_VIDEO_ENCODER,
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
        (None, Some(&made)),
        attributes.as_ref(),
    )
}

/// The decoder that Windows has for it, which makes the graphics card work.
///
/// # Errors
///
/// If there is none.
pub(super) fn decoder_of(profile: Profile) -> Result<IMFTransform> {
    let given = of_format(profile);
    let found = find(
        &MFT_CATEGORY_VIDEO_DECODER,
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
        (Some(&given), None),
        None,
    )?;
    let first = found.first().ok_or_else(Error::empty)?;
    // SAFETY: it takes nothing but what it makes.
    unsafe { first.ActivateObject() }
}

const fn of_format(profile: Profile) -> MFT_REGISTER_TYPE_INFO {
    MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: format(profile),
    }
}

type Wanted<'a> = Option<&'a MFT_REGISTER_TYPE_INFO>;

/// What Windows knows of a kind that takes the one and makes the other.
fn find(
    category: &GUID,
    flags: MFT_ENUM_FLAG,
    (given, made): (Wanted<'_>, Wanted<'_>),
    attributes: Option<&IMFAttributes>,
) -> Result<Vec<IMFActivate>> {
    use_media()?;
    let (mut list, mut count) = (ptr::null_mut(), 0);
    // SAFETY: the places live until the calls return. What `MFTEnum2` gives is a list of so
    // many, each counted once for us, in memory that is ours to free.
    unsafe {
        MFTEnum2(
            *category,
            flags,
            given.map(ptr::from_ref),
            made.map(ptr::from_ref),
            attributes,
            &raw mut list,
            &raw mut count,
        )?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let found = slice::from_raw_parts_mut(list, count as usize)
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(found)
    }
}

/// What the maker of the card calls it.
pub(super) fn name(encoder: &IMFActivate) -> Option<String> {
    text(encoder, &MFT_FRIENDLY_NAME_Attribute)
}

/// A text that belongs to something that can be opened.
pub(super) fn text(of: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut text, mut length) = (PWSTR::null(), 0);
    // SAFETY: the places live until the call returns. The text ends with a zero and is ours to
    // free.
    unsafe {
        of.GetAllocatedString(key, &raw mut text, &raw mut length)
            .ok()?;
        let name = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        name.ok()
    }
}

/// Two numbers as one, as sizes and rates are written.
pub(super) fn pair(first: u32, second: u32) -> u64 {
    (u64::from(first) << 32) | u64::from(second)
}

/// Pictures of this size and format, in the colours of high definition.
pub(super) fn media_type(format: &GUID, size: Size, rate: u32) -> Result<IMFMediaType> {
    let number = |value: i32| value.cast_unsigned();
    // SAFETY: they take only values and keys that live long enough.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.width, size.height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(rate, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        for (key, value) in [
            (&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0),
            (&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0),
            (&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0),
            (&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
            (&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0),
        ] {
            kind.SetUINT32(key, number(value))?;
        }
        Ok(kind)
    }
}

/// Takes what a codec made.
///
/// # Errors
///
/// `MF_E_TRANSFORM_NEED_MORE_INPUT` if it has nothing, `MF_E_TRANSFORM_STREAM_CHANGE` if what
/// it makes is of another kind from now on.
pub(super) fn take_output(
    codec: &IMFTransform,
    into: Option<IMFSample>,
) -> Result<Option<IMFSample>> {
    let mut outputs = [MFT_OUTPUT_DATA_BUFFER {
        pSample: ManuallyDrop::new(into),
        ..Default::default()
    }];
    let mut status = 0;
    // SAFETY: the places live until the call returns. What is in them afterwards is counted
    // once for us, and taken out exactly once.
    unsafe {
        let result = codec.ProcessOutput(0, &mut outputs, &raw mut status);
        let [output] = &mut outputs;
        drop(ManuallyDrop::take(&mut output.pEvents));
        let sample = ManuallyDrop::take(&mut output.pSample);
        result.map(|()| sample)
    }
}

/// Lends the bytes of a sample.
pub(super) fn with_bytes<T>(sample: &IMFSample, work: impl FnOnce(&[u8]) -> T) -> Result<T> {
    let (mut start, mut length) = (ptr::null_mut(), 0);
    // SAFETY: a locked buffer has so many bytes at this place until it is unlocked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        buffer.Lock(&raw mut start, None, Some(&raw mut length))?;
        let result = work(if start.is_null() {
            &[]
        } else {
            slice::from_raw_parts(start, length as usize)
        });
        buffer.Unlock()?;
        Ok(result)
    }
}
