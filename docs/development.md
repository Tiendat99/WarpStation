# Development Guide

## Prerequisites

- **Windows Host (`host-rust/`):**
  - Rust toolchain (`rustc` / `cargo` stable, MSRV `1.85`):
    - `x86_64-pc-windows-msvc` (with Visual Studio 2022 Build Tools / Windows 10/11 SDK + Visual Studio CMake on `PATH` for `opus-static-sys`; plus `i686-pc-windows-msvc` via `rustup target add i686-pc-windows-msvc` for 32-bit `warp-xinput-shim.dll`), **or**
    - `stable-x86_64-pc-windows-gnu` (optional fallback for headless/non-MSVC environments).
- **Android Client (`client-android/`):**
  - JDK 17 (`JAVA_HOME`)
  - Android SDK (`ANDROID_HOME`, `minSdk = 26`, `targetSdk = 35`)
  - Gradle 8.11.1 wrapper (`gradlew` / `gradlew.bat` in `client-android/`)

## Quick Commands

```powershell
# Option A: Full Host build + shim DLLs + lint + tests (auto-adds VS CMake to PATH)
.\scripts\build-host.ps1
.\scripts\build-host.ps1 -Release   # Produces host-rust/target/release/warp-station.exe

# Option B: Direct Cargo commands (ensure VS CMake is in PATH if compiling opus-static-sys fresh)
cd host-rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin warp-station -- doctor
cargo run --bin warp-station -- doctor --json
cargo run --bin warp-station            # Launches native GPUI console + System Tray (--minimized supported)

# Bundle dist/warp-station-windows-x64.zip, dist/WarpStation-android.apk, dist/SHA256SUMS.txt
.\scripts\package-release.ps1

# Android tasks, unit tests across all modules, and debug APK build
cd ..\client-android
.\gradlew.bat :core-proto:test testDebugUnitTest lint assembleDebug --no-daemon
```
