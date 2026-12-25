//! `IDXGIOutput5::DuplicateOutput1` capture, `SetGPUThreadPriority(7)`,
//! separate hardware pointer shape/position extraction, and `<100ms` `DXGI_ERROR_ACCESS_LOST` recovery.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use warp_proto::media::PointerUpdate;
use warp_win::power::is_secure_desktop_active;
use windows::Win32::Foundation::{E_ACCESSDENIED, HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE,
    DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    DXGI_OUTDUPL_POINTER_SHAPE_INFO, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
    IDXGIOutput, IDXGIOutput5, IDXGIOutputDuplication,
};
use windows::core::Interface;

use crate::StreamError;
use crate::capture::{CaptureStatus, CapturedFrame, DesktopCapturer};

const DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME: u32 = 1;
const DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR: u32 = 2;
const DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR: u32 = 4;
const DXGI_RING_POOL_SIZE: usize = 3;
const MAX_POINTER_SHAPE_BYTES: usize = 4 * 1024 * 1024;

/// Zero-copy DXGI Desktop Duplication capturer bound to a specific output (`docs/docs/PLAN.md §4.3`).
pub struct DxgiDesktopCapturer {
    adapter: IDXGIAdapter1,
    output_name: String,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    ring_textures: Vec<ID3D11Texture2D>,
    ring_cursor: usize,
    width: u32,
    height: u32,
    start_instant: Instant,
    pointer_shape_id: u32,
    pointer_buf: Vec<u8>,
}

impl DxgiDesktopCapturer {
    /// Initializes D3D11 + `IDXGIOutput5::DuplicateOutput1` on the target output (or primary desktop).
    pub fn open(preferred_output_name: Option<&str>) -> Result<Self, StreamError> {
        // SAFETY: Creates DXGI factory.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let (adapter, output, output_name, width, height) =
            find_target_output(&factory, preferred_output_name)?;

        let adapter_base: IDXGIAdapter = adapter.cast()?;
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];

        // SAFETY: Creates D3D11 device directly on the owning DXGI adapter (`Same-Adapter Affinity`).
        unsafe {
            D3D11CreateDevice(
                &adapter_base,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }

        let device =
            device.ok_or_else(|| StreamError::Capture("D3D11CreateDevice returned null".into()))?;
        let context =
            context.ok_or_else(|| StreamError::Capture("D3D11CreateDevice null context".into()))?;

        // Enable multithread protection for shared GPU texture use with Media Foundation MFT (`docs/PLAN.md §8.1`).
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            // SAFETY: Enables internal D3D11 thread safety lock.
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }

        // Elevate GPU scheduler priority so capture/encode isn't starved by 99% GPU games (`docs/PLAN.md §4.3`).
        if let Ok(dxgi_dev) = device.cast::<IDXGIDevice>() {
            // SAFETY: Highest user-mode GPU thread priority `7`.
            let _ = unsafe { dxgi_dev.SetGPUThreadPriority(7) };
        }

        let duplication = create_duplication(&output, &device)?;

        Ok(Self {
            adapter,
            output_name,
            device,
            context,
            duplication,
            ring_textures: Vec::new(),
            ring_cursor: 0,
            width,
            height,
            start_instant: Instant::now(),
            pointer_shape_id: 1,
            pointer_buf: Vec::new(),
        })
    }

    #[must_use]
    pub fn d3d11_device(&self) -> &ID3D11Device {
        &self.device
    }

    #[must_use]
    pub fn d3d11_context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    #[must_use]
    pub fn adapter(&self) -> &IDXGIAdapter1 {
        &self.adapter
    }

    /// Re-initializes `IDXGIOutputDuplication` in `< 100ms` after `DXGI_ERROR_ACCESS_LOST`.
    pub fn recreate_duplication(&mut self) -> Result<(), StreamError> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let (_, output, name, w, h) = find_target_output(&factory, Some(&self.output_name))?;
        self.output_name = name;
        self.width = w;
        self.height = h;
        self.ring_textures.clear();
        self.ring_cursor = 0;
        self.duplication = create_duplication(&output, &self.device)?;
        Ok(())
    }

    fn ensure_gpu_copy_texture(
        &mut self,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D, StreamError> {
        let pool_valid = self.ring_textures.len() == DXGI_RING_POOL_SIZE
            && self.ring_textures.first().is_some_and(|existing| {
                let mut cur_desc = D3D11_TEXTURE2D_DESC::default();
                // SAFETY: Reads texture descriptor.
                unsafe { existing.GetDesc(&mut cur_desc) };
                cur_desc.Width == desc.Width
                    && cur_desc.Height == desc.Height
                    && cur_desc.Format == desc.Format
            });

        if !pool_valid {
            self.ring_textures.clear();
            self.ring_cursor = 0;
            let tex_desc = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            for _ in 0..DXGI_RING_POOL_SIZE {
                let mut tex: Option<ID3D11Texture2D> = None;
                // SAFETY: Allocates default VRAM copy texture matching desktop dimensions/format.
                unsafe { self.device.CreateTexture2D(&tex_desc, None, Some(&mut tex)) }?;
                let tex = tex
                    .ok_or_else(|| StreamError::Capture("CreateTexture2D returned null".into()))?;
                self.ring_textures.push(tex);
            }
        }

        let idx = self.ring_cursor;
        self.ring_cursor = (self.ring_cursor + 1) % self.ring_textures.len();
        Ok(self.ring_textures[idx].clone())
    }

    fn read_pointer_update(&mut self, info: &DXGI_OUTDUPL_FRAME_INFO) -> Option<PointerUpdate> {
        if info.LastMouseUpdateTime == 0 && info.PointerShapeBufferSize == 0 {
            return None;
        }
        let pos: POINT = info.PointerPosition.Position;
        let visible = info.PointerPosition.Visible.as_bool();

        let (width, height, hx, hy, bgra_pixels) = if info.PointerShapeBufferSize > 0
            && (info.PointerShapeBufferSize as usize) <= MAX_POINTER_SHAPE_BYTES
        {
            self.pointer_buf
                .resize(info.PointerShapeBufferSize as usize, 0);
            let mut req_size = 0u32;
            let mut shape_info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            // SAFETY: `self.pointer_buf` has `PointerShapeBufferSize` capacity.
            let res = unsafe {
                self.duplication.GetFramePointerShape(
                    self.pointer_buf.len() as u32,
                    self.pointer_buf.as_mut_ptr().cast::<c_void>(),
                    &mut req_size,
                    &mut shape_info,
                )
            };
            if res.is_ok() {
                self.pointer_shape_id = self.pointer_shape_id.wrapping_add(1).max(1);
                let valid = (req_size as usize).min(self.pointer_buf.len());
                let (w, h, pixels) = convert_pointer_shape(&shape_info, &self.pointer_buf[..valid]);
                (
                    w,
                    h,
                    shape_info.HotSpot.x.clamp(0, u16::MAX as i32) as u16,
                    shape_info.HotSpot.y.clamp(0, u16::MAX as i32) as u16,
                    pixels,
                )
            } else {
                (0, 0, 0, 0, Vec::new())
            }
        } else {
            (0, 0, 0, 0, Vec::new())
        };

        Some(PointerUpdate {
            visible,
            x: pos.x,
            y: pos.y,
            hotspot_x: hx,
            hotspot_y: hy,
            shape_id: self.pointer_shape_id,
            width,
            height,
            bgra_pixels,
        })
    }
}

impl DesktopCapturer for DxgiDesktopCapturer {
    fn acquire_next_frame(&mut self, timeout_ms: u32) -> Result<CaptureStatus, StreamError> {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;

        // SAFETY: Acquires next desktop frame from `IDXGIOutputDuplication`.
        let res = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
        };

        if let Err(err) = res {
            let code = err.code();
            if code == DXGI_ERROR_WAIT_TIMEOUT {
                return Ok(CaptureStatus::Timeout);
            }
            if code == DXGI_ERROR_ACCESS_LOST
                || code == E_ACCESSDENIED
                || code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE
            {
                if is_secure_desktop_active() {
                    return Ok(CaptureStatus::SecureDesktopActive);
                }
                // Attempt sub-100ms duplication recreation immediately (`docs/docs/PLAN.md §4.3`).
                let started = Instant::now();
                while started.elapsed() < Duration::from_millis(90) {
                    if self.recreate_duplication().is_ok() {
                        // Recovered cleanly: signal caller to poll next frame without tearing down.
                        return Ok(CaptureStatus::Timeout);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                return Ok(CaptureStatus::AccessLost);
            }
            return Err(StreamError::Windows(err));
        }

        struct FrameReleaseGuard(IDXGIOutputDuplication);
        impl Drop for FrameReleaseGuard {
            fn drop(&mut self) {
                // SAFETY: Paired with successful `AcquireNextFrame`.
                let _ = unsafe { self.0.ReleaseFrame() };
            }
        }
        let _release_guard = FrameReleaseGuard(self.duplication.clone());

        let pointer = self.read_pointer_update(&frame_info);
        if frame_info.AccumulatedFrames == 0 {
            if let Some(ptr) = pointer {
                return Ok(CaptureStatus::PointerOnly(ptr));
            }
            return Ok(CaptureStatus::Timeout);
        }

        let Some(res_obj) = resource else {
            return Ok(CaptureStatus::Timeout);
        };
        let desktop_tex: ID3D11Texture2D = res_obj.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Reads desktop texture format & size.
        unsafe { desktop_tex.GetDesc(&mut desc) };
        self.width = desc.Width;
        self.height = desc.Height;

        let copy_tex = self.ensure_gpu_copy_texture(&desc)?;
        // SAFETY: Copies desktop frame strictly in GPU VRAM before releasing duplication lock.
        unsafe { self.context.CopyResource(&copy_tex, &desktop_tex) };

        let capture_timestamp_us = self.start_instant.elapsed().as_micros() as u64;
        Ok(CaptureStatus::Frame(CapturedFrame {
            texture: copy_tex,
            width: desc.Width,
            height: desc.Height,
            format: desc.Format,
            capture_timestamp_us,
            pointer,
        }))
    }

    fn output_dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

fn find_target_output(
    factory: &IDXGIFactory1,
    preferred_name: Option<&str>,
) -> Result<(IDXGIAdapter1, IDXGIOutput, String, u32, u32), StreamError> {
    let mut fallback: Option<(IDXGIAdapter1, IDXGIOutput, String, u32, u32)> = None;
    let mut adapter_idx = 0u32;

    loop {
        // SAFETY: Enumerates DXGI adapters.
        let adapter = match unsafe { factory.EnumAdapters1(adapter_idx) } {
            Ok(a) => a,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(StreamError::Windows(e)),
        };
        adapter_idx += 1;

        let mut out_idx = 0u32;
        loop {
            // SAFETY: Enumerates DXGI outputs attached to `adapter`.
            let output = match unsafe { adapter.EnumOutputs(out_idx) } {
                Ok(o) => o,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => break,
            };
            out_idx += 1;

            // SAFETY: Reads output descriptor.
            let Ok(desc) = (unsafe { output.GetDesc() }) else {
                continue;
            };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            let end = desc
                .DeviceName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.DeviceName.len());
            let name = String::from_utf16_lossy(&desc.DeviceName[..end]);
            let rect = desc.DesktopCoordinates;
            let w = (rect.right - rect.left).max(0) as u32;
            let h = (rect.bottom - rect.top).max(0) as u32;

            if preferred_name.is_some_and(|p| p.eq_ignore_ascii_case(&name)) {
                return Ok((adapter, output, name, w, h));
            }
            if fallback.is_none() {
                fallback = Some((adapter.clone(), output, name, w, h));
            }
        }
    }

    fallback.ok_or_else(|| StreamError::Capture("No attached DXGI desktop output found".into()))
}

fn create_duplication(
    output: &IDXGIOutput,
    device: &ID3D11Device,
) -> Result<IDXGIOutputDuplication, StreamError> {
    let output5: IDXGIOutput5 = output.cast()?;
    let formats = [
        DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_FLOAT,
    ];
    // SAFETY: Creates `IDXGIOutputDuplication` supporting SDR 8-bit and HDR10/FP16 surfaces.
    let dupl = unsafe { output5.DuplicateOutput1(device, 0, &formats) }?;
    Ok(dupl)
}

fn convert_pointer_shape(
    info: &DXGI_OUTDUPL_POINTER_SHAPE_INFO,
    raw: &[u8],
) -> (u16, u16, Vec<u8>) {
    let w = info.Width.min(u16::MAX as u32) as u16;
    let h_raw = match info.Type {
        DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME => info.Height / 2,
        _ => info.Height,
    };
    let h = h_raw.min(u16::MAX as u32) as u16;
    let w_usize = usize::from(w);
    let h_usize = usize::from(h);
    let Some(byte_len) = w_usize
        .checked_mul(h_usize)
        .and_then(|v| v.checked_mul(4))
        .filter(|&len| len <= MAX_POINTER_SHAPE_BYTES)
    else {
        return (0, 0, Vec::new());
    };

    match info.Type {
        DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR | DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR => {
            let mut out = vec![0u8; byte_len];
            let pitch = info.Pitch as usize;
            for y in 0..h_usize {
                let src_off = y * pitch;
                let dst_off = y * w_usize * 4;
                if src_off + w_usize * 4 <= raw.len() {
                    out[dst_off..dst_off + w_usize * 4]
                        .copy_from_slice(&raw[src_off..src_off + w_usize * 4]);
                }
            }
            (w, h, out)
        }
        DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME => {
            let mut out = vec![0u8; byte_len];
            let pitch = info.Pitch as usize;
            let xor_offset = h_usize * pitch;
            for y in 0..h_usize {
                for x in 0..w_usize {
                    let byte_idx = y * pitch + (x / 8);
                    let bit = 0x80u8 >> (x % 8);
                    let and_bit = raw.get(byte_idx).is_some_and(|b| (b & bit) != 0);
                    let xor_bit = raw
                        .get(xor_offset + byte_idx)
                        .is_some_and(|b| (b & bit) != 0);
                    let dst = (y * w_usize + x) * 4;
                    match (and_bit, xor_bit) {
                        (true, false) => out[dst..dst + 4].copy_from_slice(&[0, 0, 0, 0]),
                        (false, false) => out[dst..dst + 4].copy_from_slice(&[0, 0, 0, 255]),
                        _ => out[dst..dst + 4].copy_from_slice(&[255, 255, 255, 255]),
                    }
                }
            }
            (w, h, out)
        }
        _ => (0, 0, Vec::new()),
    }
}
