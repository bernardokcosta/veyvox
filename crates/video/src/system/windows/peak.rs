//! How bright the brightest colour of a picture is.

use std::{thread, time::Duration};

use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct3D::{
                D3D_SRV_DIMENSION_TEXTURE2D,
                Fxc::{D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_IEEE_STRICTNESS, D3DCompile},
            },
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BIND_UNORDERED_ACCESS, D3D11_BOX, D3D11_BUFFER_DESC, D3D11_BUFFER_UAV,
                D3D11_BUFFER_UAV_FLAG_RAW, D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT,
                D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS, D3D11_SHADER_RESOURCE_VIEW_DESC,
                D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_SRV, D3D11_UAV_DIMENSION_BUFFER,
                D3D11_UNORDERED_ACCESS_VIEW_DESC, D3D11_UNORDERED_ACCESS_VIEW_DESC_0,
                D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, ID3D11Buffer, ID3D11ComputeShader,
                ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11UnorderedAccessView,
            },
            Dxgi::{
                Common::{
                    DXGI_FORMAT_R16G16B16A16_TYPELESS, DXGI_FORMAT_R16G16B16A16_UINT,
                    DXGI_FORMAT_R32_TYPELESS,
                },
                DXGI_ERROR_WAS_STILL_DRAWING,
            },
        },
    },
    core::{Error, Result, s},
};

use super::{
    card::{About, Card},
    colour::WHITE,
    surface::Surface,
};
use crate::Size;

/// The result is one number.
const RESULT: u32 = 4;
const DIMENSIONS: u32 = 16;
/// How many pixels a group of the shader looks at each way.
const GROUP: u32 = 16;
const PAUSE: Duration = Duration::from_micros(500);
const PATIENCE: u32 = 1000;

/// Measures pictures.
pub(super) struct Peak {
    shader: ID3D11ComputeShader,
    dimensions: ID3D11Buffer,
    result: ID3D11Buffer,
    written: ID3D11UnorderedAccessView,
    readable: ID3D11Buffer,
    input: Option<Input>,
}

struct Input {
    size: Size,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

fn buffer(card: &Card, about: &D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
    let mut made = None;
    // SAFETY: the description and the place live until the call returns.
    unsafe {
        card.device.CreateBuffer(about, None, Some(&raw mut made))?;
    }
    made.ok_or_else(Error::empty)
}

impl Peak {
    pub(super) fn new(card: &Card) -> Result<Self> {
        let source = include_bytes!("peak.hlsl");
        let mut shader = None;
        // SAFETY: the source is as long as is said, and the places live until the calls return.
        // What is compiled is as long as it says.
        unsafe {
            let mut compiled = None;
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                s!("peak"),
                None,
                None,
                s!("main"),
                s!("cs_5_0"),
                D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_IEEE_STRICTNESS,
                0,
                &raw mut compiled,
                None,
            )?;
            let compiled = compiled.ok_or_else(Error::empty)?;
            let bytes = std::slice::from_raw_parts(
                compiled.GetBufferPointer().cast::<u8>(),
                compiled.GetBufferSize(),
            );
            card.device
                .CreateComputeShader(bytes, None, Some(&raw mut shader))?;
        }

        let result = D3D11_BUFFER_DESC {
            ByteWidth: RESULT,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0.cast_unsigned(),
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0.cast_unsigned(),
            ..Default::default()
        };
        let readable = D3D11_BUFFER_DESC {
            ByteWidth: RESULT,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            ..Default::default()
        };
        let dimensions = D3D11_BUFFER_DESC {
            ByteWidth: DIMENSIONS,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0.cast_unsigned(),
            ..Default::default()
        };
        let result = buffer(card, &result)?;
        Ok(Self {
            shader: shader.ok_or_else(Error::empty)?,
            dimensions: buffer(card, &dimensions)?,
            written: written(card, &result)?,
            result,
            readable: buffer(card, &readable)?,
            input: None,
        })
    }

    /// How bright the brightest colour is, in candela per square metre.
    pub(super) fn measure(&mut self, card: &Card, surface: &Surface, shown: Size) -> Result<f32> {
        let input = match self.input.take().filter(|input| input.size == shown) {
            Some(input) => input,
            None => Input::new(card, shown)?,
        };
        let context = &card.context;
        let part = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: shown.width,
            bottom: shown.height,
            back: 1,
        };
        let dimensions = [shown.width, shown.height, 0, 0];
        {
            let _alone = card.alone();
            // SAFETY: everything they are given lives until the last of them returns, the part
            // is inside of both textures, and nobody else uses the card meanwhile.
            unsafe {
                context.CopySubresourceRegion(
                    &input.texture,
                    0,
                    0,
                    0,
                    0,
                    &surface.texture,
                    surface.slice,
                    Some(&raw const part),
                );
                context.UpdateSubresource(
                    &self.dimensions,
                    0,
                    None,
                    dimensions.as_ptr().cast(),
                    0,
                    0,
                );
                context.ClearUnorderedAccessViewUint(&self.written, &[0; 4]);

                context.CSSetShader(&self.shader, None);
                context.CSSetShaderResources(0, Some(&[Some(input.view.clone())]));
                let written = [Some(self.written.clone())];
                context.CSSetUnorderedAccessViews(0, 1, Some(written.as_ptr()), None);
                context.CSSetConstantBuffers(0, Some(&[Some(self.dimensions.clone())]));
                context.Dispatch(shown.width.div_ceil(GROUP), shown.height.div_ceil(GROUP), 1);

                context.CSSetShaderResources(0, Some(&[None]));
                context.CSSetUnorderedAccessViews(0, 1, Some([None].as_ptr()), None);
                context.CSSetConstantBuffers(0, Some(&[None]));
                context.CSSetShader(None, None);
                context.CopyResource(&self.readable, &self.result);
            }
        }
        self.input = Some(input);

        Ok(self.read(card)? * WHITE)
    }

    fn read(&self, card: &Card) -> Result<f32> {
        for _ in 0..PATIENCE {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: the place lives until the call returns. The buffer has one number, which can
            // be read until it is unmapped.
            unsafe {
                let result = card.context.Map(
                    &self.readable,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0.cast_unsigned(),
                    Some(&raw mut mapped),
                );
                match result {
                    Ok(()) => {
                        let number = mapped.pData.cast::<f32>().read_unaligned();
                        card.context.Unmap(&self.readable, 0);
                        return Ok(number);
                    }
                    Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {}
                    Err(error) => return Err(error),
                }
            }
            thread::sleep(PAUSE);
        }
        Err(E_FAIL.into())
    }
}

fn written(card: &Card, result: &ID3D11Buffer) -> Result<ID3D11UnorderedAccessView> {
    let about = D3D11_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
        Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D11_BUFFER_UAV {
                FirstElement: 0,
                NumElements: 1,
                Flags: D3D11_BUFFER_UAV_FLAG_RAW.0.cast_unsigned(),
            },
        },
    };
    let mut view = None;
    // SAFETY: the description and the place live until the call returns.
    unsafe {
        card.device.CreateUnorderedAccessView(
            result,
            Some(&raw const about),
            Some(&raw mut view),
        )?;
    }
    view.ok_or_else(Error::empty)
}

impl Input {
    fn new(card: &Card, size: Size) -> Result<Self> {
        let texture = card.texture(&About::new(
            size,
            DXGI_FORMAT_R16G16B16A16_TYPELESS,
            D3D11_BIND_SHADER_RESOURCE,
        ))?;
        let about = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R16G16B16A16_UINT,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let mut view = None;
        // SAFETY: the description and the place live until the call returns.
        unsafe {
            card.device.CreateShaderResourceView(
                &texture,
                Some(&raw const about),
                Some(&raw mut view),
            )?;
        }
        Ok(Self {
            size,
            texture,
            view: view.ok_or_else(Error::empty)?,
        })
    }
}
