# Build & Packaging Scripts

- `build-host.ps1` — Builds `warp-xinput-shim` (`x64` & `x86`), runs Rust `fmt`/`clippy`/`test`, and builds standalone `warp-station.exe` (`-Release`).
- `build-android.ps1` — Auto-detects JDK 17 / Android SDK, runs `:core-proto:test` + `testDebugUnitTest`, and builds `app-debug.apk` / release APK (`-Release`).
- `package-release.ps1` — Bundles `dist/warp-station-windows-x64.zip` (`WarpStation/` portable folder with `warp-station.exe`, docs, inner `SHA256SUMS.txt`, `./data/config.toml`), `dist/WarpStation-android.apk`, optional Authenticode/Keystore signatures, and top-level `dist/SHA256SUMS.txt`.
