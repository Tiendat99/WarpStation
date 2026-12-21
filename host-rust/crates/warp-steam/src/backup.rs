//! Timestamped snapshot backups (`./data/backups/<timestamp>/`), atomic `.warp.tmp` writes, and 1-Click Restore.

use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use warp_win::{atomic_write_bytes, sha256_hex};

use crate::SteamError;

/// Maximum number of rolling backup snapshots retained in `./data/backups/`.
pub const MAX_ROLLING_BACKUPS: usize = 20;

/// Single file entry recorded inside a backup snapshot's `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackedUpFile {
    pub backup_filename: String,
    pub original_path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Metadata manifest persisted inside each timestamped backup directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub timestamp_label: String,
    pub created_at_unix_ms: u128,
    pub files: Vec<BackedUpFile>,
}

/// Summary listed in the GUI 1-Click Restore panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSummary {
    pub snapshot_dir: PathBuf,
    pub manifest: BackupManifest,
}

/// Creates a timestamped backup snapshot copying every existing `(backup_filename, source_path)`
/// with SHA-256 verification and rotating snapshots to keep at most [`MAX_ROLLING_BACKUPS`].
pub fn create_backup_snapshot(
    backups_root: &Path,
    targets: &[(&str, &Path)],
) -> Result<PathBuf, SteamError> {
    std::fs::create_dir_all(backups_root)?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = format_utc_timestamp_label(now_ms);
    let mut snapshot_dir = backups_root.join(&label);
    let mut suffix = 1u32;
    while snapshot_dir.exists() {
        snapshot_dir = backups_root.join(format!("{label}_{suffix}"));
        suffix += 1;
    }
    std::fs::create_dir_all(&snapshot_dir)?;

    let mut files = Vec::new();
    for &(backup_name, src_path) in targets {
        if !src_path.is_file() || !is_safe_backup_filename(backup_name) {
            continue;
        }
        let bytes = std::fs::read(src_path)?;
        let sha256 = sha256_hex(&bytes);
        let dst = snapshot_dir.join(backup_name);
        atomic_write_bytes(&dst, &bytes)?;
        files.push(BackedUpFile {
            backup_filename: backup_name.to_string(),
            original_path: src_path.to_path_buf(),
            sha256,
            size_bytes: bytes.len() as u64,
        });
    }

    if files.is_empty() {
        let _ = std::fs::remove_dir_all(&snapshot_dir);
        return Err(SteamError::Sync(
            "no existing files available to snapshot".to_string(),
        ));
    }

    let manifest = BackupManifest {
        timestamp_label: snapshot_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&label)
            .to_string(),
        created_at_unix_ms: now_ms,
        files,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    atomic_write_bytes(&snapshot_dir.join("manifest.json"), &manifest_json)?;

    prune_old_backups(backups_root, MAX_ROLLING_BACKUPS);
    Ok(snapshot_dir)
}

/// Lists all valid backup snapshots sorted newest-first.
#[must_use]
pub fn list_backups(backups_root: &Path) -> Vec<BackupSummary> {
    let Ok(entries) = std::fs::read_dir(backups_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let manifest_path = dir.join("manifest.json");
        let Ok(raw) = std::fs::read(&manifest_path) else {
            continue;
        };
        if let Ok(manifest) = serde_json::from_slice::<BackupManifest>(&raw) {
            out.push(BackupSummary {
                snapshot_dir: dir,
                manifest,
            });
        }
    }
    out.sort_by(|a, b| {
        b.manifest
            .created_at_unix_ms
            .cmp(&a.manifest.created_at_unix_ms)
            .then_with(|| b.manifest.timestamp_label.cmp(&a.manifest.timestamp_label))
    });
    out
}

/// Verifies every backed-up file's SHA-256 against `manifest.json` and atomically restores all files
/// to their recorded `original_path` (or overridden destination if specified).
pub fn restore_backup_snapshot(snapshot_dir: &Path) -> Result<Vec<PathBuf>, SteamError> {
    let manifest_raw = std::fs::read(snapshot_dir.join("manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_raw)?;

    // Verify all SHA-256 hashes BEFORE mutating any target file (single read per file).
    let mut verified_payloads = Vec::with_capacity(manifest.files.len());
    for entry in &manifest.files {
        if !is_safe_backup_filename(&entry.backup_filename) {
            return Err(SteamError::BackupIntegrity(format!(
                "unsafe backup filename rejected: {}",
                entry.backup_filename
            )));
        }
        let backed_file = snapshot_dir.join(&entry.backup_filename);
        if !backed_file.is_file() {
            return Err(SteamError::BackupIntegrity(format!(
                "missing backup file {}",
                backed_file.display()
            )));
        }
        let bytes = std::fs::read(&backed_file)?;
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != entry.sha256 {
            return Err(SteamError::BackupIntegrity(format!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                entry.backup_filename, entry.sha256, actual_sha
            )));
        }
        verified_payloads.push((entry.original_path.clone(), bytes));
    }

    let mut restored_paths = Vec::with_capacity(verified_payloads.len());
    for (target_path, bytes) in verified_payloads {
        atomic_write_bytes(&target_path, &bytes)?;
        restored_paths.push(target_path);
    }
    Ok(restored_paths)
}

fn is_safe_backup_filename(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let mut comps = Path::new(name).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

fn prune_old_backups(backups_root: &Path, keep: usize) {
    let backups = list_backups(backups_root);
    if backups.len() <= keep {
        return;
    }
    for old in &backups[keep..] {
        if let Err(err) = std::fs::remove_dir_all(&old.snapshot_dir) {
            eprintln!(
                "warp-steam: failed to prune old backup {}: {err}",
                old.snapshot_dir.display()
            );
        }
    }
}

fn format_utc_timestamp_label(unix_ms: u128) -> String {
    let total_secs = (unix_ms / 1000) as i64;
    let millis = (unix_ms % 1000) as u32;
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}_{hour:02}{min:02}{sec:02}_{millis:03}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use warp_win::sha256_file;

    #[test]
    fn backup_and_restore_match_sha256_100_percent_and_reject_tamper() {
        let root = std::env::temp_dir().join(format!("warp_backup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let live_dir = root.join("live");
        let backups_dir = root.join("backups");
        std::fs::create_dir_all(&live_dir).unwrap();

        let shortcuts = live_dir.join("shortcuts.vdf");
        let localconfig = live_dir.join("localconfig.vdf");
        let orig_sc = b"\x00shortcuts\x00\x08";
        let orig_lc = br#""UserLocalConfigStore" { }"#;
        std::fs::write(&shortcuts, orig_sc).unwrap();
        std::fs::write(&localconfig, orig_lc).unwrap();

        let orig_sc_hash = sha256_file(&shortcuts).unwrap();
        let orig_lc_hash = sha256_file(&localconfig).unwrap();

        let snap = create_backup_snapshot(
            &backups_dir,
            &[
                ("shortcuts.vdf", shortcuts.as_path()),
                ("localconfig.vdf", localconfig.as_path()),
            ],
        )
        .expect("create snapshot");

        // Overwrite live files
        std::fs::write(&shortcuts, b"mutated").unwrap();
        std::fs::write(&localconfig, b"mutated").unwrap();

        let restored = restore_backup_snapshot(&snap).expect("restore snapshot");
        assert_eq!(restored.len(), 2);
        assert_eq!(sha256_file(&shortcuts).unwrap(), orig_sc_hash);
        assert_eq!(sha256_file(&localconfig).unwrap(), orig_lc_hash);

        // Corrupt a backup file -> restore must refuse before mutating live files
        std::fs::write(snap.join("shortcuts.vdf"), b"corrupted").unwrap();
        assert!(matches!(
            restore_backup_snapshot(&snap),
            Err(SteamError::BackupIntegrity(_))
        ));

        let _ = std::fs::remove_dir_all(&root);
    }
}
