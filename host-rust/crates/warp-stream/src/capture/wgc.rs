//! `Windows.Graphics.Capture` (`WGC`) fallback capturer for outputs where `DuplicateOutput1` is unavailable.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::core::{HSTRING, Interface};

use crate::StreamError;
use crate::capture::{CaptureStatus, CapturedFrame, DesktopCapturer};

/// `Windows.Graphics.Capture` fallback capturer targeting a Win32 `HMONITOR`.
pub struct WgcCapturer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    frame_arrived_token: i64,
    latest_frame: Arc<(Mutex<Option<CapturedFrame>>, Condvar)>,
    last_cursor: Option<(bool, i32, i32)>,
    width: u32,
    height: u32,
}

impl WgcCapturer {
    /// Opens a `WgcCapturer` on the primary desktop monitor with a standalone D3D11 device.
    pub fn open_primary() -> Result<Self, StreamError> {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE,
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
            device.ok_or_else(|| StreamError::Capture("WGC D3D11CreateDevice null".into()))?;
        let context =
            context.ok_or_else(|| StreamError::Capture("WGC D3D11 context null".into()))?;
        let hmonitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        Self::open_for_monitor(device, context, hmonitor)
    }

    /// Initializes a `GraphicsCaptureSession` for `hmonitor` sharing `d3d_device`.
    pub fn open_for_monitor(
        d3d_device: ID3D11Device,
        context: ID3D11DeviceContext,
        hmonitor: HMONITOR,
    ) -> Result<Self, StreamError> {
        if let Ok(mt) = d3d_device.cast::<ID3D11Multithread>() {
            // SAFETY: WGC free-threaded callback shares `d3d_device`/`context` with the capture caller.
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }
        let dxgi_dev: IDXGIDevice = d3d_device.cast()?;
        // SAFETY: Creates WinRT `IDirect3DDevice` wrapping `IDXGIDevice`.
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_dev) }?;
        let winrt_device: IDirect3DDevice = inspectable.cast()?;

        let class_name = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureItem");
        // SAFETY: Acquires `IGraphicsCaptureItemInterop` activation factory.
        let interop: IGraphicsCaptureItemInterop = unsafe { RoGetActivationFactory(&class_name) }?;
        // SAFETY: Creates `GraphicsCaptureItem` for the specified monitor handle.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(hmonitor) }?;
        let size = item.Size()?;
        let width = size.Width.max(1) as u32;
        let height = size.Height.max(1) as u32;

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = frame_pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);

        let latest_frame = Arc::new((Mutex::new(None), Condvar::new()));
        let frame_sink = Arc::clone(&latest_frame);
        let start = Instant::now();
        let ctx_clone = context.clone();
        let dev_clone = d3d_device.clone();
        let mut reuse_tex: Option<(u32, u32, ID3D11Texture2D)> = None;

        let frame_arrived_token =
            frame_pool.FrameArrived(&windows::Foundation::TypedEventHandler::<
                Direct3D11CaptureFramePool,
                windows::core::IInspectable,
            >::new(move |pool, _| {
                let Some(pool) = pool.as_ref() else {
                    return Ok(());
                };
                let Ok(frame) = pool.TryGetNextFrame() else {
                    return Ok(());
                };
                let Ok(surface) = frame.Surface() else {
                    return Ok(());
                };
                let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() else {
                    return Ok(());
                };
                // SAFETY: Extracting underlying `ID3D11Texture2D` from WinRT `IDirect3DSurface`.
                let Ok(src_tex) = (unsafe { access.GetInterface::<ID3D11Texture2D>() }) else {
                    return Ok(());
                };
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                // SAFETY: Reading texture description.
                unsafe { src_tex.GetDesc(&mut desc) };

                let needs_alloc = reuse_tex
                    .as_ref()
                    .is_none_or(|(rw, rh, _)| *rw != desc.Width || *rh != desc.Height);
                if needs_alloc {
                    let copy_desc = D3D11_TEXTURE2D_DESC {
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
                        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0)
                            as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    };
                    let mut copy: Option<ID3D11Texture2D> = None;
                    if unsafe { dev_clone.CreateTexture2D(&copy_desc, None, Some(&mut copy)) }
                        .is_ok()
                        && let Some(dst_tex) = copy
                    {
                        reuse_tex = Some((desc.Width, desc.Height, dst_tex));
                    } else {
                        return Ok(());
                    }
                }

                if let Some((_, _, dst_tex)) = &reuse_tex {
                    // SAFETY: Copying frame on GPU before releasing WGC frame back to pool.
                    unsafe { ctx_clone.CopyResource(dst_tex, &src_tex) };
                    if let Ok(mut guard) = frame_sink.0.lock() {
                        *guard = Some(CapturedFrame {
                            texture: dst_tex.clone(),
                            width: desc.Width,
                            height: desc.Height,
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            capture_timestamp_us: start.elapsed().as_micros() as u64,
                            pointer: None,
                        });
                        frame_sink.1.notify_one();
                    }
                }
                Ok(())
            }))?;

        session.StartCapture()?;

        Ok(Self {
            device: d3d_device,
            context,
            winrt_device,
            frame_pool,
            session,
            frame_arrived_token: frame_arrived_token.Value,
            latest_frame,
            last_cursor: None,
            width,
            height,
        })
    }

    /// Returns a clone of the backing D3D11 device.
    #[must_use]
    pub fn d3d11_device(&self) -> &ID3D11Device {
        &self.device
    }

    /// Returns a clone of the backing D3D11 immediate context.
    #[must_use]
    pub fn d3d11_context(&self) -> &ID3D11DeviceContext {
        &self.context
    }
}

impl Drop for WgcCapturer {
    fn drop(&mut self) {
        let _ = self
            .frame_pool
            .RemoveFrameArrived(windows::Foundation::EventRegistrationToken {
                Value: self.frame_arrived_token,
            });
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}

impl DesktopCapturer for WgcCapturer {
    fn acquire_next_frame(&mut self, timeout_ms: u32) -> Result<CaptureStatus, StreamError> {
        let frame_opt = match self.latest_frame.0.lock() {
            Ok(mut guard) => {
                if guard.is_none() && timeout_ms > 0 {
                    let wait = Duration::from_millis(u64::from(timeout_ms));
                    let (mut g, _) = self
                        .latest_frame
                        .1
                        .wait_timeout_while(guard, wait, |f| f.is_none())
                        .unwrap_or_else(|e| e.into_inner());
                    g.take()
                } else {
                    guard.take()
                }
            }
            Err(_) => None,
        };
        let cursor_update =
            crate::input::sendinput::query_host_cursor_snapshot().and_then(|snap| {
                let state = (snap.visible, snap.x, snap.y);
                if self.last_cursor == Some(state) {
                    return None;
                }
                self.last_cursor = Some(state);
                Some(warp_proto::media::PointerUpdate {
                    visible: snap.visible,
                    x: snap.x,
                    y: snap.y,
                    hotspot_x: 0,
                    hotspot_y: 0,
                    shape_id: 0,
                    width: 0,
                    height: 0,
                    bgra_pixels: Vec::new(),
                })
            });
        match frame_opt {
            Some(mut frame) => {
                if frame.width != self.width || frame.height != self.height {
                    self.width = frame.width;
                    self.height = frame.height;
                    let _ = self.frame_pool.Recreate(
                        &self.winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        windows::Graphics::SizeInt32 {
                            Width: frame.width as i32,
                            Height: frame.height as i32,
                        },
                    );
                }
                if frame.pointer.is_none() {
                    frame.pointer = cursor_update;
                }
                Ok(CaptureStatus::Frame(frame))
            }
            None => {
                if let Some(ptr) = cursor_update {
                    Ok(CaptureStatus::PointerOnly(ptr))
                } else {
                    Ok(CaptureStatus::Timeout)
                }
            }
        }
    }

    fn output_dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
