# WarpStation

> **Clean-room, standalone Dual-App game streaming ecosystem** replacing Moonlight / Sunshine (Apollo / Artemis) and SGDBoop / BoilR — built from scratch in **Rust** (Windows Host) and **Kotlin / Jetpack Compose** (Android Client).

[![CI](https://github.com/Tiendat99/WarpStation/actions/workflows/ci.yml/badge.svg)](https://github.com/Tiendat99/WarpStation/actions/workflows/ci.yml)
[![Release](https://github.com/Tiendat99/WarpStation/actions/workflows/release.yml/badge.svg)](https://github.com/Tiendat99/WarpStation/releases/latest)
[![Latest Version](https://img.shields.io/github/v/release/Tiendat99/WarpStation)](https://github.com/Tiendat99/WarpStation/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Tiendat99/WarpStation/total)](https://github.com/Tiendat99/WarpStation/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Windows Host](https://img.shields.io/badge/Windows%2010%2F11-Rust%20%2B%20GPUI-0078D4)
![Android Client](https://img.shields.io/badge/Android%208.0%2B-Kotlin%20Compose-3DDC84)

![WarpStation Banner](docs/images/social-preview.png)

---

## Screenshots (`v1.0.1` UI)

### Windows Host (`Rust + GPUI`)

| Home | Library | Settings |
| :---: | :---: | :---: |
| <img src="docs/images/pc-home.png" width="280" alt="WarpStation Windows Home" /> | <img src="docs/images/pc-library.png" width="280" alt="WarpStation Windows Library" /> | <img src="docs/images/pc-settings.png" width="280" alt="WarpStation Windows Settings" /> |

### Android Client (`Kotlin + Jetpack Compose`)

| Home | Link PC (QR-Only) | Settings |
| :---: | :---: | :---: |
| <img src="docs/images/android-home.png" width="240" alt="WarpStation Android Home" /> | <img src="docs/images/android-link-pc.png" width="240" alt="WarpStation Android Link PC" /> | <img src="docs/images/android-settings.png" width="240" alt="WarpStation Android Settings" /> |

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
- **Native GPUI Bento Console UI & Hardened Background Runtime:** Built on **`gpui 0.3.0`** (custom frameless window, `windows_subsystem = "windows"`, explicit `WM_SETICON` taskbar/Alt-Tab icon), minimalist **3-tab** primary navigation (`Home`, `Library`, `Settings`; `Connect`/QR and `Steam Sync` reachable via 1-click cards), **Violet × Emerald** theme with **Dark & Light Mode** toggle, **Bento Home Dashboard** (Hero showcase + `SDR BT.709 Limited` / `HDR10 Active` badge, Focus Mode DPI `100–175%`, Device & Network / QR), `safe_worker` panic-guarded workers & image-buffer validation, single persistent System Tray icon (`set_language` in place, wake event on second launch), rotating `data/logs/app.log` + panic `crash.log`, background MTA `doctor`, async `rfd` dialogs & artwork decoding, and standalone `./data/` portability.
- **Multi-Storefront Non-Steam Discovery & Manual Add:** Discovers **Steam Native** (`libraryfolders.vdf` / `appmanifest_*.acf`, never duplicated into `shortcuts.vdf`), **Epic**, **GOG**, **Xbox / Game Pass**, **Ubisoft Connect**, **EA App**, **Battle.net**, **Riot Games**, standalone folders, and `.lnk` shortcuts (`IShellLinkW`) with priority deduplication, plus an in-app **`+ Add Game`** drawer for `.exe`, `.lnk`, or launcher URIs. Non-Steam games launch directly without invoking Steam (`resolve_launch_action`).
- **100% QR-Only Pairing & Self-Update:** Generates rotating multi-IP `warpstation://pair/v1` QR codes (`qrcode`) with zero manual IP/PIN entry, throttled `1 Hz` countdown redraws, GitHub Releases updates (`SHA256SUMS.txt` verified) with atomic `--apply-update` swap (preserving `./data/`), and remote update triggers from paired phones.
- **Zero-Driver Standard Mode:** Built-in `warp-xinput-shim` (`x64` & `x86` proxy DLLs with hidden ordinal `XInputGetStateEx @100..@103`) embedded directly inside `warp-station.exe`, communicating over `Local\WarpStationPad_<slot>` Shared Memory + Win32 `SendInput` KB/M/Gyro (`GamepadToKbMouseMapper` + optional opt-in `OptionalViGemAdapter`).
- **3-Tier Artwork Engine (SteamGridDB + Steam CDN + Procedural Fallback):** Auto-scans game folders (`notify` live watcher), inspects PE32/PE32+ compatibility, fetches official `600x900` / `920x430` / `1920x620` / logo art from **SteamGridDB** (optional free key + interactive picker) or keyless **Steam Store CDN**, falls back to procedural cover art (`BeVietnamPro-Medium.ttf` embedded), and performs safe atomic `shortcuts.vdf` / `localconfig.vdf` sync with 20 rolling SHA-256 backups.
- **Hardware Low-Latency Streaming Pipeline:**
  - `IDXGIOutput5::DuplicateOutput1` (+ `WGC` fallback with `query_host_cursor_snapshot()`, `SetGPUThreadPriority(7)`, `<100ms` recovery), `CaptureStatus::PointerOnly`, UDP AEAD position updates + reliable TLS `PointerShape` cursor bitmaps
  - `D3D11VideoConverter` 4-slot VRAM ring-pool (`BGRA/R10G10B10A2/FP16 -> NV12/P010`, **BT.709 Limited `16–235` SDR** & **BT.2020 PQ Limited HDR10** gated on real Windows `is_output_hdr_active()`)
  - Dedicated COM MTA **Media Foundation Hardware MFT** (`H.264` / `HEVC` / `AV1` with `AVLowLatencyMode`, complete colorimetry metadata & 200ms AIMD ABR)
  - 3-tier `WASAPI` audio capture (`ProcessLoopback` -> `Steam Streaming Speakers` -> default) + static `libopus` (`10ms` In-Band FEC + `N-1` piggyback)
  - Adaptive UDP Micro-Pacing (`<= 6` packets 0ms burst) + Windows `qWave` QoS (`QOSCreateHandle`).
- **Virtual Display, Auto-DPI & OS Perf Tuner:** Matches client resolution/Hz/HDR via `DisplayNegotiator` (`provision_online_vdd` + `MTTVirtualDisplayPipe` / `SudoVda` / `ParsecVda` hot-control + `SoftFocusFallback`), auto-scales **dedicated FOCUS virtual displays** (`100–200%`, default **`150%`**) with snapshot & restore on teardown/crash, disables `PROCESS_POWER_THROTTLING`, enforces `timeBeginPeriod(1)` + MMCSS (`"Games"` / `"Pro Audio"`), never writes `SDC_SAVE_TO_DATABASE`, and pairs with out-of-process `warp-station guardian --parent-pid <pid>` (`<500ms` crash rollback) + `Ctrl+Alt+Shift+R` Panic Hotkey + 15s reconnect grace window.

### 2. Android Client (`client-android/` -> `WarpStation-android.apk`)
- **Gamer-Friendly Console UI, `Framed Prism` Icon & 100% QR-Only Link:** Minimalist **3-tab** primary navigation (`Station`, `Vault`, `Settings`; `Dock` reachable from the PC button), prominent **Focus Mode Hero Card**, **Violet × Emerald** theme synced 1:1 with Windows GPUI (**Dark & Light Mode** toggle), `Framed Prism` adaptive + monochrome launcher icon, `CrashGuard` crash diagnostics (`last_crash.txt` viewer/clear), tactile spring press bounce & haptics (`warpTactileClick`), CameraX + ZXing QR pairing (`warpstation://pair/v1`), multi-IP connect racing, silent mDNS IP refresh, Wake-on-LAN, and 1-click Android/PC updates.
- **True Aspect-Ratio Mirroring & FOCUS-Gated `FILL`:** Preserves the PC monitor's exact aspect ratio (`FIT`) when mirroring without a virtual display so frames never stretch horizontally; `FILL` is enabled only inside active FOCUS Mode with a dedicated GPU virtual display matching the phone's aspect ratio.
- **Display Negotiation & SoC Refresh Locking:** Inspects `Display.getSupportedModes()`, `HdrCapabilities`, and camera cutout `SafeInsets`; locks panel refresh rate with both `preferredDisplayModeId` and `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)`, acquires `WIFI_MODE_FULL_LOW_LATENCY`, and signals `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`.
- **Low-Latency Video/Audio & Pro Input:** Async hardware `MediaCodec` (`FEATURE_LowLatency`, **BT.709 Limited `16–235` SDR** / opt-in `enableHdr` **BT.2020 PQ HDR10**, `500ms` stall fallback ladder), `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`), reliable TLS `PointerShape` + `FallbackVectorCursor` overlay (never invisible), seamless 15-second reconnect inside `StreamActivity`, unbuffered controller mapping (`Xbox` / `Switch`), `HapticsController`, `GyroAimController` (`Always` / `Aim L2`), laptop-like **Trackpad** + rebuilt **Direct Touch** (1-finger swipe inertia scroll, double-tap-drag, `450ms` long-press right-click, 1-tap `Direct / Trackpad / Pad` HUD pill), and `InStreamQuickMenuOverlay` (`L1+R1+Start+Back`).

---

## Quick Start

1. **On Windows PC:**
   - Download [`warp-station-windows-x64.zip`](https://github.com/Tiendat99/WarpStation/releases/latest/download/warp-station-windows-x64.zip) and extract the `WarpStation/` folder anywhere (settings, artwork cache, backups, and updates stay cleanly inside `./data/`).
   - Double-click `warp-station.exe` (opens directly into the native GPUI console with zero terminal popups; auto-detects game folders, click **Sync to Steam** when ready).
   - Open **Connect** (`Kết nối`) in the left rail to display your QR code.
   - *(Optional CLI check)* Run `.\warp-station.exe doctor` from PowerShell for read-only hardware diagnostics.
2. **On Android Phone / Tablet / Handheld:**
   - Install [`WarpStation-android.apk`](https://github.com/Tiendat99/WarpStation/releases/latest/download/WarpStation-android.apk).
   - Point the camera at the QR code on your Windows PC — zero IP or PIN entry needed.
   - Pick a game (or `Steam Big Picture` / `Windows Desktop`) and press **Play Now**. On future launches, the app reconnects automatically.

---

## Easy Updates (PC & Android)

- **Windows PC Host:** Open **Settings → Updates** inside `warp-station.exe` and click **Check / Update**. The updater verifies `SHA256SUMS.txt`, atomically swaps the binary via `apply-update`, relaunches silently, and preserves your `./data/` folder (config, certs, backups, artwork cache). You can also trigger a PC update remotely from a paired Android phone.
- **Android Client:** Open **Settings → Updates** and tap **Check / Update**. The app downloads `WarpStation-android.apk` from GitHub Releases, verifies `SHA256SUMS.txt` and signing-certificate match, and opens the Android package installer for a seamless in-place update.
  > **One-time note for `v1.0.1` → `v1.1.0+`:** `v1.1.0` enables a **persistent release keystore** on Android. If you currently have `v1.0.1` installed, uninstall it once before installing `v1.1.0`; every future update will install in place seamlessly.

---

## Repository Layout

```text
WarpStation/
├── .github/                 # CI & Release CD (`warp-station-windows-x64.zip`, `WarpStation-android.apk`, `SHA256SUMS.txt`)
├── CHANGELOG.md             # Release history (v0.1.0 -> v1.2.0)
├── LICENSE                  # MIT License
├── THIRD_PARTY_NOTICES.md   # Open-source dependency attributions
├── CONTRIBUTING.md          # Clean-room policy, dev setup, coding invariants, test/QA guide
├── SECURITY.md              # Threat model, crypto model & private vulnerability disclosure
├── assets/                  # BeVietnamPro font (+ OFL.txt), SVG, `.ico`, Tray PNGs, UI icons
├── host-rust/               # Windows Host Rust workspace
│   └── crates/
│       ├── warp-proto/        # Wire protocol, QR HMAC-SHA256, ChaCha20-Poly1305 AEAD, Reed-Solomon FEC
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
├── docs/                    # Architecture, protocol, signing, development & final PLAN.md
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
- **[docs/PLAN.md](docs/PLAN.md)** — Final Version (`v1.0.0`) architecture, audit ledger & UX/UI design plan

---

## License

Licensed under the **[MIT License](LICENSE)** — Copyright (c) 2026 Tiendat99 and WarpStation Contributors. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for bundled/linked third-party library licenses.
