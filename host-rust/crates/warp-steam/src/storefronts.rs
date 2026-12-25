//! Playnite-inspired clean-room storefront game discovery & deduplication.
//!
//! Reads local manifests and Windows Registry keys for:
//! - Steam Native (`libraryfolders.vdf` + `appmanifest_*.acf`, never duplicated into `shortcuts.vdf`)
//! - Epic Games (`C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item`)
//! - GOG Galaxy (`HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\*`)
//! - Xbox / PC Game Pass (`XboxGames\*\MicrosoftGame.config`)
//! - Ubisoft Connect (`HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\*`)
//! - EA App / Origin (`HKLM\SOFTWARE\WOW6432Node\Electronic Arts\*`)
//! - Battle.net (`Uninstall\*` entries published by Blizzard)
//! - Riot Games (`C:\ProgramData\Riot Games\RiotClientInstalls.json`)

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use warp_win::pe::{
    CompatibilityClass, PeArch, PeInspection, XInputDllTarget, inspect_pe_executable,
};
use warp_win::registry::{
    enum_hkcu_subkeys, enum_hklm_subkeys, read_hkcu_string, read_hklm_string,
};

use crate::scanner::{
    LocalArtworkCandidates, find_local_artwork_public, is_auxiliary_executable, is_auxiliary_subdir,
};
use crate::vdf::parse_text_vdf;

/// Originating launcher / storefront for a discovered game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameSource {
    SteamNative,
    Epic,
    Gog,
    XboxGamePass,
    Ubisoft,
    EaApp,
    BattleNet,
    Riot,
    #[default]
    StandaloneFolder,
    ShortcutLnk,
    ManualCustom,
}

impl GameSource {
    #[must_use]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::SteamNative => "Steam",
            Self::Epic => "Epic",
            Self::Gog => "GOG",
            Self::XboxGamePass => "Xbox",
            Self::Ubisoft => "Ubi",
            Self::EaApp => "EA",
            Self::BattleNet => "Battle.net",
            Self::Riot => "Riot",
            Self::StandaloneFolder => "PC",
            Self::ShortcutLnk => "Shortcut",
            Self::ManualCustom => "Custom",
        }
    }

    /// Priority used when deduplicating identical games found from multiple sources.
    #[must_use]
    pub const fn dedup_priority(self) -> u8 {
        match self {
            Self::ManualCustom => 100,
            Self::SteamNative => 90,
            Self::Epic => 85,
            Self::Gog => 85,
            Self::XboxGamePass => 85,
            Self::Ubisoft => 85,
            Self::EaApp => 85,
            Self::BattleNet => 85,
            Self::Riot => 85,
            Self::ShortcutLnk => 60,
            Self::StandaloneFolder => 50,
        }
    }

    /// Whether WarpStation should propose syncing this title as a non-Steam shortcut in `shortcuts.vdf`.
    #[must_use]
    pub const fn can_sync_to_steam_shortcuts(self) -> bool {
        !matches!(self, Self::SteamNative | Self::XboxGamePass)
    }
}

/// How WarpStation launches a game (direct `.exe`, Steam native URI, storefront URI, or AUMID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameLaunchSpec {
    SteamAppId {
        app_id: u64,
    },
    DirectExe {
        exe_path: PathBuf,
        start_dir: PathBuf,
        args: String,
    },
    LauncherUri {
        uri: String,
        hint_process_names: Vec<String>,
    },
    ShellAppId {
        aumid: String,
    },
}

/// Discovered storefront or native Steam game record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorefrontGame {
    pub game_id: String,
    pub name: String,
    pub source: GameSource,
    pub launch_spec: GameLaunchSpec,
    pub exe_path: PathBuf,
    pub install_dir: PathBuf,
    pub pe: PeInspection,
    pub local_art: LocalArtworkCandidates,
}

/// Aggregated result from storefront scanners.
#[derive(Debug, Clone, Default)]
pub struct StorefrontDiscoveryResult {
    pub games: Vec<StorefrontGame>,
    pub steam_library_dirs: Vec<PathBuf>,
}

fn synthetic_pe(compatibility: CompatibilityClass) -> PeInspection {
    PeInspection {
        arch: PeArch::X64,
        file_description: None,
        product_name: None,
        imported_dlls: Vec::new(),
        xinput_target: if compatibility == CompatibilityClass::ZeroDriverXInputReady {
            XInputDllTarget::XInput1_4
        } else {
            XInputDllTarget::None
        },
        engine_markers: Vec::new(),
        blocking_markers: Vec::new(),
        compatibility,
    }
}

fn slugify(prefix: &str, name: &str, key: &str) -> String {
    let mut slug = String::with_capacity(name.len() + prefix.len() + 12);
    slug.push_str(prefix);
    slug.push('_');
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let hash = crc32fast::hash(key.as_bytes());
    let trimmed = slug.trim_matches('_');
    format!("{trimmed}_{hash:08x}")
}

fn should_skip_steam_app(app_id: u64, name: &str) -> bool {
    // Common Steamworks redistributables / runtimes / tools.
    if matches!(app_id, 228_980 | 1_070_560 | 1_391_110 | 1_628_350) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.contains("steamworks common")
        || lower.starts_with("proton ")
        || lower.contains("steam linux runtime")
        || lower.contains("redistributable")
        || lower.ends_with(" dedicated server")
}

/// Discovers native Steam libraries and installed games from `libraryfolders.vdf` + `appmanifest_*.acf`.
#[must_use]
pub fn discover_steam_native_games(steam_root: &Path) -> StorefrontDiscoveryResult {
    let mut result = StorefrontDiscoveryResult::default();
    let mut library_roots = BTreeSet::new();
    library_roots.insert(steam_root.to_path_buf());

    let lib_vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(raw) = std::fs::read_to_string(&lib_vdf)
        && let Ok(tree) = parse_text_vdf(&raw)
        && let Some((_, root_val)) = tree
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("libraryfolders"))
        && let Some(entries) = root_val.as_object()
    {
        for (_, val) in entries {
            if let Some(path_str) = val.get_str("path") {
                // `parse_text_vdf` already unescapes `\\` -> `\`, so preserve leading UNC `\\server\share`.
                let p = PathBuf::from(path_str);
                if p.is_dir() {
                    library_roots.insert(p);
                }
            }
        }
    }

    let mut seen_app_ids = BTreeSet::new();
    for lib_root in library_roots {
        let steamapps = lib_root.join("steamapps");
        if !steamapps.is_dir() {
            continue;
        }
        let common_dir = steamapps.join("common");
        if common_dir.is_dir() {
            result.steam_library_dirs.push(common_dir.clone());
        }
        result.steam_library_dirs.push(steamapps.clone());

        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            if !(lower.starts_with("appmanifest_") && lower.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(tree) = parse_text_vdf(&text) else {
                continue;
            };
            let Some((_, app_state)) = tree
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("AppState"))
            else {
                continue;
            };
            let Some(app_id) = app_state
                .get_str("appid")
                .and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            if !seen_app_ids.insert(app_id) {
                continue;
            }
            let Some(name) = app_state
                .get_str("name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if should_skip_steam_app(app_id, name) {
                continue;
            }
            let Some(installdir) = app_state
                .get_str("installdir")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let full_dir = common_dir.join(installdir);
            if !full_dir.is_dir() {
                continue;
            }
            let best_exe =
                find_best_exe_shallow(&full_dir).unwrap_or_else(|| full_dir.join("steam_app"));
            let pe = if best_exe.is_file() {
                inspect_pe_executable(&best_exe)
                    .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady))
            } else {
                synthetic_pe(CompatibilityClass::ZeroDriverXInputReady)
            };
            let local_art = find_local_artwork_public(&full_dir);
            result.games.push(StorefrontGame {
                game_id: format!("steam_{app_id}"),
                name: name.to_string(),
                source: GameSource::SteamNative,
                launch_spec: GameLaunchSpec::SteamAppId { app_id },
                exe_path: best_exe,
                install_dir: full_dir,
                pe,
                local_art,
            });
        }
    }

    result
}

/// Discovers installed Epic Games titles from `*.item` JSON manifests.
#[must_use]
pub fn discover_epic_games(manifest_dir: &Path) -> Vec<StorefrontGame> {
    let mut games = Vec::new();
    let Ok(entries) = std::fs::read_dir(manifest_dir) else {
        return games;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("item"))
        {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if val["bIsIncompleteInstall"].as_bool().unwrap_or(false) {
            continue;
        }
        let app_name = val["AppName"].as_str().unwrap_or_default();
        let main_game = val["MainGameAppName"].as_str().unwrap_or_default();
        if !main_game.is_empty() && !app_name.is_empty() && main_game != app_name {
            continue;
        }
        if let Some(cats) = val["AppCategories"].as_array() {
            let is_dlc = cats.iter().any(|c| {
                c.as_str().is_some_and(|s| {
                    let l = s.to_ascii_lowercase();
                    l == "addons" || l == "dlc" || l == "plugins"
                })
            });
            if is_dlc && cats.len() == 1 {
                continue;
            }
        }
        let Some(name) = val["DisplayName"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(install_loc) = val["InstallLocation"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let install_dir = PathBuf::from(install_loc);
        if !install_dir.is_dir() {
            continue;
        }
        let launch_exe = val["LaunchExecutable"].as_str().unwrap_or_default().trim();
        let exe_path = if !launch_exe.is_empty() {
            install_dir.join(launch_exe)
        } else {
            find_best_exe_shallow(&install_dir).unwrap_or_else(|| install_dir.clone())
        };
        let catalog_ns = val["CatalogNamespace"].as_str().unwrap_or_default();
        let catalog_id = val["CatalogItemId"].as_str().unwrap_or_default();
        let launch_spec = if !catalog_ns.is_empty()
            && !catalog_id.is_empty()
            && !app_name.is_empty()
        {
            let hint = exe_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| vec![s.to_string()])
                .unwrap_or_default();
            GameLaunchSpec::LauncherUri {
                uri: format!(
                    "com.epicgames.launcher://apps/{catalog_ns}:{catalog_id}:{app_name}?action=launch&silent=true"
                ),
                hint_process_names: hint,
            }
        } else {
            GameLaunchSpec::DirectExe {
                exe_path: exe_path.clone(),
                start_dir: exe_path.parent().unwrap_or(&install_dir).to_path_buf(),
                args: val["LaunchCommand"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            }
        };
        let pe = if exe_path.is_file() {
            inspect_pe_executable(&exe_path)
                .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady))
        } else {
            synthetic_pe(CompatibilityClass::ZeroDriverXInputReady)
        };
        let key = if !app_name.is_empty() {
            app_name.to_string()
        } else {
            install_loc.to_string()
        };
        games.push(StorefrontGame {
            game_id: slugify("epic", name, &key),
            name: name.to_string(),
            source: GameSource::Epic,
            launch_spec,
            local_art: find_local_artwork_public(&install_dir),
            exe_path,
            install_dir,
            pe,
        });
    }
    games
}

/// Discovers Xbox / PC Game Pass games containing `MicrosoftGame.config` under `XboxGames` roots.
#[must_use]
pub fn discover_xbox_games(xbox_roots: &[PathBuf]) -> Vec<StorefrontGame> {
    let mut games = Vec::new();
    for root in xbox_roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let game_dir = entry.path();
            if !game_dir.is_dir() {
                continue;
            }
            let content_dir = if game_dir.join("Content").is_dir() {
                game_dir.join("Content")
            } else {
                game_dir.clone()
            };
            let cfg_path = content_dir.join("MicrosoftGame.config");
            let Ok(xml) = std::fs::read_to_string(&cfg_path) else {
                continue;
            };
            let name = extract_xml_attr(&xml, "ShellVisuals", "DefaultDisplayName")
                .or_else(|| extract_xml_tag(&xml, "TitleId"))
                .or_else(|| {
                    game_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "Xbox Game".to_string());
            // Skip unexpanded ms-resource strings by falling back to folder name.
            let display_name = if name.starts_with("ms-resource:") {
                game_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Xbox Game")
                    .to_string()
            } else {
                name
            };
            let exe_rel = extract_xml_attr(&xml, "Executable", "Name").unwrap_or_default();
            let exe_path = if !exe_rel.is_empty() {
                content_dir.join(&exe_rel)
            } else {
                content_dir.clone()
            };
            let pkg_family = extract_xml_tag(&xml, "PackageFamilyName")
                .or_else(|| extract_xml_attr(&xml, "Package", "FamilyName"));
            let app_id_attr = extract_xml_attr(&xml, "Executable", "Id")
                .or_else(|| extract_xml_attr(&xml, "Application", "Id"));
            let launch_spec = match (pkg_family, app_id_attr) {
                (Some(pfn), Some(app_id)) if !pfn.is_empty() && !app_id.is_empty() => {
                    GameLaunchSpec::ShellAppId {
                        aumid: format!("{pfn}!{app_id}"),
                    }
                }
                _ => GameLaunchSpec::DirectExe {
                    exe_path: exe_path.clone(),
                    start_dir: content_dir.clone(),
                    args: String::new(),
                },
            };
            games.push(StorefrontGame {
                game_id: slugify("xbox", &display_name, &cfg_path.to_string_lossy()),
                name: display_name,
                source: GameSource::XboxGamePass,
                launch_spec,
                local_art: find_local_artwork_public(&content_dir),
                exe_path,
                install_dir: content_dir,
                pe: synthetic_pe(CompatibilityClass::AntiCheatOrUwpWarning),
            });
        }
    }
    games
}

/// Discovers Riot Games installs from `RiotClientInstalls.json`.
#[must_use]
pub fn discover_riot_games(installs_json: &Path) -> Vec<StorefrontGame> {
    let mut games = Vec::new();
    let Ok(raw) = std::fs::read_to_string(installs_json) else {
        return games;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return games;
    };
    let Some(map) = val["associated_client"].as_object() else {
        return games;
    };
    for (dir_str, _client_exe) in map {
        let lower_dir = dir_str.to_ascii_lowercase();
        if lower_dir.contains("riot client") {
            continue;
        }
        let dir = PathBuf::from(dir_str);
        if !dir.is_dir() {
            continue;
        }
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Riot Game")
            .to_string();
        let exe_path = find_best_exe_shallow(&dir).unwrap_or_else(|| dir.clone());
        games.push(StorefrontGame {
            game_id: slugify("riot", &name, dir_str),
            name,
            source: GameSource::Riot,
            launch_spec: GameLaunchSpec::DirectExe {
                exe_path: exe_path.clone(),
                start_dir: dir.clone(),
                args: String::new(),
            },
            local_art: find_local_artwork_public(&dir),
            exe_path,
            install_dir: dir,
            pe: synthetic_pe(CompatibilityClass::AntiCheatOrUwpWarning),
        });
    }
    games
}

#[cfg(target_os = "windows")]
fn discover_registry_storefronts() -> Vec<StorefrontGame> {
    let mut games = Vec::new();

    // GOG Galaxy
    let gog_root = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    if let Ok(subkeys) = enum_hklm_subkeys(gog_root) {
        for sub in subkeys {
            let key = format!(r"{gog_root}\{sub}");
            let Some(name) = read_hklm_string(&key, "gameName")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
            else {
                continue;
            };
            let Some(exe_str) = read_hklm_string(&key, "exe")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
            else {
                continue;
            };
            let exe_path = PathBuf::from(exe_str);
            if !exe_path.is_file() {
                continue;
            }
            let start_dir = read_hklm_string(&key, "workingDir")
                .ok()
                .flatten()
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| exe_path.parent().unwrap_or(Path::new(".")).to_path_buf());
            let args = read_hklm_string(&key, "launchParam")
                .ok()
                .flatten()
                .unwrap_or_default();
            let pe = inspect_pe_executable(&exe_path)
                .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady));
            games.push(StorefrontGame {
                game_id: slugify("gog", &name, &sub),
                name,
                source: GameSource::Gog,
                launch_spec: GameLaunchSpec::DirectExe {
                    exe_path: exe_path.clone(),
                    start_dir: start_dir.clone(),
                    args,
                },
                local_art: find_local_artwork_public(&start_dir),
                exe_path,
                install_dir: start_dir,
                pe,
            });
        }
    }

    // Ubisoft Connect
    let ubi_root = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
    if let Ok(subkeys) = enum_hklm_subkeys(ubi_root) {
        for sub in subkeys {
            let key = format!(r"{ubi_root}\{sub}");
            let Some(dir_str) = read_hklm_string(&key, "InstallDir")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
            else {
                continue;
            };
            let install_dir = PathBuf::from(dir_str.trim_end_matches('/'));
            if !install_dir.is_dir() {
                continue;
            }
            let name = install_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Ubisoft Game")
                .to_string();
            let exe_path =
                find_best_exe_shallow(&install_dir).unwrap_or_else(|| install_dir.clone());
            let pe = if exe_path.is_file() {
                inspect_pe_executable(&exe_path)
                    .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady))
            } else {
                synthetic_pe(CompatibilityClass::ZeroDriverXInputReady)
            };
            games.push(StorefrontGame {
                game_id: slugify("ubi", &name, &sub),
                name,
                source: GameSource::Ubisoft,
                launch_spec: GameLaunchSpec::LauncherUri {
                    uri: format!("uplay://launch/{sub}/0"),
                    hint_process_names: exe_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| vec![s.to_string()])
                        .unwrap_or_default(),
                },
                local_art: find_local_artwork_public(&install_dir),
                exe_path,
                install_dir,
                pe,
            });
        }
    }

    // EA App / Origin (both 64-bit EA Desktop and legacy WOW6432Node roots)
    for ea_root in [
        r"SOFTWARE\Electronic Arts\EA Desktop",
        r"SOFTWARE\Electronic Arts\EA Games",
        r"SOFTWARE\WOW6432Node\Electronic Arts\EA Games",
        r"SOFTWARE\WOW6432Node\Origin Games",
    ] {
        if let Ok(subkeys) = enum_hklm_subkeys(ea_root) {
            for sub in subkeys {
                let key = format!(r"{ea_root}\{sub}");
                let dir_str = read_hklm_string(&key, "Install Dir")
                    .ok()
                    .flatten()
                    .or_else(|| read_hklm_string(&key, "InstallDir").ok().flatten());
                let Some(dir_str) = dir_str.filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                let install_dir = PathBuf::from(dir_str);
                if !install_dir.is_dir() {
                    continue;
                }
                let name = read_hklm_string(&key, "DisplayName")
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| sub.clone());
                let exe_path =
                    find_best_exe_shallow(&install_dir).unwrap_or_else(|| install_dir.clone());
                let pe = if exe_path.is_file() {
                    inspect_pe_executable(&exe_path)
                        .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady))
                } else {
                    synthetic_pe(CompatibilityClass::ZeroDriverXInputReady)
                };
                games.push(StorefrontGame {
                    game_id: slugify("ea", &name, &sub),
                    name,
                    source: GameSource::EaApp,
                    launch_spec: GameLaunchSpec::DirectExe {
                        exe_path: exe_path.clone(),
                        start_dir: exe_path.parent().unwrap_or(&install_dir).to_path_buf(),
                        args: String::new(),
                    },
                    local_art: find_local_artwork_public(&install_dir),
                    exe_path,
                    install_dir,
                    pe,
                });
            }
        }
    }

    // Battle.net via Uninstall entries published by Blizzard Entertainment (64-bit, WOW6432Node, and HKCU).
    let uninstall_roots: &[(bool, &str)] = &[
        (
            false,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            false,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (true, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for &(is_hkcu, uninstall_root) in uninstall_roots {
        let subkeys = if is_hkcu {
            enum_hkcu_subkeys(uninstall_root)
        } else {
            enum_hklm_subkeys(uninstall_root)
        };
        let Ok(subkeys) = subkeys else {
            continue;
        };
        let read_str = |key: &str, val: &str| {
            if is_hkcu {
                read_hkcu_string(key, val)
            } else {
                read_hklm_string(key, val)
            }
        };
        for sub in subkeys {
            let key = format!(r"{uninstall_root}\{sub}");
            let pub_name = read_str(&key, "Publisher")
                .ok()
                .flatten()
                .unwrap_or_default();
            if !pub_name.to_ascii_lowercase().contains("blizzard") {
                continue;
            }
            let Some(name) = read_str(&key, "DisplayName").ok().flatten().filter(|s| {
                let l = s.to_ascii_lowercase();
                !l.trim().is_empty() && l != "battle.net"
            }) else {
                continue;
            };
            let Some(loc) = read_str(&key, "InstallLocation")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
            else {
                continue;
            };
            let install_dir = PathBuf::from(loc);
            if !install_dir.is_dir() {
                continue;
            }
            let exe_path =
                find_best_exe_shallow(&install_dir).unwrap_or_else(|| install_dir.clone());
            let pe = if exe_path.is_file() {
                inspect_pe_executable(&exe_path)
                    .unwrap_or_else(|_| synthetic_pe(CompatibilityClass::ZeroDriverXInputReady))
            } else {
                synthetic_pe(CompatibilityClass::ZeroDriverXInputReady)
            };
            games.push(StorefrontGame {
                game_id: slugify("bnet", &name, &sub),
                name,
                source: GameSource::BattleNet,
                launch_spec: GameLaunchSpec::DirectExe {
                    exe_path: exe_path.clone(),
                    start_dir: exe_path.parent().unwrap_or(&install_dir).to_path_buf(),
                    args: String::new(),
                },
                local_art: find_local_artwork_public(&install_dir),
                exe_path,
                install_dir,
                pe,
            });
        }
    }

    games
}

#[cfg(not(target_os = "windows"))]
fn discover_registry_storefronts() -> Vec<StorefrontGame> {
    Vec::new()
}

/// Runs all read-only storefront discoveries (Steam Native, Epic, GOG, Xbox, Ubisoft, EA, Battle.net, Riot).
/// Individual provider errors are isolated so one broken launcher never crashes discovery.
#[must_use]
pub fn discover_all_storefronts(steam_root: Option<&Path>) -> StorefrontDiscoveryResult {
    let mut combined = StorefrontDiscoveryResult::default();

    if let Some(root) = steam_root {
        let steam = discover_steam_native_games(root);
        combined.steam_library_dirs.extend(steam.steam_library_dirs);
        combined.games.extend(steam.games);
    }

    let program_data = std::env::var_os("PROGRAMDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));

    combined.games.extend(discover_epic_games(
        &program_data
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests"),
    ));

    let xbox_roots: Vec<PathBuf> = ('A'..='Z')
        .map(|d| PathBuf::from(format!(r"{d}:\XboxGames")))
        .filter(|p| p.is_dir())
        .collect();
    combined.games.extend(discover_xbox_games(&xbox_roots));

    combined.games.extend(discover_riot_games(
        &program_data
            .join("Riot Games")
            .join("RiotClientInstalls.json"),
    ));

    combined.games.extend(discover_registry_storefronts());
    combined.games = deduplicate_storefront_games(combined.games);
    combined
}

/// Deduplicates discovered games by normalized exe/install path, keeping the highest-priority `GameSource`.
#[must_use]
pub fn deduplicate_storefront_games(mut games: Vec<StorefrontGame>) -> Vec<StorefrontGame> {
    games.sort_by(|a, b| {
        b.source
            .dedup_priority()
            .cmp(&a.source.dedup_priority())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let mut seen_paths = BTreeSet::new();
    let mut seen_names: std::collections::BTreeMap<String, (GameSource, PathBuf)> =
        std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for g in games {
        let exe_is_file = g.exe_path.is_file();
        let exe_key = if exe_is_file {
            g.exe_path.to_string_lossy().to_ascii_lowercase()
        } else {
            String::new()
        };
        let name_key = g
            .name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        if !exe_key.is_empty() && seen_paths.contains(&exe_key) {
            continue;
        }
        // Only collapse by normalized title when at least one entry lacks a concrete exe,
        // is a lower-priority folder/shortcut scan, or shares the same install directory.
        // This prevents distinct storefronts' editions/titles from colliding.
        if !name_key.is_empty()
            && let Some((prev_source, prev_dir)) = seen_names.get(&name_key)
        {
            let same_dir = !g.install_dir.as_os_str().is_empty()
                && g.install_dir
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&prev_dir.to_string_lossy());
            let low_priority_match = matches!(
                g.source,
                GameSource::StandaloneFolder | GameSource::ShortcutLnk
            ) || matches!(
                prev_source,
                GameSource::StandaloneFolder | GameSource::ShortcutLnk
            );
            if exe_key.is_empty() || same_dir || low_priority_match {
                continue;
            }
        }
        if !exe_key.is_empty() {
            seen_paths.insert(exe_key);
        }
        if !name_key.is_empty() {
            seen_names
                .entry(name_key)
                .or_insert_with(|| (g.source, g.install_dir.clone()));
        }
        out.push(g);
    }
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

/// Returns `true` if `path` resides inside any native Steam library folder.
#[must_use]
pub fn is_inside_steam_library(path: &Path, steam_library_dirs: &[PathBuf]) -> bool {
    let norm = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('/', "\\");
    if norm.contains(r"\steamapps\common\")
        || norm.ends_with(r"\steamapps\common")
        || norm.ends_with(r"\steamapps")
    {
        return true;
    }
    steam_library_dirs.iter().any(|lib| {
        let lib_norm = lib
            .to_string_lossy()
            .to_ascii_lowercase()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_string();
        !lib_norm.is_empty() && (norm == lib_norm || norm.starts_with(&format!("{lib_norm}\\")))
    })
}

fn find_best_exe_shallow(dir: &Path) -> Option<PathBuf> {
    let mut cands = Vec::new();
    collect_exes(dir, 0, 2, &mut cands);
    cands.sort_by_key(|p| {
        let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        std::cmp::Reverse(sz)
    });
    cands.into_iter().next()
}

fn collect_exes(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let dir_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if is_auxiliary_subdir(dir_name) {
                continue;
            }
            collect_exes(&p, depth + 1, max_depth, out);
        } else if p.is_file()
            && let Some(fname) = p.file_name().and_then(|n| n.to_str())
            && !is_auxiliary_executable(fname)
        {
            out.push(p);
        }
    }
}

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut search_from = 0usize;
    while let Some(rel) = xml[search_from..].find(&open) {
        let tag_start = search_from + rel;
        let after_tag = tag_start + open.len();
        let next_ch = xml[after_tag..].chars().next()?;
        if !matches!(next_ch, ' ' | '\t' | '\r' | '\n' | '>' | '/') {
            search_from = after_tag;
            continue;
        }
        let slice = &xml[after_tag..];
        let tag_end = slice.find('>')?;
        let header = &slice[..tag_end];
        let mut attr_search = 0usize;
        while let Some(a_rel) = header[attr_search..].find(attr) {
            let a_start = attr_search + a_rel;
            let preceded_ok = a_start == 0
                || header[..a_start]
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace);
            let after_attr = &header[a_start + attr.len()..];
            if preceded_ok && let Some(after_eq) = after_attr.trim_start().strip_prefix('=') {
                let after_ws = after_eq.trim_start();
                let (quote, rest) = if let Some(r) = after_ws.strip_prefix('"') {
                    ('"', r)
                } else if let Some(r) = after_ws.strip_prefix('\'') {
                    ('\'', r)
                } else {
                    attr_search = a_start + attr.len();
                    continue;
                };
                if let Some(end) = rest.find(quote) {
                    return Some(rest[..end].to_string());
                }
                return None;
            }
            attr_search = a_start + attr.len();
        }
        search_from = after_tag + tag_end;
    }
    None
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steam_native_library_and_excludes_redist() {
        let root = std::env::temp_dir().join(format!("warp_steam_nat_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let steamapps = root.join("steamapps");
        let game_dir = steamapps.join("common").join("Hades II");
        let redist_dir = steamapps.join("common").join("Steamworks Shared");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::create_dir_all(&redist_dir).unwrap();

        std::fs::write(
            steamapps.join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} }}",
                root.to_string_lossy().replace('\\', "\\\\")
            ),
        )
        .unwrap();
        std::fs::write(
            steamapps.join("appmanifest_1145350.acf"),
            "\"AppState\" { \"appid\" \"1145350\" \"name\" \"Hades II\" \"installdir\" \"Hades II\" }",
        )
        .unwrap();
        std::fs::write(
            steamapps.join("appmanifest_228980.acf"),
            "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" \"installdir\" \"Steamworks Shared\" }",
        )
        .unwrap();

        let res = discover_steam_native_games(&root);
        assert_eq!(res.games.len(), 1);
        assert_eq!(res.games[0].name, "Hades II");
        assert_eq!(res.games[0].source, GameSource::SteamNative);
        assert!(matches!(
            res.games[0].launch_spec,
            GameLaunchSpec::SteamAppId { app_id: 1_145_350 }
        ));
        assert!(is_inside_steam_library(&game_dir, &res.steam_library_dirs));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_epic_item_and_deduplicates_priority() {
        let root = std::env::temp_dir().join(format!("warp_epic_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let manifests = root.join("Manifests");
        let game_dir = root.join("Control");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("Control.exe"), b"MZ").unwrap();

        let item = serde_json::json!({
            "DisplayName": "Control",
            "InstallLocation": game_dir.to_string_lossy(),
            "LaunchExecutable": "Control.exe",
            "CatalogNamespace": "calluna",
            "CatalogItemId": "abc123",
            "AppName": "Calluna"
        });
        std::fs::write(manifests.join("control.item"), item.to_string()).unwrap();

        let epic = discover_epic_games(&manifests);
        assert_eq!(epic.len(), 1);
        assert_eq!(epic[0].source, GameSource::Epic);
        assert!(matches!(
            epic[0].launch_spec,
            GameLaunchSpec::LauncherUri { .. }
        ));

        let mut dup = epic[0].clone();
        dup.source = GameSource::StandaloneFolder;
        let deduped = deduplicate_storefront_games(vec![dup, epic[0].clone()]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].source, GameSource::Epic);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_xbox_microsoft_game_config() {
        let root = std::env::temp_dir().join(format!("warp_xbox_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let content = root.join("Forza").join("Content");
        std::fs::create_dir_all(&content).unwrap();
        std::fs::write(
            content.join("MicrosoftGame.config"),
            "<Game><ShellVisuals DefaultDisplayName=\"Forza Horizon 5\" /><Executable Name=\"ForzaHorizon5.exe\" /></Game>",
        )
        .unwrap();

        let found = discover_xbox_games(std::slice::from_ref(&root));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Forza Horizon 5");
        assert_eq!(found[0].source, GameSource::XboxGamePass);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dedup_preserves_distinct_storefront_exes_and_unicode_titles() {
        let root = std::env::temp_dir().join(format!("warp_dedup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir_a = root.join("GameA");
        let dir_b = root.join("GameB");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        let exe_a = dir_a.join("a.exe");
        let exe_b = dir_b.join("b.exe");
        std::fs::write(&exe_a, b"MZ").unwrap();
        std::fs::write(&exe_b, b"MZ").unwrap();

        let make = |id: &str, name: &str, src: GameSource, exe: &Path, dir: &Path| StorefrontGame {
            game_id: id.into(),
            name: name.into(),
            source: src,
            launch_spec: GameLaunchSpec::DirectExe {
                exe_path: exe.to_path_buf(),
                start_dir: dir.to_path_buf(),
                args: String::new(),
            },
            local_art: LocalArtworkCandidates::default(),
            exe_path: exe.to_path_buf(),
            install_dir: dir.to_path_buf(),
            pe: synthetic_pe(CompatibilityClass::ZeroDriverXInputReady),
        };

        // Two distinct storefront entries with same normalized name but different exes/dirs are preserved.
        let kept = deduplicate_storefront_games(vec![
            make("g1", "Đấu Trường", GameSource::Epic, &exe_a, &dir_a),
            make("g2", "Đấu Trường", GameSource::Gog, &exe_b, &dir_b),
        ]);
        assert_eq!(kept.len(), 2);

        // Standalone duplicate of a storefront entry still collapses cleanly.
        let collapsed = deduplicate_storefront_games(vec![
            make("g1", "Đấu Trường", GameSource::Epic, &exe_a, &dir_a),
            make(
                "g3",
                "Đấu Trường",
                GameSource::StandaloneFolder,
                &exe_b,
                &dir_b,
            ),
        ]);
        assert_eq!(collapsed.len(), 1);
        assert_eq!(collapsed[0].source, GameSource::Epic);
        let _ = std::fs::remove_dir_all(&root);
    }
}
