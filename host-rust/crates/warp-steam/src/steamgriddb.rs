//! SteamGridDB API v2 lookup, interactive artwork candidate browser, and keyless Steam Store CDN fallback.

use std::io::Read;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::Agent;

use crate::SteamError;

const SGDB_API_BASE: &str = "https://www.steamgriddb.com/api/v2";
const STEAM_STORE_SEARCH: &str = "https://store.steampowered.com/api/storesearch";
const STEAM_CDN_BASE: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps";
const MAX_ARTWORK_DOWNLOAD_BYTES: usize = 12 * 1024 * 1024;

/// Summary of a matched game from SteamGridDB or Steam Store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SgdbGameSummary {
    pub id: u64,
    pub name: String,
    pub release_date: Option<i64>,
    pub verified: bool,
}

/// Candidate artwork asset returned by SteamGridDB for user picking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SgdbArtworkCandidate {
    pub id: u64,
    pub url: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
    pub style: String,
    pub score: i64,
}

/// Resolved remote URLs for a full 5-file Steam Grid bundle.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteArtworkBundle {
    pub source_label: String,
    pub remote_game_id: Option<u64>,
    pub poster_url: Option<String>,
    pub grid_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub icon_url: Option<String>,
}

/// Normalizes a raw scanned game name or executable stem into a clean search query
/// (e.g., `"EldenRing-Win64-Shipping"` -> `"Elden Ring"`, `"Hades_v1.0_[x64]"` -> `"Hades"`).
#[must_use]
pub fn clean_game_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();

    // Strip common engine/binary suffixes (case-insensitive) only at end or separator boundaries.
    for suffix in [
        "-win64-shipping",
        "_win64_shipping",
        "-win32-shipping",
        "_win32_shipping",
        ".x64",
        "_x64",
        "-x64",
        "_x86",
        "-x86",
        "win64",
        "win32",
    ] {
        let lower = s.to_ascii_lowercase();
        if let Some(idx) = lower.rfind(suffix)
            && idx > 1
        {
            let end = idx + suffix.len();
            let before_ok = !suffix.starts_with("win")
                || matches!(
                    lower.as_bytes().get(idx - 1),
                    Some(b'-' | b'_' | b'.' | b' ')
                );
            let after_ok = end == lower.len()
                || matches!(
                    lower.as_bytes().get(end),
                    Some(b'-' | b'_' | b'.' | b' ' | b'(' | b'[')
                );
            if before_ok && after_ok {
                let trim_idx = if suffix.starts_with("win") {
                    idx - 1
                } else {
                    idx
                };
                s.truncate(trim_idx);
            }
        }
    }

    // Strip bracketed tags like `[FitGirl]`, `(x64)`, `(2024)`.
    let mut stripped = String::with_capacity(s.len());
    let mut depth_paren = 0u32;
    let mut depth_bracket = 0u32;
    for ch in s.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_bracket += 1,
            ']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ if depth_paren == 0 && depth_bracket == 0 => stripped.push(ch),
            _ => {}
        }
    }

    // Drop version tokens like `v1.0`, `v1.2.3`, `v12` BEFORE replacing `.` with space.
    let no_versions: String = stripped
        .replace('_', " ")
        .split_whitespace()
        .filter(|tok| {
            let tl = tok.to_ascii_lowercase();
            !(tl.starts_with('v')
                && tl.len() >= 2
                && tl[1..].chars().any(|c| c.is_ascii_digit())
                && tl[1..].chars().all(|c| c.is_ascii_digit() || c == '.'))
        })
        .collect::<Vec<_>>()
        .join(" ");

    // Replace dots with spaces and split CamelCase boundaries lightly.
    let replaced: String = no_versions
        .chars()
        .map(|c| if c == '.' { ' ' } else { c })
        .collect();

    let mut spaced = String::with_capacity(replaced.len() + 4);
    let mut prev: Option<char> = None;
    for ch in replaced.chars() {
        if let Some(p) = prev
            && p.is_ascii_lowercase()
            && ch.is_ascii_uppercase()
        {
            spaced.push(' ');
        }
        spaced.push(ch);
        prev = Some(ch);
    }

    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// HTTP client for SteamGridDB API v2 and keyless Steam Store fallback.
#[derive(Clone)]
pub struct SteamGridDbClient {
    agent: Agent,
    api_key: Option<String>,
}

impl SteamGridDbClient {
    /// Creates a client with an optional SteamGridDB Bearer API key.
    #[must_use]
    pub fn new(api_key: Option<String>) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout_read(Duration::from_secs(10))
            .build();
        let cleaned_key = api_key
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
        Self {
            agent,
            api_key: cleaned_key,
        }
    }

    /// Returns `true` if a SteamGridDB API key is configured.
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }

    /// Searches SteamGridDB autocomplete for matching games (requires API key).
    pub fn search_games(&self, raw_title: &str) -> Result<Vec<SgdbGameSummary>, SteamError> {
        let key = self
            .api_key
            .as_deref()
            .ok_or_else(|| SteamError::Sync("SteamGridDB API key not configured".into()))?;
        let cleaned = clean_game_title(raw_title);
        if cleaned.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!(
            "{SGDB_API_BASE}/search/autocomplete/{}",
            pct_encode_path(&cleaned)
        );
        let json: serde_json::Value = self
            .agent
            .get(&url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("User-Agent", "WarpStation/1.0")
            .call()
            .map_err(|e| SteamError::Sync(format!("SteamGridDB search failed: {e}")))?
            .into_json()
            .map_err(|e| SteamError::Sync(format!("SteamGridDB JSON parse failed: {e}")))?;

        let mut games = Vec::new();
        if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
            for item in arr {
                let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
                    continue;
                };
                let name = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                let release_date = item.get("release_date").and_then(|v| v.as_i64());
                let verified = item
                    .get("verified")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                games.push(SgdbGameSummary {
                    id,
                    name,
                    release_date,
                    verified,
                });
            }
        }
        Ok(games)
    }

    /// Lists up to 12 artwork candidates (`poster`, `grid`, `hero`, `logo`, `icon`) for interactive selection.
    pub fn list_candidates(
        &self,
        sgdb_game_id: u64,
        endpoint: &str,
        query: &str,
    ) -> Result<Vec<SgdbArtworkCandidate>, SteamError> {
        let key = self
            .api_key
            .as_deref()
            .ok_or_else(|| SteamError::Sync("SteamGridDB API key not configured".into()))?;
        let url = format!("{SGDB_API_BASE}/{endpoint}/game/{sgdb_game_id}?{query}");
        let json: serde_json::Value = self
            .agent
            .get(&url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("User-Agent", "WarpStation/1.0")
            .call()
            .map_err(|e| SteamError::Sync(format!("SteamGridDB {endpoint} query failed: {e}")))?
            .into_json()
            .map_err(|e| SteamError::Sync(format!("SteamGridDB {endpoint} JSON failed: {e}")))?;

        let mut list = Vec::new();
        if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
            for item in arr.iter().take(12) {
                let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
                    continue;
                };
                let Some(url_str) = item.get("url").and_then(|v| v.as_str()) else {
                    continue;
                };
                let thumb = item
                    .get("thumb")
                    .and_then(|v| v.as_str())
                    .unwrap_or(url_str)
                    .to_string();
                let width = item.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let height = item.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let style = item
                    .get("style")
                    .and_then(|v| v.as_str())
                    .unwrap_or("alternate")
                    .to_string();
                let score = item.get("upvotes").and_then(|v| v.as_i64()).unwrap_or(0);
                list.push(SgdbArtworkCandidate {
                    id,
                    url: url_str.to_string(),
                    thumb,
                    width,
                    height,
                    style,
                    score,
                });
            }
        }
        list.sort_by_key(|a| std::cmp::Reverse(a.score));
        Ok(list)
    }

    /// Resolves the best 5-image URL bundle from SteamGridDB API v2 for `sgdb_game_id`.
    pub fn resolve_sgdb_bundle(
        &self,
        sgdb_game_id: u64,
    ) -> Result<RemoteArtworkBundle, SteamError> {
        let posters = self
            .list_candidates(
                sgdb_game_id,
                "grids",
                "dimensions=600x900&types=static&nsfw=false",
            )
            .unwrap_or_default();
        let grids = self
            .list_candidates(
                sgdb_game_id,
                "grids",
                "dimensions=920x430,460x215&types=static&nsfw=false",
            )
            .unwrap_or_default();
        let heroes = self
            .list_candidates(sgdb_game_id, "heroes", "types=static&nsfw=false")
            .unwrap_or_default();
        let logos = self
            .list_candidates(sgdb_game_id, "logos", "types=static&nsfw=false")
            .unwrap_or_default();
        let icons = self
            .list_candidates(sgdb_game_id, "icons", "types=static&nsfw=false")
            .unwrap_or_default();

        Ok(RemoteArtworkBundle {
            source_label: format!("SteamGridDB #{sgdb_game_id}"),
            remote_game_id: Some(sgdb_game_id),
            poster_url: posters.first().map(|c| c.url.clone()),
            grid_url: grids.first().map(|c| c.url.clone()),
            hero_url: heroes.first().map(|c| c.url.clone()),
            logo_url: logos.first().map(|c| c.url.clone()),
            icon_url: icons.first().map(|c| c.url.clone()),
        })
    }

    /// Keyless fallback via Valve's public Store Search endpoint + Steam CDN assets.
    pub fn resolve_steam_store_fallback(
        &self,
        raw_title: &str,
    ) -> Result<Option<RemoteArtworkBundle>, SteamError> {
        let cleaned = clean_game_title(raw_title);
        if cleaned.is_empty() {
            return Ok(None);
        }
        let url = format!(
            "{STEAM_STORE_SEARCH}/?term={}&l=english&cc=US",
            pct_encode_path(&cleaned)
        );
        let json: serde_json::Value = self
            .agent
            .get(&url)
            .set("User-Agent", "WarpStation/1.0")
            .call()
            .map_err(|e| SteamError::Sync(format!("Steam Store search failed: {e}")))?
            .into_json()
            .map_err(|e| SteamError::Sync(format!("Steam Store JSON failed: {e}")))?;

        let Some(items) = json.get("items").and_then(|v| v.as_array()) else {
            return Ok(None);
        };
        let norm_query = normalize_cmp(&cleaned);
        let best = items
            .iter()
            .filter_map(|item| {
                let id = item.get("id").and_then(|v| v.as_u64())?;
                let name = item.get("name").and_then(|v| v.as_str())?;
                let norm_name = normalize_cmp(name);
                let score = if norm_name == norm_query {
                    300
                } else if norm_name.starts_with(&norm_query) || norm_query.starts_with(&norm_name) {
                    200
                } else if norm_name.contains(&norm_query) {
                    100
                } else {
                    10
                };
                Some((score, id, name.to_string()))
            })
            .max_by_key(|(score, _, _)| *score);

        let Some((score, app_id, _)) = best else {
            return Ok(None);
        };
        if score < 100 && items.len() > 1 {
            return Ok(None);
        }

        Ok(Some(RemoteArtworkBundle {
            source_label: format!("Steam Store #{app_id}"),
            remote_game_id: None,
            poster_url: Some(format!("{STEAM_CDN_BASE}/{app_id}/library_600x900_2x.jpg")),
            grid_url: Some(format!("{STEAM_CDN_BASE}/{app_id}/header.jpg")),
            hero_url: Some(format!("{STEAM_CDN_BASE}/{app_id}/library_hero.jpg")),
            logo_url: Some(format!("{STEAM_CDN_BASE}/{app_id}/logo.png")),
            icon_url: None,
        }))
    }

    /// Automatically resolves the best remote artwork bundle (`SteamGridDB` -> keyless `Steam Store`).
    pub fn resolve_best_bundle(
        &self,
        raw_title: &str,
        preferred_sgdb_id: Option<u64>,
    ) -> Option<RemoteArtworkBundle> {
        if self.has_api_key() {
            if let Some(id) = preferred_sgdb_id
                && let Ok(bundle) = self.resolve_sgdb_bundle(id)
                && (bundle.poster_url.is_some() || bundle.hero_url.is_some())
            {
                return Some(bundle);
            }
            match self.search_games(raw_title) {
                Ok(matches) => {
                    if let Some(top) = pick_best_sgdb_match(raw_title, &matches)
                        && let Ok(bundle) = self.resolve_sgdb_bundle(top.id)
                        && (bundle.poster_url.is_some() || bundle.hero_url.is_some())
                    {
                        return Some(bundle);
                    }
                }
                Err(err) => {
                    let msg = err.to_string();
                    if msg.contains("401") || msg.contains("403") {
                        eprintln!("warp-steam: invalid SteamGridDB API key ({msg})");
                    }
                }
            }
        }

        self.resolve_steam_store_fallback(raw_title).ok().flatten()
    }

    /// Downloads image bytes from a remote URL with a strict 12 MiB cap.
    pub fn download_image_bytes(&self, url: &str) -> Result<Vec<u8>, SteamError> {
        let resp = self
            .agent
            .get(url)
            .set("User-Agent", "WarpStation/1.0")
            .call()
            .map_err(|e| SteamError::Sync(format!("image download failed ({url}): {e}")))?;

        let mut reader = resp
            .into_reader()
            .take((MAX_ARTWORK_DOWNLOAD_BYTES + 1) as u64);
        let mut buf = Vec::with_capacity(64 * 1024);
        reader.read_to_end(&mut buf)?;
        if buf.len() > MAX_ARTWORK_DOWNLOAD_BYTES {
            return Err(SteamError::Sync(format!(
                "artwork image exceeds {MAX_ARTWORK_DOWNLOAD_BYTES} bytes"
            )));
        }
        Ok(buf)
    }
}

fn pick_best_sgdb_match<'a>(
    raw_title: &str,
    candidates: &'a [SgdbGameSummary],
) -> Option<&'a SgdbGameSummary> {
    let target = normalize_cmp(&clean_game_title(raw_title));
    if target.len() < 2 || candidates.is_empty() {
        return None;
    }
    candidates.iter().max_by_key(|c| {
        let cand = normalize_cmp(&c.name);
        let match_score = if cand == target {
            1000
        } else if cand.len() >= 2 && (cand.starts_with(&target) || target.starts_with(&cand)) {
            500
        } else {
            100
        };
        match_score + if c.verified { 50 } else { 0 }
    })
}

fn normalize_cmp(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn pct_encode_path(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_game_titles_for_steamgriddb_queries() {
        assert_eq!(clean_game_title("EldenRing-Win64-Shipping"), "Elden Ring");
        assert_eq!(clean_game_title("Hades_v1.0_[FitGirl]"), "Hades");
        assert_eq!(clean_game_title("Hollow_Knight (x64)"), "Hollow Knight");
        assert_eq!(clean_game_title("Cyberpunk2077"), "Cyberpunk2077");
    }

    #[test]
    fn picks_exact_and_verified_sgdb_match_first() {
        let items = vec![
            SgdbGameSummary {
                id: 10,
                name: "Hades II".into(),
                release_date: None,
                verified: true,
            },
            SgdbGameSummary {
                id: 42,
                name: "Hades".into(),
                release_date: None,
                verified: true,
            },
        ];
        let best = pick_best_sgdb_match("Hades_x64", &items).unwrap();
        assert_eq!(best.id, 42);
    }
}
