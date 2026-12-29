//! Brings the bright colours of a screen into the usual range, as Windows does it for programs
//! that cannot show them.

use std::mem::ManuallyDrop;

use windows::{
    Win32::Graphics::{
        Direct2D::{
            CLSID_D2D1ColorManagement, CLSID_D2D1HdrToneMap, CLSID_D2D1WhiteLevelAdjustment,
            Common::{
                D2D_RECT_F, D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
                D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_PIXEL_FORMAT,
            },
            D2D1_BITMAP_OPTIONS, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
            D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_16BPC_FLOAT,
            D2D1_COLOR_SPACE, D2D1_COLOR_SPACE_SCRGB, D2D1_COLOR_SPACE_SRGB,
            D2D1_COLORMANAGEMENT_PROP_DESTINATION_COLOR_CONTEXT,
            D2D1_COLORMANAGEMENT_PROP_SOURCE_COLOR_CONTEXT, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
            D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HDRTONEMAP_DISPLAY_MODE_SDR,
            D2D1_HDRTONEMAP_PROP_DISPLAY_MODE, D2D1_HDRTONEMAP_PROP_INPUT_MAX_LUMINANCE,
            D2D1_HDRTONEMAP_PROP_OUTPUT_MAX_LUMINANCE, D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_PROPERTY_TYPE, D2D1_PROPERTY_TYPE_COLOR_CONTEXT, D2D1_PROPERTY_TYPE_ENUM,
            D2D1_PROPERTY_TYPE_FLOAT, D2D1_RENDERING_CONTROLS, D2D1_UNIT_MODE_PIXELS,
            D2D1_WHITELEVELADJUSTMENT_PROP_INPUT_WHITE_LEVEL,
            D2D1_WHITELEVELADJUSTMENT_PROP_OUTPUT_WHITE_LEVEL, D2D1CreateFactory, ID2D1Bitmap1,
            ID2D1ColorContext, ID2D1DeviceContext, ID2D1Effect, ID2D1Factory1, ID2D1Image,
        },
        Direct3D11::{D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, ID3D11Texture2D},
        Dxgi::{
            Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT},
            IDXGIDevice, IDXGISurface,
        },
    },
    core::{GUID, Interface as _, Result},
};

use super::{
    card::{About, Card},
    colour::{Range, WHITE},
    peak::Peak,
    surface::{Colours, Surface},
};
use crate::Size;

/// Nothing is brighter than this in any format there is.
const BRIGHTEST: f32 = 10_000.0;
/// Points for each inch where a point is a pixel.
const DENSITY: f32 = 96.0;

/// Changes the colours of pictures.
pub(super) struct ToneMapper {
    context: ID2D1DeviceContext,
    linear: ID2D1ColorContext,
    usual: ID2D1ColorContext,
    peak: Peak,
    target: Option<Target>,
}

struct Target {
    size: Size,
    texture: ID3D11Texture2D,
    bitmap: ID2D1Bitmap1,
}

impl ToneMapper {
    pub(super) fn new(card: &Card) -> Result<Self> {
        let precise = D2D1_RENDERING_CONTROLS {
            bufferPrecision: D2D1_BUFFER_PRECISION_16BPC_FLOAT,
            ..Default::default()
        };
        // SAFETY: what is given lives until the calls return.
        let context = unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context = factory
                .CreateDevice(&card.device.cast::<IDXGIDevice>()?)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            context.SetRenderingControls(&raw const precise);
            context
        };
        let colours = |space: D2D1_COLOR_SPACE| {
            // SAFETY: a space that is known by its name needs nothing else.
            unsafe { context.CreateColorContext(space, None) }
        };
        Ok(Self {
            linear: colours(D2D1_COLOR_SPACE_SCRGB)?,
            usual: colours(D2D1_COLOR_SPACE_SRGB)?,
            context,
            peak: Peak::new(card)?,
            target: None,
        })
    }

    /// The same picture in the usual range. It is there until the next one is.
    pub(super) fn map(
        &mut self,
        card: &Card,
        surface: &Surface,
        shown: Size,
        range: Range,
    ) -> Result<Surface> {
        let mut peak = range.white;
        if range.is_high {
            peak = self
                .peak
                .measure(card, surface, shown)?
                .clamp(range.white, BRIGHTEST);
        }
        let target = match self.target.take().filter(|target| target.size == shown) {
            Some(target) => target,
            None => self.target(card, shown)?,
        };

        let _alone = card.alone();
        let input = self.bitmap(
            &surface.texture,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
            D2D1_ALPHA_MODE_IGNORE,
            D2D1_BITMAP_OPTIONS_NONE,
            &self.linear,
        )?;
        let output = self.effects(&input, range.white, peak)?;
        let part = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: length(shown.width),
            bottom: length(shown.height),
        };
        // SAFETY: everything they are given lives until the last of them returns, and nobody
        // else uses the card meanwhile.
        unsafe {
            self.context.SetTarget(&target.bitmap);
            self.context.BeginDraw();
            self.context.DrawImage(
                &output,
                None,
                Some(&raw const part),
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_COPY,
            );
            let drawn = self.context.EndDraw(None, None);
            self.context.SetTarget(None);
            drawn?;
        }
        let texture = target.texture.clone();
        self.target = Some(target);
        Ok(Surface {
            texture,
            slice: 0,
            colours: Colours::Screen,
            size: shown,
        })
    }

    fn target(&self, card: &Card, size: Size) -> Result<Target> {
        let texture = card.texture(&About::new(
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
        ))?;
        let bitmap = self.bitmap(
            &texture,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D2D1_ALPHA_MODE_PREMULTIPLIED,
            D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            &self.usual,
        )?;
        Ok(Target {
            size,
            texture,
            bitmap,
        })
    }

    fn bitmap(
        &self,
        texture: &ID3D11Texture2D,
        format: DXGI_FORMAT,
        solid: D2D1_ALPHA_MODE,
        options: D2D1_BITMAP_OPTIONS,
        colours: &ID2D1ColorContext,
    ) -> Result<ID2D1Bitmap1> {
        let mut about = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format,
                alphaMode: solid,
            },
            dpiX: DENSITY,
            dpiY: DENSITY,
            bitmapOptions: options,
            colorContext: ManuallyDrop::new(Some(colours.clone())),
        };
        // SAFETY: the description lives until the call returns, and what it counts is given
        // back once.
        unsafe {
            let made = self.context.CreateBitmapFromDxgiSurface(
                &texture.cast::<IDXGISurface>()?,
                Some(&raw const about),
            );
            ManuallyDrop::drop(&mut about.colorContext);
            made
        }
    }

    /// Bright colours become less so, then white as bright as it is in the usual range, then
    /// the numbers what they are there.
    fn effects(&self, input: &ID2D1Bitmap1, white: f32, peak: f32) -> Result<ID2D1Image> {
        let mut image: ID2D1Image = input.cast()?;
        if peak > white {
            let number = |property: i32| property.cast_unsigned();
            image = self.effect(
                &CLSID_D2D1HdrToneMap,
                &image,
                &[
                    (
                        number(D2D1_HDRTONEMAP_PROP_INPUT_MAX_LUMINANCE.0),
                        Value::Number(peak),
                    ),
                    (
                        number(D2D1_HDRTONEMAP_PROP_OUTPUT_MAX_LUMINANCE.0),
                        Value::Number(white),
                    ),
                    (
                        number(D2D1_HDRTONEMAP_PROP_DISPLAY_MODE.0),
                        Value::Choice(D2D1_HDRTONEMAP_DISPLAY_MODE_SDR.0),
                    ),
                ],
            )?;
        }
        let number = |property: i32| property.cast_unsigned();
        let image = self.effect(
            &CLSID_D2D1WhiteLevelAdjustment,
            &image,
            &[
                (
                    number(D2D1_WHITELEVELADJUSTMENT_PROP_INPUT_WHITE_LEVEL.0),
                    Value::Number(WHITE),
                ),
                (
                    number(D2D1_WHITELEVELADJUSTMENT_PROP_OUTPUT_WHITE_LEVEL.0),
                    Value::Number(white),
                ),
            ],
        )?;
        self.effect(
            &CLSID_D2D1ColorManagement,
            &image,
            &[
                (
                    number(D2D1_COLORMANAGEMENT_PROP_SOURCE_COLOR_CONTEXT.0),
                    Value::Colours(&self.linear),
                ),
                (
                    number(D2D1_COLORMANAGEMENT_PROP_DESTINATION_COLOR_CONTEXT.0),
                    Value::Colours(&self.usual),
                ),
            ],
        )
    }

    fn effect(
        &self,
        kind: &GUID,
        input: &ID2D1Image,
        values: &[(u32, Value)],
    ) -> Result<ID2D1Image> {
        // SAFETY: each value is of the kind and size that its property has, and lives until the
        // call returns.
        unsafe {
            let effect: ID2D1Effect = self.context.CreateEffect(kind)?;
            effect.SetInput(0, input, true);
            for (property, value) in values {
                let (kind, bytes) = value.bytes();
                effect.SetValue(*property, kind, &bytes)?;
            }
            effect.GetOutput()
        }
    }
}

enum Value<'a> {
    Number(f32),
    Choice(i32),
    Colours(&'a ID2D1ColorContext),
}

impl Value<'_> {
    fn bytes(&self) -> (D2D1_PROPERTY_TYPE, Vec<u8>) {
        match self {
            Self::Number(number) => (D2D1_PROPERTY_TYPE_FLOAT, number.to_ne_bytes().to_vec()),
            Self::Choice(choice) => (D2D1_PROPERTY_TYPE_ENUM, choice.to_ne_bytes().to_vec()),
            Self::Colours(colours) => {
                let place = colours.as_raw() as usize;
                (
                    D2D1_PROPERTY_TYPE_COLOR_CONTEXT,
                    place.to_ne_bytes().to_vec(),
                )
            }
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "sides are far smaller")]
fn length(side: u32) -> f32 {
    side as f32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_FLAG, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
        D3D11_USAGE_STAGING,
    };

    use super::*;

    /// How bright white is on a screen with a high range, as Windows sets it at first.
    const HIGH: Range = Range {
        is_high: true,
        white: 203.0,
    };
    const USUAL: Range = Range {
        is_high: false,
        white: WHITE,
    };

    /// A number with half as many bits, for those that are used here.
    fn half(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let sign = bits >> 16 & 0x8000;
        let power = (bits >> 23 & 0xff) + 15 - 127;
        u16::try_from(sign | power << 10 | bits >> 13 & 0x3ff).unwrap()
    }

    /// Greys in a row, and one more line of the brightest there is, which is not part of what
    /// is shown.
    fn greys(card: &Card, levels: &[f32]) -> (Surface, Size) {
        let width = u32::try_from(levels.len()).unwrap();
        let size = Size::new(width, 2);
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let texture = card
            .texture(&About::new(size, format, D3D11_BIND_SHADER_RESOURCE))
            .unwrap();
        let pixels: Vec<u16> = levels
            .iter()
            .chain(std::iter::repeat_n(&100.0, levels.len()))
            .flat_map(|&level| [half(level), half(level), half(level), half(1.0)])
            .collect();
        // SAFETY: there are as many pixels as the texture has.
        unsafe {
            card.context
                .UpdateSubresource(&texture, 0, None, pixels.as_ptr().cast(), width * 8, 0);
        }
        let surface = Surface {
            texture,
            slice: 0,
            colours: Colours::Screen,
            size,
        };
        (surface, Size::new(width, 1))
    }

    /// Blue, green and red of each pixel afterwards.
    fn mapped(levels: &[f32], range: Range) -> Option<Vec<[u8; 3]>> {
        let card = Card::get().ok()?;
        let (surface, shown) = greys(&card, levels);
        let mut mapper = ToneMapper::new(&card).unwrap();
        let result = mapper.map(&card, &surface, shown, range).unwrap();

        let readable = card
            .texture(&About {
                usage: D3D11_USAGE_STAGING,
                access: D3D11_CPU_ACCESS_READ,
                ..About::new(
                    shown,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    D3D11_BIND_FLAG::default(),
                )
            })
            .unwrap();
        let mut place = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures are the same, and what is mapped has one line of pixels.
        unsafe {
            card.context.CopyResource(&readable, &result.texture);
            card.context
                .Map(&readable, 0, D3D11_MAP_READ, 0, Some(&raw mut place))
                .unwrap();
            let bytes = std::slice::from_raw_parts(place.pData.cast::<u8>(), levels.len() * 4);
            Some(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| [pixel[0], pixel[1], pixel[2]])
                    .collect(),
            )
        }
    }

    #[rstest]
    #[case::of_the_usual_range(&[-1.0, 0.0, 0.18, 1.0], USUAL, &[0, 0, 118, 255])]
    #[case::with_brighter_white(&[0.0, 0.456_75, 2.5375], HIGH, &[0, 118, 255])]
    fn ordinary_colours_stay_what_they_are(
        #[case] levels: &[f32],
        #[case] range: Range,
        #[case] expected: &[u8],
    ) {
        let Some(pixels) = mapped(levels, range) else {
            return;
        };
        for (pixel, expected) in pixels.iter().zip(expected) {
            assert!(
                pixel.iter().all(|value| value.abs_diff(*expected) <= 2),
                "{pixels:?}"
            );
        }
    }

    #[test]
    fn bright_colours_stay_apart_and_grey() {
        let Some(pixels) = mapped(&[0.0, 0.18, 1.0, 4.0, 12.5], HIGH) else {
            return;
        };

        assert!(
            pixels.windows(2).all(|pair| pair[1][0] > pair[0][0]),
            "{pixels:?}"
        );
        assert!(
            pixels.iter().all(|[blue, green, red]| {
                blue.abs_diff(*green) <= 1 && blue.abs_diff(*red) <= 1
            }),
            "{pixels:?}"
        );
    }

    #[rstest]
    #[case::white(&[0.0, 0.18, 1.0], 80.0)]
    #[case::brighter(&[0.18, 12.5, 1.0], 1000.0)]
    #[case::nothing(&[0.0; 33], 0.0)]
    #[case::in_another_group(&[&[0.0; 32][..], &[2.0]].concat(), 160.0)]
    fn only_what_is_shown_is_measured(#[case] levels: &[f32], #[case] brightest: f32) {
        let Ok(card) = Card::get() else {
            return;
        };
        let (surface, shown) = greys(&card, levels);
        let measured = Peak::new(&card)
            .unwrap()
            .measure(&card, &surface, shown)
            .unwrap();

        assert!((measured - brightest).abs() < 0.1, "{measured}");
    }
}
