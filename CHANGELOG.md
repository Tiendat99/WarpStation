# Changelog

All notable changes to **WarpStation** are documented in this file.

## [v1.2.0] — 2026-12-25

### Highlights & New Features
- **Accurate SDR Colorimetry & Real Windows HDR10 Gating:**
  - Switched SDR streaming end-to-end to **BT.709 Limited/Studio range (`16–235`)** across `D3D11VideoConverter` (`DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709` + legacy bitfield fallback), Media Foundation HW MFT (`MFNominalRange_16_235`), and Android `MediaCodec` (`MediaFormat.COLOR_RANGE_LIMITED`) to eliminate washed-out/mismatched colors across NVENC/AMF/QSV and OLED Android decoders.
  - Added `warp_win::watchdog::is_output_hdr_active()` (`DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO` over `QDC_ONLY_ACTIVE_PATHS`, fail-safe `false`) so HDR10 (`BT.2020 PQ`) is negotiated **only** when Windows HDR is genuinely active **and** Android's new `enableHdr` toggle (default `false`) is enabled.
- **Visible Hardware Cursor (3 Root Causes Fixed):**
  - Added `ControlMessage::PointerShape` (`shape_id`, `width`, `height`, `hotspot_x`, `hotspot_y`, `bgra_hex`) over reliable TLS so ≥4 KB cursor bitmaps are never truncated by UDP MTU, while keeping position-only updates on UDP (`ByteArray(65535)` receive buffer).
  - Added `CaptureStatus::PointerOnly(PointerUpdate)` so DXGI emits cursor updates even when `AccumulatedFrames == 0`, and polled `query_host_cursor_snapshot()` inside `WgcCapturer`.
  - Added `FallbackVectorCursor` on Android so the Trackpad pointer is never invisible even when host cursor bitmaps are absent or invalid.
- **Rebuilt Direct Touch & 1-Tap HUD Mode Switching:**
  - Rebuilt `DirectTouchHandler` to match the Windows touchscreen model: 1-finger tap = Left Click, `450ms` long-press + haptic = Right Click, **1-finger swipe = inertia scroll**, **double-tap & drag = left-click hold drag**, 2-finger swipe = inertia scroll, 2-finger pinch = `Ctrl+Wheel` zoom.
  - Added a 1-tap `Direct / Trackpad / Pad` mode pill in the `StreamActivity` top-right HUD and backup SharedPreferences keys (`touch_mode_backup`, `focus_enabled_backup`) so `touchMode` and `focusEnabled` survive malformed settings recovery.
- **Violet × Emerald Bento UI, Dark/Light Mode & WCAG AA Contrast:**
  - Added dynamic `ThemeMode` (`Dark` / `Light`, default `Dark`) on both PC GPUI (`config.rs`, `gui/theme.rs`) and Android Compose (`ClientPrefs.kt`, `WarpTheme.kt`) with 1-click **Light / Dark** toggles synced hex-for-hex.
  - Rebuilt PC Home into a **Bento Dashboard** (`station_view.rs`) featuring Hero Showcase (`SDR BT.709 Limited` / `HDR10 Active` badge), **Focus Mode DPI** (`100 / 125 / 150 / 175%`), and **Device & Network / QR / Firewall** cards.
  - Simplified primary navigation to a minimalist **3-tab** layout on both platforms (`Home · Library · System` on PC with `LinkQr`/`SteamSync` 1-click reachable; `Station · Vault · Settings` on Android with `Dock` reachable from the PC button), and surfaced a prominent **Focus Mode Hero Card** on Android Home & Settings.
  - Audited and fixed Dark/Light contrast across PC and Android: always-white QR background (`#FFFFFF`), hero dark scrims applied only over loaded artwork, `OnAccent` (`#FFFFFF`) text/icons on colored buttons (replacing inverted `Background` tint across 14 Android call sites), `OnDarkScrim` (`#F5F3FF`) on dark HUD/Pad overlays, and WCAG AA token calibration.
- **Redesigned `Framed Prism` Gaming Icon:**
  - Replaced Windows (`warpstation_logo.svg`, `app_icon_256.png`, `warpstation.ico`, `tray_ready_64.png`, `tray_streaming_64.png`) and Android (`ic_launcher_{background,foreground,monochrome}.xml`, all `mipmap-*` PNGs) icons with the selected `Framed Prism` design.

### Reliability & Crash Hardening
- **Android `CrashGuard`:** Added global `UncaughtExceptionHandler` (`debug/CrashGuard.kt`) persisting crashes to `filesDir/logs/last_crash.txt` with an in-app viewer/clear card in Settings, plus guarded `startActivity` and `performHapticFeedback` calls.
- **PC GPUI `safe_worker`:** Added `gui/safe_worker.rs` (`spawn_guarded` with `catch_unwind` + `validate_image_buffer`) wired into GUI background workers and image decoding in `gui/mod.rs` and `gui/theme.rs`.

## [v1.1.0] — 2026-12-25

### Highlights & New Features
- **Accurate Streaming Colorimetry (`SDR` & `HDR10`):**
  - Switched SDR PC → Android pipeline end-to-end to **BT.709 Full-range (`0–255`)** across `D3D11VideoProcessor` (`DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709` with legacy fallback), Media Foundation HW MFT (`MF_MT_VIDEO_PRIMARIES`, `TRANSFER_FUNCTION`, `YUV_MATRIX`, `NOMINAL_RANGE`), and Android `MediaCodec` (`COLOR_STANDARD_BT709` / `COLOR_TRANSFER_SDR_VIDEO` / `COLOR_RANGE_FULL`).
  - Kept HDR10 spec-compliant (`BT.2020`, `ST.2084 PQ`, Limited `16–235`) end-to-end.
- **Smooth Laptop-like Trackpad & Direct Touch Mode:**
  - Upgraded **Trackpad** mode with cursor acceleration, momentum/inertia scrolling (`postOnAnimation`), double-tap-and-drag, 2-finger pinch-to-zoom (`Ctrl+Wheel`), and 3-finger tap/swipe gestures (`Win+Tab`, `Win+D`, `Alt+Tab`, `Alt+Shift+Tab`).
  - Added **Direct Touch** mode (`TouchInputMode.DIRECT_TOUCH`) with absolute `0..65535` cursor mapping, drag, `450ms` long-press right-click + haptic tick, and 2-finger scroll/pinch.
  - Removed `MOUSEEVENTF_VIRTUALDESK` for absolute mouse injection in `sendinput.rs` so touch coordinates map accurately to the streamed primary/FOCUS display.
- **Esports Gaming Icon Redesign:**
  - Redesigned `warpstation_logo.svg` (sharp hexagonal shield, symmetric gamepad, warp play prism, speed fins in cyan `#38BDF8` & mint `#34D399` on `#07090F`).
  - Regenerated seamless 4x-supersampled Windows icons (`app_icon_256.png`, `tray_ready_64.png`, `tray_streaming_64.png`, multi-size `warpstation.ico`) and Android adaptive/monochrome launcher drawables & all `mipmap-*` PNGs.
- **FOCUS Virtual Display Auto-DPI Scaling (`150%` Default):**
  - Added configurable `focus_dpi_scale_percent` (`100 / 125 / 150 / 175 / 200%`, default `150%`) in Windows Host Settings (EN/VI).
  - Applies **only** when a dedicated `IddCx` virtual display is active (never on `SoftFocusFallback` physical monitors); snapshots prior DPI and restores it on clean teardown and out-of-process `--guardian` crash rollback.
- **Non-Steam Direct Launch Bug Fix:**
  - Fixed a bug where non-Steam `.exe` games with a non-zero `long_app_id` mistakenly launched Steam (`steam://rungameid/`). Extracted testable `resolve_launch_action()` gated on `launch_via_steam` with unit coverage.

### Reliability & Quality Hardening
- **Windows Host (`host-rust`):** Cached `ChaCha20Poly1305` cipher instance; hybrid `HighResTimer::sleep` pacing; per-connection `owner_socket_id`; measured FPS telemetry; snapshot perf-tuner GUIDs; `virtual_gdi_name` tracking; guardian `teardown_vdd_by_kind_name`; 64-bit EA storefront roots & Unicode-safe deduplication; `enable_power_plan_tweak` and `opt_in_vigem` defaulting to `false`.
- **Android Client (`client-android`):** Multi-IP connection & reconnect racing; `lastActiveHostUuid` & `ensureGameDetailArtwork`; `selectBestRefreshMode()`; `HEARTBEAT_ACK_TIMEOUT_MS`; `updateOutputSurface` & HDR colorMode; `QuickMenuOverlay` Right Stick / D-Pad / L3 / R3; `GamepadInputMapper` digital L2/R2, trigger deadzone, per-slot chord, and 5th-controller fix; decoder blacklist & stall watchdog; audio focus & format-change handling; `rttUs`, `droppedStaleFrames`, and EMA decode time metrics.
- **Persistent Android Release Signing:** Repository `ANDROID_KEYSTORE_*` secrets are now enabled starting with **`v1.1.0`**. *(Users upgrading from `v1.0.1` need to uninstall `v1.0.1` once before installing `v1.1.0`; all future releases update seamlessly in place.)*

## [v1.0.1] — 2026-12-22

### Security & Dependency Hardening
- **Cleared all 4 Dependabot alerts (`host-rust/Cargo.lock`):**
  - Upgraded `zip` from `2.6.1` to `9.10.0` (fixes critical Zip Cloaking parser differential, high symlink-target memory issue, and medium AES HMAC bypass; merged via PR #26).
  - Upgraded `tray-icon` from `0.19.3` to `0.28.0` (`default-features = false`, `muda 0.22.3`), completely removing `glib 0.18.5` (medium `VariantStrIter` unsoundness) and `gtk` from `Cargo.lock`.
- **Explicit Win32 Feature Declaration:** Added `Win32_Globalization` explicitly to `warp-app/Cargo.toml` (no longer implicitly pulled via transitive feature unification).
- **Android Version Parity:** Bumped `versionCode` `5 → 6`, `versionName` `"1.0.0" → "1.0.1"`.
- **Social Preview Banner:** Added `docs/images/social-preview.png` (`1280×640`) matching WarpStation visual tokens.

## [v1.0.0] — 2026-12-21

### Final Release Highlights
- **Full Line-by-Line Audit & Security / Reliability Hardening:**
  - **Control Auth & Session Ownership (`warp-app`):** Gated all post-pairing control commands and telemetry/rumble/clipboard pushes on authenticated paired identity; tracked `owns_session_id` per socket so unrelated disconnects never pause live streams; atomic single-use QR token consumption with attempt cap; stop-before-start session binding preventing UDP `EADDRINUSE`.
  - **Windows Host & Streaming Pipeline (`host-rust`):** Fixed System Tray event delivery (forwarding `TrayIconEvent`/`MenuEvent` through channels); gated gamepad navigation on active window focus; fixed `D3D11VideoProcessor` per-frame COM refcount leak; fixed `MFShutdown` drop order UAF and async `MEError`/adapter-LUID handling; fixed `isolate_single_virtual_path` explicit GDI/adapter match; fixed infinite Steam restart loop when `localconfig.vdf` is missing & duplicate shortcut entries; wrapped WASAPI async activation state in `Arc`; preserved original `.warp.bak` hash and real game PID in `shim_backend`; real seqlock + reconnect cooldown in `warp-xinput-shim`; fail-closed online VDD SHA-256 verification; replaced sub-ms `thread::sleep` with `AdaptivePacer::compute_offsets`; clamped RS(255) large I-frames; ZIP-bomb caps & HTTPS checks in `updater.rs`; Win32 clipboard leak/wipe fix; panic-hook `Once` + `try_lock`.
  - **Android Client (`client-android`):** Atomic `_state.update {}` mutations; safe `StreamActivity` shutdown/abort guards, transient `surfaceDestroyed` preservation, cutout-only padding, touch-blocking reconnect scrim, and Retry UI; fail-closed APK signing-certificate verification; `LowLatencyVideoDecoder` buffer/keyframe/IDR/ladder fixes; runtime JCA `ChaCha20-Poly1305` (API 28+); cached `ReedSolomonGf256` with completed-frame ring & real `unrecoveredFrames`/RTT telemetry; `TouchTrackpadHandler` `ACTION_POINTER_UP`/`ACTION_CANCEL`; `GyroAimController` `ROTATION_270`; `HapticsController` controller cancel; `GamepadInputMapper` disconnect pruning & `AtomicReferenceArray`; KB-bounded downsampling `ArtworkBitmapCache`; `QrScannerSheet` `unbindAll()`, stride fix, flashlight, and permanent-deny settings CTA.
- **Minimal, Friendly UX/UI & OS Locale Auto-Detect:**
  - Defaults automatically to the OS display language (`Vietnamese` when system locale is `vi`, `English` otherwise) on both Windows Host and Android Client.
  - Moved all Android UI copy to `res/values/strings.xml` + `res/values-vi/strings.xml` with live in-app switching (`ProvideWarpLanguage`).
  - Removed duplicate CTAs, remaining technical jargon, and ambiguous labels; added confirm dialogs (Unpair PC, Quit Game), empty-search states with clear buttons, `>= 48dp` touch targets, WCAG AA `TextMuted`, `Escape`/caret fixes on PC inputs, and neutral gamepad reset on `VirtualGamepadOverlay` dispose.
  - Enabled `isShrinkResources = true` and enum R8 keep rules for compact, safe Android release builds.
- **Repository Cleanup & Release Engineering:**
  - Moved `PLAN.md` to `docs/PLAN.md` for a minimal repository root.
  - Removed orphaned `assets/icons/ui_doctor.png`, added official `assets/fonts/OFL.txt` (`SIL OFL-1.1`), removed unused dependencies/dead code (`sha2`, `HelloAckMeta`, `write_control_frame`, `read_control_frame`, `performPinPairing`, `FocusVisor`, `probeNow`, etc.).
  - Updated `THIRD_PARTY_NOTICES.md` (`gpui`/`gpui_platform`/`crc32fast`/`OFL.txt`), `SECURITY.md`, `CONTRIBUTING.md`, `docs/{SIGNING,architecture,protocol}.md`, `.gitignore`, `README.md`.
  - Fixed `CARGO_TARGET_DIR` handling across `warp-app/build.rs`, `scripts/build-host.ps1`, and `scripts/package-release.ps1`; disabled `auto_sync_on_startup` and removed hardcoded `language = "vi"` in packaged default configs; fixed `release.yml` version fallback and `$stArgs`; added `doctor --json` smoke test to `ci.yml`.

## [v0.4.0] — 2026-12-21

### Highlights
- **PC Host Anti-Freeze & Anti-Crash Hardening (GPUI `0.3.0`):**
  - Added rotating file logger (`data/logs/app.log`, 2 MB cap) and panic hook (`data/logs/crash.log` with thread/location/backtrace) plus a Win32 error dialog fallback when GUI startup fails.
  - Moved `collect_doctor_report()` off the STA UI thread onto a dedicated background MTA thread (`warp-doctor-mta`) and removed mid-session `SetProcessDpiAwarenessContext` mutation.
  - Moved all `rfd::FileDialog` prompts, `write_vdd_settings_xml()`, and full artwork / SGDB thumbnail image decoding onto worker threads.
  - Switched `HostTray` to a single persistent instance (`Once` event registration + in-place `set_language()`) and added `Local\WarpStationShowWindowEvent` so reopening `warp-station.exe` wakes a tray-minimized window.
  - Added single-flight scan coalescing (`scan_in_flight` + `pending_rescan`), disabled silent Steam auto-shutdown on launch (`auto_sync_on_startup: false` default), throttled `LinkQr` redraws to `1 Hz`, capped concurrent TLS client threads (`16`), and removed `.expect(...)` from `IconAtlas::load()`.
  - Hardened VDD IPC with `WaitNamedPipeW` timeout (`1500ms`) for `MTTVirtualDisplayPipe`, streaming downloads with `ureq` timeouts, and detailed error logging.
- **Playnite-Inspired Non-Steam Game Discovery & Manual Add:**
  - Added `warp-steam::storefronts` (`GameSource`, `GameLaunchSpec`) discovering **Steam Native** (`libraryfolders.vdf` + `appmanifest_*.acf`, excluded from non-Steam `.exe` scanning), **Epic Games** (`*.item`), **GOG Galaxy** (Registry), **Xbox / Game Pass** (`MicrosoftGame.config`), **Ubisoft Connect**, **EA App / Origin**, **Battle.net**, and **Riot Games** (`RiotClientInstalls.json`) with priority deduplication.
  - Added `warp-win::lnk` (`IShellLinkW` + `IPersistFile`) `.lnk` shortcut resolution.
  - Added a **`+ Thêm game` / `+ Add Game`** slide-over drawer in PC Library supporting `.exe`, `.lnk`, or launcher URIs (`epic://`, `uplay://`, `shell:AppsFolder\...`) with custom launch arguments, source badges, and delete controls for manual entries.
  - Updated startup scan ordering to run after `DoctorFinished` resolves `steam_path` and always skip `\steamapps\common` paths from raw `.exe` crawling.
- **Aspect-Ratio Protection & FOCUS-Gated `FILL`:**
  - `FocusDisplaySession::is_virtual_display_active()` now accurately reports `true` only when a dedicated `IddCx` virtual display is active (fixing false `focus_active` reporting in fallback mirror mode).
  - Added `fit_dimensions_preserving_aspect()` on the Host (`session.rs`) so mirroring a physical PC monitor locks both `StartSessionAck` and the D3D11/MF encoder to the monitor's exact aspect ratio (no horizontal stretching on wider phones).
  - Android `StreamActivity` strictly enforces `FIT` when `!focusActiveState`, gating `FILL` (and `STRETCH`) to FOCUS Mode with a dedicated GPU virtual display; updated `QuickMenuOverlay` and `SettingsScreen` labels/warnings.
- **Android Responsive UI Fixes:**
  - Converted non-wrapping `Row` groups of buttons, pills, and `FilterChip`s to `FlowRow` with `maxLines = 1, softWrap = false` and proper `weight(1f)`/`Ellipsis` across `SettingsScreen`, `StreamTuneSheet`, `QuickMenuOverlay`, `HostsScreen`, `LibraryScreen`, `GameDetailSheet`, and `ConsoleShell` (fixing narrow portrait `360dp` bottom nav and compact landscape footer).
- **Minimalist Adaptive App Icon & Tactile Game-Like UX:**
  - Redesigned the WarpStation icon as a minimalist cyan-to-mint open orbital ring + rounded play/warp chevron on deep void `#07090F`.
  - Fixed Android corner clipping by keeping the adaptive vector foreground well inside the `66dp` circular safe zone, removing the inner background box, adding `ic_launcher_monochrome.xml`, and regenerating `mipmap-mdpi..xxxhdpi` + `app_icon_256.png` / `tray_*_64.png` / multi-size `warpstation.ico`.
  - Added explicit Win32 `WM_SETICON` (`ICON_BIG` / `ICON_SMALL`) on the GPUI `WarpStation` HWND so Windows taskbar, Alt-Tab, and titlebar show the crisp new icon.
  - Added game-like micro-interactions: hover glow shadows, active press feedback, focused `▶` badge, carousel dots & `‹`/`›` arrows on PC GPUI; spring press bounce + haptic clicks (`warpTactileClick`), breathing `OrbitalPulseDot`, subtle nebula breath backdrop, Hero `Crossfade`, and directional `AnimatedContent` tab transitions on Android.

## [v0.3.0] — 2026-12-21

### Highlights
- **Native GPUI Windows Host Console (`gpui 0.3.0`):**
  - Replaced `eframe`/`egui` completely with a custom frameless DirectX 11 **GPUI** console synced 1:1 with Android Jetpack Compose (`#07090F` void canvas, `#34D399` phosphor mint, `#38BDF8` ion cyan).
  - 5 clean tabs (`Trang chủ` / `Home`, `Thư viện` / `Library`, `Kết nối` / `Connect`, `Steam`, `Cài đặt` / `Settings`), keyboard & XInput gamepad navigation (`gamepad_nav.rs` via dynamic `xinput1_4.dll` / `xinput9_1_0.dll`), and `QuitMode::Explicit` System Tray minimize/reopen (`0%` GPU when closed to tray).
- **100% QR-Only Pairing & Open-and-Play UX:**
  - Removed all manual IP/Port entry, 6-digit PIN UI, and Paste QR URI flows on both Windows and Android.
  - Android auto-reconnects to the last paired PC (or opens straight into the responsive CameraX QR scanner when unpaired); mDNS/UDP discovery runs silently only to refresh changed LAN IPs of paired PCs.
  - Built-in `Steam Big Picture` and `Windows Desktop` quick launch cards alongside the auto-scanned game shelf.
- **Minimal Gamer-Friendly UI Overhaul (PC & Android):**
  - Removed technical jargon across every visible screen (`AppID`, raw `.exe` paths, `TLS 1.3`, raw UUID/LAN IP pills, `Dry-Run Diff`, `GPU Adapters`, `WASAPI Loopback`, `QWAVE`, `SHA-256`, `vdd_settings.xml`, `WARP-BOY // OS`, `Zero IP`, `Instant Resume`, `UAC/LOCK`, `IDR`, `Telemetry Pill`, `Low Latency`/`VSYNC`).
  - Unified Vietnamese & English copy across PC GPUI, Windows System Tray menu, Android Compose UI, `WarpClientController` status banners, and `InStreamQuickMenuOverlay`.
- **Streaming & Display Completeness:**
  - 1-click online VDD provisioning (`provision_online_vdd` with SHA-256 verification) + named-pipe/IOCTL hot-control (`MTTVirtualDisplayPipe` / `SudoVda` / `ParsecVda`).
  - Decoupled `PointerUpdate` hardware cursor over UDP AEAD + Android overlay bitmap rendering.
  - `GamepadToKbMouseMapper` (`ControllerMode::SendInputKbMouse`) and dynamic `OptionalViGemAdapter`.
  - 15-second seamless reconnect loop inside Android `StreamActivity`.
- **Stability & QA Fixes:**
  - Fixed Android Kotlin `Long` overflow on Rust `u64` `long_app_id` values with bit 63 set (`UnsignedLongAsLongSerializer`).
  - Fixed potential duplicate `steam_big_picture` Compose key crash when Steam is installed on PC (`distinctBy { it.gameId }`).
  - Replaced single `worker_rx` with multi-producer channel + `active_workers` counter in PC GPUI so concurrent background jobs never drop each other, and prevented stale SteamGridDB results when switching inspected games.
  - Fixed Android rotation re-opening the QR Scanner and added responsive landscape reticle sizing + full-width `SettingsCard` alignment.
  - Fixed `scripts/package-release.ps1` PowerShell hashtable splatting & exit-code propagation, plus `.github/workflows/release.yml` default `config.toml` keys.

## [v0.2.0] — 2026-12-14

### Highlights
- **WARP-BOY // ORBITAL CONSOLE Identity & Complete Icon Pack:**
  - Added bespoke `assets/icons/` SVG, Windows `.ico` embedded via `winresource`, 256×256 window icon, 64×64 Ready/Streaming tray icons, 10 UI icon textures, Android Adaptive Icon (`mipmap-anydpi-v26`), mipmaps (`mdpi`–`xxxhdpi`), and Compose `WarpIcons` vector set.
- **Instant QR Pairing (`warpstation://pair/v1`):**
  - Multi-IP LAN/VPN QR generator (`qrcode`) on Windows Host with 120s rotating ephemeral token & HMAC-SHA256 TLS proof alongside 6-digit PIN and mDNS fallbacks.
  - CameraX + ZXing offline QR scanner (`QrScannerSheet`) and parallel IP probing on Android.
- **SteamGridDB (`steamgriddb.rs`) Auto-Artwork & Server Fixes:**
  - 3-tier artwork pipeline: Local overrides -> SteamGridDB API v2 (optional free key + interactive slot picker) -> keyless Steam Store Search CDN fallback -> Orbital Game-Boy procedural 5-image generator.
  - Implemented `ControlMessage::GetArtwork`, genuine `art_sha256` cache-busting metadata, Android on-disk image caching (`Poster`/`Grid`/`Hero`/`Logo`), and fixed game launch resolution via `long_app_id` / `exe_path`.
- **Steam Console UX/UI Redesign:**
  - **Windows Host (`eframe`/`egui`):** Left Orbital Nav Rail, Station Home hero + linked devices strip, clean Poster Vault + slide-over Game Inspector drawer, Link QR Terminal, and responsive full-width Settings & Doctor cards.
  - **Android Client (Compose):** Adaptive `ConsoleShell` (Landscape Orbital Rail & Portrait Floating Pill Bar with controller `L1`/`R1`/`Y` navigation), SteamOS-inspired `ConsoleHomeScreen` (Hero + Logo + Horizontal Shelf + Controller Hint Bar), `StreamTuneSheet`, and `GameDetailSheet`.
- **Zero-Terminal Execution & Portable Standalone ZIP:**
  - Compiled `warp-station.exe` under Windows GUI subsystem (`IMAGE_SUBSYSTEM_WINDOWS_GUI = 2`) with `AttachConsole` restricted to explicit CLI flags (`doctor`/`--help`), `CREATE_NO_WINDOW` across background spawns, pure-Rust `zip` extraction for VDD archives, and single-instance focus mutex.
  - Packaged Windows releases as `warp-station-windows-x64.zip` (`WarpStation/` containing `warp-station.exe`, `README.txt`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, `windows-sig.txt`, `SHA256SUMS.txt`, and pre-seeded `./data/config.toml`).
- **GitHub Releases Self-Update (PC & Android) + Remote PC Update Trigger:**
  - Verifies latest `Tiendat99/WarpStation` release digests against `SHA256SUMS.txt` on both platforms; supports atomic `--apply-update` binary swap (preserving `./data/`) on Windows, `FileProvider` APK installer on Android, and authenticated `CheckHostUpdate` / `TriggerHostUpdate` / `HostUpdateStatus` control messages from Android to Windows.

## [v0.1.0] — Initial Release
- Initial clean-room Dual-App monorepo (`host-rust` + `client-android`), `warp-proto` / `:core-proto` (`TLS 1.3` + `UDP ChaCha20-Poly1305 AEAD` + `Reed-Solomon FEC`), Steam VDF auto-sync + 20 rolling SHA-256 backups, embedded `x64`/`x86` `warp-xinput-shim`, `DXGI`/`WGC` + `MF HW MFT` + `WASAPI`/`Opus`, `FOCUS` Display Negotiation, and low-latency Android `MediaCodec`/`AudioTrack`/Gamepad streaming.
