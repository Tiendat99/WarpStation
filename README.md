# WarpStation

> **Clean-room, standalone Dual-App game streaming ecosystem** replacing Moonlight / Sunshine (Apollo / Artemis) and SGDBoop / BoilR — built from scratch in **Rust** (Windows Host) and **Kotlin / Jetpack Compose** (Android Client).

[![CI](https://github.com/Tiendat99/WarpStation/actions/workflows/ci.yml/badge.svg)](https://github.com/Tiendat99/WarpStation/actions/workflows/ci.yml)
[![Release](https://github.com/Tiendat99/WarpStation/actions/workflows/release.yml/badge.svg)](https://github.com/Tiendat99/WarpStation/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Windows Host](https://img.shields.io/badge/Windows%2010%2F11-Rust%20Portable%20EXE-0078D4)
![Android Client](https://img.shields.io/badge/Android%208.0%2B-Kotlin%20Compose%20APK-3DDC84)

---

## Direct Downloads

> **[Browse All Releases & Changelogs](https://github.com/Tiendat99/WarpStation/releases)**

| Platform | Direct Download (Latest Release) | Package Details |
| :--- | :--- | :--- |
| **Windows 10/11 Host (`x64`)** | **[Download `warp-station-windows-x64.zip`](https://github.com/Tiendat99/WarpStation/releases/latest/download/warp-station-windows-x64.zip)** | Standalone portable `WarpStation/` ZIP bundle (zero-terminal `warp-station.exe`, `README.txt`, `SHA256SUMS.txt`, pre-seeded `./data/config.toml`, embedded XInput shims & icons) |
| **Android Client (`API 26–35`)** | **[Download `WarpStation-android.apk`](https://github.com/Tiendat99/WarpStation/releases/latest/download/WarpStation-android.apk)** | R8-minified APK (`APK Signature Scheme v2/v3` signed, Jetpack Compose UI, Hardware `MediaCodec`, Low-Latency `AudioTrack`) |
| **Checksums (`SHA-256`)** | **[Download `SHA256SUMS.txt`](https://github.com/Tiendat99/WarpStation/releases/latest/download/SHA256SUMS.txt)** | SHA-256 digests & GitHub Build Provenance Attestations |

### Verify Signatures & Checksums

```powershell
# Windows (PowerShell): verify ZIP SHA-256 & GitHub Build Provenance
Get-FileHash .\warp-station-windows-x64.zip -Algorithm SHA256
gh attestation verify .\warp-station-windows-x64.zip --owner Tiendat99
```

```bash
# Android / Linux / macOS: verify APK v2/v3 signature & provenance
sha256sum -c SHA256SUMS.txt
apksigner verify --verbose --print-certs WarpStation-android.apk
gh attestation verify WarpStation-android.apk --owner Tiendat99
```

See [docs/SIGNING.md](docs/SIGNING.md) for complete release signing details (Authenticode, Android Keystore v2/v3, Build Provenance, and runtime mTLS certificate pinning).

---

## Core Design & Key Features

WarpStation follows one strict Windows principle: **the only external application required on Windows is Steam** — no Sunshine/Apollo, no SGDBoop/BoilR, and **no mandatory `ViGEmBus` or virtual display driver** in the default **Standard Mode** (`warp-station-windows-x64.zip` runs cleanly from an extracted portable `WarpStation/` folder).

### 1. Windows Host (`host-rust/` -> `warp-station-windows-x64.zip`)
- **Orbital Console UI & Zero-Terminal Execution:** Runs silently with no console/terminal window (`windows_subsystem = "windows"`), Left Orbital Nav Rail, clean Poster Vault + slide-over Cartridge Inspector, tray minimize/restore, single-instance focus mutex, and standalone `./data/` portability.
- **Instant QR Pairing & Self-Update:** Generates rotating multi-IP `warpstation://pair/v1` QR codes (`qrcode`), verifies GitHub Releases updates (`SHA256SUMS.txt`) with atomic `--apply-update` binary swap (preserving `./data/`), and accepts authenticated remote update triggers from paired mobile clients.
- **Zero-Driver Standard Mode:** Built-in `warp-xinput-shim` (`x64` & `x86` proxy DLLs with hidden ordinal `XInputGetStateEx @100..@103`) embedded directly inside `warp-station.exe`, communicating over `Local\WarpStationPad_<slot>` Shared Memory + Win32 `SendInput` KB/M/Gyro.
- **3-Tier Artwork Engine (SteamGridDB + Steam CDN + Orbital Procedural):** Auto-scans game folders (`notify` live watcher), inspects PE32/PE32+ compatibility, fetches official `600x900` / `920x430` / `1920x620` / logo art from **SteamGridDB** (optional free API key + interactive picker) or keyless **Steam Store CDN**, falls back to procedural Orbital Game-Boy art (`BeVietnamPro-Medium.ttf` embedded), and performs safe atomic `shortcuts.vdf` / `localconfig.vdf` sync with Dry-Run Diff Preview + 20 rolling SHA-256 backups.
- **Hardware Low-Latency Streaming Pipeline:**
  - `IDXGIOutput5::DuplicateOutput1` (+ `WGC` fallback, `SetGPUThreadPriority(7)`, `<100ms` recovery)
  - `D3D11VideoConverter` 4-slot VRAM ring-pool (`BGRA/R10G10B10A2/FP16 -> NV12/P010` + HDR->SDR tone-mapping)
  - Dedicated COM MTA **Media Foundation Hardware MFT** (`H.264` / `HEVC` / `AV1` with `AVLowLatencyMode` & 200ms AIMD ABR)
  - 3-tier `WASAPI` audio capture (`ProcessLoopback` -> `Steam Streaming Speakers` -> default) + static `libopus` (`10ms` In-Band FEC + `N-1` piggyback)
  - Adaptive UDP Micro-Pacing (`<= 6` packets 0ms burst) + Windows `qWave` QoS (`QOSCreateHandle`).
- **FOCUS Mode & OS Perf Tuner:** Matches client resolution/Hz/HDR via `DisplayNegotiator` (`vdd_settings.xml` dGPU affinity for `MttVDD` / `SudoVDA` / `Parsec VDD` / `SoftFocusFallback`), disables `PROCESS_POWER_THROTTLING`, enforces `timeBeginPeriod(1)` + MMCSS (`"Games"` / `"Pro Audio"`), freezes GUI repaints while streaming, never writes `SDC_SAVE_TO_DATABASE`, and pairs with out-of-process `warp-station guardian --parent-pid <pid>` (`<500ms` crash rollback) + `Ctrl+Alt+Shift+R` Panic Hotkey + 15s Instant Resume grace window.

### 2. Android Client (`client-android/` -> `WarpStation-android.apk`)
- **Orbital Console UI & Instant QR Link:** Adaptive Landscape Orbital Rail & Portrait Bottom Bar in Jetpack Compose Material 3 (`WARP-BOY // ORBITAL CONSOLE`), full controller navigation (`A`/`X`/`Y`/`LB`/`RB`), CameraX + ZXing QR pairing (`warpstation://pair/v1`) with multi-IP probing, `NsdManager` mDNS LAN discovery (`_warpstation._udp.`), Wake-on-LAN (`Magic Packet`), 6-digit PIN fallback, on-disk SteamGridDB artwork caching, and in-app GitHub Releases self-update + remote PC Host update trigger.
- **Display Negotiation & SoC Refresh Locking:** Inspects `Display.getSupportedModes()`, `HdrCapabilities`, and camera cutout `SafeInsets`; locks panel refresh rate with both `preferredDisplayModeId` and `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)`, acquires `WIFI_MODE_FULL_LOW_LATENCY`, and signals `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`.
- **Low-Latency Video/Audio & Pro Input:** Async hardware `MediaCodec` (`FEATURE_LowLatency`, `Immediate` zero-snowball / `Balanced` Choreographer VSYNC pacing, `500ms` stall fallback ladder), `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`), unbuffered controller mapping (`Xbox ABXY` / `Nintendo BAYX`, zero battery polling), controller/device `HapticsController`, `GyroAimController` (`Always` / `L2 ADS Hold`), `TouchTrackpadHandler`, customizable `VirtualGamepadOverlay`, and `InStreamQuickMenuOverlay` (`L1+R1+Start+Back`).

---

## Quick Start

1. **On Windows PC:**
   - Download [`warp-station-windows-x64.zip`](https://github.com/Tiendat99/WarpStation/releases/latest/download/warp-station-windows-x64.zip) and extract the `WarpStation/` folder anywhere (settings, SteamGridDB cache, backups, and updates stay cleanly inside `./data/`).
   - Double-click `warp-station.exe` (opens directly into the Orbital Console with zero terminal popups) -> add your game folders -> click **Sync to Steam** (or stream Desktop/games directly).
   - Open **Link QR** in the left rail to display a multi-IP pairing QR code (or 6-digit PIN fallback).
   - *(Optional CLI check)* Run `.\warp-station.exe doctor` from PowerShell to inspect GPU encoders, Hybrid/Optimus topology, HAGS/MPO, QWAVE, WASAPI audio, and VDD status cleanly without modifying any files.
2. **On Android Phone / Tablet / Handheld:**
   - Install [`WarpStation-android.apk`](https://github.com/Tiendat99/WarpStation/releases/latest/download/WarpStation-android.apk).
   - Tap **Scan QR Code** and point the camera at the Windows PC's **Link QR** screen (or select your PC discovered on LAN / enter IP + 6-digit PIN).
   - Browse the SteamOS-inspired **Console Home** shelf, open **Stream Tune** (**FOCUS** / FPS Tier `60`/`90`/`120`/`144Hz` / Preset) or **System & Updates** (update Android APK or remotely trigger PC Host update!).

---

## Repository Layout

```text
WarpStation/
├── .github/                 # CI & Release CD (`warp-station-windows-x64.zip`, `WarpStation-android.apk`, `SHA256SUMS.txt`)
├── CHANGELOG.md             # Release history (v0.1.0 -> v0.2.0)
├── PLAN.md                  # Full technical architecture blueprint & completion status (§10)
├── LICENSE                  # MIT License
├── THIRD_PARTY_NOTICES.md   # Open-source dependency attributions
├── CONTRIBUTING.md          # Clean-room policy, dev setup, coding invariants, test/QA guide
├── SECURITY.md              # Threat model, crypto model & private vulnerability disclosure
├── assets/icons/            # WARP-BOY SVG, `.ico`, Tray PNGs, UI sprite atlas
├── host-rust/               # Windows Host Rust workspace
│   └── crates/
│       ├── warp-proto/        # Wire protocol, PIN/QR HMAC-SHA256, ChaCha20-Poly1305 AEAD, Reed-Solomon FEC
│       ├── warp-win/          # Registry, network/MAC enum, PE/IAT & icon extractor, perf tuner, `--guardian`
│       ├── warp-steam/        # Scanner, VDF round-trip, SteamGridDB + Store CDN + procedural art, 20-backup sync
│       ├── warp-xinput-shim/  # Embedded zero-driver x64 & x86 XInput proxy DLLs (Shared Memory)
│       ├── warp-stream/       # DXGI/WGC capture, D3D11 NV12/P010, MF HW MFT, WASAPI+Opus, FOCUS Display & VDD
│       └── warp-app/          # Silent GUI `warp-station.exe`: Orbital UI, Tray, CLI, TLS+UDP server, self-updater
├── client-android/          # Android Gradle multi-module project (Kotlin + Jetpack Compose)
│   ├── core-proto/          # mDNS/WoL, QR URI & TLS 1.3 pairing/control, UDP AEAD + GF(2^8) FEC
│   ├── core-media/          # HW MediaCodec decoder, AudioTrack low-latency Opus, UDP media/telemetry client
│   ├── core-input/          # Unbuffered Gamepad mapper, Gyroscope ADS, Haptics, Touch Trackpad
│   └── app/                 # Orbital Console UI, CameraX QR scanner, updater, DisplayProfileProbe & StreamActivity
├── shared/test-vectors/     # Cross-language Rust <-> Kotlin golden crypto/framing vectors
├── docs/                    # Architecture, protocol, signing & development docs
└── scripts/                 # PowerShell build, test & ZIP release packaging helpers
```

---

## Documentation & Links

- **[CONTRIBUTING.md](CONTRIBUTING.md)** — Clean-room rules, local toolchain setup, invariants & PR workflow
- **[docs/SIGNING.md](docs/SIGNING.md)** — Release signing, checksum verification & GitHub Provenance Attestations
- **[docs/architecture.md](docs/architecture.md)** — Crate/module dependency boundaries
- **[docs/protocol.md](docs/protocol.md)** — Two-channel (`TLS 1.3` + `UDP AEAD/FEC`) wire specification
- **[docs/development.md](docs/development.md)** — Quick build & CLI test commands
- **[SECURITY.md](SECURITY.md)** — Security model & responsible disclosure
- **[PLAN.md](PLAN.md)** — Original full technical design document

---

## License

Licensed under the **[MIT License](LICENSE)** — Copyright (c) 2026 Tiendat99 and WarpStation Contributors. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for bundled/linked third-party library licenses.
