//! Portable `./data/` path layout (`config.toml`, `state.json`, `paired_clients.json`, `certs/`, `backups/`, `cache/art/`, `logs/`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use warp_win::{WinError, atomic_write_bytes};

/// Portable `./data/` directory tree located next to `warp-station.exe` (`docs/PLAN.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortablePaths {
    pub root_data_dir: PathBuf,
    pub config_toml: PathBuf,
    pub state_json: PathBuf,
    pub active_shims_json: PathBuf,
    pub active_focus_snapshot_json: PathBuf,
    pub paired_clients_json: PathBuf,
    pub certs_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub cache_art_dir: PathBuf,
    pub drivers_dir: PathBuf,
    pub updates_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl PortablePaths {
    /// Resolves `./data/` alongside the running executable (or a custom directory if supplied).
    #[must_use]
    pub fn resolve(custom_data_dir: Option<&Path>) -> Self {
        let data_dir = custom_data_dir.map_or_else(
            || {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .unwrap_or_else(|| PathBuf::from("."));
                exe_dir.join("data")
            },
            Path::to_path_buf,
        );

        Self {
            config_toml: data_dir.join("config.toml"),
            state_json: data_dir.join("state.json"),
            active_shims_json: data_dir.join("active_shims.json"),
            active_focus_snapshot_json: data_dir.join("active_focus_snapshot.json"),
            paired_clients_json: data_dir.join("paired_clients.json"),
            certs_dir: data_dir.join("certs"),
            backups_dir: data_dir.join("backups"),
            cache_art_dir: data_dir.join("cache").join("art"),
            drivers_dir: data_dir.join("drivers"),
            updates_dir: data_dir.join("updates"),
            logs_dir: data_dir.join("logs"),
            root_data_dir: data_dir,
        }
    }

    /// Creates the portable `./data/` directory structure on disk when launching the host app.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.root_data_dir,
            &self.certs_dir,
            &self.backups_dir,
            &self.cache_art_dir,
            &self.drivers_dir,
            &self.updates_dir,
            &self.logs_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Supported UI color themes for the PC GPUI console (synced with Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Supported UI languages for the native GPUI console interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    En,
    Vi,
}

/// Detects the default UI language from the OS locale (`Vi` for Vietnamese, otherwise `En`).
#[must_use]
pub fn detect_system_language() -> UiLanguage {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: `GetUserDefaultUILanguage` takes no pointers and returns the Win32 LANGID.
        let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        const LANG_VIETNAMESE: u16 = 0x2A;
        if (lang_id & 0x03FF) == LANG_VIETNAMESE {
            return UiLanguage::Vi;
        }
        UiLanguage::En
    }
    #[cfg(not(target_os = "windows"))]
    {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key)
                && val.to_ascii_lowercase().starts_with("vi")
            {
                return UiLanguage::Vi;
            }
        }
        UiLanguage::En
    }
}

/// User overrides per discovered game (`docs/PLAN.md`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameOverride {
    pub custom_name: Option<String>,
    pub launch_options: String,
    pub hidden: bool,
    pub disable_steam_input: bool,
    pub custom_cover: Option<PathBuf>,
    pub sgdb_game_id: Option<u64>,
    pub custom_art_locked: bool,
}

/// Launch mechanism for a user-added manual game entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualLaunchKind {
    #[default]
    DirectExe,
    ShortcutLnk,
    LauncherUri,
}

/// User-added non-Steam game entry (`.exe`, `.lnk`, or launcher URI such as `epic://` / `uplay://`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualGameEntry {
    pub game_id: String,
    pub name: String,
    pub target: String,
    pub launch_kind: ManualLaunchKind,
    pub start_dir: Option<PathBuf>,
    pub launch_options: String,
    pub sync_to_steam: bool,
    pub hidden: bool,
}

/// Persistent portable configuration saved to `./data/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    pub language: UiLanguage,
    pub theme_mode: ThemeMode,
    pub scan_folders: Vec<PathBuf>,
    pub auto_sync_on_startup: bool,
    pub minimize_to_tray_on_close: bool,
    pub selected_steam_id3: Option<u32>,
    pub control_port: u16,
    pub media_port: u16,
    pub default_bitrate_kbps: u32,
    pub steamgriddb_api_key: Option<String>,
    pub auto_fetch_artwork: bool,
    pub enable_power_plan_tweak: bool,
    pub opt_in_vigem: bool,
    pub focus_dpi_scale_percent: u32,
    pub manual_games: Vec<ManualGameEntry>,
    pub game_overrides: BTreeMap<String, GameOverride>,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            language: detect_system_language(),
            theme_mode: ThemeMode::Dark,
            scan_folders: Vec::new(),
            // Never silently shut down Steam on startup; Steam sync is opt-in or manual.
            auto_sync_on_startup: false,
            minimize_to_tray_on_close: true,
            selected_steam_id3: None,
            control_port: warp_proto::DEFAULT_CONTROL_PORT,
            media_port: warp_proto::DEFAULT_MEDIA_PORT,
            default_bitrate_kbps: 30_000,
            steamgriddb_api_key: None,
            auto_fetch_artwork: true,
            enable_power_plan_tweak: false,
            opt_in_vigem: false,
            focus_dpi_scale_percent: 150,
            manual_games: Vec::new(),
            game_overrides: BTreeMap::new(),
        }
    }
}

impl HostConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        match toml::from_str(&raw) {
            Ok(cfg) => cfg,
            Err(err) => {
                crate::logger::log_warn(&format!(
                    "Failed to parse config at {}: {err}; backing up corrupt file before using defaults",
                    path.display()
                ));
                let bak = path.with_extension("toml.bak");
                let _ = std::fs::copy(path, &bak);
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), WinError> {
        let serialized = toml::to_string_pretty(self).map_err(|e| WinError::Io {
            op: "toml::to_string_pretty",
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        atomic_write_bytes(path, serialized.as_bytes())
    }
}

/// Auto-discovers common non-Steam PC game directories on local drives.
/// Native Steam libraries are discovered separately via `libraryfolders.vdf` + `appmanifest_*.acf`
/// so Steam games are never duplicated as raw `.exe` shortcuts.
#[must_use]
pub fn detect_recommended_game_folders(_steam_path: Option<&Path>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut push_if_dir = |p: PathBuf| {
        if p.is_dir() && !found.contains(&p) {
            found.push(p);
        }
    };
    for drive in 'C'..='Z' {
        push_if_dir(PathBuf::from(format!(r"{drive}:\Games")));
        push_if_dir(PathBuf::from(format!(r"{drive}:\GOG Games")));
        push_if_dir(PathBuf::from(format!(r"{drive}:\Epic Games")));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_paths_and_host_config_roundtrip() {
        let root = std::env::temp_dir().join(format!("warp_cfg_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = PortablePaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();
        assert!(paths.backups_dir.is_dir());
        assert!(paths.cache_art_dir.is_dir());

        let mut cfg = HostConfig::default();
        assert!(!cfg.auto_sync_on_startup);
        cfg.scan_folders.push(PathBuf::from(r"D:\Games"));
        cfg.language = UiLanguage::En;
        cfg.selected_steam_id3 = Some(736_769_523);
        cfg.manual_games.push(ManualGameEntry {
            game_id: "manual_demo".into(),
            name: "Demo Game".into(),
            target: r"D:\Games\Demo\demo.exe".into(),
            launch_kind: ManualLaunchKind::DirectExe,
            start_dir: Some(PathBuf::from(r"D:\Games\Demo")),
            launch_options: "-windowed".into(),
            sync_to_steam: false,
            hidden: false,
        });
        cfg.save(&paths.config_toml).unwrap();

        let reloaded = HostConfig::load_or_default(&paths.config_toml);
        assert_eq!(reloaded, cfg);

        let steam_fake = root.join("SteamFake");
        let common_dir = steam_fake.join("steamapps").join("common");
        std::fs::create_dir_all(&common_dir).unwrap();
        let detected = detect_recommended_game_folders(Some(&steam_fake));
        // Native Steam libraries must NOT be added to non-Steam `.exe` scan folders.
        assert!(!detected.contains(&common_dir));

        let _ = std::fs::remove_dir_all(&root);
    }
}
