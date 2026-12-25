//! FOCUS Display Engine: `DisplayNegotiator`, `IddCx` VDD backend probing, and atomic 7-step `FocusDisplaySession` (`docs/docs/PLAN.md §2.2`, `§4.5`).

pub mod vdd;

use std::path::{Path, PathBuf};

pub use vdd::{
    DEFAULT_MTT_VDD_DIR, MTT_VDD_UPSTREAM_REPO, VddProvisionOutcome, generate_vdd_settings_xml,
    install_vdd_driver_package, provision_online_vdd, vdd_hot_control_attach,
    vdd_hot_control_detach, write_vdd_settings_xml,
};

use warp_proto::control::{
    ClientDisplayProfile, DisplayOrientation, FocusModeConfig, HdrMode, RenderScalePreset,
};
use warp_win::watchdog::{
    FocusSnapshot, apply_display_config_bytes, capture_display_config_bytes,
    get_default_audio_endpoint_id, get_display_dpi_scale_rel, load_focus_snapshot,
    save_focus_snapshot, set_display_dpi_scale_rel,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_PRESENT, SETUP_DI_REGISTRY_PROPERTY, SP_DEVINFO_DATA, SPDRP_DEVICEDESC, SPDRP_HARDWAREID,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceRegistryPropertyW,
};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
    SetDisplayConfig,
};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Gdi::{
    CDS_TEST, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DISPLAY_DEVICEW,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW,
    EnumDisplaySettingsW,
};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
use windows::core::{GUID, PCWSTR};

use crate::StreamError;
use crate::audio::AudioIsolationGuard;

/// Standard Windows `Display` device setup class GUID (`{4d36e968-e325-11ce-bfc1-08002be10318}`).
const GUID_DEVCLASS_DISPLAY: GUID = GUID::from_u128(0x4d36_e968_e325_11ce_bfc1_0800_2be1_0318);

/// Resolved virtual display target produced by [`DisplayNegotiator`].
#[derive(Debug, Clone, PartialEq)]
pub struct NegotiatedDisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f32,
    pub hdr_mode: HdrMode,
    pub aspect_ratio: f32,
    pub fallback_candidates: Vec<(u32, u32, f32)>,
}

/// Computes Virtual Display modes from Android `ClientDisplayProfile` without shrinking by `safe_insets`.
pub struct DisplayNegotiator;

impl DisplayNegotiator {
    /// Negotiates exact landscape Virtual Display width/height/Hz + fallback ladder.
    #[must_use]
    pub fn negotiate(
        client: &ClientDisplayProfile,
        focus: &FocusModeConfig,
        host_hdr_supported: bool,
    ) -> NegotiatedDisplayMode {
        // Normalize orientation to Landscape (`long` x `short`) FIRST, then clamp minimums; never subtract `safe_insets`.
        let (long_side, short_side) = match client.orientation {
            DisplayOrientation::Landscape | DisplayOrientation::Portrait => (
                client.native_width.max(client.native_height).max(640),
                client.native_width.min(client.native_height).max(360),
            ),
        };

        let (target_w, target_h) = match client.render_scale_preset {
            RenderScalePreset::Native => (
                align8_clamped(long_side, 640),
                align8_clamped(short_side, 360),
            ),
            RenderScalePreset::Balanced75 => {
                let scaled_short = ((short_side as f64) * 0.75).round() as u32;
                let floor_short = short_side.min(720);
                let final_short = scaled_short.max(floor_short);
                let final_long = ((final_short as f64) * (long_side as f64) / (short_side as f64))
                    .round() as u32;
                (
                    align8_clamped(final_long, 640),
                    align8_clamped(final_short, 360),
                )
            }
            RenderScalePreset::Aspect1080p => {
                let target_short = short_side.min(1080).max(short_side.min(720));
                let scaled_long = ((target_short as f64) * (long_side as f64) / (short_side as f64))
                    .round() as u32;
                (
                    align8_clamped(scaled_long, 640),
                    align8_clamped(target_short, 360),
                )
            }
        };

        let refresh_hz = select_refresh_rate(
            &client.supported_refresh_rates,
            client.preferred_fps,
            focus.fps_tier,
        );
        let hdr_mode = if client.hdr_capabilities.hdr10 && host_hdr_supported {
            HdrMode::Hdr10
        } else if client.hdr_capabilities.sdr_10bit && host_hdr_supported {
            HdrMode::Sdr10Bit
        } else {
            HdrMode::Sdr8Bit
        };

        let mut fallback_candidates = vec![(target_w, target_h, refresh_hz)];
        for &(fw, fh, fhz) in &[
            (target_w, target_h, 60.0_f32),
            (1920_u32, 1080_u32, refresh_hz.min(60.0)),
            (1280_u32, 720_u32, 60.0_f32),
        ] {
            if !fallback_candidates
                .iter()
                .any(|&(w, h, hz)| w == fw && h == fh && (hz - fhz).abs() < 0.1)
            {
                fallback_candidates.push((fw, fh, fhz));
            }
        }

        NegotiatedDisplayMode {
            width: target_w,
            height: target_h,
            refresh_hz,
            hdr_mode,
            aspect_ratio: (target_w as f32) / (target_h.max(1) as f32),
            fallback_candidates,
        }
    }
}

fn align8_clamped(val: u32, min_val: u32) -> u32 {
    let clamped = val.max(min_val);
    ((clamped + 4) / 8) * 8
}

fn select_refresh_rate(supported: &[f32], preferred_fps: u32, fps_tier: u32) -> f32 {
    let max_tier = match fps_tier {
        0 => preferred_fps.max(60),
        t => t.min(preferred_fps.max(60)),
    } as f32;

    let candidate = supported
        .iter()
        .copied()
        .filter(|hz| hz.is_finite() && *hz >= 24.0 && *hz <= max_tier + 0.5)
        .fold(0.0_f32, f32::max);

    if candidate >= 24.0 {
        // Snap common quantized Android display modes cleanly.
        if (candidate - 59.94).abs() < 0.2 || (candidate - 60.0).abs() < 0.5 {
            60.0
        } else if (candidate - 90.0).abs() < 0.8 {
            90.0
        } else if (candidate - 120.0).abs() < 1.0 {
            120.0
        } else if (candidate - 144.0).abs() < 1.0 {
            144.0
        } else {
            candidate.round()
        }
    } else {
        max_tier.max(60.0)
    }
}

/// Detected `IddCx` virtual display driver backend (`docs/PLAN.md §4.5.1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VddBackendKind {
    MttVdd,
    SudoVda,
    ParsecVdd,
    SoftFocusFallback,
}

/// Detaches a virtual display adapter matching a serialized [`VddBackendKind`] debug name
/// (used by `--guardian` and startup crash rollback).
pub fn teardown_vdd_by_kind_name(kind_name: &str) {
    let kind = match kind_name {
        "MttVdd" => VddBackendKind::MttVdd,
        "SudoVda" => VddBackendKind::SudoVda,
        "ParsecVdd" => VddBackendKind::ParsecVdd,
        _ => return,
    };
    let _ = vdd_hot_control_detach(&kind);
}

/// Discovered Windows display adapter / virtual display driver record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedDisplayDriver {
    pub kind: VddBackendKind,
    pub description: String,
    pub hardware_id: String,
    pub gdi_device_name: Option<String>,
}

/// Probes installed `Display` class PnP adapters and active GDI outputs for `MttVdd`, `SudoVDA`, or `ParsecVdd`.
#[must_use]
pub fn detect_vdd_backend() -> DetectedDisplayDriver {
    let adapters = enumerate_display_adapters();
    for (desc, hwid) in &adapters {
        let lower_desc = desc.to_ascii_lowercase();
        let lower_hwid = hwid.to_ascii_lowercase();
        let kind = if lower_desc.contains("mtt")
            || lower_desc.contains("virtual display driver (hdr)")
            || lower_hwid.contains("mttvdd")
        {
            Some(VddBackendKind::MttVdd)
        } else if lower_desc.contains("sudovda") || lower_hwid.contains("sudovda") {
            Some(VddBackendKind::SudoVda)
        } else if lower_desc.contains("parsec virtual") || lower_hwid.contains("parsec\\vda") {
            Some(VddBackendKind::ParsecVdd)
        } else {
            None
        };

        if let Some(kind) = kind {
            let gdi = find_matching_gdi_display(&lower_desc);
            return DetectedDisplayDriver {
                kind,
                description: desc.clone(),
                hardware_id: hwid.clone(),
                gdi_device_name: gdi,
            };
        }
    }

    DetectedDisplayDriver {
        kind: VddBackendKind::SoftFocusFallback,
        description: "No IddCx virtual display driver installed; using Soft FOCUS Fallback".into(),
        hardware_id: String::new(),
        gdi_device_name: primary_gdi_display_name(),
    }
}

fn enumerate_display_adapters() -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(dev_info) =
            SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_DISPLAY), None, None, DIGCF_PRESENT)
        else {
            return out;
        };
        let mut idx = 0u32;
        loop {
            let mut data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(dev_info, idx, &mut data).is_err() {
                break;
            }
            idx += 1;
            let desc = read_dev_prop(dev_info, &data, SPDRP_DEVICEDESC.0).unwrap_or_default();
            let hwid = read_dev_prop(dev_info, &data, SPDRP_HARDWAREID.0).unwrap_or_default();
            out.push((desc, hwid));
        }
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    out
}

unsafe fn read_dev_prop(
    dev_info: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &SP_DEVINFO_DATA,
    prop: u32,
) -> Option<String> {
    let mut buf = vec![0u16; 512];
    let mut reg_type = 0u32;
    let bytes = (buf.len() * 2) as u32;
    let slice_u8 =
        unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), bytes as usize) };
    if unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            dev_info,
            data,
            SETUP_DI_REGISTRY_PROPERTY(prop),
            Some(&mut reg_type),
            Some(slice_u8),
            None,
        )
    }
    .is_err()
    {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..nul]))
}

fn find_matching_gdi_display(needle_lower: &str) -> Option<String> {
    unsafe {
        let mut idx = 0u32;
        loop {
            let mut dd = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(None, idx, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME).as_bool() {
                break;
            }
            idx += 1;
            let name = utf16_slice_to_string(&dd.DeviceName);
            let string = utf16_slice_to_string(&dd.DeviceString).to_ascii_lowercase();
            if !string.is_empty()
                && (string.contains(needle_lower) || needle_lower.contains(&string))
            {
                return Some(name);
            }
        }
    }
    None
}

fn primary_gdi_display_name() -> Option<String> {
    unsafe {
        let mut idx = 0u32;
        loop {
            let mut dd = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(None, idx, &mut dd, 0).as_bool() {
                break;
            }
            idx += 1;
            // DISPLAY_DEVICE_PRIMARY_DEVICE = 0x4
            if (dd.StateFlags & 0x4) != 0 {
                return Some(utf16_slice_to_string(&dd.DeviceName));
            }
        }
    }
    None
}

fn utf16_slice_to_string(slice: &[u16]) -> String {
    let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..nul])
}

/// Atomic FOCUS Display Engine session (`docs/docs/PLAN.md §4.5.3`) enforcing write-ahead snapshots,
/// `>= 1` active display invariants, and zero `SDC_SAVE_TO_DATABASE` mutation.
pub struct FocusDisplaySession {
    snapshot_path: PathBuf,
    driver: DetectedDisplayDriver,
    negotiated: NegotiatedDisplayMode,
    audio_isolation: Option<AudioIsolationGuard>,
    saved_dpi: Option<(LUID, u32, i32)>,
    display_mutated: bool,
    attach_attempted: bool,
    torn_down: bool,
}

impl FocusDisplaySession {
    /// Executes the 7-step atomic FOCUS activation sequence using default `150%` virtual display DPI.
    pub fn activate(
        snapshot_path: impl AsRef<Path>,
        client: &ClientDisplayProfile,
        focus: &FocusModeConfig,
        host_hdr_supported: bool,
    ) -> Result<Self, StreamError> {
        Self::activate_with_dpi(snapshot_path, client, focus, host_hdr_supported, 150)
    }

    /// Executes the 7-step atomic FOCUS activation sequence, optionally scaling a dedicated
    /// `IddCx` virtual display to `dpi_scale_percent` (`100 / 125 / 150 / 175 / 200`, default `150`).
    ///
    /// When `focus.enabled == false` or `driver.kind == SoftFocusFallback`, no destructive monitor
    /// blanking or DPI mutation occurs.
    pub fn activate_with_dpi(
        snapshot_path: impl AsRef<Path>,
        client: &ClientDisplayProfile,
        focus: &FocusModeConfig,
        host_hdr_supported: bool,
        dpi_scale_percent: u32,
    ) -> Result<Self, StreamError> {
        let snapshot_path = snapshot_path.as_ref().to_path_buf();
        let negotiated = DisplayNegotiator::negotiate(client, focus, host_hdr_supported);
        let mut driver = detect_vdd_backend();

        // Step 1 (Write-Ahead): Capture current display topology + audio default before mutating anything.
        let (path_bytes, mode_bytes) = capture_display_config_bytes()?;
        let active_paths_count = count_active_display_paths()?;
        if active_paths_count == 0 {
            return Err(StreamError::Display(
                "refusing FOCUS activation: 0 active display paths reported".into(),
            ));
        }

        let snapshot = FocusSnapshot {
            host_pid: std::process::id(),
            path_bytes,
            mode_bytes,
            default_audio_endpoint_id: get_default_audio_endpoint_id(),
            previous_power_scheme_guid: None,
            wlan_disabled_guids: Vec::new(),
            vdd_backend_kind: format!("{:?}", driver.kind),
            previous_dpi_scale_rel: None,
            previous_dpi_adapter_luid: None,
            previous_dpi_source_id: None,
        };
        save_focus_snapshot(&snapshot_path, &snapshot)?;

        let mut display_mutated = false;
        let mut attach_attempted = false;
        let mut saved_dpi: Option<(LUID, u32, i32)> = None;

        // Steps 2-5: Hot-attach VDD if needed & apply negotiated virtual mode when FOCUS is enabled.
        if focus.enabled && driver.kind != VddBackendKind::SoftFocusFallback {
            attach_attempted = true;
            let attach_res = vdd_hot_control_attach(
                &driver.kind,
                negotiated.width,
                negotiated.height,
                negotiated.refresh_hz.round() as u32,
                negotiated.hdr_mode == HdrMode::Hdr10,
            );
            if let Err(err) = attach_res
                && focus.disable_physical_monitors
            {
                let _ = vdd_hot_control_detach(&driver.kind);
                let _ = std::fs::remove_file(&snapshot_path);
                return Err(StreamError::Display(format!(
                    "aborting physical monitor isolation because VDD attach failed: {err}"
                )));
            }

            // Poll briefly for PnP display arrival after hot-attach.
            if driver.gdi_device_name.is_none() {
                for _ in 0..15 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    let refreshed = detect_vdd_backend();
                    if refreshed.gdi_device_name.is_some() {
                        driver.gdi_device_name = refreshed.gdi_device_name;
                        break;
                    }
                }
            }

            if let Some(dev_name) = driver.gdi_device_name.as_deref()
                && try_apply_display_mode(dev_name, &negotiated).is_ok()
            {
                display_mutated = true;
            }
            if focus.disable_physical_monitors {
                let Some(virtual_gdi) = driver.gdi_device_name.as_deref() else {
                    let _ = apply_display_config_bytes(&snapshot.path_bytes, &snapshot.mode_bytes);
                    let _ = vdd_hot_control_detach(&driver.kind);
                    let _ = std::fs::remove_file(&snapshot_path);
                    return Err(StreamError::Display(
                        "aborting physical monitor isolation: virtual display GDI name not found"
                            .into(),
                    ));
                };
                if let Err(err) = isolate_single_virtual_path(virtual_gdi) {
                    let _ = apply_display_config_bytes(&snapshot.path_bytes, &snapshot.mode_bytes);
                    let _ = vdd_hot_control_detach(&driver.kind);
                    let _ = std::fs::remove_file(&snapshot_path);
                    return Err(err);
                }
                display_mutated = true;
            }
            // Auto-scale DPI ONLY on dedicated IddCx virtual display (never on physical fallback monitors).
            if let Some(virtual_gdi) = driver.gdi_device_name.as_deref()
                && let Some((adapter_luid, source_id)) = find_active_path_source(virtual_gdi)
                && let Some((min_rel, cur_rel, max_rel)) =
                    get_display_dpi_scale_rel(adapter_luid, source_id)
            {
                let target_rel = compute_target_dpi_rel(dpi_scale_percent, min_rel, max_rel);
                if target_rel != cur_rel {
                    if let Ok(Some(mut snap)) = load_focus_snapshot(&snapshot_path) {
                        snap.previous_dpi_scale_rel = Some(cur_rel);
                        snap.previous_dpi_adapter_luid =
                            Some((adapter_luid.LowPart, adapter_luid.HighPart));
                        snap.previous_dpi_source_id = Some(source_id);
                        let _ = save_focus_snapshot(&snapshot_path, &snap);
                    }
                    if set_display_dpi_scale_rel(adapter_luid, source_id, target_rel).is_ok() {
                        saved_dpi = Some((adapter_luid, source_id, cur_rel));
                        display_mutated = true;
                    }
                }
            }
        }

        // Step 6: Activate audio-first isolation if requested.
        let audio_isolation = if focus.enabled && focus.audio_first_isolation {
            Some(AudioIsolationGuard::activate(true))
        } else {
            None
        };

        Ok(Self {
            snapshot_path,
            driver,
            negotiated,
            audio_isolation,
            saved_dpi,
            display_mutated,
            attach_attempted,
            torn_down: false,
        })
    }

    /// Returns `true` when a dedicated IddCx virtual display is actively backing this session
    /// (GPU renders natively at the client's aspect ratio instead of mirroring a physical monitor).
    #[must_use]
    pub const fn is_virtual_display_active(&self) -> bool {
        self.display_mutated && !matches!(self.driver.kind, VddBackendKind::SoftFocusFallback)
    }

    /// Persists mutated power scheme & WLAN scan GUIDs into the write-ahead snapshot so
    /// `--guardian` can fully restore OS settings after a crash or forced kill.
    pub fn record_perf_tuner_snapshot(
        &self,
        previous_power_scheme_guid: Option<String>,
        wlan_disabled_guids: Vec<String>,
    ) {
        if previous_power_scheme_guid.is_none() && wlan_disabled_guids.is_empty() {
            return;
        }
        if let Ok(Some(mut snapshot)) = load_focus_snapshot(&self.snapshot_path) {
            snapshot.previous_power_scheme_guid = previous_power_scheme_guid;
            snapshot.wlan_disabled_guids = wlan_disabled_guids;
            let _ = save_focus_snapshot(&self.snapshot_path, &snapshot);
        }
    }

    /// Returns the detected VDD backend used by this session.
    #[must_use]
    pub fn driver(&self) -> &DetectedDisplayDriver {
        &self.driver
    }

    /// Returns the negotiated Virtual Display resolution, FPS, and HDR mode.
    #[must_use]
    pub fn negotiated(&self) -> &NegotiatedDisplayMode {
        &self.negotiated
    }

    /// Performs ordered teardown: restore audio -> restore display snapshot (never `SDC_SAVE_TO_DATABASE`) -> clean snapshot file.
    pub fn teardown(&mut self) -> Result<(), StreamError> {
        if self.torn_down {
            return Ok(());
        }
        self.torn_down = true;

        if let Some(iso) = &mut self.audio_isolation {
            iso.restore();
        }

        if let Some((adapter_luid, source_id, prev_rel)) = self.saved_dpi.take() {
            let _ = set_display_dpi_scale_rel(adapter_luid, source_id, prev_rel);
        }

        if let Some(snapshot) = load_focus_snapshot(&self.snapshot_path)? {
            let restore_res = if self.display_mutated {
                Some(apply_display_config_bytes(
                    &snapshot.path_bytes,
                    &snapshot.mode_bytes,
                ))
            } else {
                None
            };
            if self.display_mutated || self.attach_attempted {
                let _ = vdd_hot_control_detach(&self.driver.kind);
            }
            if let Some(Err(err)) = restore_res {
                return Err(err.into());
            }
            let _ = std::fs::remove_file(&self.snapshot_path);
        } else if self.attach_attempted {
            let _ = vdd_hot_control_detach(&self.driver.kind);
        }
        Ok(())
    }
}

impl Drop for FocusDisplaySession {
    fn drop(&mut self) {
        let _ = self.teardown();
    }
}

fn count_active_display_paths() -> Result<u32, StreamError> {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            .ok()
            .map_err(|e| StreamError::Display(format!("GetDisplayConfigBufferSizes: {e}")))?;
        Ok(path_count)
    }
}

fn try_apply_display_mode(
    gdi_device: &str,
    negotiated: &NegotiatedDisplayMode,
) -> Result<(), StreamError> {
    let wide_name: Vec<u16> = gdi_device
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    for &(w, h, hz) in &negotiated.fallback_candidates {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        unsafe {
            if !EnumDisplaySettingsW(PCWSTR(wide_name.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm)
                .as_bool()
            {
                continue;
            }
            dm.dmPelsWidth = w;
            dm.dmPelsHeight = h;
            dm.dmDisplayFrequency = hz.round() as u32;
            dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;

            let test_rc = ChangeDisplaySettingsExW(
                PCWSTR(wide_name.as_ptr()),
                Some(&dm),
                None,
                CDS_TEST,
                None,
            );
            if test_rc == DISP_CHANGE_SUCCESSFUL {
                // Non-persistent dynamic change (CDS_UPDATEREGISTRY omitted intentionally).
                let apply_rc = ChangeDisplaySettingsExW(
                    PCWSTR(wide_name.as_ptr()),
                    Some(&dm),
                    None,
                    Default::default(),
                    None,
                );
                if apply_rc == DISP_CHANGE_SUCCESSFUL {
                    return Ok(());
                }
            }
        }
    }
    Err(StreamError::Display(format!(
        "driver rejected all candidate modes for {gdi_device}"
    )))
}

/// Keeps ONLY the explicitly matched virtual display path active when >= 2 paths exist.
fn isolate_single_virtual_path(target_gdi_name: &str) -> Result<(), StreamError> {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            .ok()
            .map_err(|e| StreamError::Display(format!("GetDisplayConfigBufferSizes: {e}")))?;
        if path_count < 2 {
            return Ok(());
        }

        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .map_err(|e| StreamError::Display(format!("QueryDisplayConfig: {e}")))?;
        paths.truncate(path_count as usize);
        modes.truncate(mode_count as usize);

        let Some(target_idx) = paths.iter().position(|p| {
            get_path_gdi_source_name(p)
                .is_some_and(|name| name.eq_ignore_ascii_case(target_gdi_name))
        }) else {
            return Err(StreamError::Display(format!(
                "refusing display isolation: active path for virtual display '{target_gdi_name}' not found"
            )));
        };

        // Preserve at least 1 active path; never save topology into Windows Display Database.
        let keep_one = &paths[target_idx..=target_idx];
        let rc = SetDisplayConfig(
            Some(keep_one),
            Some(&modes),
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
        );
        if rc != 0 {
            return Err(StreamError::Display(format!(
                "SetDisplayConfig virtual isolation returned Win32 error {rc}"
            )));
        }
        Ok(())
    }
}

fn get_path_gdi_source_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let rc = unsafe { DisplayConfigGetDeviceInfo(&mut source_name.header) };
    if rc != 0 {
        return None;
    }
    Some(utf16_slice_to_string(&source_name.viewGdiDeviceName))
}

/// Standard Windows discrete DPI scaling percentage ladder used by `DISPLAYCONFIG_SOURCE_DPI_SCALE_*`.
const WINDOWS_DPI_LADDER: &[u32] = &[100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

/// Maps a target DPI percentage (e.g. `150`) to Win32 relative DPI index clamped to `[min_rel, max_rel]`.
#[must_use]
pub fn compute_target_dpi_rel(target_percent: u32, min_rel: i32, max_rel: i32) -> i32 {
    let clamped_pct = target_percent.clamp(100, 500);
    let target_idx = WINDOWS_DPI_LADDER
        .iter()
        .enumerate()
        .min_by_key(|(_, pct)| pct.abs_diff(clamped_pct))
        .map_or(2i32, |(idx, _)| idx as i32);
    // `min_rel` represents index 0 (100%) relative to the monitor's Windows-recommended index.
    (target_idx + min_rel).clamp(min_rel, max_rel)
}

fn find_active_path_source(target_gdi_name: &str) -> Option<(LUID, u32)> {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            != windows::Win32::Foundation::ERROR_SUCCESS
            || path_count == 0
        {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        ) != windows::Win32::Foundation::ERROR_SUCCESS
        {
            return None;
        }
        paths.truncate(path_count as usize);
        paths.into_iter().find_map(|p| {
            get_path_gdi_source_name(&p)
                .filter(|name| name.eq_ignore_ascii_case(target_gdi_name))
                .map(|_| (p.sourceInfo.adapterId, p.sourceInfo.id))
        })
    }
}

#[cfg(test)]
mod tests {
    use warp_proto::control::{HdrCapabilities, SafeInsets};

    use super::*;

    fn phone_profile(
        preset: RenderScalePreset,
        orientation: DisplayOrientation,
    ) -> ClientDisplayProfile {
        ClientDisplayProfile {
            client_uuid: "pixel-9".into(),
            native_width: 1080,
            native_height: 2424,
            render_scale_preset: preset,
            supported_refresh_rates: vec![60.0, 90.0, 120.0],
            preferred_fps: 120,
            hdr_capabilities: HdrCapabilities {
                hdr10: true,
                max_luminance_nits: 1000,
                sdr_10bit: true,
            },
            orientation,
            safe_insets: SafeInsets {
                left: 112,
                top: 0,
                right: 0,
                bottom: 24,
            },
        }
    }

    #[test]
    fn negotiator_ignores_safe_insets_normalizes_landscape_and_aligns_by_8() {
        let focus = FocusModeConfig {
            enabled: true,
            disable_physical_monitors: false,
            audio_first_isolation: true,
            fps_tier: 90,
        };
        let native = DisplayNegotiator::negotiate(
            &phone_profile(RenderScalePreset::Native, DisplayOrientation::Portrait),
            &focus,
            true,
        );
        assert_eq!(native.width, 2424);
        assert_eq!(native.height, 1080);
        assert_eq!(native.width % 8, 0);
        assert_eq!(native.height % 8, 0);
        assert!((native.refresh_hz - 90.0).abs() < 0.01);
        assert_eq!(native.hdr_mode, HdrMode::Hdr10);

        let balanced = DisplayNegotiator::negotiate(
            &phone_profile(RenderScalePreset::Balanced75, DisplayOrientation::Landscape),
            &focus,
            false,
        );
        assert_eq!(balanced.height, 808); // 1080 * 0.75 = 810 -> align8 = 808
        assert_eq!(balanced.width % 8, 0);
        assert!(balanced.height >= 720);
        assert_eq!(balanced.hdr_mode, HdrMode::Sdr8Bit);
    }

    #[test]
    fn negotiator_enforces_720p_floor_on_balanced75_and_preserves_aspect_at_1080p() {
        let mut p = phone_profile(RenderScalePreset::Balanced75, DisplayOrientation::Landscape);
        p.native_width = 1600;
        p.native_height = 720;
        let focus = FocusModeConfig {
            enabled: true,
            disable_physical_monitors: false,
            audio_first_isolation: false,
            fps_tier: 60,
        };
        let res = DisplayNegotiator::negotiate(&p, &focus, false);
        assert_eq!(res.height, 720);
        assert_eq!(res.width, 1600);

        let mut tablet = phone_profile(
            RenderScalePreset::Aspect1080p,
            DisplayOrientation::Landscape,
        );
        tablet.native_width = 2560;
        tablet.native_height = 1600;
        let res_1080 = DisplayNegotiator::negotiate(&tablet, &focus, false);
        assert_eq!(res_1080.height, 1080);
        assert_eq!(res_1080.width, 1728); // 1080 * 1.6 = 1728
    }

    #[test]
    fn probes_vdd_backend_and_captures_live_display_snapshot_safely() {
        let detected = detect_vdd_backend();
        assert!(!detected.description.is_empty());

        let temp_snap =
            std::env::temp_dir().join(format!("warp_focus_snap_test_{}.json", std::process::id()));
        let focus = FocusModeConfig {
            enabled: false,
            disable_physical_monitors: false,
            audio_first_isolation: false,
            fps_tier: 60,
        };
        let mut session = FocusDisplaySession::activate(
            &temp_snap,
            &phone_profile(
                RenderScalePreset::Aspect1080p,
                DisplayOrientation::Landscape,
            ),
            &focus,
            false,
        )
        .expect("capture focus snapshot");
        assert!(temp_snap.exists());
        session.teardown().expect("clean focus teardown");
        assert!(!temp_snap.exists());
    }

    #[test]
    fn computes_windows_dpi_rel_index_accurately_across_recommended_baselines() {
        // Recommended 100% (min_rel = 0): 150% is +2
        assert_eq!(compute_target_dpi_rel(150, 0, 4), 2);
        // Recommended 125% (min_rel = -1): 150% is +1, 100% is -1
        assert_eq!(compute_target_dpi_rel(150, -1, 3), 1);
        assert_eq!(compute_target_dpi_rel(100, -1, 3), -1);
        // Recommended 150% (min_rel = -2): 150% is 0
        assert_eq!(compute_target_dpi_rel(150, -2, 2), 0);
        // Clamped when driver reports tighter max_rel
        assert_eq!(compute_target_dpi_rel(200, 0, 2), 2);
    }
}
