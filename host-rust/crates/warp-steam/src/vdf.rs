//! Binary (`shortcuts.vdf`) & text (`localconfig.vdf`, `loginusers.vdf`) VDF parser/writer and AppID/LongAppID math.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::SteamError;

/// SteamID64 base offset for individual user accounts (`0x0110000100000000`).
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// Computes Steam's 32-bit non-Steam shortcut AppID: `crc32(quoted_exe + app_name) | 0x80000000`.
#[must_use]
pub fn compute_shortcut_appid(quoted_exe: &str, app_name: &str) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(quoted_exe.as_bytes());
    hasher.update(app_name.as_bytes());
    hasher.finalize() | 0x8000_0000
}

/// Computes Steam's 64-bit `LongAppID` used by `steam://rungameid/<LongAppID>` and Steam Grid/Big Picture:
/// `(u64::from(appid_u32) << 32) | 0x02000000`.
#[must_use]
pub const fn compute_long_appid(appid_u32: u32) -> u64 {
    ((appid_u32 as u64) << 32) | 0x0200_0000
}

/// Quotes an executable or directory path in Steam's standard `"path"` format if not already quoted.
#[must_use]
pub fn quote_vdf_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim_matches('"');
    format!("\"{trimmed}\"")
}

/// Read-only Steam user entry parsed from `<SteamPath>/config/loginusers.vdf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SteamUserInfo {
    pub steam_id64: u64,
    pub steam_id3: u32,
    pub account_name: String,
    pub persona_name: String,
    pub most_recent: bool,
    pub timestamp: Option<u64>,
}

/// Converts a 64-bit SteamID to a 32-bit `SteamID3` (`[U:1:<SteamID3>]`).
#[must_use]
pub fn steam_id64_to_id3(steam_id64: u64) -> Option<u32> {
    let diff = steam_id64.checked_sub(STEAM_ID64_BASE)?;
    u32::try_from(diff).ok()
}

/// Node in a Valve text KeyValues (VDF) document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextVdfValue {
    String(String),
    Object(Vec<(String, TextVdfValue)>),
}

impl TextVdfValue {
    #[must_use]
    pub fn as_object(&self) -> Option<&[(String, TextVdfValue)]> {
        match self {
            Self::Object(entries) => Some(entries),
            Self::String(_) => None,
        }
    }

    #[must_use]
    pub fn get_str(&self, key: &str) -> Option<&str> {
        let entries = self.as_object()?;
        entries.iter().find_map(|(k, v)| {
            if k.eq_ignore_ascii_case(key)
                && let Self::String(s) = v
            {
                return Some(s.as_str());
            }
            None
        })
    }

    #[must_use]
    pub fn get_path(&self, path: &[&str]) -> Option<&TextVdfValue> {
        let mut cur = self;
        for segment in path {
            let entries = cur.as_object()?;
            let (_, next) = entries
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(segment))?;
            cur = next;
        }
        Some(cur)
    }
}

/// Parses a Valve text VDF document into an ordered tree of `(key, value)` pairs.
pub fn parse_text_vdf(input: &str) -> Result<Vec<(String, TextVdfValue)>, SteamError> {
    let tokens = tokenize_text_vdf(input)?;
    let mut pos = 0;
    parse_object_body(&tokens, &mut pos, false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Atom(String),
    LBrace,
    RBrace,
}

fn tokenize_text_vdf(input: &str) -> Result<Vec<Token>, SteamError> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    if chars.first() == Some(&'\u{feff}') {
        i += 1;
    }

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '{' {
            tokens.push(Token::LBrace);
            i += 1;
            continue;
        }
        if ch == '}' {
            tokens.push(Token::RBrace);
            i += 1;
            continue;
        }
        if ch == '"' {
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let c = chars[i];
                if c == '"' {
                    closed = true;
                    i += 1;
                    break;
                }
                if c == '\\' {
                    i += 1;
                    if i >= chars.len() {
                        return Err(SteamError::VdfParse(
                            "unterminated escape sequence in quoted string".to_string(),
                        ));
                    }
                    let esc = chars[i];
                    match esc {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        other => s.push(other),
                    }
                    i += 1;
                } else {
                    s.push(c);
                    i += 1;
                }
            }
            if !closed {
                return Err(SteamError::VdfParse(
                    "unterminated quoted string".to_string(),
                ));
            }
            tokens.push(Token::Atom(s));
            continue;
        }

        let mut s = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                break;
            }
            s.push(c);
            i += 1;
        }
        tokens.push(Token::Atom(s));
    }

    Ok(tokens)
}

fn parse_object_body(
    tokens: &[Token],
    pos: &mut usize,
    expect_closing_brace: bool,
) -> Result<Vec<(String, TextVdfValue)>, SteamError> {
    let mut entries = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos] {
            Token::RBrace => {
                if expect_closing_brace {
                    *pos += 1;
                    return Ok(entries);
                }
                return Err(SteamError::VdfParse(
                    "unexpected `}` at top level".to_string(),
                ));
            }
            Token::LBrace => {
                return Err(SteamError::VdfParse(
                    "unexpected `{` without key".to_string(),
                ));
            }
            Token::Atom(key) => {
                let key = key.clone();
                *pos += 1;
                if *pos >= tokens.len() {
                    return Err(SteamError::VdfParse(format!(
                        "missing value for key `{key}`"
                    )));
                }
                match &tokens[*pos] {
                    Token::Atom(val) => {
                        let val = val.clone();
                        *pos += 1;
                        entries.push((key, TextVdfValue::String(val)));
                    }
                    Token::LBrace => {
                        *pos += 1;
                        let nested = parse_object_body(tokens, pos, true)?;
                        entries.push((key, TextVdfValue::Object(nested)));
                    }
                    Token::RBrace => {
                        return Err(SteamError::VdfParse(format!(
                            "unexpected `}}` after key `{key}`"
                        )));
                    }
                }
            }
        }
    }

    if expect_closing_brace {
        return Err(SteamError::VdfParse("unclosed `{` block".to_string()));
    }
    Ok(entries)
}

/// Parses `<SteamPath>/config/loginusers.vdf` contents into sorted user records (`MostRecent` first).
pub fn parse_loginusers(content: &str) -> Result<Vec<SteamUserInfo>, SteamError> {
    let root = parse_text_vdf(content)?;
    let users_entries = root
        .iter()
        .find_map(|(k, v)| {
            if k.eq_ignore_ascii_case("users") {
                v.as_object()
            } else {
                None
            }
        })
        .ok_or_else(|| SteamError::VdfParse("missing `users` root object".to_string()))?;

    let mut by_id: BTreeMap<u64, SteamUserInfo> = BTreeMap::new();
    for (id_str, val) in users_entries {
        let Ok(steam_id64) = id_str.parse::<u64>() else {
            continue;
        };
        let Some(steam_id3) = steam_id64_to_id3(steam_id64) else {
            continue;
        };
        let account_name = val.get_str("AccountName").unwrap_or("").to_string();
        let persona_name = val.get_str("PersonaName").unwrap_or("").to_string();
        let most_recent = val.get_str("MostRecent") == Some("1");
        let timestamp = val.get_str("Timestamp").and_then(|t| t.parse::<u64>().ok());

        by_id.insert(
            steam_id64,
            SteamUserInfo {
                steam_id64,
                steam_id3,
                account_name,
                persona_name,
                most_recent,
                timestamp,
            },
        );
    }

    let mut users: Vec<SteamUserInfo> = by_id.into_values().collect();
    users.sort_by(|a, b| {
        b.most_recent
            .cmp(&a.most_recent)
            .then_with(|| b.timestamp.cmp(&a.timestamp))
            .then_with(|| a.steam_id3.cmp(&b.steam_id3))
    });
    Ok(users)
}

/// Read-only helper that reads `<steam_path>/config/loginusers.vdf` if present.
pub fn inspect_loginusers(steam_path: &Path) -> Result<Vec<SteamUserInfo>, SteamError> {
    let path = steam_path.join("config").join("loginusers.vdf");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = std::fs::read_to_string(path)?;
    parse_loginusers(&content)
}

// ============================================================================
// Binary VDF (`shortcuts.vdf`) Lossless Parser & Writer
// ============================================================================

/// Value node in Valve's binary KeyValues (`shortcuts.vdf`) format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryVdfValue {
    Map(Vec<(String, BinaryVdfValue)>),
    String(String),
    Int32(i32),
    Uint64(u64),
}

/// Parses a binary VDF buffer (`0x00`=Map, `0x01`=String, `0x02`=Int32, `0x07`=Uint64, `0x08`=EndMap).
pub fn parse_binary_vdf(bytes: &[u8]) -> Result<Vec<(String, BinaryVdfValue)>, SteamError> {
    let mut cursor = 0usize;
    parse_binary_map(bytes, &mut cursor, false)
}

fn parse_binary_map(
    bytes: &[u8],
    cursor: &mut usize,
    expect_end_marker: bool,
) -> Result<Vec<(String, BinaryVdfValue)>, SteamError> {
    let mut entries = Vec::new();
    while *cursor < bytes.len() {
        let tag = bytes[*cursor];
        *cursor += 1;
        if tag == 0x08 {
            // Valve's Steam client writes an extra `0x08` EOF marker at root end after the `"shortcuts"` map.
            if expect_end_marker || *cursor == bytes.len() {
                return Ok(entries);
            }
            return Err(SteamError::BinaryVdf(
                "unexpected 0x08 end-of-map at root".to_string(),
            ));
        }

        let key = read_cstr(bytes, cursor)?;
        let val = match tag {
            0x00 => {
                let nested = parse_binary_map(bytes, cursor, true)?;
                BinaryVdfValue::Map(nested)
            }
            0x01 => BinaryVdfValue::String(read_cstr(bytes, cursor)?),
            0x02 => {
                if *cursor + 4 > bytes.len() {
                    return Err(SteamError::BinaryVdf("truncated Int32 value".to_string()));
                }
                let v = i32::from_le_bytes([
                    bytes[*cursor],
                    bytes[*cursor + 1],
                    bytes[*cursor + 2],
                    bytes[*cursor + 3],
                ]);
                *cursor += 4;
                BinaryVdfValue::Int32(v)
            }
            0x07 => {
                if *cursor + 8 > bytes.len() {
                    return Err(SteamError::BinaryVdf("truncated Uint64 value".to_string()));
                }
                let v = u64::from_le_bytes([
                    bytes[*cursor],
                    bytes[*cursor + 1],
                    bytes[*cursor + 2],
                    bytes[*cursor + 3],
                    bytes[*cursor + 4],
                    bytes[*cursor + 5],
                    bytes[*cursor + 6],
                    bytes[*cursor + 7],
                ]);
                *cursor += 8;
                BinaryVdfValue::Uint64(v)
            }
            other => {
                return Err(SteamError::BinaryVdf(format!(
                    "unsupported binary VDF type tag {other:#04x}"
                )));
            }
        };
        entries.push((key, val));
    }

    if expect_end_marker {
        return Err(SteamError::BinaryVdf(
            "unexpected EOF before 0x08 map terminator".to_string(),
        ));
    }
    Ok(entries)
}

fn read_cstr(bytes: &[u8], cursor: &mut usize) -> Result<String, SteamError> {
    let rel_end = bytes[*cursor..]
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| SteamError::BinaryVdf("unterminated NUL string".to_string()))?;
    let s = String::from_utf8_lossy(&bytes[*cursor..*cursor + rel_end]).into_owned();
    *cursor += rel_end + 1;
    Ok(s)
}

/// Serializes an ordered binary VDF map tree into Valve's binary VDF bytes.
#[must_use]
pub fn serialize_binary_vdf(entries: &[(String, BinaryVdfValue)]) -> Vec<u8> {
    let mut out = Vec::new();
    write_binary_map_entries(entries, &mut out);
    out
}

fn write_binary_map_entries(entries: &[(String, BinaryVdfValue)], out: &mut Vec<u8>) {
    for (key, val) in entries {
        match val {
            BinaryVdfValue::Map(children) => {
                out.push(0x00);
                out.extend_from_slice(key.as_bytes());
                out.push(0x00);
                write_binary_map_entries(children, out);
                out.push(0x08);
            }
            BinaryVdfValue::String(s) => {
                out.push(0x01);
                out.extend_from_slice(key.as_bytes());
                out.push(0x00);
                out.extend_from_slice(s.as_bytes());
                out.push(0x00);
            }
            BinaryVdfValue::Int32(v) => {
                out.push(0x02);
                out.extend_from_slice(key.as_bytes());
                out.push(0x00);
                out.extend_from_slice(&v.to_le_bytes());
            }
            BinaryVdfValue::Uint64(v) => {
                out.push(0x07);
                out.extend_from_slice(key.as_bytes());
                out.push(0x00);
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// Strongly-typed Steam non-Steam shortcut preserving unknown extra fields (`docs/PLAN.md §4.1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamShortcut {
    pub appid: u32,
    pub app_name: String,
    pub exe: String,
    pub start_dir: String,
    pub icon: String,
    pub shortcut_path: String,
    pub launch_options: String,
    pub is_hidden: i32,
    pub allow_desktop_config: i32,
    pub allow_overlay: i32,
    pub open_vr: i32,
    pub devkit: i32,
    pub devkit_game_id: String,
    pub devkit_override_app_id: i32,
    pub last_play_time: i32,
    pub flatpak_app_id: String,
    pub tags: Vec<String>,
    pub extra_fields: Vec<(String, BinaryVdfValue)>,
}

impl SteamShortcut {
    /// Creates a new shortcut populated with all required Steam fields (`docs/PLAN.md §4.1`).
    #[must_use]
    pub fn new_managed(
        appid: u32,
        app_name: impl Into<String>,
        quoted_exe: impl Into<String>,
        quoted_start_dir: impl Into<String>,
        icon_path: impl Into<String>,
        launch_options: impl Into<String>,
    ) -> Self {
        Self {
            appid,
            app_name: app_name.into(),
            exe: quoted_exe.into(),
            start_dir: quoted_start_dir.into(),
            icon: icon_path.into(),
            shortcut_path: String::new(),
            launch_options: launch_options.into(),
            is_hidden: 0,
            allow_desktop_config: 1,
            allow_overlay: 1,
            open_vr: 0,
            devkit: 0,
            devkit_game_id: String::new(),
            devkit_override_app_id: 0,
            last_play_time: 0,
            flatpak_app_id: String::new(),
            tags: vec!["WarpStation".to_string()],
            extra_fields: Vec::new(),
        }
    }

    #[must_use]
    pub fn long_app_id(&self) -> u64 {
        compute_long_appid(self.appid)
    }

    fn to_binary_map(&self) -> Vec<(String, BinaryVdfValue)> {
        let mut fields = vec![
            (
                "appid".to_string(),
                BinaryVdfValue::Int32(self.appid as i32),
            ),
            (
                "AppName".to_string(),
                BinaryVdfValue::String(self.app_name.clone()),
            ),
            ("Exe".to_string(), BinaryVdfValue::String(self.exe.clone())),
            (
                "StartDir".to_string(),
                BinaryVdfValue::String(self.start_dir.clone()),
            ),
            (
                "icon".to_string(),
                BinaryVdfValue::String(self.icon.clone()),
            ),
            (
                "ShortcutPath".to_string(),
                BinaryVdfValue::String(self.shortcut_path.clone()),
            ),
            (
                "LaunchOptions".to_string(),
                BinaryVdfValue::String(self.launch_options.clone()),
            ),
            (
                "IsHidden".to_string(),
                BinaryVdfValue::Int32(self.is_hidden),
            ),
            (
                "AllowDesktopConfig".to_string(),
                BinaryVdfValue::Int32(self.allow_desktop_config),
            ),
            (
                "AllowOverlay".to_string(),
                BinaryVdfValue::Int32(self.allow_overlay),
            ),
            ("OpenVR".to_string(), BinaryVdfValue::Int32(self.open_vr)),
            ("Devkit".to_string(), BinaryVdfValue::Int32(self.devkit)),
            (
                "DevkitGameID".to_string(),
                BinaryVdfValue::String(self.devkit_game_id.clone()),
            ),
            (
                "DevkitOverrideAppID".to_string(),
                BinaryVdfValue::Int32(self.devkit_override_app_id),
            ),
            (
                "LastPlayTime".to_string(),
                BinaryVdfValue::Int32(self.last_play_time),
            ),
            (
                "FlatpakAppID".to_string(),
                BinaryVdfValue::String(self.flatpak_app_id.clone()),
            ),
        ];

        for (k, v) in &self.extra_fields {
            fields.push((k.clone(), v.clone()));
        }

        let tag_entries = self
            .tags
            .iter()
            .enumerate()
            .map(|(i, t)| (i.to_string(), BinaryVdfValue::String(t.clone())))
            .collect();
        fields.push(("tags".to_string(), BinaryVdfValue::Map(tag_entries)));
        fields
    }

    fn from_binary_map(entries: Vec<(String, BinaryVdfValue)>) -> Self {
        let mut sc = Self {
            appid: 0,
            app_name: String::new(),
            exe: String::new(),
            start_dir: String::new(),
            icon: String::new(),
            shortcut_path: String::new(),
            launch_options: String::new(),
            is_hidden: 0,
            allow_desktop_config: 1,
            allow_overlay: 1,
            open_vr: 0,
            devkit: 0,
            devkit_game_id: String::new(),
            devkit_override_app_id: 0,
            last_play_time: 0,
            flatpak_app_id: String::new(),
            tags: Vec::new(),
            extra_fields: Vec::new(),
        };

        for (k, v) in entries {
            match k.to_ascii_lowercase().as_str() {
                "appid" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.appid = i as u32;
                    }
                }
                "appname" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.app_name = s;
                    }
                }
                "exe" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.exe = s;
                    }
                }
                "startdir" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.start_dir = s;
                    }
                }
                "icon" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.icon = s;
                    }
                }
                "shortcutpath" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.shortcut_path = s;
                    }
                }
                "launchoptions" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.launch_options = s;
                    }
                }
                "ishidden" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.is_hidden = i;
                    }
                }
                "allowdesktopconfig" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.allow_desktop_config = i;
                    }
                }
                "allowoverlay" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.allow_overlay = i;
                    }
                }
                "openvr" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.open_vr = i;
                    }
                }
                "devkit" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.devkit = i;
                    }
                }
                "devkitgameid" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.devkit_game_id = s;
                    }
                }
                "devkitoverrideappid" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.devkit_override_app_id = i;
                    }
                }
                "lastplaytime" => {
                    if let BinaryVdfValue::Int32(i) = v {
                        sc.last_play_time = i;
                    }
                }
                "flatpakappid" => {
                    if let BinaryVdfValue::String(s) = v {
                        sc.flatpak_app_id = s;
                    }
                }
                "tags" => {
                    if let BinaryVdfValue::Map(tag_map) = v {
                        for (_, tv) in tag_map {
                            if let BinaryVdfValue::String(s) = tv {
                                sc.tags.push(s);
                            }
                        }
                    }
                }
                _ => sc.extra_fields.push((k, v)),
            }
        }
        sc
    }
}

/// Parses a binary `shortcuts.vdf` buffer into a list of [`SteamShortcut`] entries.
pub fn parse_shortcuts_vdf(bytes: &[u8]) -> Result<Vec<SteamShortcut>, SteamError> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let root = parse_binary_vdf(bytes)?;
    let (_, shortcuts_val) = root
        .into_iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("shortcuts"))
        .ok_or_else(|| SteamError::BinaryVdf("missing `shortcuts` root map".to_string()))?;

    let BinaryVdfValue::Map(entries) = shortcuts_val else {
        return Err(SteamError::BinaryVdf(
            "`shortcuts` entry is not a map".to_string(),
        ));
    };

    let mut out = Vec::with_capacity(entries.len());
    for (_, item) in entries {
        if let BinaryVdfValue::Map(fields) = item {
            out.push(SteamShortcut::from_binary_map(fields));
        }
    }
    Ok(out)
}

/// Serializes [`SteamShortcut`] entries into Valve's binary `shortcuts.vdf` format (`"shortcuts" -> "0", "1", ...`)
/// including Steam's trailing root `0x08` EOF marker.
#[must_use]
pub fn serialize_shortcuts_vdf(shortcuts: &[SteamShortcut]) -> Vec<u8> {
    let items: Vec<(String, BinaryVdfValue)> = shortcuts
        .iter()
        .enumerate()
        .map(|(idx, sc)| (idx.to_string(), BinaryVdfValue::Map(sc.to_binary_map())))
        .collect();
    let root = vec![("shortcuts".to_string(), BinaryVdfValue::Map(items))];
    let mut bytes = serialize_binary_vdf(&root);
    bytes.push(0x08);
    bytes
}

// ============================================================================
// Surgical Span-Preserving `localconfig.vdf` Updater
// ============================================================================

#[derive(Debug, Clone)]
struct ByteSpanToken {
    kind: SpanTokenKind,
    raw_start: usize,
    raw_end: usize,
}

#[derive(Debug, Clone)]
enum SpanTokenKind {
    Atom(String),
    LBrace,
    RBrace,
}

#[derive(Debug, Clone)]
struct VdfBlockSpan {
    close_brace: usize,
    entries: Vec<VdfEntrySpan>,
}

#[derive(Debug, Clone)]
enum VdfEntryValueSpan {
    String {
        raw_start: usize,
        raw_end: usize,
        value: String,
    },
    Object(VdfBlockSpan),
}

#[derive(Debug, Clone)]
struct VdfEntrySpan {
    key: String,
    value: VdfEntryValueSpan,
}

fn tokenize_with_spans(input: &str) -> Result<Vec<ByteSpanToken>, SteamError> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            tokens.push(ByteSpanToken {
                kind: SpanTokenKind::LBrace,
                raw_start: i,
                raw_end: i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(ByteSpanToken {
                kind: SpanTokenKind::RBrace,
                raw_start: i,
                raw_end: i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'"' {
            let raw_start = i;
            i += 1;
            let mut val = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let ch_byte = bytes[i];
                if ch_byte == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if ch_byte == b'\\' {
                    i += 1;
                    if i >= bytes.len() {
                        return Err(SteamError::VdfParse("unterminated escape".to_string()));
                    }
                    let esc_ch = input[i..]
                        .chars()
                        .next()
                        .ok_or_else(|| SteamError::VdfParse("invalid UTF-8 escape".to_string()))?;
                    match esc_ch {
                        'n' => val.push('\n'),
                        'r' => val.push('\r'),
                        't' => val.push('\t'),
                        '\\' => val.push('\\'),
                        '"' => val.push('"'),
                        other => val.push(other),
                    }
                    i += esc_ch.len_utf8();
                } else {
                    let s = input[i..]
                        .chars()
                        .next()
                        .ok_or_else(|| SteamError::VdfParse("invalid UTF-8".to_string()))?;
                    val.push(s);
                    i += s.len_utf8();
                }
            }
            if !closed {
                return Err(SteamError::VdfParse("unterminated string".to_string()));
            }
            tokens.push(ByteSpanToken {
                kind: SpanTokenKind::Atom(val),
                raw_start,
                raw_end: i,
            });
            continue;
        }

        let raw_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'{' | b'}' | b'"')
        {
            i += 1;
        }
        tokens.push(ByteSpanToken {
            kind: SpanTokenKind::Atom(input[raw_start..i].to_string()),
            raw_start,
            raw_end: i,
        });
    }

    Ok(tokens)
}

fn parse_span_block(
    tokens: &[ByteSpanToken],
    pos: &mut usize,
    expect_close: bool,
) -> Result<(Vec<VdfEntrySpan>, usize), SteamError> {
    let mut entries = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos].kind {
            SpanTokenKind::RBrace => {
                if expect_close {
                    let close_pos = tokens[*pos].raw_start;
                    *pos += 1;
                    return Ok((entries, close_pos));
                }
                return Err(SteamError::VdfParse("unexpected `}`".to_string()));
            }
            SpanTokenKind::LBrace => {
                return Err(SteamError::VdfParse("unexpected `{`".to_string()));
            }
            SpanTokenKind::Atom(key) => {
                let key = key.clone();
                *pos += 1;
                if *pos >= tokens.len() {
                    return Err(SteamError::VdfParse(format!("missing value for `{key}`")));
                }
                match &tokens[*pos].kind {
                    SpanTokenKind::Atom(val) => {
                        let value = VdfEntryValueSpan::String {
                            raw_start: tokens[*pos].raw_start,
                            raw_end: tokens[*pos].raw_end,
                            value: val.clone(),
                        };
                        *pos += 1;
                        entries.push(VdfEntrySpan { key, value });
                    }
                    SpanTokenKind::LBrace => {
                        *pos += 1;
                        let (child_entries, close_brace) = parse_span_block(tokens, pos, true)?;
                        entries.push(VdfEntrySpan {
                            key,
                            value: VdfEntryValueSpan::Object(VdfBlockSpan {
                                close_brace,
                                entries: child_entries,
                            }),
                        });
                    }
                    SpanTokenKind::RBrace => {
                        return Err(SteamError::VdfParse("unexpected `}`".to_string()));
                    }
                }
            }
        }
    }

    if expect_close {
        return Err(SteamError::VdfParse("unclosed `{`".to_string()));
    }
    Ok((entries, 0))
}

fn find_object_span<'a>(entries: &'a [VdfEntrySpan], path: &[&str]) -> Option<&'a VdfBlockSpan> {
    let (first, rest) = path.split_first()?;
    let found = entries.iter().find(|e| e.key.eq_ignore_ascii_case(first))?;
    let VdfEntryValueSpan::Object(block) = &found.value else {
        return None;
    };
    if rest.is_empty() {
        Some(block)
    } else {
        find_object_span(&block.entries, rest)
    }
}

/// Reads `"UseSteamControllerConfig"` for `app_id_key` inside `localconfig.vdf`, if present.
#[must_use]
pub fn read_localconfig_controller_setting(content: &str, app_id_key: &str) -> Option<String> {
    let root = parse_text_vdf(content).ok()?;
    let store = root.iter().find_map(|(k, v)| {
        if k.eq_ignore_ascii_case("UserLocalConfigStore") {
            Some(v)
        } else {
            None
        }
    })?;
    let app_obj = store.get_path(&["Software", "Valve", "Steam", "apps", app_id_key])?;
    app_obj
        .get_str("UseSteamControllerConfig")
        .map(ToString::to_string)
}

/// Surgically sets `"UseSteamControllerConfig"` (`"0"` or `"1"`) for each `(app_id_key, value)` pair
/// inside `UserLocalConfigStore -> Software -> Valve -> Steam -> apps` without altering any other app
/// block, whitespace, or comment in `localconfig.vdf` (`docs/docs/PLAN.md §7`).
pub fn update_localconfig_controller_settings(
    content: &str,
    updates: &[(&str, &str)],
) -> Result<String, SteamError> {
    if updates.is_empty() {
        return Ok(content.to_string());
    }
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    // Deduplicate updates keeping the last desired value per app_key while preserving order.
    let mut deduped: Vec<(&str, &str)> = Vec::new();
    for &(app_key, desired_val) in updates {
        if let Some(pos) = deduped
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(app_key))
        {
            deduped[pos] = (app_key, desired_val);
        } else {
            deduped.push((app_key, desired_val));
        }
    }

    let tokens = tokenize_with_spans(content)?;
    let mut pos = 0;
    let (root_entries, _) = parse_span_block(&tokens, &mut pos, false)?;

    // Collect non-overlapping byte-range edits `(start, end, replacement)`.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut missing_apps: Vec<(&str, &str)> = Vec::new();

    for (app_key, desired_val) in deduped {
        if let Some(app_block) = find_object_span(
            &root_entries,
            &[
                "UserLocalConfigStore",
                "Software",
                "Valve",
                "Steam",
                "apps",
                app_key,
            ],
        ) {
            if let Some(existing) = app_block
                .entries
                .iter()
                .find(|e| e.key.eq_ignore_ascii_case("UseSteamControllerConfig"))
            {
                if let VdfEntryValueSpan::String {
                    raw_start,
                    raw_end,
                    value,
                } = &existing.value
                    && value != desired_val
                {
                    edits.push((*raw_start, *raw_end, format!("\"{desired_val}\"")));
                }
            } else {
                let indent = line_indent_at(content, app_block.close_brace);
                let (insert_at, prefix) =
                    block_insertion_point(content, app_block.close_brace, newline);
                let insertion = format!(
                    "{prefix}{indent}\t\"UseSteamControllerConfig\"\t\t\"{desired_val}\"{newline}"
                );
                edits.push((insert_at, insert_at, insertion));
            }
        } else {
            missing_apps.push((app_key, desired_val));
        }
    }

    if !missing_apps.is_empty() {
        if let Some(apps_block) = find_object_span(
            &root_entries,
            &["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"],
        ) {
            let indent = line_indent_at(content, apps_block.close_brace);
            let (insert_at, prefix) =
                block_insertion_point(content, apps_block.close_brace, newline);
            let mut insertion = String::from(prefix);
            for (app_key, desired_val) in missing_apps {
                insertion.push_str(&format!(
                    "{indent}\t\"{app_key}\"{newline}{indent}\t{{{newline}{indent}\t\t\"UseSteamControllerConfig\"\t\t\"{desired_val}\"{newline}{indent}\t}}{newline}"
                ));
            }
            edits.push((insert_at, insert_at, insertion));
        } else if let Some(steam_block) = find_object_span(
            &root_entries,
            &["UserLocalConfigStore", "Software", "Valve", "Steam"],
        ) {
            let indent = line_indent_at(content, steam_block.close_brace);
            let (insert_at, prefix) =
                block_insertion_point(content, steam_block.close_brace, newline);
            let mut insertion = format!("{prefix}{indent}\t\"apps\"{newline}{indent}\t{{{newline}");
            for (app_key, desired_val) in missing_apps {
                insertion.push_str(&format!(
                    "{indent}\t\t\"{app_key}\"{newline}{indent}\t\t{{{newline}{indent}\t\t\t\"UseSteamControllerConfig\"\t\t\"{desired_val}\"{newline}{indent}\t\t}}{newline}"
                ));
            }
            insertion.push_str(&format!("{indent}\t}}{newline}"));
            edits.push((insert_at, insert_at, insertion));
        } else {
            return Err(SteamError::VdfParse(
                "localconfig.vdf missing UserLocalConfigStore/Software/Valve/Steam path"
                    .to_string(),
            ));
        }
    }

    // Apply edits from end to start so byte offsets remain valid.
    edits.sort_by_key(|(start, end, _)| std::cmp::Reverse((*start, *end)));
    let mut updated = content.to_string();
    for (start, end, replacement) in edits {
        updated.replace_range(start..end, &replacement);
    }

    // Single round-trip syntax verification after all surgical edits.
    let _ = parse_text_vdf(&updated)?;
    Ok(updated)
}

fn block_insertion_point<'a>(text: &str, close_brace: usize, newline: &'a str) -> (usize, &'a str) {
    let line_start = line_start_at(text, close_brace);
    if text[line_start..close_brace].trim().is_empty() {
        (line_start, "")
    } else {
        (close_brace, newline)
    }
}

fn line_start_at(text: &str, byte_pos: usize) -> usize {
    text[..byte_pos].rfind('\n').map_or(0, |i| i + 1)
}

fn line_indent_at(text: &str, byte_pos: usize) -> String {
    let start = line_start_at(text, byte_pos);
    text[start..byte_pos]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_id64_converts_to_id3() {
        assert_eq!(steam_id64_to_id3(76561197960265729), Some(1));
        assert_eq!(steam_id64_to_id3(76561198000000000), Some(39_734_272));
        assert_eq!(steam_id64_to_id3(12345), None);
    }

    #[test]
    fn shortcut_appid_and_long_appid_math_sets_high_bits() {
        let appid = compute_shortcut_appid(r#""D:\Games\Hades\Hades.exe""#, "Hades");
        assert_ne!(appid & 0x8000_0000, 0);
        let long_id = compute_long_appid(appid);
        assert_eq!(long_id & 0xFFFF_FFFF, 0x0200_0000);
        assert_eq!((long_id >> 32) as u32, appid);
    }

    #[test]
    fn parses_loginusers_and_sorts_most_recent_first() {
        let sample = r#"
// Steam loginusers snapshot
"users"
{
    "76561198000000001"
    {
        "AccountName"   "alt_user"
        "PersonaName"   "Alt \"Player\""
        "MostRecent"    "0"
        "Timestamp"     "1700000100"
    }
    "76561198000000002"
    {
        "AccountName"   "main_user"
        "PersonaName"   "Main Player"
        "MostRecent"    "1"
        "Timestamp"     "1700000200"
    }
}
"#;
        let users = parse_loginusers(sample).expect("valid loginusers.vdf");
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].account_name, "main_user");
        assert_eq!(users[0].steam_id3, 39_734_274);
        assert!(users[0].most_recent);
        assert_eq!(users[1].persona_name, r#"Alt "Player""#);
        assert_eq!(users[1].steam_id3, 39_734_273);
    }

    #[test]
    fn shortcuts_binary_vdf_roundtrips_with_extra_user_fields() {
        let mut existing = SteamShortcut::new_managed(
            0x9123_4567,
            "User Custom Game",
            r#""C:\Games\User\Game.exe""#,
            r#""C:\Games\User""#,
            "",
            "--windowed",
        );
        existing.tags = vec!["Favorites".to_string(), "RPG".to_string()];
        existing.extra_fields = vec![(
            "CustomUserFlag".to_string(),
            BinaryVdfValue::String("keep-me".to_string()),
        )];

        let warp_game = SteamShortcut::new_managed(
            compute_shortcut_appid(r#""D:\Games\Việt\Game.exe""#, "Tựa Game Việt"),
            "Tựa Game Việt",
            r#""D:\Games\Việt\Game.exe""#,
            r#""D:\Games\Việt""#,
            r"D:\Warp\data\cache\art\123_icon.png",
            "",
        );

        let bytes = serialize_shortcuts_vdf(&[existing.clone(), warp_game.clone()]);
        let parsed = parse_shortcuts_vdf(&bytes).expect("roundtrip shortcuts.vdf");
        assert_eq!(parsed, vec![existing, warp_game]);

        let reserialized = serialize_shortcuts_vdf(&parsed);
        assert_eq!(bytes, reserialized);

        // Valve Steam writes a trailing `0x08` end-of-map byte at root EOF; verify it is present and parses.
        assert_eq!(bytes.last(), Some(&0x08));
        let parsed_eof = parse_shortcuts_vdf(&bytes).expect("parse trailing root 0x08");
        assert_eq!(parsed_eof, parsed);
    }

    #[test]
    fn localconfig_surgical_update_changes_only_target_app_block() {
        let original = concat!(
            "\"UserLocalConfigStore\"\n",
            "{\n",
            "\t\"Software\"\n",
            "\t{\n",
            "\t\t\"Valve\"\n",
            "\t\t{\n",
            "\t\t\t\"Steam\"\n",
            "\t\t\t{\n",
            "\t\t\t\t\"apps\"\n",
            "\t\t\t\t{\n",
            "\t\t\t\t\t\"730\"\n",
            "\t\t\t\t\t{\n",
            "\t\t\t\t\t\t\"LastPlayed\"\t\t\"1700000000\"\n",
            "\t\t\t\t\t\t\"UseSteamControllerConfig\"\t\t\"1\"\n",
            "\t\t\t\t\t}\n",
            "\t\t\t\t\t\"2147483649\"\n",
            "\t\t\t\t\t{\n",
            "\t\t\t\t\t\t\"UseSteamControllerConfig\"\t\t\"1\"\n",
            "\t\t\t\t\t}\n",
            "\t\t\t\t}\n",
            "\t\t\t}\n",
            "\t\t}\n",
            "\t}\n",
            "\t\"friends\"\n",
            "\t{\n",
            "\t\t\"PersonaName\"\t\t\"Untouched\"\n",
            "\t}\n",
            "}\n"
        );

        let updated = update_localconfig_controller_settings(
            original,
            &[("2147483649", "0"), ("2147483999", "0")],
        )
        .expect("surgical update");

        // App 730 and friends section must remain untouched!
        assert!(updated.contains("\"730\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1700000000\"\n\t\t\t\t\t\t\"UseSteamControllerConfig\"\t\t\"1\""));
        assert!(updated.contains("\"PersonaName\"\t\t\"Untouched\""));
        assert_eq!(
            read_localconfig_controller_setting(&updated, "2147483649").as_deref(),
            Some("0")
        );
        assert_eq!(
            read_localconfig_controller_setting(&updated, "2147483999").as_deref(),
            Some("0")
        );
        assert_eq!(
            read_localconfig_controller_setting(&updated, "730").as_deref(),
            Some("1")
        );
    }
}
