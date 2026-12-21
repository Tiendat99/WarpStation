//! Smart directory scanner, auxiliary `.exe` filtering, and background `notify` watcher.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use warp_win::pe::{PeInspection, inspect_pe_executable};

use crate::SteamError;

/// Local artwork files discovered alongside a game's installation folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalArtworkCandidates {
    pub poster_or_cover: Option<PathBuf>,
    pub banner_or_grid: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    pub icon: Option<PathBuf>,
}

impl LocalArtworkCandidates {
    fn merge_missing(&mut self, fallback: Self) {
        if self.poster_or_cover.is_none() {
            self.poster_or_cover = fallback.poster_or_cover;
        }
        if self.banner_or_grid.is_none() {
            self.banner_or_grid = fallback.banner_or_grid;
        }
        if self.hero.is_none() {
            self.hero = fallback.hero;
        }
        if self.logo.is_none() {
            self.logo = fallback.logo;
        }
        if self.icon.is_none() {
            self.icon = fallback.icon;
        }
    }
}

/// Discovered PC game executable and its inspected metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedGame {
    pub game_id: String,
    pub name: String,
    pub exe_path: PathBuf,
    pub start_dir: PathBuf,
    pub pe: PeInspection,
    pub local_art: LocalArtworkCandidates,
}

/// Shared auxiliary subdirectory names skipped by both directory and storefront scanners.
pub(crate) const AUXILIARY_SUBDIRS: &[&str] = &[
    "redist",
    "_commonredist",
    "directx",
    "easyanticheat",
    "battleye",
    "__installer",
    "support",
    "bonus",
    "soundtrack",
    "artbook",
    "crashreport",
];

/// Returns `true` when `dir_name` matches a known non-game auxiliary subdirectory.
pub(crate) fn is_auxiliary_subdir(dir_name: &str) -> bool {
    let lower = dir_name.to_ascii_lowercase();
    AUXILIARY_SUBDIRS.iter().any(|s| *s == lower)
}

/// Returns `true` for installer, crash-handler, redistributable, and updater `.exe` files (`docs/PLAN.md §4.1`).
#[must_use]
pub fn is_auxiliary_executable(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if !lower.ends_with(".exe") {
        return true;
    }
    let stem = lower.trim_end_matches(".exe");
    stem.starts_with("unins")
        || stem == "setup"
        || stem.ends_with("_setup")
        || stem.ends_with("-setup")
        || stem.ends_with("setup")
        || stem == "dxsetup"
        || stem.starts_with("vcredist")
        || stem.starts_with("vc_redist")
        || stem.starts_with("unitycrashhandler")
        || stem.starts_with("crashreportclient")
        || stem == "updater"
        || stem.ends_with("updater")
        || stem.ends_with("_updater")
        || stem.ends_with("-updater")
        || stem.starts_with("ue4prereq")
        || stem.starts_with("ueprereq")
        || stem.starts_with("redist")
        || stem.starts_with("dotnet")
        || stem.starts_with("easyanticheat")
        || stem.starts_with("battleye")
}

/// Scans configured root folders for games, filtering auxiliary executables and inspecting PE/IAT metadata.
#[must_use]
pub fn scan_game_directories(roots: &[PathBuf]) -> Vec<ScannedGame> {
    let mut games = Vec::new();
    let mut seen_exes = BTreeSet::new();

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };

        let mut direct_exes = Vec::new();
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                subdirs.push(path);
            } else if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                direct_exes.push(path);
            }
        }

        // Subfolders inside a root directory (e.g. `D:\Games\Hades\...`).
        let mut found_in_subdirs = false;
        for game_dir in subdirs {
            if let Some(scanned) = scan_single_game_folder(&game_dir) {
                let norm = scanned.exe_path.to_string_lossy().to_ascii_lowercase();
                if seen_exes.insert(norm) {
                    games.push(scanned);
                    found_in_subdirs = true;
                }
            }
        }

        // Only treat `root` itself as a single game folder when it contains a direct `.exe`
        // and no subfolder games were already discovered (avoids duplicating a stray exe in `D:\Games`).
        if !direct_exes.is_empty()
            && !found_in_subdirs
            && let Some(scanned) = scan_single_game_folder(root)
        {
            let norm = scanned.exe_path.to_string_lossy().to_ascii_lowercase();
            if seen_exes.insert(norm) {
                games.push(scanned);
            }
        }
    }

    games.sort_by_key(|a| a.name.to_lowercase());
    games
}

fn scan_single_game_folder(game_dir: &Path) -> Option<ScannedGame> {
    let folder_name = game_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Game")
        .to_string();

    let mut candidates = Vec::new();
    collect_exe_candidates(game_dir, 0, 4, &mut candidates);
    if candidates.is_empty() {
        return None;
    }

    let folder_norm = normalize_alnum(&folder_name);
    candidates.sort_by_key(|path| {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let stem_norm = normalize_alnum(file_name.trim_end_matches(".exe"));
        let path_lower = path.to_string_lossy().to_ascii_lowercase();

        let is_ue_shipping =
            path_lower.contains("binaries\\win64\\") && file_name.ends_with("-win64-shipping.exe");
        let matches_folder = !folder_norm.is_empty()
            && stem_norm.len() >= 3
            && (stem_norm == folder_norm
                || (folder_norm.len() >= 4 && stem_norm.contains(&folder_norm))
                || (stem_norm.len() >= 4 && folder_norm.contains(&stem_norm)));
        let top_level = path.parent() == Some(game_dir);
        let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);

        let score = (if is_ue_shipping { 1_000_000_000u64 } else { 0 })
            + (if matches_folder { 500_000_000u64 } else { 0 })
            + (if top_level { 100_000_000u64 } else { 0 })
            + file_size.min(99_999_999);
        std::cmp::Reverse(score)
    });

    // Try ranked candidates until one parses cleanly as a valid PE executable.
    let (best_exe, pe) = candidates
        .into_iter()
        .find_map(|exe| inspect_pe_executable(&exe).ok().map(|pe| (exe, pe)))?;
    let start_dir = best_exe.parent().unwrap_or(game_dir).to_path_buf();

    let display_name = choose_display_name(&folder_name, &pe);
    let game_id = slugify_id(&display_name, &best_exe);
    let mut local_art = find_local_artwork(game_dir);
    if start_dir != game_dir {
        local_art.merge_missing(find_local_artwork(&start_dir));
    }

    Some(ScannedGame {
        game_id,
        name: display_name,
        exe_path: best_exe,
        start_dir,
        pe,
        local_art,
    })
}

fn collect_exe_candidates(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let dir_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_auxiliary_subdir(&dir_name) {
                continue;
            }
            collect_exe_candidates(&path, depth + 1, max_depth, out);
        } else if path.is_file()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && !is_auxiliary_executable(name)
        {
            out.push(path);
        }
    }
}

fn choose_display_name(folder_name: &str, pe: &PeInspection) -> String {
    let candidate = pe
        .product_name
        .as_deref()
        .or(pe.file_description.as_deref())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.eq_ignore_ascii_case("bootstrapper")
                && !s.eq_ignore_ascii_case("unreal engine")
                && !s.eq_ignore_ascii_case("unity")
        });
    match candidate {
        Some(name) if name.len() >= 2 => name.to_string(),
        _ => folder_name.to_string(),
    }
}

fn normalize_alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn slugify_id(name: &str, exe_path: &Path) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('_');
    let norm_path = exe_path.to_string_lossy().to_ascii_lowercase();
    let hash = crc32fast::hash(norm_path.as_bytes());
    if trimmed.is_empty() {
        format!("game_{hash:08x}")
    } else {
        format!("{trimmed}_{hash:08x}")
    }
}

/// Public wrapper so storefront scanners reuse local artwork detection (`cover.*`, `hero.*`, `logo.*`, `icon.*`).
#[must_use]
pub fn find_local_artwork_public(dir: &Path) -> LocalArtworkCandidates {
    find_local_artwork(dir)
}

fn find_local_artwork(dir: &Path) -> LocalArtworkCandidates {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return LocalArtworkCandidates::default();
    };
    let mut out = LocalArtworkCandidates::default();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ext_l = ext.to_ascii_lowercase();
        if !matches!(ext_l.as_str(), "png" | "jpg" | "jpeg" | "webp" | "ico") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match stem.as_str() {
            "cover" | "poster" | "boxart" if out.poster_or_cover.is_none() => {
                out.poster_or_cover = Some(path);
            }
            "banner" | "grid" | "header" if out.banner_or_grid.is_none() => {
                out.banner_or_grid = Some(path);
            }
            "hero" | "background" if out.hero.is_none() => {
                out.hero = Some(path);
            }
            "logo" if out.logo.is_none() => {
                out.logo = Some(path);
            }
            "icon" if out.icon.is_none() => {
                out.icon = Some(path);
            }
            _ => {}
        }
    }
    out
}

/// Non-blocking directory watcher using `notify` to signal background rescans when folders change.
pub struct DirectoryWatcher {
    _watcher: RecommendedWatcher,
    rx: Receiver<()>,
}

impl DirectoryWatcher {
    /// Starts watching `roots` recursively for new or removed game executables.
    pub fn watch(roots: &[PathBuf]) -> Result<Self, SteamError> {
        let (tx, rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res
                && !event.paths.is_empty()
            {
                let _ = tx.send(());
            }
        })
        .map_err(|e| SteamError::Sync(format!("notify watcher init failed: {e}")))?;

        for root in roots {
            if root.is_dir()
                && let Err(err) = watcher.watch(root, RecursiveMode::Recursive)
            {
                eprintln!(
                    "warp-steam: DirectoryWatcher failed to watch {}: {err}",
                    root.display()
                );
            }
        }

        Ok(Self {
            _watcher: watcher,
            rx,
        })
    }

    /// Drains pending notifications and returns `true` if at least one change event arrived.
    #[must_use]
    pub fn poll_changed(&self) -> bool {
        let mut changed = false;
        while self.rx.try_recv().is_ok() {
            changed = true;
        }
        if changed {
            // Brief coalesce delay so partial file copies settle before rescanning.
            std::thread::sleep(Duration::from_millis(50));
            while self.rx.try_recv().is_ok() {}
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_auxiliary_executables_accurately() {
        assert!(is_auxiliary_executable("unins000.exe"));
        assert!(is_auxiliary_executable("DXSETUP.exe"));
        assert!(is_auxiliary_executable("vc_redist.x64.exe"));
        assert!(is_auxiliary_executable("UnityCrashHandler64.exe"));
        assert!(is_auxiliary_executable("CrashReportClient.exe"));
        assert!(is_auxiliary_executable("GameUpdater.exe"));
        assert!(!is_auxiliary_executable("Hades.exe"));
        assert!(!is_auxiliary_executable("EldenRing-Win64-Shipping.exe"));
    }
}
