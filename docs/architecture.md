# Architecture Overview

See [PLAN.md](../PLAN.md) for the complete architectural specification.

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

- `warp-win::registry` — Read-only Steam Registry discovery (`SteamPath` / `InstallPath`, `ActiveProcess/pid`, `RunningAppID`, `Apps/*/Running`).
- `warp-win::inspector` — Read-only OS & driver inspection (`TokenElevation`, `HwSchMode` HAGS, `OverlayTestMode` MPO, `QWAVE` SCM service, active Power Scheme, `WLAN` interfaces & background scan status, `ViGEmBus`, `IddCx` VDDs).
- `warp-win::pe` — PE32/PE32+ import/engine/anti-cheat inspection (`CompatibilityClass`) and highest-resolution `RT_GROUP_ICON` RGBA extraction (`pelite` + `ico`).
- `warp-win::process` — Multi-layer Steam & running game detection, `Local\WarpStationSyncMutex`, graceful `steam.exe -shutdown` / `-silent`, and user-scope Start-with-Windows (`HKCU\...\Run`).
- `warp-win::power` & `warp-win::watchdog` — `OsPerfTunerGuard` (`MmcssThreadGuard`, `timeBeginPeriod(1)`, `PROCESS_POWER_THROTTLING`), Write-Ahead `active_shims.json` & `active_focus_snapshot.json`, out-of-process `guardian --parent-pid <pid>` recovery, and `Ctrl+Alt+Shift+R` panic hotkey.
- `warp-xinput-shim` — Zero-driver x64 & x86 XInput DLL (`XInputGetState`..`@103` `XInputGetStateEx`) bridging game calls to Shared Memory + passthrough to System32.
- `warp-steam::vdf` — `loginusers.vdf` (`SteamID3`), lossless binary `shortcuts.vdf` round-trip, AppID/LongAppID math, and surgical span-preserving `localconfig.vdf` updates.
- `warp-steam::scanner` — Auxiliary `.exe` filtering, folder scoring, local art lookup, and `notify` directory watcher.
- `warp-steam::artwork` — Zero-API-Key procedural 5-image Steam Grid generator (`<id>p.png`, `<id>.png`, `_hero.png`, `_logo.png`, `_icon.png`) with embedded `BeVietnamPro-Medium.ttf`.
- `warp-steam::backup` & `warp-steam::sync` — Rolling 20-snapshot SHA-256 backups + 1-Click Restore, ownership manifest (`state.json`), Dry-Run Diff Preview, and diff-guarded safe background sync.
- `warp-stream::{capture, encode, audio, display, input, probe}` — Read-only capability probing plus `DXGI`/`WGC` capture, `D3D11VideoConverter` (`NV12`/`P010`), `Media Foundation` Async HW MFT, 3-tier `WASAPI` + static `Opus` (`N-1` + In-Band FEC), `DisplayNegotiator` + `FocusDisplaySession`, and `GamepadBackend`/`SendInputInjector`.
- `warp-app` — Portable `./data/` config (`config.rs`), `warp-station doctor [--json]` & `guardian --parent-pid <pid>` (`cli.rs`), TLS 1.3 Pairing/Control + UDP AEAD streaming server (`server/`), and GPU-accelerated `eframe`/`egui` bilingual UI + `tray-icon` System Tray (`gui/`).

### Android Client (`client-android/`)

```text
:app               (Phase 4+: Jetpack Compose UI, NsdManager mDNS, DisplayProfileProbe, StreamActivity)
├── :core-proto    (Phase 1–4: mDNS/WoL, TLS 1.3 Control & PIN Pairing, ChaCha20-Poly1305 AEAD, Reed-Solomon GF(2^8))
├── :core-media ──▶ :core-proto  (Phase 4: HardwareDecoderSelector, LowLatencyVideoDecoder, LowLatencyAudioPlayer, MediaStreamClient)
└── :core-input ──▶ :core-proto  (Phase 4–5: Unbuffered GamepadInputMapper, GyroAimController, HapticsController, TouchTrackpadHandler)
```
