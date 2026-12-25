//! D3D11 GPU `BGRA/R10G10B10A2/FP16 -> NV12/P010` converter + HDR->SDR tone-mapping via `ID3D11VideoProcessor`
//! backed by a 4-texture VRAM ring-pool (`docs/PLAN.md §4.3 & §8.1`).

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoContext1, ID3D11VideoDevice, ID3D11VideoProcessor,
    ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_COLOR_SPACE_TYPE,
    DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020,
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_FORMAT_R10G10B10A2_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::StreamError;

const RING_POOL_SIZE: usize = 4;

/// GPU color-space converter (`BGRA8` / `HDR10` -> `NV12` / `P010`) with a 4-texture VRAM ring-pool.
pub struct D3D11VideoConverter {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    video_context1: Option<ID3D11VideoContext1>,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    width: u32,
    height: u32,
    output_format: DXGI_FORMAT,
    output_color_space: DXGI_COLOR_SPACE_TYPE,
    last_in_color_space: Option<DXGI_COLOR_SPACE_TYPE>,
    last_out_color_space: Option<DXGI_COLOR_SPACE_TYPE>,
    pool_textures: Vec<ID3D11Texture2D>,
    pool_views: Vec<ID3D11VideoProcessorOutputView>,
    ring_cursor: usize,
}

impl D3D11VideoConverter {
    /// Creates a GPU-only `ID3D11VideoProcessor` converting `(in_w, in_h)` -> `(out_w, out_h)` (`NV12` or `P010`)
    /// using a default `60 fps` content descriptor.
    pub fn new(
        device: ID3D11Device,
        context: &ID3D11DeviceContext,
        in_w: u32,
        in_h: u32,
        out_w: u32,
        out_h: u32,
        output_p010: bool,
    ) -> Result<Self, StreamError> {
        Self::new_with_fps(device, context, in_w, in_h, out_w, out_h, output_p010, 60)
    }

    /// Creates a GPU-only `ID3D11VideoProcessor` configured for the negotiated stream refresh rate.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_fps(
        device: ID3D11Device,
        context: &ID3D11DeviceContext,
        in_w: u32,
        in_h: u32,
        out_w: u32,
        out_h: u32,
        output_p010: bool,
        fps: u32,
    ) -> Result<Self, StreamError> {
        let video_device: ID3D11VideoDevice = device.cast()?;
        let video_context: ID3D11VideoContext = context.cast()?;
        let video_context1 = video_context.cast::<ID3D11VideoContext1>().ok();
        let safe_fps = fps.clamp(1, 240);

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: safe_fps,
                Denominator: 1,
            },
            InputWidth: in_w,
            InputHeight: in_h,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: safe_fps,
                Denominator: 1,
            },
            OutputWidth: out_w,
            OutputHeight: out_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };

        // SAFETY: Creates D3D11 video processor enumerator & processor for GPU color conversion.
        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&content_desc) }?;
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0) }?;

        let output_format = if output_p010 {
            DXGI_FORMAT_P010
        } else {
            DXGI_FORMAT_NV12
        };

        let mut pool_textures = Vec::with_capacity(RING_POOL_SIZE);
        let mut pool_views = Vec::with_capacity(RING_POOL_SIZE);

        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: out_w,
            Height: out_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: output_format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };

        let ov_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: Default::default(),
            },
        };

        for _ in 0..RING_POOL_SIZE {
            let mut tex = None;
            // SAFETY: Allocates GPU VRAM output surface (`NV12` / `P010`).
            unsafe { device.CreateTexture2D(&tex_desc, None, Some(&mut tex)) }?;
            let tex = tex.ok_or_else(|| StreamError::Encoder("NV12 ring texture null".into()))?;
            let mut view = None;
            // SAFETY: Creates video processor output view for `tex`.
            unsafe {
                video_device.CreateVideoProcessorOutputView(
                    &tex,
                    &enumerator,
                    &ov_desc,
                    Some(&mut view),
                )
            }?;
            let view = view.ok_or_else(|| {
                StreamError::Encoder("CreateVideoProcessorOutputView returned null".into())
            })?;
            pool_textures.push(tex);
            pool_views.push(view);
        }

        let output_color_space = output_color_space_for(output_p010, output_p010);

        Ok(Self {
            video_device,
            video_context,
            video_context1,
            enumerator,
            processor,
            width: out_w,
            height: out_h,
            output_format,
            output_color_space,
            last_in_color_space: None,
            last_out_color_space: None,
            pool_textures,
            pool_views,
            ring_cursor: 0,
        })
    }

    /// Configures whether P010 output uses SDR BT.709 Full-range or HDR10 (Rec.2020 PQ Limited).
    pub fn set_output_hdr(&mut self, hdr10: bool) {
        self.output_color_space =
            output_color_space_for(self.output_format == DXGI_FORMAT_P010, hdr10);
    }

    #[must_use]
    pub const fn output_dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[must_use]
    pub const fn output_format(&self) -> DXGI_FORMAT {
        self.output_format
    }

    /// Converts an input desktop GPU texture (`BGRA8` / `R10G10B10A2` / `FP16`) into the next
    /// `NV12`/`P010` surface in the 4-slot VRAM ring-pool without leaving GPU memory.
    pub fn convert_to_ring_surface(
        &mut self,
        src_texture: &ID3D11Texture2D,
        src_format: DXGI_FORMAT,
    ) -> Result<ID3D11Texture2D, StreamError> {
        let idx = self.ring_cursor;
        self.ring_cursor = (self.ring_cursor + 1) % self.pool_textures.len();

        let in_cs = input_color_space(src_format);
        let out_cs = self.output_color_space;
        if self.last_in_color_space != Some(in_cs) || self.last_out_color_space != Some(out_cs) {
            if let Some(vc1) = &self.video_context1 {
                // SAFETY: Configures input/output color spaces via ID3D11VideoContext1 when changed.
                unsafe {
                    vc1.VideoProcessorSetStreamColorSpace1(&self.processor, 0, in_cs);
                    vc1.VideoProcessorSetOutputColorSpace1(&self.processor, out_cs);
                }
            } else {
                // Fallback for drivers lacking ID3D11VideoContext1: BT.709 Full-range bitfields.
                let in_legacy = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
                let nominal_range_bits = if out_cs == DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709 {
                    2u32 << 4 // 0-255 full range
                } else {
                    1u32 << 4 // 16-235 studio range
                };
                let out_legacy = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: (1u32 << 2) | nominal_range_bits, // YCbCr_Matrix = BT.709
                };
                // SAFETY: Applies legacy D3D11 color-space flags on valid video processor.
                unsafe {
                    self.video_context.VideoProcessorSetStreamColorSpace(
                        &self.processor,
                        0,
                        &in_legacy,
                    );
                    self.video_context
                        .VideoProcessorSetOutputColorSpace(&self.processor, &out_legacy);
                }
            }
            self.last_in_color_space = Some(in_cs);
            self.last_out_color_space = Some(out_cs);
        }

        let iv_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: Default::default(),
            },
        };
        let mut input_view: Option<ID3D11VideoProcessorInputView> = None;
        // SAFETY: Wraps `src_texture` for the duration of `VideoProcessorBlt`.
        unsafe {
            self.video_device.CreateVideoProcessorInputView(
                src_texture,
                &self.enumerator,
                &iv_desc,
                Some(&mut input_view),
            )
        }?;
        let input_view = input_view.ok_or_else(|| {
            StreamError::Encoder("CreateVideoProcessorInputView returned null".into())
        })?;

        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            OutputIndex: 0,
            InputFrameOrField: 0,
            PastFrames: 0,
            FutureFrames: 0,
            ppPastSurfaces: std::ptr::null_mut(),
            pInputSurface: std::mem::ManuallyDrop::new(Some(input_view.clone())),
            ppFutureSurfaces: std::ptr::null_mut(),
            ppPastSurfacesRight: std::ptr::null_mut(),
            pInputSurfaceRight: std::mem::ManuallyDrop::new(None),
            ppFutureSurfacesRight: std::ptr::null_mut(),
        };

        // SAFETY: Performs GPU-side color conversion / scaling / HDR->SDR tone-mapping.
        let blt_res = unsafe {
            self.video_context.VideoProcessorBlt(
                &self.processor,
                &self.pool_views[idx],
                0,
                std::slice::from_ref(&stream),
            )
        };
        // SAFETY: Release the cloned COM interface inside `ManuallyDrop` after `VideoProcessorBlt`.
        unsafe {
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurfaceRight);
        }
        drop(input_view);
        blt_res?;

        Ok(self.pool_textures[idx].clone())
    }
}

fn input_color_space(fmt: DXGI_FORMAT) -> DXGI_COLOR_SPACE_TYPE {
    if fmt == DXGI_FORMAT_R10G10B10A2_UNORM {
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
    } else if fmt == DXGI_FORMAT_R16G16B16A16_FLOAT {
        // Windows HDR desktop composition uses linear scRGB (FP16, gamma 1.0, BT.709 primaries).
        DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
    } else {
        DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
    }
}

/// Selects exact YCbCr output color space:
/// - SDR (`Sdr8Bit` / `Sdr10Bit`): BT.709 **Full-range (0-255)** matching desktop RGB directly.
/// - HDR10 (`P010` + `hdr10`): Rec.2020 PQ (G2084) Studio range per CTA-861/MediaCodec spec.
fn output_color_space_for(output_p010: bool, hdr10: bool) -> DXGI_COLOR_SPACE_TYPE {
    if output_p010 && hdr10 {
        DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020
    } else {
        DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    #[test]
    fn maps_fp16_scrgb_hdr10_and_sdr_color_spaces_correctly() {
        assert_eq!(
            input_color_space(DXGI_FORMAT_R16G16B16A16_FLOAT),
            DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
        );
        assert_eq!(
            input_color_space(DXGI_FORMAT_R10G10B10A2_UNORM),
            DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
        );
        assert_eq!(
            input_color_space(DXGI_FORMAT_B8G8R8A8_UNORM),
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
        );
    }

    #[test]
    fn selects_bt709_full_range_for_sdr_and_bt2020_pq_studio_for_hdr10() {
        assert_eq!(
            output_color_space_for(false, false),
            DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709
        );
        assert_eq!(
            output_color_space_for(true, false),
            DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709
        );
        assert_eq!(
            output_color_space_for(true, true),
            DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020
        );
    }
}
