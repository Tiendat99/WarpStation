//! PE header, IAT / Delay-Load IAT, engine marker (`UnityPlayer.dll`, `SDL2.dll`, Anti-Cheat/UWP), and icon extraction.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::Path;

use pelite::resources::Resources;
use pelite::{FileMap, PeFile, Wrap};
use serde::{Deserialize, Serialize};

use crate::WinError;

/// Executable CPU architecture detected from PE headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeArch {
    X64,
    X86,
}

/// Preferred XInput DLL name to shadow when `warp-xinput-shim` is active in Phase 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XInputDllTarget {
    XInput1_4,
    XInput1_3,
    XInput9_1_0,
    None,
}

/// 3-tier compatibility classification (`docs/PLAN.md §8.2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityClass {
    ZeroDriverXInputReady,
    KbMouseOrDirectInput,
    AntiCheatOrUwpWarning,
}

/// Complete PE + directory heuristic inspection result for a game executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeInspection {
    pub arch: PeArch,
    pub file_description: Option<String>,
    pub product_name: Option<String>,
    pub imported_dlls: Vec<String>,
    pub xinput_target: XInputDllTarget,
    pub engine_markers: Vec<String>,
    pub blocking_markers: Vec<String>,
    pub compatibility: CompatibilityClass,
}

/// Highest-resolution RGBA icon decoded from a PE `RT_GROUP_ICON` resource.
#[derive(Debug, Clone)]
pub struct ExtractedIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Inspects a PE32 or PE32+ executable (`IAT`, `VersionInfo`, sibling engine/anti-cheat markers).
pub fn inspect_pe_executable(exe_path: &Path) -> Result<PeInspection, WinError> {
    let map = FileMap::open(exe_path).map_err(|source| WinError::Io {
        op: "FileMap::open(pe)",
        source,
    })?;
    let pe = PeFile::from_bytes(&map).map_err(|e| WinError::Pe(e.to_string()))?;

    let (arch, imported_dlls, resources) = match pe {
        Wrap::T64(file) => {
            use pelite::pe64::Pe as _;
            let mut dlls = BTreeSet::new();
            if let Ok(imports) = file.imports() {
                for desc in imports {
                    if let Ok(name) = desc.dll_name() {
                        dlls.insert(name.to_string());
                    }
                }
            }
            if let Some(dd) = file
                .data_directory()
                .get(pelite::image::IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT)
                && dd.VirtualAddress != 0
            {
                let image_base = file.optional_header().ImageBase;
                let max_bytes = (dd.Size as usize).min(256 * 32);
                if let Ok(bytes) = file.derva_slice::<u8>(dd.VirtualAddress, max_bytes) {
                    for chunk in bytes.chunks_exact(32) {
                        let attrs = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        let raw_name = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                        if raw_name == 0 {
                            break;
                        }
                        let name_rva = if attrs & 1 != 0 {
                            raw_name
                        } else {
                            let Some(rva) = u64::from(raw_name)
                                .checked_sub(image_base)
                                .and_then(|v| u32::try_from(v).ok())
                            else {
                                continue;
                            };
                            rva
                        };
                        if let Ok(cstr) = file.derva_c_str(name_rva)
                            && let Ok(name) = cstr.to_str()
                        {
                            dlls.insert(name.to_string());
                        }
                    }
                }
            }
            let res = file.resources().ok();
            (PeArch::X64, dlls.into_iter().collect::<Vec<_>>(), res)
        }
        Wrap::T32(file) => {
            use pelite::pe32::Pe as _;
            let mut dlls = BTreeSet::new();
            if let Ok(imports) = file.imports() {
                for desc in imports {
                    if let Ok(name) = desc.dll_name() {
                        dlls.insert(name.to_string());
                    }
                }
            }
            if let Some(dd) = file
                .data_directory()
                .get(pelite::image::IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT)
                && dd.VirtualAddress != 0
            {
                let image_base = file.optional_header().ImageBase;
                let max_bytes = (dd.Size as usize).min(256 * 32);
                if let Ok(bytes) = file.derva_slice::<u8>(dd.VirtualAddress, max_bytes) {
                    for chunk in bytes.chunks_exact(32) {
                        let attrs = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        let raw_name = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                        if raw_name == 0 {
                            break;
                        }
                        let name_rva = if attrs & 1 != 0 {
                            raw_name
                        } else {
                            let Some(rva) = raw_name.checked_sub(image_base) else {
                                continue;
                            };
                            rva
                        };
                        if let Ok(cstr) = file.derva_c_str(name_rva)
                            && let Ok(name) = cstr.to_str()
                        {
                            dlls.insert(name.to_string());
                        }
                    }
                }
            }
            let res = file.resources().ok();
            (PeArch::X86, dlls.into_iter().collect::<Vec<_>>(), res)
        }
    };

    let (file_description, product_name) = resources
        .as_ref()
        .map(extract_version_strings)
        .unwrap_or((None, None));

    let lower_dlls: Vec<String> = imported_dlls
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut xinput_target = if lower_dlls.iter().any(|d| d == "xinput1_4.dll") {
        XInputDllTarget::XInput1_4
    } else if lower_dlls.iter().any(|d| d == "xinput1_3.dll") {
        XInputDllTarget::XInput1_3
    } else if lower_dlls.iter().any(|d| d == "xinput9_1_0.dll") {
        XInputDllTarget::XInput9_1_0
    } else {
        XInputDllTarget::None
    };

    let mut engine_markers = Vec::new();
    let mut blocking_markers = Vec::new();

    if let Some(parent) = exe_path.parent() {
        detect_folder_markers(parent, &mut engine_markers, &mut blocking_markers);
        if let Some(grandparent) = parent.parent()
            && grandparent != parent
        {
            detect_folder_markers(grandparent, &mut engine_markers, &mut blocking_markers);
        }
    }

    let path_lower = exe_path.to_string_lossy().to_ascii_lowercase();
    if path_lower.contains("windowsapps") || path_lower.contains(".msixvc") {
        blocking_markers.push("Windows Store UWP".to_string());
    }
    if lower_dlls.iter().any(|d| {
        d.contains("gaming.input")
            || (d.contains("winrt") && !d.starts_with("api-ms-win-core-winrt-"))
    }) {
        blocking_markers.push("Windows.Gaming.Input".to_string());
    }

    // Engines like Unity / Unreal / SDL2 often load `xinput1_4.dll` or `xinput1_3.dll` dynamically via LoadLibrary.
    if xinput_target == XInputDllTarget::None
        && (!engine_markers.is_empty()
            || path_lower.contains("-win64-shipping.exe")
            || lower_dlls.iter().any(|d| d == "sdl2.dll"))
    {
        xinput_target = XInputDllTarget::XInput1_4;
    }

    let compatibility = if !blocking_markers.is_empty() {
        CompatibilityClass::AntiCheatOrUwpWarning
    } else if xinput_target != XInputDllTarget::None {
        CompatibilityClass::ZeroDriverXInputReady
    } else {
        CompatibilityClass::KbMouseOrDirectInput
    };

    Ok(PeInspection {
        arch,
        file_description,
        product_name,
        imported_dlls,
        xinput_target,
        engine_markers,
        blocking_markers,
        compatibility,
    })
}

fn extract_version_strings(resources: &Resources<'_>) -> (Option<String>, Option<String>) {
    let Ok(vi) = resources.version_info() else {
        return (None, None);
    };
    let langs = vi.translation();
    let en_us = pelite::resources::version_info::Language {
        lang_id: 0x0409,
        charset_id: 0x04b0,
    };
    let candidates = langs.iter().copied().chain(std::iter::once(en_us));
    let mut desc = None;
    let mut prod = None;
    for lang in candidates {
        if desc.is_none() {
            desc = vi
                .value(lang, "FileDescription")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if prod.is_none() {
            prod = vi
                .value(lang, "ProductName")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if desc.is_some() && prod.is_some() {
            break;
        }
    }
    (desc, prod)
}

fn detect_folder_markers(
    dir: &Path,
    engine_markers: &mut Vec<String>,
    blocking_markers: &mut Vec<String>,
) {
    let engine_candidates = [
        ("UnityPlayer.dll", "Unity"),
        ("SDL2.dll", "SDL2"),
        ("SDL3.dll", "SDL3"),
        ("UnrealEngine", "Unreal"),
    ];
    for (file, label) in engine_candidates {
        if dir.join(file).exists() && !engine_markers.iter().any(|m| m == label) {
            engine_markers.push(label.to_string());
        }
    }

    let blocker_candidates = [
        ("EasyAntiCheat", "EasyAntiCheat"),
        ("EasyAntiCheat_EOS", "EasyAntiCheat"),
        ("BattlEye", "BattlEye"),
        ("gamelaunchhelper.exe", "Xbox/UWP Launch Helper"),
    ];
    for (entry, label) in blocker_candidates {
        if dir.join(entry).exists() && !blocking_markers.iter().any(|m| m == label) {
            blocking_markers.push(label.to_string());
        }
    }
}

/// Extracts the highest-resolution RGBA icon from a PE executable's `RT_GROUP_ICON` resources.
pub fn extract_best_pe_icon(exe_path: &Path) -> Result<Option<ExtractedIcon>, WinError> {
    let map = FileMap::open(exe_path).map_err(|source| WinError::Io {
        op: "FileMap::open(icon)",
        source,
    })?;
    let pe = PeFile::from_bytes(&map).map_err(|e| WinError::Pe(e.to_string()))?;

    let resources = match pe {
        Wrap::T64(file) => {
            use pelite::pe64::Pe as _;
            file.resources().ok()
        }
        Wrap::T32(file) => {
            use pelite::pe32::Pe as _;
            file.resources().ok()
        }
    };
    let Some(resources) = resources else {
        return Ok(None);
    };

    let mut best: Option<ExtractedIcon> = None;
    let mut best_area: u64 = 0;

    for (_name, group) in resources.icons().filter_map(Result::ok) {
        let mut ico_bytes = Vec::new();
        if group.write(&mut ico_bytes).is_err() {
            continue;
        }
        let Ok(icon_dir) = ico::IconDir::read(Cursor::new(&ico_bytes)) else {
            continue;
        };
        for entry in icon_dir.entries() {
            let area = u64::from(entry.width()) * u64::from(entry.height());
            if area < best_area {
                continue;
            }
            if let Ok(decoded) = entry.decode() {
                let w = decoded.width();
                let h = decoded.height();
                let actual_area = u64::from(w) * u64::from(h);
                if actual_area >= best_area {
                    best_area = actual_area;
                    best = Some(ExtractedIcon {
                        width: w,
                        height: h,
                        rgba: decoded.rgba_data().to_vec(),
                    });
                }
            }
        }
    }

    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_current_test_executable_and_system_exe() {
        let self_exe = std::env::current_exe().expect("current_exe");
        let info = inspect_pe_executable(&self_exe).expect("inspect self pe");
        assert_eq!(info.arch, PeArch::X64);

        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        if notepad.exists() {
            let np = inspect_pe_executable(notepad).expect("inspect notepad");
            assert_eq!(np.arch, PeArch::X64);
            let icon = extract_best_pe_icon(notepad).expect("extract notepad icon");
            assert!(icon.is_some());
            let icon = icon.unwrap();
            assert!(icon.width >= 16 && icon.height >= 16);
            assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        }
    }
}
