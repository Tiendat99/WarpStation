# Architecture Overview

See [PLAN.md](PLAN.md) for the complete Final Version (`v1.0.0`) specification.

## Dependency Graph

### Windows Host (`host-rust/`)

```text
warp-app
├── warp-proto         (Phase 1+: wire framing, ChaCha20-Poly1305 AEAD, Reed-Solomon FEC, pacing, qWave QoS)
├── warp-win           (Phase 0–3: Registry, OS/driver inspector, PE/IAT & icon extractor, process tracker, power tuner, guardian watchdog)
├── warp-steam ──▶ warp-win (Phase 0–2+: VDF binary/text round-trip, scanner, procedural art, backup/restore, safe auto-sync)
├── warp-stream        (Phase 0–3: probe + DXGI/WGC capture, D3D11/MF HW encode, WASAPI/Opus, FOCUS display, input backends)
│   ├── warp-proto
│   ├── warp-win
│   └── warp-xinput-shim (Shared Memory IPC `Local\WarpStationPad_<slot>`)
└── [embedded build artifacts]: `warp_xinput_shim.dll` (`x86_64` & `i686`)
```

### Phase 0–3 Module Boundaries

- `warp-win::lnk` — Windows `.lnk` Shell Link resolver (`IShellLinkW` + `IPersistFile`).
- `warp-win::registry` — Read-only Steam & storefront Registry discovery (`SteamPath` / `InstallPath`, `read_hklm_string`, `enum_hklm_subkeys`, `ActiveProcess/pid`, `RunningAppID`, `Apps/*/Running`).
- `warp-win::inspector` — Read-only OS & driver inspection (`TokenElevation`, `HwSchMode` HAGS, `OverlayTestMode` MPO, `QWAVE` SCM service, active Power Scheme, `WLAN` interfaces & background scan status, `ViGEmBus`, `IddCx` VDDs).
- `warp-win::pe` — PE32/PE32+ import/engine/anti-cheat inspection (`CompatibilityClass`) and highest-resolution `RT_GROUP_ICON` RGBA extraction (`pelite` + `ico`).
- `warp-win::network` — LAN/VPN IPv4 address enumeration and Wake-on-LAN MAC discovery (`enumerate_host_network`).
- `warp-win::process` — Multi-layer Steam & running game detection, `Local\WarpStationSyncMutex`, `acquire_single_instance_or_focus` with `Local\WarpStationShowWindowEvent` tray wake, `command_no_window` (`CREATE_NO_WINDOW`), graceful `steam.exe -shutdown` / `-silent`, and user-scope Start-with-Windows (`HKCU\...\Run`).
- `warp-win::power` & `warp-win::watchdog` — `OsPerfTunerGuard` (`MmcssThreadGuard`, `timeBeginPeriod(1)`, `PROCESS_POWER_THROTTLING`), `is_output_hdr_active()` (`DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO` real HDR gating), Write-Ahead `active_shims.json` & `active_focus_snapshot.json`, out-of-process `guardian --parent-pid <pid>` recovery, and `Ctrl+Alt+Shift+R` panic hotkey.
- `warp-xinput-shim` — Zero-driver x64 & x86 XInput DLL (`XInputGetState`..`@103` `XInputGetStateEx`) bridging game calls to Shared Memory + passthrough to System32.
- `warp-steam::vdf` — `loginusers.vdf` (`SteamID3`), lossless binary `shortcuts.vdf` round-trip, AppID/LongAppID math, and surgical span-preserving `localconfig.vdf` updates.
- `warp-steam::storefronts` — Playnite-inspired multi-storefront discovery (`SteamNative`, `Epic`, `Gog`, `XboxGamePass`, `Ubisoft`, `EaApp`, `BattleNet`, `Riot`) with `GameLaunchSpec` and priority deduplication, keeping native Steam libraries out of `shortcuts.vdf`.
- `warp-steam::scanner` — Auxiliary `.exe` filtering, folder scoring, local art lookup, and `notify` directory watcher.
- `warp-steam::steamgriddb` — SteamGridDB API v2 autocomplete/grids/heroes/logos client (`Bearer` key optional) + keyless Steam Store Search CDN fallback + title sanitizer (`clean_game_title`).
- `warp-steam::artwork` — 3-tier artwork resolver (`ensure_game_artwork_with_options`, `apply_artwork_bytes_for_slot`) plus Zero-API-Key procedural 5-image Steam Grid generator (`<id>p.png`, `<id>.png`, `_hero.png`, `_logo.png`, `_icon.png`) with embedded `BeVietnamPro-Medium.ttf`.
- `warp-steam::backup` & `warp-steam::sync` — Rolling 20-snapshot SHA-256 backups + 1-Click Restore, ownership manifest (`state.json`), Dry-Run Diff Preview, and diff-guarded safe background sync.
- `warp-stream::{capture, encode, audio, display, input, probe}` — Read-only capability probing plus `DXGI`/`WGC` capture (`CaptureStatus::PointerOnly` + `query_host_cursor_snapshot()`), `D3D11VideoConverter` (`NV12`/`P010`, BT.709 Limited `16–235` SDR & BT.2020 PQ Limited HDR10), `Media Foundation` Async HW MFT (`MFNominalRange_16_235` SDR), 3-tier `WASAPI` + static `Opus` (`N-1` + In-Band FEC), `DisplayNegotiator` + `FocusDisplaySession` (online SHA-256 VDD provisioning, VDD-only DPI auto-scaling with snapshot/rollback via `DISPLAYCONFIG_DEVICE_INFO_*_DPI_SCALE`, named-pipe/IOCTL hot-control + pure-Rust `zip` extraction), `GamepadToKbMouseMapper`, optional opt-in `OptionalViGemAdapter`, and `GamepadBackend`/`SendInputInjector` (primary/FOCUS-scoped absolute coordinate mapping).
- `warp-app` — Portable `./data/` config (`config.rs`, `ThemeMode`, `ManualGameEntry`, `focus_dpi_scale_percent`, `enable_power_plan_tweak`, `opt_in_vigem`), rotating `app.log` / panic `crash.log` (`logger.rs`), `windows_subsystem = "windows"` zero-terminal entrypoint + `AttachConsole` CLI (`doctor`, `guardian`, `apply-update`), `updater.rs` GitHub Releases self-updater (`SHA256SUMS.txt` verified), TLS 1.3 QR-Only Pairing/Control (`PointerShape` queue) + UDP AEAD streaming server (`server/`, `resolve_launch_action`, `owner_socket_id`, capped TCP clients, aspect-preserving `fit_dimensions_preserving_aspect`), and native DirectX 11 **`gpui 0.3.0`** console UI (3-tab primary nav, Violet × Emerald Dark/Light theme, Bento Home `station_view.rs`, `safe_worker.rs` panic-guarded workers & image-buffer validation, background MTA `doctor`, async `rfd`/artwork workers, `WM_SETICON` HWND icon, persistent `HostTray::set_language`, manual game drawer, hover glow & carousel controls).

### Android Client (`client-android/`)

```text
:app               (3-tab primary Console: Violet × Emerald Dark/Light ThemeMode, Focus Mode Hero, enableHdr, CrashGuard diagnostics, Framed Prism icon, QrScannerSheet, GitHubReleaseUpdater, NsdManager, DisplayProfileProbe, StreamActivity with FallbackVectorCursor, 1-tap mode pill, FIT-locked mirroring & FOCUS-gated FILL)
├── :core-proto    (mDNS/WoL, QrPairingPayload, TLS 1.3 Control & PointerShape + Self-Update protocol, ChaCha20-Poly1305 AEAD, Reed-Solomon GF(2^8))
├── :core-media ──▶ :core-proto  (HardwareDecoderSelector with BT.709 Limited / BT.2020 PQ colorConfigFor, LowLatencyVideoDecoder, LowLatencyAudioPlayer, MediaStreamClient)
└── :core-input ──▶ :core-proto  (Unbuffered GamepadInputMapper, GyroAimController, HapticsController, TouchTrackpadHandler + rebuilt DirectTouchHandler)
```
