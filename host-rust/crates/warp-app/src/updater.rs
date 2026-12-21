//! Portable GitHub Releases self-updater (`SHA256SUMS.txt` verified) and silent `--apply-update` swapper.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use warp_proto::control::UpdatePhase;
use warp_win::{atomic_write_bytes, command_no_window, sha256_file};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;

/// Built-in official GitHub repository for 1-click self-updates (never prompted from user).
pub const OFFICIAL_UPDATE_REPO: &str = "Tiendat99/WarpStation";

const MAX_RELEASE_ZIP_BYTES: usize = 128 * 1024 * 1024;
const MAX_RELEASE_JSON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SHA256SUMS_BYTES: u64 = 1024 * 1024;
const MAX_ZIP_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const WINDOWS_ZIP_ASSET_NAME: &str = "warp-station-windows-x64.zip";

/// Latest GitHub release metadata resolved from `/repos/<owner>/<repo>/releases/latest`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseCheckInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub changelog: String,
    pub zip_url: Option<String>,
    pub sha256sums_url: Option<String>,
}

/// Staged Windows portable update ready for `--apply-update`.
#[derive(Debug, Clone)]
pub struct StagedHostUpdate {
    pub staged_exe_path: PathBuf,
}

/// Parses a semantic version like `"v1.0.0"` or `"1.0.0-rc1"` into `(major, minor, patch)`.
#[must_use]
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `latest` is strictly newer than `current`.
#[must_use]
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Parses standard `sha256sum` output (`<hex>  <filename>`) into a map keyed by lowercase filename.
#[must_use]
pub fn parse_sha256sums(contents: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let clean_name = name
            .trim_start_matches('*')
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .to_ascii_lowercase();
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            map.insert(clean_name, hash.to_ascii_lowercase());
        }
    }
    map
}

/// Queries GitHub Releases `/latest` for `repo` (`"Owner/Repo"`).
pub fn check_latest_release(repo: &str, current_version: &str) -> Result<ReleaseCheckInfo, String> {
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        repo.trim()
    );
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .build();

    let resp = agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &format!("WarpStation/{current_version}"))
        .call()
        .map_err(|e| format!("GitHub release check failed: {e}"))?;
    let mut raw_json = String::new();
    resp.into_reader()
        .take(MAX_RELEASE_JSON_BYTES)
        .read_to_string(&mut raw_json)
        .map_err(|e| format!("GitHub release read failed: {e}"))?;
    let json: serde_json::Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("GitHub release JSON invalid: {e}"))?;

    let latest_version = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GitHub release missing tag_name".to_string())?
        .trim()
        .to_string();
    let changelog = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut zip_url = None;
    let mut sha256sums_url = None;
    if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let dl = asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            if name == WINDOWS_ZIP_ASSET_NAME {
                zip_url = dl;
            } else if name == "sha256sums.txt" {
                sha256sums_url = dl;
            }
        }
    }

    let update_available = is_newer_version(current_version, &latest_version);
    Ok(ReleaseCheckInfo {
        current_version: current_version.to_string(),
        latest_version,
        update_available,
        changelog,
        zip_url,
        sha256sums_url,
    })
}

/// Downloads `SHA256SUMS.txt` and `warp-station-windows-x64.zip`, verifies SHA-256,
/// and extracts into `./data/updates/staging/<tag>/` without touching user `./data/` files.
pub fn download_and_stage_update(
    info: &ReleaseCheckInfo,
    updates_dir: &Path,
    mut on_progress: impl FnMut(UpdatePhase, u8),
) -> Result<StagedHostUpdate, String> {
    let zip_url = info.zip_url.as_deref().ok_or_else(|| {
        format!(
            "Release {} is missing {WINDOWS_ZIP_ASSET_NAME}",
            info.latest_version
        )
    })?;
    let sums_url = info
        .sha256sums_url
        .as_deref()
        .ok_or_else(|| format!("Release {} is missing SHA256SUMS.txt", info.latest_version))?;
    if !zip_url.starts_with("https://") || !sums_url.starts_with("https://") {
        return Err("Refusing non-HTTPS update URL".into());
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(30))
        .build();

    on_progress(UpdatePhase::Downloading, 5);
    let sums_resp = agent
        .get(sums_url)
        .set("User-Agent", "WarpStation-Updater")
        .call()
        .map_err(|e| format!("Download SHA256SUMS.txt failed: {e}"))?;
    let mut sums_text = String::new();
    sums_resp
        .into_reader()
        .take(MAX_SHA256SUMS_BYTES)
        .read_to_string(&mut sums_text)
        .map_err(|e| format!("Read SHA256SUMS.txt failed: {e}"))?;

    let sums = parse_sha256sums(&sums_text);
    let expected_sha = sums
        .get(&WINDOWS_ZIP_ASSET_NAME.to_ascii_lowercase())
        .ok_or_else(|| format!("SHA256SUMS.txt has no entry for {WINDOWS_ZIP_ASSET_NAME}"))?
        .clone();

    let safe_tag: String = info
        .latest_version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let staging_dir = updates_dir.join("staging").join(&safe_tag);
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    std::fs::create_dir_all(&staging_dir).map_err(|e| format!("create staging dir: {e}"))?;
    let zip_path = staging_dir.join(WINDOWS_ZIP_ASSET_NAME);

    let resp = agent
        .get(zip_url)
        .set("User-Agent", "WarpStation-Updater")
        .call()
        .map_err(|e| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            format!("Download {WINDOWS_ZIP_ASSET_NAME} failed: {e}")
        })?;

    let total_bytes = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = resp.into_reader().take((MAX_RELEASE_ZIP_BYTES + 1) as u64);
    let mut file = std::fs::File::create(&zip_path).map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging_dir);
        format!("create zip: {e}")
    })?;
    let mut chunk = [0u8; 32 * 1024];
    let mut downloaded = 0u64;
    let mut last_pct = 5u8;

    loop {
        let n = reader.read(&mut chunk).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            format!("read zip stream: {e}")
        })?;
        if n == 0 {
            break;
        }
        downloaded += n as u64;
        if downloaded > MAX_RELEASE_ZIP_BYTES as u64 {
            drop(file);
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err("Update archive exceeds 128 MiB limit".into());
        }
        file.write_all(&chunk[..n]).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            format!("write zip: {e}")
        })?;
        if let Some(ratio) = downloaded.saturating_mul(75).checked_div(total_bytes) {
            let pct = (10 + ratio).min(85) as u8;
            if pct >= last_pct + 5 {
                last_pct = pct;
                on_progress(UpdatePhase::Downloading, pct);
            }
        }
    }
    drop(file);

    on_progress(UpdatePhase::Verifying, 88);
    let actual_sha = sha256_file(&zip_path).map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging_dir);
        format!("hash zip: {e}")
    })?;
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(format!(
            "SHA-256 verification failed: expected {expected_sha}, got {actual_sha}"
        ));
    }

    on_progress(UpdatePhase::Applying, 92);
    let extract_root = staging_dir.join("extracted");
    if let Err(err) = extract_zip_preserving_data(&zip_path, &extract_root) {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let staged_exe = find_staged_exe(&extract_root).ok_or_else(|| {
        let _ = std::fs::remove_dir_all(&staging_dir);
        format!(
            "Extracted archive missing warp-station.exe inside {}",
            extract_root.display()
        )
    })?;

    on_progress(UpdatePhase::Restarting, 98);
    Ok(StagedHostUpdate {
        staged_exe_path: staged_exe,
    })
}

/// Extracts `zip_path` into `dest_dir`, skipping any `data/` directory entries so live user state is preserved.
pub fn extract_zip_preserving_data(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("create extract dir: {e}"))?;
    let file = std::fs::File::open(zip_path).map_err(|e| format!("open zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("parse zip: {e}"))?;

    let mut total_extracted = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("zip entry {i}: {e}"))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        // Never extract `data/*` over live config/certs/backups; keep only program binaries & docs.
        let is_user_data = rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("data"));
        if is_user_data {
            continue;
        }
        let out_path = dest_dir.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(|e| format!("mkdir zip dir: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("mkdir zip parent: {e}"))?;
            }
            let mut buf = Vec::new();
            entry
                .take(MAX_ZIP_ENTRY_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("read zip entry: {e}"))?;
            if buf.len() as u64 > MAX_ZIP_ENTRY_BYTES {
                return Err("Zip entry exceeds 128 MiB safety limit".into());
            }
            total_extracted = total_extracted.saturating_add(buf.len() as u64);
            if total_extracted > MAX_ZIP_TOTAL_BYTES {
                return Err("Extracted archive exceeds 256 MiB safety limit".into());
            }
            atomic_write_bytes(&out_path, &buf).map_err(|e| format!("write zip entry: {e}"))?;
        }
    }
    Ok(())
}

fn find_staged_exe(root: &Path) -> Option<PathBuf> {
    let direct = root.join("warp-station.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let nested = root.join("WarpStation").join("warp-station.exe");
    if nested.is_file() {
        return Some(nested);
    }
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let candidate = p.join("warp-station.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Spawns the staged executable with `apply-update` and `CREATE_NO_WINDOW`.
pub fn spawn_staged_apply_and_exit(
    staged: &StagedHostUpdate,
    target_dir: &Path,
    relaunch_minimized: bool,
) -> Result<(), String> {
    let mut cmd = command_no_window(&staged.staged_exe_path);
    cmd.arg("apply-update")
        .arg("--target-dir")
        .arg(target_dir)
        .arg("--parent-pid")
        .arg(std::process::id().to_string());
    if relaunch_minimized {
        cmd.arg("--minimized");
    }
    cmd.spawn()
        .map_err(|e| format!("spawn staged updater failed: {e}"))?;
    Ok(())
}

/// Executed inside the staged `warp-station.exe apply-update ...` child process:
/// waits for `parent_pid` to exit, swaps `warp-station.exe` + release docs atomically,
/// and relaunches the updated portable binary cleanly without a console window.
pub fn run_apply_update(target_dir: &Path, parent_pid: u32, relaunch_minimized: bool) -> i32 {
    if !wait_for_pid_exit(parent_pid, Duration::from_secs(15)) {
        eprintln!("Timed out waiting for parent process {parent_pid} to exit");
        return 1;
    }
    // Give Windows filesystem lock release a tiny grace window.
    std::thread::sleep(Duration::from_millis(200));

    let Ok(current_exe) = std::env::current_exe() else {
        return 1;
    };
    let Some(staged_dir) = current_exe.parent() else {
        return 1;
    };

    let target_exe = target_dir.join("warp-station.exe");
    let backup_old = target_dir.join("warp-station.exe.old");
    let _ = std::fs::remove_file(&backup_old);
    if target_exe.is_file()
        && let Err(err) = std::fs::rename(&target_exe, &backup_old)
    {
        eprintln!("Failed to back up existing warp-station.exe: {err}");
        return 1;
    }

    if let Err(err) = std::fs::copy(&current_exe, &target_exe) {
        eprintln!("Failed to copy updated warp-station.exe: {err}");
        let _ = std::fs::rename(&backup_old, &target_exe);
        return 1;
    }

    for doc_name in [
        "README.txt",
        "LICENSE",
        "THIRD_PARTY_NOTICES.txt",
        "SHA256SUMS.txt",
        "windows-sig.txt",
    ] {
        let src = staged_dir.join(doc_name);
        if src.is_file() {
            let _ = std::fs::copy(&src, target_dir.join(doc_name));
        }
    }

    let mut relaunch = command_no_window(&target_exe);
    if relaunch_minimized {
        relaunch.arg("--minimized");
    }
    if let Err(err) = relaunch.spawn() {
        eprintln!("Failed to relaunch updated warp-station.exe: {err}");
        return 1;
    }
    0
}

/// Removes leftover `warp-station.exe.old` and old staged folders after a successful update.
pub fn cleanup_old_update_artifacts(updates_dir: &Path) {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        // Only clean `.old` when we are NOT running from inside `updates/staging`.
        let normalized = dir
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        if !normalized.contains("updates/staging") {
            let old_exe = dir.join("warp-station.exe.old");
            if old_exe.is_file() {
                let _ = std::fs::remove_file(old_exe);
            }
            let staging = updates_dir.join("staging");
            if staging.is_dir() {
                let _ = std::fs::remove_dir_all(staging);
            }
        }
    }
}

fn wait_for_pid_exit(pid: u32, timeout: Duration) -> bool {
    if pid == 0 {
        return true;
    }
    // SAFETY: Opening process handle strictly with `PROCESS_SYNCHRONIZE` (0x00100000) to wait for parent exit.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return true;
    }
    // SAFETY: `handle` is valid and owned here.
    unsafe {
        let res = WaitForSingleObject(handle, timeout.as_millis() as u32);
        CloseHandle(handle);
        res == WAIT_OBJECT_0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("0.1.5-rc1"), Some((0, 1, 5)));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn parses_sha256sums_and_preserves_data_dir_on_zip_extract() {
        let sums = parse_sha256sums(&format!(
            "{}  warp-station-windows-x64.zip\n{} *WarpStation-android.apk\n",
            "a".repeat(64),
            "b".repeat(64),
        ));
        assert_eq!(
            sums.get("warp-station-windows-x64.zip").map(String::as_str),
            Some("a".repeat(64).as_str())
        );

        let root = std::env::temp_dir().join(format!("warp_upd_zip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("test.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("WarpStation/warp-station.exe", opts).unwrap();
            zw.write_all(b"new-exe-bytes").unwrap();
            zw.start_file("WarpStation/data/config.toml", opts).unwrap();
            zw.write_all(b"do-not-overwrite").unwrap();
            zw.finish().unwrap();
        }
        let extract_dir = root.join("out");
        extract_zip_preserving_data(&zip_path, &extract_dir).unwrap();
        assert!(extract_dir.join("WarpStation/warp-station.exe").is_file());
        assert!(!extract_dir.join("WarpStation/data/config.toml").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
