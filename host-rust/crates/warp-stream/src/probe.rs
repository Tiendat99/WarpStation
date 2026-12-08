//! Read-only hardware & streaming capability probes (DXGI, Hybrid Optimus, Media Foundation HW MFT, WASAPI).

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::mem::ManuallyDrop;

use serde::Serialize;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{HMODULE, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, IDXGIAdapter,
    IDXGIAdapter1, IDXGIFactory1, IDXGIOutput5,
};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, MF_VERSION, MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_FRIENDLY_NAME_Attribute, MFT_REGISTER_TYPE_INFO, MFTEnumEx,
    MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::core::{GUID, Interface, PWSTR};

/// Complete read-only streaming capability snapshot.
#[derive(Debug, Clone, Serialize)]
pub struct StreamProbeReport {
    pub adapters: Vec<GpuAdapterReport>,
    pub hybrid_topology: HybridGpuTopology,
    pub encoders: MediaFoundationEncodersReport,
    pub audio: AudioEndpointProbeReport,
}

/// DXGI adapter and attached outputs summary.
#[derive(Debug, Clone, Serialize)]
pub struct GpuAdapterReport {
    pub index: u32,
    pub description: String,
    pub vendor_id: u32,
    pub vendor_name: String,
    pub device_id: u32,
    pub luid: String,
    pub dedicated_vram_mb: u64,
    pub shared_system_mb: u64,
    pub is_software: bool,
    pub outputs: Vec<DxgiOutputReport>,
}

/// DXGI output and `DuplicateOutput1` availability summary.
#[derive(Debug, Clone, Serialize)]
pub struct DxgiOutputReport {
    pub device_name: String,
    pub attached_to_desktop: bool,
    pub desktop_rect: [i32; 4],
    pub duplicate_output1_supported: bool,
    pub duplicate_output1_status: String,
}

/// Hybrid / Optimus GPU detection result.
#[derive(Debug, Clone, Serialize)]
pub struct HybridGpuTopology {
    pub is_hybrid_optimus: bool,
    pub hardware_adapter_count: usize,
    pub summary: String,
}

/// Available Media Foundation hardware encoder MFTs.
#[derive(Debug, Clone, Serialize)]
pub struct MediaFoundationEncodersReport {
    pub mf_initialized: bool,
    pub h264_hw: Vec<String>,
    pub hevc_hw: Vec<String>,
    pub av1_hw: Vec<String>,
    pub note: Option<String>,
}

/// Read-only WASAPI active render endpoint inventory.
#[derive(Debug, Clone, Serialize)]
pub struct AudioEndpointProbeReport {
    pub default_render_device: Option<String>,
    pub steam_streaming_speakers_present: bool,
    pub active_render_devices: Vec<String>,
    pub error: Option<String>,
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_multithreaded() -> Result<Self, String> {
        // SAFETY: Initializes COM MTA on the calling thread; cleaned up in `Drop` when `S_OK`/`S_FALSE`.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Paired with successful `CoInitializeEx`.
            unsafe { CoUninitialize() };
        }
    }
}

/// Runs all read-only DXGI, Media Foundation, and WASAPI probes without mutating OS state.
pub fn inspect_streaming_capabilities() -> StreamProbeReport {
    // Per-Monitor V2 DPI awareness is required by `IDXGIOutput5::DuplicateOutput1`.
    // Ignore errors if the host process already locked its DPI awareness context.
    // SAFETY: Process-wide read-only capability query setup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = ComGuard::init_multithreaded();
    let adapters = enumerate_dxgi_adapters();
    let hybrid_topology = detect_hybrid_topology(&adapters);
    let encoders = probe_mf_hw_encoders();
    let audio = probe_audio_endpoints();

    StreamProbeReport {
        adapters,
        hybrid_topology,
        encoders,
        audio,
    }
}

fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn vendor_name(vendor_id: u32) -> &'static str {
    match vendor_id {
        0x10DE => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x1414 => "Microsoft",
        0x5143 => "Qualcomm",
        _ => "Unknown",
    }
}

fn enumerate_dxgi_adapters() -> Vec<GpuAdapterReport> {
    // SAFETY: `CreateDXGIFactory1` creates a read-only DXGI factory.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };

    let mut adapters = Vec::new();
    let mut idx = 0u32;
    loop {
        // SAFETY: Enumerating adapters sequentially until `DXGI_ERROR_NOT_FOUND`.
        let adapter = match unsafe { factory.EnumAdapters1(idx) } {
            Ok(a) => a,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(_) => break,
        };

        // SAFETY: `GetDesc1` reads adapter metadata.
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0;
            let outputs = if is_software {
                Vec::new()
            } else {
                enumerate_adapter_outputs(&adapter)
            };

            adapters.push(GpuAdapterReport {
                index: idx,
                description: from_wide_nul(&desc.Description),
                vendor_id: desc.VendorId,
                vendor_name: vendor_name(desc.VendorId).to_string(),
                device_id: desc.DeviceId,
                luid: format!(
                    "{:08X}:{:08X}",
                    desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart
                ),
                dedicated_vram_mb: (desc.DedicatedVideoMemory as u64) / (1024 * 1024),
                shared_system_mb: (desc.SharedSystemMemory as u64) / (1024 * 1024),
                is_software,
                outputs,
            });
        }
        idx += 1;
    }

    adapters
}

fn enumerate_adapter_outputs(adapter: &IDXGIAdapter1) -> Vec<DxgiOutputReport> {
    let mut outputs = Vec::new();
    let adapter_base: Option<IDXGIAdapter> = adapter.cast().ok();
    let d3d_device = adapter_base
        .as_ref()
        .and_then(|a| create_probe_d3d11_device(a).ok());

    let mut out_idx = 0u32;
    loop {
        // SAFETY: Enumerating DXGI outputs owned by `adapter`.
        let output = match unsafe { adapter.EnumOutputs(out_idx) } {
            Ok(o) => o,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(_) => break,
        };
        out_idx += 1;

        // SAFETY: `GetDesc` reads output coordinates and attachment state.
        let Ok(desc) = (unsafe { output.GetDesc() }) else {
            continue;
        };

        let device_name = from_wide_nul(&desc.DeviceName);
        let attached_to_desktop = desc.AttachedToDesktop.as_bool();
        let rect = desc.DesktopCoordinates;

        let (duplicate_output1_supported, duplicate_output1_status) = match &d3d_device {
            Some(dev) => probe_duplicate_output1(&output, dev),
            None => (
                false,
                "D3D11 probe device creation failed on adapter".to_string(),
            ),
        };

        outputs.push(DxgiOutputReport {
            device_name,
            attached_to_desktop,
            desktop_rect: [rect.left, rect.top, rect.right, rect.bottom],
            duplicate_output1_supported,
            duplicate_output1_status,
        });
    }

    outputs
}

fn create_probe_d3d11_device(adapter: &IDXGIAdapter) -> Result<ID3D11Device, String> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: Creating a transient D3D11 device on the explicit DXGI adapter (`D3D_DRIVER_TYPE_UNKNOWN`).
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;

    device.ok_or_else(|| "D3D11CreateDevice returned null device".to_string())
}

fn probe_duplicate_output1(
    output: &windows::Win32::Graphics::Dxgi::IDXGIOutput,
    device: &ID3D11Device,
) -> (bool, String) {
    let Ok(output5) = output.cast::<IDXGIOutput5>() else {
        return (
            false,
            "IDXGIOutput5 not supported (requires Windows 10+)".to_string(),
        );
    };

    let formats = [
        DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_FLOAT,
    ];

    // SAFETY: Transiently creates `IDXGIOutputDuplication` and drops it immediately without acquiring frames.
    match unsafe { output5.DuplicateOutput1(device, 0, &formats) } {
        Ok(dupl) => {
            drop(dupl);
            (
                true,
                "Supported (BGRA8 + HDR10 R10G10B10A2 + FP16)".to_string(),
            )
        }
        Err(e) => {
            let code = e.code().0 as u32;
            let detail = match code {
                0x887A_0004 => {
                    "DXGI_ERROR_UNSUPPORTED (e.g. output on another hybrid GPU or Session 0)"
                }
                0x887A_0022 => {
                    "DXGI_ERROR_NOT_CURRENTLY_AVAILABLE (max duplication sessions or protected desktop)"
                }
                0x8007_0005 => "E_ACCESSDENIED (Secure Desktop / UAC / Lock Screen active)",
                0x887A_0026 => "DXGI_ERROR_ACCESS_LOST (mode switch in progress)",
                _ => "DuplicateOutput1 returned error",
            };
            (false, format!("{detail} ({code:#010x}: {})", e.message()))
        }
    }
}

/// Detects hybrid / Optimus multi-GPU configurations from enumerated DXGI adapters.
#[must_use]
pub fn detect_hybrid_topology(adapters: &[GpuAdapterReport]) -> HybridGpuTopology {
    let hw_adapters: Vec<&GpuAdapterReport> = adapters.iter().filter(|a| !a.is_software).collect();
    let unique_vendors: BTreeSet<u32> = hw_adapters.iter().map(|a| a.vendor_id).collect();
    let has_discrete_and_integrated = hw_adapters.len() >= 2 && unique_vendors.len() >= 2;

    let summary = if has_discrete_and_integrated {
        let names: Vec<String> = hw_adapters
            .iter()
            .map(|a| format!("{} ({} MB VRAM)", a.description, a.dedicated_vram_mb))
            .collect();
        format!(
            "Hybrid/Optimus topology detected ({} hardware GPUs across {} vendors): {}",
            hw_adapters.len(),
            unique_vendors.len(),
            names.join(" + ")
        )
    } else if hw_adapters.len() > 1 {
        format!(
            "Multi-GPU same-vendor topology ({} hardware adapters)",
            hw_adapters.len()
        )
    } else if let Some(gpu) = hw_adapters.first() {
        format!(
            "Single hardware GPU: {} ({} MB VRAM)",
            gpu.description, gpu.dedicated_vram_mb
        )
    } else {
        "No hardware DXGI adapter found (software fallback only)".to_string()
    };

    HybridGpuTopology {
        is_hybrid_optimus: has_discrete_and_integrated,
        hardware_adapter_count: hw_adapters.len(),
        summary,
    }
}

fn probe_mf_hw_encoders() -> MediaFoundationEncodersReport {
    struct MfGuard;
    impl Drop for MfGuard {
        fn drop(&mut self) {
            // SAFETY: Paired with successful `MFStartup`.
            let _ = unsafe { MFShutdown() };
        }
    }

    // SAFETY: Initializes Media Foundation with `MFSTARTUP_NOSOCKET` for read-only MFT enumeration.
    if let Err(e) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) } {
        return MediaFoundationEncodersReport {
            mf_initialized: false,
            h264_hw: Vec::new(),
            hevc_hw: Vec::new(),
            av1_hw: Vec::new(),
            note: Some(format!("MFStartup failed: {e}")),
        };
    }
    let _mf_guard = MfGuard;

    let h264_hw = enum_hw_encoders_for_subtype(MFVideoFormat_H264);
    let hevc_hw = enum_hw_encoders_for_subtype(MFVideoFormat_HEVC);
    let av1_hw = enum_hw_encoders_for_subtype(MFVideoFormat_AV1);

    MediaFoundationEncodersReport {
        mf_initialized: true,
        h264_hw,
        hevc_hw,
        av1_hw,
        note: None,
    }
}

fn enum_hw_encoders_for_subtype(subtype: GUID) -> Vec<String> {
    let output_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;

    let mut activate_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count: u32 = 0;

    // SAFETY: Enumerates hardware video encoder `IMFActivate` objects into a `CoTaskMemAlloc` array.
    let res = unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            None,
            Some(&output_info),
            &mut activate_ptr,
            &mut count,
        )
    };
    if res.is_err() || activate_ptr.is_null() {
        return Vec::new();
    }

    let mut names = Vec::with_capacity(count as usize);
    // SAFETY: `activate_ptr` holds `count` `Option<IMFActivate>` slots allocated by `MFTEnumEx`.
    let slots = unsafe { std::slice::from_raw_parts_mut(activate_ptr, count as usize) };
    for slot in slots {
        if let Some(activate) = slot.take() {
            let friendly = read_activate_friendly_name(&activate)
                .unwrap_or_else(|| "<Unnamed Hardware MFT>".to_string());
            names.push(friendly);
            drop(activate);
        }
    }
    // SAFETY: Freeing the `CoTaskMemAlloc` array returned by `MFTEnumEx`.
    unsafe { CoTaskMemFree(Some(activate_ptr.cast::<c_void>())) };

    names
}

fn read_activate_friendly_name(activate: &IMFActivate) -> Option<String> {
    let mut pwstr = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: `GetAllocatedString` allocates `pwstr` via `CoTaskMemAlloc`.
    unsafe { activate.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut pwstr, &mut len) }
        .ok()?;
    if pwstr.is_null() {
        return None;
    }
    struct CoTaskGuard(PWSTR);
    impl Drop for CoTaskGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `IMFActivate::GetAllocatedString`.
                unsafe { CoTaskMemFree(Some(self.0.0.cast::<c_void>())) };
            }
        }
    }
    let _guard = CoTaskGuard(pwstr);
    // SAFETY: `GetAllocatedString` returns a NUL-terminated UTF-16 string of length `len`.
    let slice = unsafe { std::slice::from_raw_parts(pwstr.0, len as usize) };
    Some(String::from_utf16_lossy(slice))
}

fn probe_audio_endpoints() -> AudioEndpointProbeReport {
    // SAFETY: Creating standard `MMDeviceEnumerator` COM object for read-only audio inspection.
    let enumerator: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => e,
            Err(e) => {
                return AudioEndpointProbeReport {
                    default_render_device: None,
                    steam_streaming_speakers_present: false,
                    active_render_devices: Vec::new(),
                    error: Some(format!("CoCreateInstance(MMDeviceEnumerator) failed: {e}")),
                };
            }
        };

    // SAFETY: Read-only query of current default console render endpoint.
    let default_render_device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .ok()
        .and_then(|dev| read_mmdevice_friendly_name(&dev));

    let mut active_render_devices = Vec::new();
    // SAFETY: Read-only enumeration of active WASAPI render endpoints.
    if let Ok(collection) = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        && let Ok(count) = unsafe { collection.GetCount() }
    {
        for idx in 0..count {
            // SAFETY: `idx < count`.
            if let Ok(dev) = unsafe { collection.Item(idx) }
                && let Some(name) = read_mmdevice_friendly_name(&dev)
            {
                active_render_devices.push(name);
            }
        }
    }

    let steam_streaming_speakers_present = active_render_devices.iter().any(|name| {
        name.to_ascii_lowercase()
            .contains("steam streaming speakers")
    });

    AudioEndpointProbeReport {
        default_render_device,
        steam_streaming_speakers_present,
        active_render_devices,
        error: None,
    }
}

fn read_mmdevice_friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: Opening device property store in `STGM_READ` mode.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    // SAFETY: Reading `PKEY_Device_FriendlyName` from the open property store.
    let mut prop = ManuallyDrop::new(unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.ok()?);
    // SAFETY: `PropVariantToStringAlloc` returns a `CoTaskMemAlloc` string.
    let result = unsafe { PropVariantToStringAlloc(&*prop) };
    // SAFETY: Ensure `PROPVARIANT` is cleared before dropping.
    let _ = unsafe { windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut *prop) };

    let pwstr = result.ok()?;
    if pwstr.is_null() {
        return None;
    }
    // SAFETY: `pwstr` is NUL-terminated UTF-16 allocated by `PropVariantToStringAlloc`.
    let text = unsafe { pwstr.to_string() }.ok();
    // SAFETY: Freeing string allocated by `PropVariantToStringAlloc`.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast::<c_void>())) };
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_topology_detects_optimus_two_vendor_gpus() {
        let adapters = vec![
            GpuAdapterReport {
                index: 0,
                description: "Intel(R) UHD Graphics".to_string(),
                vendor_id: 0x8086,
                vendor_name: "Intel".to_string(),
                device_id: 1,
                luid: "0:1".to_string(),
                dedicated_vram_mb: 128,
                shared_system_mb: 8192,
                is_software: false,
                outputs: Vec::new(),
            },
            GpuAdapterReport {
                index: 1,
                description: "NVIDIA GeForce RTX 4060".to_string(),
                vendor_id: 0x10DE,
                vendor_name: "NVIDIA".to_string(),
                device_id: 2,
                luid: "0:2".to_string(),
                dedicated_vram_mb: 8192,
                shared_system_mb: 8192,
                is_software: false,
                outputs: Vec::new(),
            },
        ];
        let topo = detect_hybrid_topology(&adapters);
        assert!(topo.is_hybrid_optimus);
        assert_eq!(topo.hardware_adapter_count, 2);
    }

    #[test]
    fn hybrid_topology_ignores_software_warp_adapter() {
        let adapters = vec![
            GpuAdapterReport {
                index: 0,
                description: "NVIDIA GeForce RTX 4070".to_string(),
                vendor_id: 0x10DE,
                vendor_name: "NVIDIA".to_string(),
                device_id: 1,
                luid: "0:1".to_string(),
                dedicated_vram_mb: 12288,
                shared_system_mb: 16384,
                is_software: false,
                outputs: Vec::new(),
            },
            GpuAdapterReport {
                index: 1,
                description: "Microsoft Basic Render Driver".to_string(),
                vendor_id: 0x1414,
                vendor_name: "Microsoft".to_string(),
                device_id: 0x8C,
                luid: "0:2".to_string(),
                dedicated_vram_mb: 0,
                shared_system_mb: 16384,
                is_software: true,
                outputs: Vec::new(),
            },
        ];
        let topo = detect_hybrid_topology(&adapters);
        assert!(!topo.is_hybrid_optimus);
        assert_eq!(topo.hardware_adapter_count, 1);
    }
}
