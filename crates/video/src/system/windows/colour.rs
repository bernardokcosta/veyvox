//! How bright the colours of a screen are.

use std::mem;

use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
            DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
            GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
        },
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID},
        Graphics::{
            Dxgi::{
                Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, CreateDXGIFactory1,
                IDXGIFactory1, IDXGIOutput6,
            },
            Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
        },
    },
    core::{Interface as _, Result},
};

use super::sources::Place;

/// The brightness of white where nothing says otherwise, in candela per square metre.
pub(super) const WHITE: f32 = 80.0;

/// How bright the colours of a screen can be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Range {
    /// Whether they go beyond white.
    pub(super) is_high: bool,
    /// How bright white is.
    pub(super) white: f32,
}

/// Of the screen itself, or the one that a window is on.
pub(super) fn range(place: Place) -> Result<Range> {
    let screen = match place {
        Place::Screen(screen) => screen,
        // SAFETY: it takes a number, which may be of a window that is gone.
        Place::Window(window) => unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) },
    };
    let usual = Range {
        is_high: false,
        white: WHITE,
    };
    let Some(output) = output(screen)? else {
        return Ok(usual);
    };
    // SAFETY: they take nothing.
    let (about, adapter) = unsafe {
        let adapter = output.GetParent::<windows::Win32::Graphics::Dxgi::IDXGIAdapter>()?;
        (output.GetDesc1()?, adapter.GetDesc()?.AdapterLuid)
    };
    if about.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        return Ok(usual);
    }
    Ok(Range {
        is_high: true,
        white: white(adapter, &about.DeviceName).unwrap_or(WHITE),
    })
}

fn output(screen: HMONITOR) -> Result<Option<IDXGIOutput6>> {
    // SAFETY: they take only numbers. An error means that there are no more.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let adapters = (0..).map_while(|index| factory.EnumAdapters1(index).ok());
        for adapter in adapters {
            let mut outputs = (0..).map_while(|index| adapter.EnumOutputs(index).ok());
            let own =
                outputs.find(|output| output.GetDesc().is_ok_and(|about| about.Monitor == screen));
            if let Some(own) = own {
                return own.cast().map(Some);
            }
        }
    }
    Ok(None)
}

/// What somebody chose in the settings of Windows for how bright ordinary programs are.
fn white(adapter: LUID, name: &[u16]) -> Option<f32> {
    let target = paths()?
        .into_iter()
        .filter(|path| path.sourceInfo.adapterId == adapter)
        .find(|path| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(),
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            // SAFETY: the place is as large as it says and lives until the call returns.
            let answer = unsafe { DisplayConfigGetDeviceInfo(&raw mut source.header) };
            answer == 0 && source.viewGdiDeviceName == *name
        })?
        .targetInfo;

    let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            size: size::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(),
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    // SAFETY: as above.
    let answer = unsafe { DisplayConfigGetDeviceInfo(&raw mut level.header) };
    #[expect(clippy::cast_precision_loss, reason = "a few thousand at most")]
    let white = level.SDRWhiteLevel as f32 / 1000.0 * WHITE;
    (answer == 0 && white > 0.0).then_some(white)
}

/// How often to ask again when screens change meanwhile.
const TRIES: u32 = 3;

/// Which outputs of cards show what at the moment.
fn paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    for _ in 0..TRIES {
        let (mut paths, mut modes) = (0, 0);
        // SAFETY: the places live until the calls return, and are as large as it is told.
        unsafe {
            let known =
                GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut paths, &raw mut modes);
            if known != ERROR_SUCCESS {
                return None;
            }
            let mut list = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
            let mut details = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
            let asked = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut paths,
                list.as_mut_ptr(),
                &raw mut modes,
                details.as_mut_ptr(),
                None,
            );
            if asked == ERROR_SUCCESS {
                list.truncate(paths as usize);
                return Some(list);
            }
            if asked != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
        }
    }
    None
}

fn size<T>() -> u32 {
    u32::try_from(mem::size_of::<T>()).unwrap_or_default()
}
