//! 1-Click FOCUS `IddCx` Virtual Display Driver provisioning, SHA-256 verification,
//! and `vdd_settings.xml` dGPU Affinity generator (`PLAN.md §4.5.1 & §7 Phase 6`).
//!
//! Strictly avoids self-signed root certificate injection: supports official MIT SignPath-signed
//! `Virtual-Display-Driver` (`MttVDD`) packages verified by SHA-256 or pre-installed `SudoVDA`/`Parsec VDD`.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use warp_win::{atomic_write_bytes, command_no_window, sha256_file};

use crate::StreamError;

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
        std::fs::create_dir_all(extract_dir)?;
        let zf = std::fs::File::open(package_or_inf_path)?;
        let mut archive = zip::ZipArchive::new(zf)
            .map_err(|e| StreamError::Display(format!("Failed to open VDD zip: {e}")))?;
        for idx in 0..archive.len() {
            let mut entry = archive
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
                entry.read_to_end(&mut bytes)?;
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
        Err(StreamError::Display(format!(
            "pnputil requires Administrator privileges ({}): {}{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        )))
    }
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
}
