# Contributing to WarpStation

Thank you for helping build **WarpStation** ([github.com/Tiendat99/WarpStation](https://github.com/Tiendat99/WarpStation))!
This guide covers our strict clean-room policy, full local environment setup, monorepo architecture, verification gates, and release workflow.

---

## 1. Clean-Room & Licensing Policy (Mandatory)

WarpStation is a **100% clean-room implementation** licensed under the **MIT License** ([LICENSE](LICENSE)).

- **DO NOT** copy, adapt line-by-line, or paste code from GPLv3-licensed projects (`Sunshine`, `Apollo`, `moonlight-android`, `Artemis`, `SGDBoop`, `BoilR`, `GlosSI`, etc.).
- **DO NOT** bundle proprietary SDK blobs, Steam proprietary DLLs, or unsigned kernel drivers.
- You **may** reference public OS/hardware APIs (Win32, DXGI, D3D11, Media Foundation, WASAPI, Windows `SetDisplayConfig`, Android `MediaCodec`, `AudioTrack`, `InputManager`, `NsdManager`), documented data formats (Valve VDF, RFC 7845 Opus), and architectural lessons documented in [docs/PLAN.md](docs/PLAN.md).

---

## 2. Prerequisites & Local Development Setup

### Windows Host (`host-rust/`)

1. **Rust Toolchain (`1.85+`, MSRV `1.85`):**
   ```powershell
   winget install Rustlang.Rustup
   rustup toolchain install stable
   rustup component add rustfmt clippy
   rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
   ```
   *(Both `x86_64` and `i686` targets are required to compile the embedded 64-bit and 32-bit `warp_xinput_shim.dll` payloads inside `warp-station.exe`.)*
2. **Visual Studio 2022 Build Tools / Desktop C++ Workload:**
   - MSVC v143 (`x64/x86`), Windows 10/11 SDK, and **CMake tools for Windows** (`opus-static-sys` compiles `libopus` statically via CMake).
   - `.\scripts\build-host.ps1` automatically detects Visual Studio's CMake directory (`Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`) if not already in your `PATH`.

### Android Client (`client-android/`)

1. **JDK 17** (Eclipse Temurin 17 recommended).
2. **Android SDK** (`ANDROID_HOME` configured):
   - Platform `android-35`
   - Build Tools `35.0.0`
3. Use the bundled Gradle Wrapper (`gradlew.bat` / `./gradlew` — Gradle `8.11.1`).

---

## 3. Repository Structure & Crate Boundaries

| Area | Path | Responsibility |
| :--- | :--- | :--- |
| **Blueprint & Spec** | [docs/PLAN.md](docs/PLAN.md) | Final v1.0.0 architecture, audit ledger, UX/UI & release plan |
| **Shared Vectors** | [shared/test-vectors/](shared/test-vectors/) | Golden Rust <-> Kotlin JSON/binary vectors for crypto, FEC, framing |
| **Protocol (Rust)** | `host-rust/crates/warp-proto` | Wire framing, QR HMAC-SHA256, ChaCha20-Poly1305 AEAD, Reed-Solomon FEC, micro-pacing, qWave QoS |
| **Windows OS Layer** | `host-rust/crates/warp-win` | Registry, LAN/VPN IP & MAC enum, PE32/PE32+ & icon extractor, `OsPerfTunerGuard`, `--guardian` watchdog, silent spawn (`CREATE_NO_WINDOW`) |
| **Steam & Art Engine** | `host-rust/crates/warp-steam` | Game scanner, `notify` watcher, lossless VDF parser, SteamGridDB API v2 + Store CDN + procedural art, 20-backup sync |
| **XInput Proxy DLL** | `host-rust/crates/warp-xinput-shim` | User-mode `x64`/`x86` XInput proxy + `@100..@103` ordinals + `Local\WarpStationPad_<slot>` Shared Memory |
| **Streaming Engine** | `host-rust/crates/warp-stream` | DXGI `DuplicateOutput1` / WGC, D3D11 NV12/P010, MF HW MFT, WASAPI + static Opus, `FocusDisplaySession`, `vdd_settings.xml`, `SendInput` |
| **Host Binary & UI** | `host-rust/crates/warp-app` | Silent portable `warp-station.exe`: native **GPUI `0.3.0`** console UI, QR terminal, Tray, `doctor`/`guardian`/`apply-update` CLI, TLS 1.3 + UDP server, GitHub Releases updater |
| **Protocol (Kotlin)** | `client-android/core-proto` | Pure JVM: mDNS TXT, WoL, QR URI (`QrPairingPayload`), TLS 1.3 pairing/control/update client, AEAD + replay filter, GF(2^8) FEC |
| **Media (Kotlin)** | `client-android/core-media` | HW `MediaCodec` (`FEATURE_LowLatency`, 500ms stall ladder), `AudioTrack` low-latency, UDP media loop |
| **Input (Kotlin)** | `client-android/core-input` | Unbuffered `GamepadInputMapper`, `GyroAimController`, `HapticsController`, `TouchTrackpadHandler` |
| **Android App** | `client-android/app` | Orbital Console Compose UI (`ConsoleShell`), CameraX + ZXing QR scanner, `GitHubReleaseUpdater`, `DisplayProfileProbe`, `StreamActivity`, Quick Menu |

---

## 4. Core Engineering Invariants

When editing code, always preserve these project invariants:

1. **Zero-Driver Windows Default (`Standard Mode`):** Never require `ViGEmBus` or custom kernel/virtual drivers during default installation or launch. Steam must be the only external prerequisite on Windows.
2. **Never Corrupt Display Database:** Any `SetDisplayConfig` mutation in `FocusDisplaySession` **must never** pass `SDC_SAVE_TO_DATABASE` and **must** maintain `active_paths.len() >= 1`, backed by write-ahead `./data/active_focus_snapshot.json` and out-of-process `--guardian`.
3. **Zero-Data-Loss Steam Writes:** Always copy originals to `./data/backups/` -> write `.warp.tmp` -> `sync_all()` -> round-trip parse verify -> atomic `MoveFileExW` rename. Preserve existing user shortcuts.
4. **No Controller Battery Polling on Android:** Never call `InputDevice.getBattery()` in input/game loops. Always attach `requestUnbufferedDispatch`.
5. **Cross-Language Protocol Parity:** Any change to packet headers, AEAD nonces, FEC matrices, or JSON control/pairing tags must update both `warp-proto` (Rust) and `:core-proto` (Kotlin) together alongside [shared/test-vectors/protocol_vectors.json](shared/test-vectors/protocol_vectors.json).
6. **Strict Lints (`-D warnings`):** `unsafe` blocks require `// SAFETY:` justifications; workspace enforces `unsafe_op_in_unsafe_fn = "warn"` and `clippy::all = "warn"` with `-D warnings`.

---

## 5. Building, Testing & Real-User QA Commands

```powershell
# Full Windows Host check + shim build + unit/integration tests + portable release EXE
.\scripts\build-host.ps1 -Release

# Full Android check + :core-proto + Debug/Release unit tests + APK build
.\scripts\build-android.ps1 -Release

# Bundle dist/warp-station-windows-x64.zip (WarpStation/ portable folder), dist/WarpStation-android.apk, dist/SHA256SUMS.txt
.\scripts\package-release.ps1
```

### Pre-PR Verification Checklist

- [ ] `.\scripts\build-host.ps1` passes `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and all Rust tests (`cargo test --workspace`).
- [ ] `.\scripts\build-android.ps1 -Release` passes `:core-proto:test`, `testDebugUnitTest`, `lintVitalRelease`, and `minifyReleaseWithR8`.
- [ ] If touching UI or Windows/Android hardware pipelines, include Real-User verification notes (e.g., GPU encode benchmark timing, `doctor --json` check, AVD / device `logcat` crash check).
- [ ] No `./data/`, `dist/`, `.exe`, `.dll`, `.apk`, `.jks`, `.pfx`, or personal Steam IDs/configs included in git diff (`git status`).

---

## 6. Commit & Release Workflow

- **Branches:** Fork `Tiendat99/WarpStation` and target `main` via focused PRs (`feat/...`, `fix/...`, `docs/...`, `ci/...`).
- **Commit Messages:** Use clear Conventional Commits (`feat(stream): ...`, `fix(steam): ...`, `docs(signing): ...`, `ci(release): ...`).
- **Automated Releases:** Pushing a semantic version tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml):
  ```bash
  git tag v1.2.0
  git push origin v1.2.0
  ```
  CI automatically compiles, tests, signs (`signtool` / `apksigner`), generates `SHA256SUMS.txt` + SLSA Build Provenance Attestations, and publishes the GitHub Release assets referenced by `README.md`.
