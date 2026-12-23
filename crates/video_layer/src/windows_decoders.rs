//! Asks Direct3D 11, which mpv decodes with, what the graphics card can decode.
#![allow(unsafe_code)]

use player_api::VideoCodec;
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11VideoDevice, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
    D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10,
    D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2, D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
    D3D11_SDK_VERSION, D3D11_VIDEO_DECODER_DESC,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;

use crate::decoders::Decoder;

/// What is asked for. No graphics card decodes H.264 in ten bits, so there is no profile for it.
const PROFILES: [(GUID, VideoCodec, bool); 7] = [
    (
        D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        VideoCodec::H264,
        false,
    ),
    (D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, VideoCodec::Hevc, false),
    (
        D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10,
        VideoCodec::Hevc,
        true,
    ),
    (
        D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
        VideoCodec::Vp9,
        false,
    ),
    (
        D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
        VideoCodec::Vp9,
        true,
    ),
    (
        D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
        VideoCodec::Av1,
        false,
    ),
    (
        D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
        VideoCodec::Av1,
        true,
    ),
];

/// Picture sizes asked for, largest first.
const SIZES: [(u32, u32); 4] = [(7680, 4320), (3840, 2160), (2560, 1440), (1920, 1080)];

/// What the graphics card decodes; empty when Windows does not tell.
pub(crate) fn decoders_of_this_pc() -> Vec<Decoder> {
    let device = match video_device() {
        Ok(device) => device,
        Err(error) => {
            tracing::warn!(%error, "Windows does not say what the graphics card decodes");
            return Vec::new();
        }
    };
    let decoders: Vec<Decoder> = PROFILES
        .iter()
        .filter_map(|(profile, codec, is_ten_bit)| {
            Some(Decoder {
                codec: *codec,
                is_ten_bit: *is_ten_bit,
                max_height: largest_height(&device, profile, *is_ten_bit)?,
            })
        })
        .collect();
    tracing::info!(?decoders, "what the graphics card decodes");
    decoders
}

/// The graphics card mpv uses: the system's first.
fn video_device() -> windows::core::Result<ID3D11VideoDevice> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: a plain call; `device` outlives it and receives an owned object or stays empty.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }?;
    device.ok_or_else(windows::core::Error::empty)?.cast()
}

/// The tallest picture `profile` decodes; `None` when the card does not know it at all.
fn largest_height(device: &ID3D11VideoDevice, profile: &GUID, is_ten_bit: bool) -> Option<u32> {
    let format = if is_ten_bit {
        DXGI_FORMAT_P010
    } else {
        DXGI_FORMAT_NV12
    };
    SIZES.iter().find_map(|&(width, height)| {
        let wanted = D3D11_VIDEO_DECODER_DESC {
            Guid: *profile,
            SampleWidth: width,
            SampleHeight: height,
            OutputFormat: format,
        };
        // SAFETY: plain calls on a live device; both pointers are to values that outlive them.
        let ways = unsafe {
            device
                .CheckVideoDecoderFormat(profile, format)
                .ok()
                .filter(|known| known.as_bool())
                .and_then(|_| device.GetVideoDecoderConfigCount(&wanted).ok())
        };
        ways.filter(|count| *count > 0).map(|_| height)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the real graphics card"]
    fn a_pc_with_a_graphics_card_decodes_h264() {
        let decoders = decoders_of_this_pc();
        let decodes_h264 = decoders.iter().any(|d| d.codec == VideoCodec::H264);
        assert!(decodes_h264, "{decoders:?}");
    }
}
