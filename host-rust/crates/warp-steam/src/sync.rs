//! Safe Background Auto-Sync, Dry-Run Diff Preview, and Ownership Manifest (`state.json`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use warp_win::atomic_write_bytes;
use warp_win::pe::CompatibilityClass;
use warp_win::process::{
    inspect_steam_runtime, launch_steam_silent, shutdown_steam_gracefully, try_acquire_sync_mutex,
};

use crate::SteamError;
use crate::artwork::GeneratedArtSet;
use crate::backup::{create_backup_snapshot, restore_backup_snapshot};
use crate::vdf::{
    SteamShortcut, compute_long_appid, compute_shortcut_appid, parse_shortcuts_vdf, parse_text_vdf,
    quote_vdf_path, read_localconfig_controller_setting, serialize_shortcuts_vdf,
    update_localconfig_controller_settings,
};

/// Ownership manifest entry persisted in `./data/state.json` (`docs/PLAN.md §6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedGameRecord {
    pub game_id: String,
    pub name: String,
    pub exe_path: PathBuf,
    pub start_dir: PathBuf,
    pub launch_options: String,
    pub appid_u32: u32,
    pub long_app_id: u64,
    pub compatibility: CompatibilityClass,
    pub disable_steam_input: bool,
    pub hidden: bool,
    pub custom_cover: Option<PathBuf>,
    pub art_sha256: Option<String>,
}

/// Root `./data/state.json` document tracking WarpStation-managed shortcuts & overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateManifest {
    pub managed_games: Vec<ManagedGameRecord>,
}

impl StateManifest {
    pub fn load(path: &Path) -> Result<Self, SteamError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = std::fs::read(path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save(&self, path: &Path) -> Result<(), SteamError> {
        let json = serde_json::to_vec_pretty(self)?;
        atomic_write_bytes(path, &json)?;
        Ok(())
    }
}

/// Desired state for a game prior to computing the Steam diff.
#[derive(Debug, Clone)]
pub struct DesiredSyncGame {
    pub game_id: String,
    pub name: String,
    pub exe_path: PathBuf,
    pub start_dir: PathBuf,
    pub launch_options: String,
    pub compatibility: CompatibilityClass,
    pub disable_steam_input: bool,
    pub hidden: bool,
    pub custom_cover: Option<PathBuf>,
    pub art_set: Option<GeneratedArtSet>,
}

/// Diff classification shown in the GUI Dry-Run Preview (`[+]`, `[~]`, `[=]`, `[!]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffAction {
    Add,
    Update,
    Unchanged,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncDiffEntry {
    pub action: DiffAction,
    pub app_name: String,
    pub appid_u32: u32,
    pub details: String,
}

#[derive(Debug, Clone)]
pub struct SyncDiffPreview {
    pub entries: Vec<SyncDiffEntry>,
    pub resulting_shortcuts: Vec<SteamShortcut>,
    pub controller_updates: Vec<(u32, String)>,
    pub grid_copies: Vec<(String, PathBuf)>,
    pub next_state: StateManifest,
    pub shortcuts_changed: bool,
    pub localconfig_changed: bool,
    pub grid_changed: bool,
}

impl SyncDiffPreview {
    #[must_use]
    pub fn has_changes(&self) -> bool {
        self.shortcuts_changed || self.localconfig_changed || self.grid_changed
    }
}

/// Result of executing [`execute_safe_sync`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    NoChanges,
    DeferredGameRunning(Vec<String>),
    DeferredMutexBusy,
    Applied {
        added: usize,
        updated: usize,
        backup_dir: Option<PathBuf>,
    },
}

/// Computes the exact Dry-Run Diff against `shortcuts.vdf`, `localconfig.vdf`, and `grid/`,
/// preserving 100% of non-WarpStation user shortcuts (`docs/PLAN.md §6`).
#[must_use]
pub fn compute_sync_diff(
    desired_games: &[DesiredSyncGame],
    prev_state: &StateManifest,
    existing_shortcuts: &[SteamShortcut],
    localconfig_text: Option<&str>,
    steam_grid_dir: &Path,
) -> SyncDiffPreview {
    let mut prev_by_exe: BTreeMap<String, &ManagedGameRecord> = BTreeMap::new();
    let mut owned_appids = BTreeMap::new();
    for rec in &prev_state.managed_games {
        let key = rec.exe_path.to_string_lossy().to_ascii_lowercase();
        prev_by_exe.insert(key, rec);
        owned_appids.insert(rec.appid_u32, rec);
    }

    let mut existing_by_appid: BTreeMap<u32, &SteamShortcut> = BTreeMap::new();
    for sc in existing_shortcuts {
        existing_by_appid.insert(sc.appid, sc);
    }

    // Compute target appid for every non-hidden game first so any user shortcut matched by
    // `quoted_exe` is upgraded in place instead of duplicated.
    let mut resolved_appids: Vec<u32> = Vec::with_capacity(desired_games.len());
    let mut claimed_appids: BTreeSet<u32> = BTreeSet::new();
    for game in desired_games {
        let exe_key = game.exe_path.to_string_lossy().to_ascii_lowercase();
        let quoted_exe = quote_vdf_path(&game.exe_path);
        let appid_u32 = prev_by_exe
            .get(&exe_key)
            .map(|r| r.appid_u32)
            .or_else(|| {
                existing_shortcuts
                    .iter()
                    .find(|sc| sc.exe.eq_ignore_ascii_case(&quoted_exe))
                    .map(|sc| sc.appid)
            })
            .unwrap_or_else(|| compute_shortcut_appid(&quoted_exe, &game.name));
        if !game.hidden {
            claimed_appids.insert(appid_u32);
        }
        resolved_appids.push(appid_u32);
    }

    // Preserve all shortcuts not owned or claimed by WarpStation (100% untouched).
    let mut resulting_shortcuts: Vec<SteamShortcut> = existing_shortcuts
        .iter()
        .filter(|sc| !owned_appids.contains_key(&sc.appid) && !claimed_appids.contains(&sc.appid))
        .cloned()
        .collect();

    let mut entries = Vec::new();
    for user_sc in &resulting_shortcuts {
        entries.push(SyncDiffEntry {
            action: DiffAction::Unchanged,
            app_name: user_sc.app_name.clone(),
            appid_u32: user_sc.appid,
            details: "User shortcut preserved".to_string(),
        });
    }

    let mut controller_updates = Vec::new();
    let mut grid_copies = Vec::new();
    let mut next_records = Vec::new();
    let mut shortcuts_changed = false;
    let mut localconfig_changed = false;
    let mut grid_changed = false;

    for (game, &appid_u32) in desired_games.iter().zip(&resolved_appids) {
        let long_app_id = compute_long_appid(appid_u32);
        if game.hidden {
            next_records.push(ManagedGameRecord {
                game_id: game.game_id.clone(),
                name: game.name.clone(),
                exe_path: game.exe_path.clone(),
                start_dir: game.start_dir.clone(),
                launch_options: game.launch_options.clone(),
                appid_u32,
                long_app_id,
                compatibility: game.compatibility,
                disable_steam_input: game.disable_steam_input,
                hidden: true,
                custom_cover: game.custom_cover.clone(),
                art_sha256: game.art_set.as_ref().map(|a| a.art_sha256.clone()),
            });
            continue;
        }
        let quoted_exe = quote_vdf_path(&game.exe_path);
        let quoted_dir = quote_vdf_path(&game.start_dir);

        let icon_str = game
            .art_set
            .as_ref()
            .map(|a| a.icon_path.to_string_lossy().into_owned())
            .unwrap_or_default();

        let target_sc = SteamShortcut::new_managed(
            appid_u32,
            &game.name,
            quoted_exe,
            quoted_dir,
            icon_str,
            &game.launch_options,
        );

        let mut sc_differs = false;
        let action = match existing_by_appid.get(&appid_u32) {
            None => {
                sc_differs = true;
                shortcuts_changed = true;
                DiffAction::Add
            }
            Some(old_sc) => {
                if **old_sc != target_sc {
                    sc_differs = true;
                    shortcuts_changed = true;
                    DiffAction::Update
                } else {
                    DiffAction::Unchanged
                }
            }
        };

        let desired_ctrl_val = if game.disable_steam_input { "0" } else { "1" };
        let app_key = appid_u32.to_string();
        if let Some(txt) = localconfig_text {
            let current_ctrl_val = read_localconfig_controller_setting(txt, &app_key);
            if current_ctrl_val.as_deref() != Some(desired_ctrl_val) {
                localconfig_changed = true;
                controller_updates.push((appid_u32, desired_ctrl_val.to_string()));
            }
        }

        if let Some(art) = &game.art_set {
            for (grid_name, src_path) in art.grid_files(appid_u32) {
                let dst = steam_grid_dir.join(&grid_name);
                if files_differ(src_path, &dst) {
                    grid_changed = true;
                    grid_copies.push((grid_name, src_path.to_path_buf()));
                }
            }
        }

        let detail = if game.compatibility == CompatibilityClass::AntiCheatOrUwpWarning {
            "Anti-Cheat/UWP detected: consider Steam Link / optional ViGEmBus"
        } else if sc_differs {
            "shortcuts.vdf + grid + controller config"
        } else {
            "Up to date"
        };

        let final_action = if game.compatibility == CompatibilityClass::AntiCheatOrUwpWarning
            && action == DiffAction::Unchanged
        {
            DiffAction::Warning
        } else {
            action
        };

        entries.push(SyncDiffEntry {
            action: final_action,
            app_name: game.name.clone(),
            appid_u32,
            details: detail.to_string(),
        });

        resulting_shortcuts.push(target_sc);
        next_records.push(ManagedGameRecord {
            game_id: game.game_id.clone(),
            name: game.name.clone(),
            exe_path: game.exe_path.clone(),
            start_dir: game.start_dir.clone(),
            launch_options: game.launch_options.clone(),
            appid_u32,
            long_app_id,
            compatibility: game.compatibility,
            disable_steam_input: game.disable_steam_input,
            hidden: game.hidden,
            custom_cover: game.custom_cover.clone(),
            art_sha256: game.art_set.as_ref().map(|a| a.art_sha256.clone()),
        });
    }

    // Check if previously managed games were removed.
    for old_rec in &prev_state.managed_games {
        let still_present = next_records
            .iter()
            .any(|r| r.appid_u32 == old_rec.appid_u32);
        if !still_present && existing_by_appid.contains_key(&old_rec.appid_u32) {
            shortcuts_changed = true;
            entries.push(SyncDiffEntry {
                action: DiffAction::Warning,
                app_name: old_rec.name.clone(),
                appid_u32: old_rec.appid_u32,
                details: "Removed from WarpStation managed list".to_string(),
            });
        }
    }

    SyncDiffPreview {
        entries,
        resulting_shortcuts,
        controller_updates,
        grid_copies,
        next_state: StateManifest {
            managed_games: next_records,
        },
        shortcuts_changed,
        localconfig_changed,
        grid_changed,
    }
}

fn files_differ(src: &Path, dst: &Path) -> bool {
    if !dst.is_file() {
        return true;
    }
    let Ok(s_meta) = std::fs::metadata(src) else {
        return true;
    };
    let Ok(d_meta) = std::fs::metadata(dst) else {
        return true;
    };
    if s_meta.len() != d_meta.len() {
        return true;
    }
    let (Ok(mut sf), Ok(mut df)) = (std::fs::File::open(src), std::fs::File::open(dst)) else {
        return true;
    };
    let mut s_buf = [0u8; 64 * 1024];
    let mut d_buf = [0u8; 64 * 1024];
    loop {
        let Ok(sn) = sf.read(&mut s_buf) else {
            return true;
        };
        let Ok(dn) = df.read(&mut d_buf) else {
            return true;
        };
        if sn != dn || s_buf[..sn] != d_buf[..dn] {
            return true;
        }
        if sn == 0 {
            return false;
        }
    }
}

/// Steam userdata paths for a given `SteamID3`.
#[derive(Debug, Clone)]
pub struct SteamUserPaths {
    pub steam_root: PathBuf,
    pub shortcuts_vdf: PathBuf,
    pub localconfig_vdf: PathBuf,
    pub grid_dir: PathBuf,
}

impl SteamUserPaths {
    #[must_use]
    pub fn from_steam_root(steam_root: &Path, steam_id3: u32) -> Self {
        let cfg = steam_root
            .join("userdata")
            .join(steam_id3.to_string())
            .join("config");
        Self {
            steam_root: steam_root.to_path_buf(),
            shortcuts_vdf: cfg.join("shortcuts.vdf"),
            localconfig_vdf: cfg.join("localconfig.vdf"),
            grid_dir: cfg.join("grid"),
        }
    }
}

/// Executes the full safe Steam sync (`docs/PLAN.md §4.1 & §8.4`):
/// - No-op if `diff.has_changes()` is `false` (never touches Steam!).
/// - Acquires `Local\WarpStationSyncMutex`.
/// - Defers if any Steam or managed game is currently running.
/// - Gracefully shuts down Steam (`steam.exe -shutdown`), creates timestamped backup,
///   atomic-writes `shortcuts.vdf` + `localconfig.vdf` (with round-trip verification),
///   copies `grid/` art, saves `state.json`, and relaunches `steam.exe -silent` if Steam was running.
pub fn execute_safe_sync(
    steam_paths: &SteamUserPaths,
    state_path: &Path,
    backups_root: &Path,
    desired_games: &[DesiredSyncGame],
    manage_live_steam_process: bool,
) -> Result<SyncOutcome, SteamError> {
    let prev_state = StateManifest::load(state_path)?;
    let existing_shortcuts = if steam_paths.shortcuts_vdf.is_file() {
        parse_shortcuts_vdf(&std::fs::read(&steam_paths.shortcuts_vdf)?)?
    } else {
        Vec::new()
    };
    let localconfig_text = if steam_paths.localconfig_vdf.is_file() {
        Some(std::fs::read_to_string(&steam_paths.localconfig_vdf)?)
    } else {
        None
    };

    let diff = compute_sync_diff(
        desired_games,
        &prev_state,
        &existing_shortcuts,
        localconfig_text.as_deref(),
        &steam_paths.grid_dir,
    );

    if !diff.has_changes() {
        return Ok(SyncOutcome::NoChanges);
    }

    let Some(_mutex) = try_acquire_sync_mutex()? else {
        return Ok(SyncOutcome::DeferredMutexBusy);
    };

    let mut steam_was_running = false;
    if manage_live_steam_process {
        let managed_dirs: Vec<PathBuf> = desired_games
            .iter()
            .filter(|g| g.start_dir.components().count() > 2)
            .map(|g| g.start_dir.clone())
            .collect();
        let runtime = inspect_steam_runtime(&steam_paths.steam_root, &managed_dirs);
        if runtime.game_running {
            return Ok(SyncOutcome::DeferredGameRunning(runtime.reasons));
        }
        steam_was_running = runtime.steam_running;
        if steam_was_running {
            shutdown_steam_gracefully(&steam_paths.steam_root, Duration::from_secs(15))?;
        }
    }

    let backup_dir = create_backup_snapshot(
        backups_root,
        &[
            ("shortcuts.vdf", steam_paths.shortcuts_vdf.as_path()),
            ("localconfig.vdf", steam_paths.localconfig_vdf.as_path()),
            ("state.json", state_path),
        ],
    )
    .ok();

    let apply_res = (|| -> Result<(), SteamError> {
        if diff.shortcuts_changed {
            let vdf_bytes = serialize_shortcuts_vdf(&diff.resulting_shortcuts);
            // Round-trip verify before atomic replace.
            let _ = parse_shortcuts_vdf(&vdf_bytes)?;
            atomic_write_bytes(&steam_paths.shortcuts_vdf, &vdf_bytes)?;
        }

        if diff.localconfig_changed
            && let Some(orig_text) = localconfig_text
        {
            let pairs: Vec<(String, String)> = diff
                .controller_updates
                .iter()
                .map(|(id, val)| (id.to_string(), val.clone()))
                .collect();
            let pair_refs: Vec<(&str, &str)> = pairs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let new_lc = update_localconfig_controller_settings(&orig_text, &pair_refs)?;
            let _ = parse_text_vdf(&new_lc)?;
            atomic_write_bytes(&steam_paths.localconfig_vdf, new_lc.as_bytes())?;
        }

        if diff.grid_changed {
            std::fs::create_dir_all(&steam_paths.grid_dir)?;
            for (grid_name, src_path) in &diff.grid_copies {
                let bytes = std::fs::read(src_path)?;
                atomic_write_bytes(&steam_paths.grid_dir.join(grid_name), &bytes)?;
            }
        }

        diff.next_state.save(state_path)?;
        Ok(())
    })();

    if let Err(err) = apply_res {
        if let Some(ref bdir) = backup_dir {
            let _ = restore_backup_snapshot(bdir);
        }
        if manage_live_steam_process && steam_was_running {
            let _ = launch_steam_silent(&steam_paths.steam_root);
        }
        return Err(err);
    }

    if manage_live_steam_process && steam_was_running {
        let _ = launch_steam_silent(&steam_paths.steam_root);
    }

    let added = diff
        .entries
        .iter()
        .filter(|e| e.action == DiffAction::Add)
        .count();
    let updated = diff
        .entries
        .iter()
        .filter(|e| e.action == DiffAction::Update)
        .count();

    Ok(SyncOutcome::Applied {
        added,
        updated,
        backup_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::ensure_game_artwork;
    use crate::backup::list_backups;
    use crate::scanner::LocalArtworkCandidates;

    #[test]
    fn auto_sync_only_touches_steam_when_games_change_and_preserves_user_shortcuts() {
        let root = std::env::temp_dir().join(format!("warp_sync_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        let steam_root = root.join("steam");
        let steam_paths = SteamUserPaths::from_steam_root(&steam_root, 12345);
        std::fs::create_dir_all(steam_paths.shortcuts_vdf.parent().unwrap()).unwrap();

        // Pre-populate an existing user-owned shortcut + localconfig.vdf
        let user_sc = SteamShortcut::new_managed(
            0x8111_2222,
            "User Existing Non-Steam",
            r#""C:\MyStuff\Existing.exe""#,
            r#""C:\MyStuff""#,
            "",
            "",
        );
        std::fs::write(
            &steam_paths.shortcuts_vdf,
            serialize_shortcuts_vdf(std::slice::from_ref(&user_sc)),
        )
        .unwrap();
        let lc_sample = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";
        std::fs::write(&steam_paths.localconfig_vdf, lc_sample).unwrap();

        let data_dir = root.join("data");
        let state_path = data_dir.join("state.json");
        let backups_dir = data_dir.join("backups");
        let art_dir = data_dir.join("cache").join("art");

        let exe_path = root.join("games").join("Demo").join("Demo.exe");
        std::fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
        std::fs::write(&exe_path, b"dummy").unwrap();
        let quoted = quote_vdf_path(&exe_path);
        let appid = compute_shortcut_appid(&quoted, "Demo Game");
        let art_set = ensure_game_artwork(
            appid,
            "Demo Game",
            &exe_path,
            None,
            &LocalArtworkCandidates::default(),
            &art_dir,
        )
        .unwrap();

        let desired = vec![DesiredSyncGame {
            game_id: "demo".to_string(),
            name: "Demo Game".to_string(),
            exe_path: exe_path.clone(),
            start_dir: exe_path.parent().unwrap().to_path_buf(),
            launch_options: String::new(),
            compatibility: CompatibilityClass::ZeroDriverXInputReady,
            disable_steam_input: true,
            hidden: false,
            custom_cover: None,
            art_set: Some(art_set),
        }];

        // First sync: adds 1 game, creates 1 backup, preserves user_sc
        let first =
            execute_safe_sync(&steam_paths, &state_path, &backups_dir, &desired, false).unwrap();
        assert!(matches!(
            first,
            SyncOutcome::Applied {
                added: 1,
                updated: 0,
                backup_dir: Some(_)
            }
        ));
        assert_eq!(list_backups(&backups_dir).len(), 1);

        let shortcuts_after =
            parse_shortcuts_vdf(&std::fs::read(&steam_paths.shortcuts_vdf).unwrap()).unwrap();
        assert_eq!(shortcuts_after.len(), 2);
        assert!(shortcuts_after.iter().any(|s| s.appid == user_sc.appid));
        assert!(shortcuts_after.iter().any(|s| s.appid == appid));

        let lc_after = std::fs::read_to_string(&steam_paths.localconfig_vdf).unwrap();
        assert_eq!(
            read_localconfig_controller_setting(&lc_after, &appid.to_string()).as_deref(),
            Some("0")
        );

        // Second sync with identical state: MUST return NoChanges and NOT create another backup!
        let second =
            execute_safe_sync(&steam_paths, &state_path, &backups_dir, &desired, false).unwrap();
        assert_eq!(second, SyncOutcome::NoChanges);
        assert_eq!(list_backups(&backups_dir).len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }
}
