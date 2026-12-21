//! 1-Click FOCUS `IddCx` Virtual Display Driver provisioning, SHA-256 verification,
//! and `vdd_settings.xml` dGPU Affinity generator (`docs/PLAN.md §4.5.1 & §7 Phase 6`).
//!
//! Strictly avoids self-signed root certificate injection: supports official MIT SignPath-signed
//! `Virtual-Display-Driver` (`MttVDD`) packages verified by SHA-256 or pre-installed `SudoVDA`/`Parsec VDD`.

use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use warp_win::{atomic_write_bytes, command_no_window, sha256_file};

use crate::StreamError;
use crate::display::VddBackendKind;

/// Default installation folder used by `Virtual-Display-Driver` (`MttVDD`).
pub const DEFAULT_MTT_VDD_DIR: &str = r"C:\VirtualDisplayDriver";

/// Official MIT SignPath-signed upstream metadata reference for user-supplied packages.
pub const MTT_VDD_UPSTREAM_REPO: &str =
    "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases";

/// Result of preparing or applying a FOCUS Virtual Display Driver configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VddProvisionOutcome {
    pub settings_xml_path: PathBuf,
    pub message: String,
    pub requires_elevation: bool,
}

/// Generates `vdd_settings.xml` locking the virtual adapter to `preferred_gpu_friendly_name`
/// (preventing Optimus/Hybrid iGPU->dGPU PCIe copy stalls) and pre-seeding client display modes.
#[must_use]
pub fn generate_vdd_settings_xml(
    preferred_gpu_friendly_name: Option<&str>,
    extra_resolutions: &[(u32, u32, u32)],
) -> String {
    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str("<vdd_settings>\n");
    xml.push_str("  <monitors>\n    <count>1</count>\n  </monitors>\n");

    xml.push_str("  <gpu>\n");
    if let Some(gpu_name) = preferred_gpu_friendly_name.filter(|s| !s.trim().is_empty()) {
        let escaped = escape_xml(gpu_name.trim());
        let _ = writeln!(xml, "    <friendlyname>{escaped}</friendlyname>");
    }
    xml.push_str("  </gpu>\n");

    xml.push_str("  <global>\n");
    xml.push_str("    <g_refresh_rate>60</g_refresh_rate>\n");
    xml.push_str("    <g_refresh_rate>90</g_refresh_rate>\n");
    xml.push_str("    <g_refresh_rate>120</g_refresh_rate>\n");
    xml.push_str("    <g_refresh_rate>144</g_refresh_rate>\n");
    xml.push_str("  </global>\n");

    xml.push_str("  <resolutions>\n");
    let defaults = [
        (1920, 1080, 120),
        (2400, 1080, 120),
        (2560, 1440, 120),
        (2560, 1600, 120),
        (3840, 2160, 60),
    ];
    for &(w, h, hz) in defaults.iter().chain(extra_resolutions.iter()) {
        xml.push_str("    <resolution>\n");
        let _ = writeln!(xml, "      <width>{}</width>", ((w + 4) / 8) * 8);
        let _ = writeln!(xml, "      <height>{}</height>", ((h + 4) / 8) * 8);
        let _ = writeln!(xml, "      <refresh_rate>{hz}</refresh_rate>");
        xml.push_str("    </resolution>\n");
    }
    xml.push_str("  </resolutions>\n");

    xml.push_str("  <colour>\n");
    xml.push_str("    <SDR10bit>true</SDR10bit>\n");
    xml.push_str("    <HDRPlus>true</HDRPlus>\n");
    xml.push_str("  </colour>\n");
    xml.push_str("</vdd_settings>\n");
    xml
}

/// Writes `vdd_settings.xml` into portable `./data/drivers/vdd_settings.xml` and syncs to
/// `C:\VirtualDisplayDriver\vdd_settings.xml` if present and writable.
pub fn write_vdd_settings_xml(
    portable_drivers_dir: &Path,
    preferred_gpu_friendly_name: Option<&str>,
    extra_resolutions: &[(u32, u32, u32)],
) -> Result<VddProvisionOutcome, StreamError> {
    std::fs::create_dir_all(portable_drivers_dir)?;
    let xml = generate_vdd_settings_xml(preferred_gpu_friendly_name, extra_resolutions);
    let portable_xml = portable_drivers_dir.join("vdd_settings.xml");
    atomic_write_bytes(&portable_xml, xml.as_bytes())?;

    let system_vdd_dir = PathBuf::from(DEFAULT_MTT_VDD_DIR);
    if system_vdd_dir.is_dir() {
        let system_xml = system_vdd_dir.join("vdd_settings.xml");
        match atomic_write_bytes(&system_xml, xml.as_bytes()) {
            Ok(()) => {
                return Ok(VddProvisionOutcome {
                    settings_xml_path: system_xml,
                    message: "Synced vdd_settings.xml to C:\\VirtualDisplayDriver".into(),
                    requires_elevation: false,
                });
            }
            Err(err) => {
                return Ok(VddProvisionOutcome {
                    settings_xml_path: portable_xml,
                    message: format!(
                        "Wrote portable vdd_settings.xml; copying to C:\\VirtualDisplayDriver requires Administrator rights ({err})"
                    ),
                    requires_elevation: true,
                });
            }
        }
    }

    Ok(VddProvisionOutcome {
        settings_xml_path: portable_xml,
        message: "Generated portable ./data/drivers/vdd_settings.xml (install SignPath-signed MttVDD when enabling full monitor-off FOCUS Mode)".into(),
        requires_elevation: false,
    })
}

/// Verifies a downloaded/local VDD package or `.inf` SHA-256 (when expected hash is provided)
/// and installs via Windows `pnputil.exe /add-driver <inf> /install`.
pub fn install_vdd_driver_package(
    package_or_inf_path: &Path,
    expected_sha256: Option<&str>,
    extract_dir: &Path,
) -> Result<String, StreamError> {
    if !package_or_inf_path.is_file() {
        return Err(StreamError::Display(format!(
            "VDD package not found: {}",
            package_or_inf_path.display()
        )));
    }

    if let Some(expected) = expected_sha256.filter(|s| !s.trim().is_empty()) {
        let actual = sha256_file(package_or_inf_path)?;
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err(StreamError::Display(format!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                package_or_inf_path.display(),
                expected.trim(),
                actual
            )));
        }
    }

    let ext = package_or_inf_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let inf_path = if ext == "inf" {
        package_or_inf_path.to_path_buf()
    } else if ext == "zip" {
        if extract_dir.exists() {
            let _ = std::fs::remove_dir_all(extract_dir);
        }
        std::fs::create_dir_all(extract_dir)?;
        let zf = std::fs::File::open(package_or_inf_path)?;
        let mut archive = zip::ZipArchive::new(zf)
            .map_err(|e| StreamError::Display(format!("Failed to open VDD zip: {e}")))?;
        const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
        const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
        let mut total_extracted: u64 = 0;
        for idx in 0..archive.len() {
            let entry = archive
                .by_index(idx)
                .map_err(|e| StreamError::Display(format!("Failed to read VDD zip entry: {e}")))?;
            let Some(rel) = entry.enclosed_name() else {
                continue;
            };
            let dest = extract_dir.join(rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&dest)?;
            } else {
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut bytes = Vec::new();
                entry.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_ENTRY_BYTES {
                    return Err(StreamError::Display(
                        "VDD zip entry exceeds maximum allowed size (128 MiB)".into(),
                    ));
                }
                total_extracted = total_extracted.saturating_add(bytes.len() as u64);
                if total_extracted > MAX_TOTAL_BYTES {
                    return Err(StreamError::Display(
                        "VDD zip extracted size exceeds maximum allowed limit (256 MiB)".into(),
                    ));
                }
                atomic_write_bytes(&dest, &bytes)?;
            }
        }
        find_first_inf(extract_dir).ok_or_else(|| {
            StreamError::Display("No .inf driver descriptor found inside extracted VDD zip".into())
        })?
    } else {
        return Err(StreamError::Display(format!(
            "Unsupported VDD package extension '.{ext}' (expected .inf or .zip)"
        )));
    };

    let output = command_no_window("pnputil.exe")
        .args(["/add-driver"])
        .arg(&inf_path)
        .args(["/install"])
        .output()?;

    if output.status.success() {
        Ok(format!(
            "Installed Virtual Display Driver via pnputil from {}",
            inf_path.display()
        ))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined_l = format!("{stdout} {stderr}").to_ascii_lowercase();
        let hint = if combined_l.contains("access is denied")
            || combined_l.contains("error 5")
            || combined_l.contains("0x00000005")
            || combined_l.contains("elevation")
        {
            " (Administrator privileges required)"
        } else {
            ""
        };
        Err(StreamError::Display(format!(
            "pnputil failed ({}){hint}: {}{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        )))
    }
}

/// Downloads the latest official MIT SignPath-signed `Virtual-Display-Driver` (`MttVDD`) x64
/// release from GitHub, enforces SHA-256 verification (fail-closed unless `WARP_ALLOW_UNVERIFIED_VDD=1`),
/// installs via `pnputil.exe`, and writes `vdd_settings.xml` for dGPU affinity after success.
pub fn provision_online_vdd(
    drivers_dir: &Path,
    preferred_gpu_friendly_name: Option<&str>,
) -> Result<String, String> {
    std::fs::create_dir_all(drivers_dir).map_err(|e| e.to_string())?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(90))
        .build();
    let api_url =
        "https://api.github.com/repos/VirtualDrivers/Virtual-Display-Driver/releases/latest";
    let resp = agent
        .get(api_url)
        .set("User-Agent", "WarpStation/1.0")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub release query failed: {e}"))?;
    let release: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Parse VDD release JSON: {e}"))?;

    let assets = release["assets"]
        .as_array()
        .ok_or_else(|| "VDD release contains no assets".to_string())?;

    let zip_asset = assets
        .iter()
        .find(|a| {
            let name = a["name"].as_str().unwrap_or_default().to_ascii_lowercase();
            name.ends_with(".zip")
                && !name.contains("arm64")
                && (name.contains("vdd")
                    || name.contains("virtual")
                    || name.contains("driver")
                    || name.contains("mtt"))
        })
        .ok_or_else(|| {
            "No x64 driver .zip asset found in Virtual-Display-Driver release".to_string()
        })?;

    let asset_name = zip_asset["name"]
        .as_str()
        .unwrap_or("MttVDD-x64.zip")
        .to_string();
    let download_url = zip_asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| "Missing browser_download_url for VDD asset".to_string())?;

    // Require GitHub asset SHA-256 digest (`sha256:<hex>`) unless explicitly opted out.
    let expected_sha256 = zip_asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_string);
    let allow_unverified = std::env::var("WARP_ALLOW_UNVERIFIED_VDD")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if expected_sha256.is_none() && !allow_unverified {
        return Err(
            "VDD release asset is missing a SHA-256 digest; refusing unverified driver install (set WARP_ALLOW_UNVERIFIED_VDD=1 to override)".to_string(),
        );
    }

    let zip_path = drivers_dir.join(&asset_name);
    let tmp_zip_path = drivers_dir.join(format!("{asset_name}.{}.warp.tmp", std::process::id()));
    let dl = agent
        .get(download_url)
        .set("User-Agent", "WarpStation/1.0")
        .call()
        .map_err(|e| format!("Download {asset_name} failed: {e}"))?;
    {
        let mut reader = dl.into_reader().take(128 * 1024 * 1024);
        let mut out_file = std::fs::File::create(&tmp_zip_path)
            .map_err(|e| format!("Create temp download {asset_name}: {e}"))?;
        std::io::copy(&mut reader, &mut out_file)
            .map_err(|e| format!("Stream download {asset_name} failed: {e}"))?;
        out_file
            .sync_all()
            .map_err(|e| format!("Flush download {asset_name}: {e}"))?;
    }
    move_file_replace(&tmp_zip_path, &zip_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_zip_path);
        format!("Finalize download {asset_name}: {e}")
    })?;

    let actual_sha = sha256_file(&zip_path).map_err(|e| e.to_string())?;
    if let Some(ref exp) = expected_sha256
        && !actual_sha.eq_ignore_ascii_case(exp)
    {
        let _ = std::fs::remove_file(&zip_path);
        return Err(format!(
            "VDD SHA-256 mismatch: expected {exp}, got {actual_sha}"
        ));
    }

    let extract_dir = drivers_dir.join("mtt_vdd_extracted");
    let install_res =
        install_vdd_driver_package(&zip_path, expected_sha256.as_deref(), &extract_dir)
            .map_err(|e| e.to_string())?;

    let xml_out = write_vdd_settings_xml(drivers_dir, preferred_gpu_friendly_name, &[])
        .map_err(|e| e.to_string())?;

    Ok(format!(
        "{install_res} • SHA-256: {} • {}",
        &actual_sha[..12.min(actual_sha.len())],
        xml_out.message
    ))
}

fn move_file_replace(src: &Path, dst: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = src
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| e.to_string())
}

/// Formats `MTTVirtualDisplayPipe` control commands (`DISPLAY_COUNT`, `HDRPLUS`, `SDR10BIT`).
#[must_use]
pub fn format_mtt_pipe_commands(enable: bool, hdr10: bool, sdr10bit: bool) -> Vec<String> {
    if enable {
        vec![
            "DISPLAY_COUNT 1".to_string(),
            format!("SDR10BIT {}", if sdr10bit { "true" } else { "false" }),
            format!("HDRPLUS {}", if hdr10 { "true" } else { "false" }),
        ]
    } else {
        vec!["DISPLAY_COUNT 0".to_string()]
    }
}

/// Sends live hot-attach commands (`MttVDD` Named Pipe, `SudoVDA` IOCTL, or `ParsecVdd` IOCTL)
/// so a virtual display activates without rebooting.
pub fn vdd_hot_control_attach(
    kind: &VddBackendKind,
    width: u32,
    height: u32,
    refresh_hz: u32,
    hdr10: bool,
) -> Result<(), StreamError> {
    match kind {
        VddBackendKind::MttVdd => {
            let cmds = format_mtt_pipe_commands(true, hdr10, true);
            send_mtt_pipe_commands(&cmds)
        }
        VddBackendKind::SudoVda => send_sudovda_ioctl(true, width, height, refresh_hz),
        VddBackendKind::ParsecVdd => send_parsec_vdd_ioctl(true),
        VddBackendKind::SoftFocusFallback => Ok(()),
    }
}

/// Sends live hot-detach commands to remove the temporary virtual monitor cleanly after teardown.
pub fn vdd_hot_control_detach(kind: &VddBackendKind) -> Result<(), StreamError> {
    match kind {
        VddBackendKind::MttVdd => {
            let cmds = format_mtt_pipe_commands(false, false, false);
            send_mtt_pipe_commands(&cmds)
        }
        VddBackendKind::SudoVda => send_sudovda_ioctl(false, 0, 0, 0),
        VddBackendKind::ParsecVdd => send_parsec_vdd_ioctl(false),
        VddBackendKind::SoftFocusFallback => Ok(()),
    }
}

fn send_mtt_pipe_commands(commands: &[String]) -> Result<(), StreamError> {
    use windows::Win32::System::Pipes::WaitNamedPipeW;
    use windows::core::w;

    const PIPE_TIMEOUT_MS: u32 = 1500;
    let pipe_path = r"\\.\pipe\MTTVirtualDisplayPipe";
    // SAFETY: Non-infinite timeout check prevents blocking the caller when the pipe server is busy/absent.
    let available =
        unsafe { WaitNamedPipeW(w!(r"\\.\pipe\MTTVirtualDisplayPipe"), PIPE_TIMEOUT_MS) };
    if !available.as_bool() {
        return Err(StreamError::Display(format!(
            "timed out waiting for {pipe_path} ({PIPE_TIMEOUT_MS}ms) — ensure MttVDD driver service is running"
        )));
    }
    let mut pipe = std::fs::OpenOptions::new()
        .write(true)
        .open(pipe_path)
        .map_err(|e| StreamError::Display(format!("open {pipe_path}: {e}")))?;
    for cmd in commands {
        writeln!(pipe, "{cmd}")
            .map_err(|e| StreamError::Display(format!("write {pipe_path} ({cmd}): {e}")))?;
    }
    pipe.flush()
        .map_err(|e| StreamError::Display(format!("flush {pipe_path}: {e}")))?;
    Ok(())
}

fn experimental_vdd_ioctl_enabled() -> bool {
    std::env::var("WARP_EXPERIMENTAL_VDD_IOCTL")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn send_sudovda_ioctl(
    attach: bool,
    width: u32,
    height: u32,
    refresh_hz: u32,
) -> Result<(), StreamError> {
    if !experimental_vdd_ioctl_enabled() {
        return Err(StreamError::Display(
            "SudoVDA direct IOCTL hot-control is disabled (unverified IOCTL codes); use MttVDD Named Pipe or set WARP_EXPERIMENTAL_VDD_IOCTL=1".into(),
        ));
    }
    use windows::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::w;

    let handle = unsafe {
        CreateFileW(
            w!(r"\\.\SudoVda"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|e| StreamError::Display(format!("open SudoVda device: {e}")))?;
    if handle == INVALID_HANDLE_VALUE {
        return Err(StreamError::Display("SudoVda invalid handle".into()));
    }

    const IOCTL_SUDOVDA_ADD_DISPLAY: u32 = (0x22 << 16) | (0x801 << 2);
    const IOCTL_SUDOVDA_REMOVE_DISPLAY: u32 = (0x22 << 16) | (0x802 << 2);

    #[repr(C)]
    struct SudoVdaAddReq {
        width: u32,
        height: u32,
        refresh_hz: u32,
    }
    let mut bytes_ret = 0u32;
    let res = if attach {
        let req = SudoVdaAddReq {
            width,
            height,
            refresh_hz,
        };
        unsafe {
            DeviceIoControl(
                handle,
                IOCTL_SUDOVDA_ADD_DISPLAY,
                Some((&req as *const SudoVdaAddReq).cast()),
                std::mem::size_of::<SudoVdaAddReq>() as u32,
                None,
                0,
                Some(&mut bytes_ret),
                None,
            )
        }
    } else {
        unsafe {
            DeviceIoControl(
                handle,
                IOCTL_SUDOVDA_REMOVE_DISPLAY,
                None,
                0,
                None,
                0,
                Some(&mut bytes_ret),
                None,
            )
        }
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    res.map_err(|e| StreamError::Display(format!("SudoVda DeviceIoControl failed: {e}")))
}

fn send_parsec_vdd_ioctl(attach: bool) -> Result<(), StreamError> {
    if !experimental_vdd_ioctl_enabled() {
        return Err(StreamError::Display(
            "ParsecVda direct IOCTL hot-control is disabled (unverified IOCTL codes); use MttVDD Named Pipe or set WARP_EXPERIMENTAL_VDD_IOCTL=1".into(),
        ));
    }
    use windows::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::w;

    let handle = unsafe {
        CreateFileW(
            w!(r"\\.\ParsecVda"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|e| StreamError::Display(format!("open ParsecVda device: {e}")))?;
    if handle == INVALID_HANDLE_VALUE {
        return Err(StreamError::Display("ParsecVda invalid handle".into()));
    }

    const IOCTL_PARSEC_VDD_ADD: u32 = (0x22 << 16) | (0x902 << 2);
    const IOCTL_PARSEC_VDD_REMOVE: u32 = (0x22 << 16) | (0x903 << 2);
    let mut bytes_ret = 0u32;
    let code = if attach {
        IOCTL_PARSEC_VDD_ADD
    } else {
        IOCTL_PARSEC_VDD_REMOVE
    };
    let res =
        unsafe { DeviceIoControl(handle, code, None, 0, None, 0, Some(&mut bytes_ret), None) };
    unsafe {
        let _ = CloseHandle(handle);
    }
    res.map_err(|e| StreamError::Display(format!("ParsecVda DeviceIoControl failed: {e}")))
}

fn find_first_inf(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_first_inf(&path) {
                return Some(found);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("inf"))
        {
            return Some(path);
        }
    }
    None
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_vdd_settings_xml_with_dgpu_affinity_and_custom_modes() {
        let xml = generate_vdd_settings_xml(Some("AMD Radeon RX 6600 & VR"), &[(2424, 1080, 120)]);
        assert!(xml.contains("<friendlyname>AMD Radeon RX 6600 &amp; VR</friendlyname>"));
        assert!(xml.contains("<width>2424</width>"));
        assert!(xml.contains("<HDRPlus>true</HDRPlus>"));
        assert!(xml.contains("<g_refresh_rate>144</g_refresh_rate>"));
    }

    #[test]
    fn write_vdd_settings_xml_writes_portable_drivers_folder() {
        let root = std::env::temp_dir().join(format!("warp_vdd_xml_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let out = write_vdd_settings_xml(&root, Some("NVIDIA RTX 4070"), &[(2520, 1080, 90)])
            .expect("write vdd_settings.xml");
        assert!(out.settings_xml_path.is_file());
        let text = std::fs::read_to_string(&out.settings_xml_path).unwrap();
        assert!(text.contains("NVIDIA RTX 4070"));
        assert!(text.contains("<width>2520</width>"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn formats_mtt_pipe_commands_for_attach_and_detach() {
        let attach = format_mtt_pipe_commands(true, true, true);
        assert_eq!(
            attach,
            vec!["DISPLAY_COUNT 1", "SDR10BIT true", "HDRPLUS true"]
        );
        let detach = format_mtt_pipe_commands(false, false, false);
        assert_eq!(detach, vec!["DISPLAY_COUNT 0"]);
    }
}
