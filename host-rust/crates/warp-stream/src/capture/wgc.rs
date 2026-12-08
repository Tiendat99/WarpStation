//! `Windows.Graphics.Capture` (`WGC`) fallback capturer for outputs where `DuplicateOutput1` is unavailable.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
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
    frame_pool: Direct3D11CaptureFramePool,
    _session: GraphicsCaptureSession,
    latest_frame: Arc<Mutex<Option<CapturedFrame>>>,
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

        let latest_frame = Arc::new(Mutex::new(None));
        let frame_sink = Arc::clone(&latest_frame);
        let start = Instant::now();
        let ctx_clone = context.clone();
        let dev_clone = d3d_device.clone();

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
            let mut desc = windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
            // SAFETY: Reading texture description.
            unsafe { src_tex.GetDesc(&mut desc) };
            let mut copy: Option<ID3D11Texture2D> = None;
            desc.MiscFlags = 0;
            // SAFETY: Creating owned GPU copy of captured WGC surface.
            if unsafe { dev_clone.CreateTexture2D(&desc, None, Some(&mut copy)) }.is_ok()
                && let Some(dst_tex) = copy
            {
                // SAFETY: Copying frame on GPU before releasing WGC frame back to pool.
                unsafe { ctx_clone.CopyResource(&dst_tex, &src_tex) };
                if let Ok(mut guard) = frame_sink.lock() {
                    *guard = Some(CapturedFrame {
                        texture: dst_tex,
                        width: desc.Width,
                        height: desc.Height,
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        capture_timestamp_us: start.elapsed().as_micros() as u64,
                        pointer: None,
                    });
                }
            }
            Ok(())
        }))?;

        session.StartCapture()?;

        Ok(Self {
            device: d3d_device,
            context,
            frame_pool,
            _session: session,
            latest_frame,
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

impl DesktopCapturer for WgcCapturer {
    fn acquire_next_frame(&mut self, _timeout_ms: u32) -> Result<CaptureStatus, StreamError> {
        let _ = (&self.context, &self.frame_pool);
        let frame_opt = self
            .latest_frame
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        match frame_opt {
            Some(frame) => {
                self.width = frame.width;
                self.height = frame.height;
                Ok(CaptureStatus::Frame(frame))
            }
            None => Ok(CaptureStatus::Timeout),
        }
    }

    fn output_dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
