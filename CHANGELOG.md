# Changelog

All notable changes to **WarpStation** are documented in this file.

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
