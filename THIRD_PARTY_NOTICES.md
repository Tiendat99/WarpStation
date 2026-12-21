# Third-Party Notices

WarpStation is an original clean-room implementation licensed under the [MIT License](LICENSE). It links or embeds the following permissively licensed third-party libraries and assets:

## Fonts & Visual Assets

- **Be Vietnam Pro** (`assets/fonts/BeVietnamPro-Medium.ttf`) — SIL Open Font License 1.1 (`assets/fonts/OFL.txt`), used for bilingual Vietnamese/English UI and procedural Steam Grid artwork generation.
- **WarpStation Icons** (`assets/icons/`) — Original vector & PNG/ICO icons created for WarpStation (MIT License).

## Windows Host (`host-rust/`)

- **libopus (`opus-static-sys`)** — BSD-3-Clause (Xiph.Org Foundation / Opus contributors).
- **rustls / rustls-pemfile / rcgen / ring** — Apache-2.0 / MIT / ISC.
- **chacha20poly1305 / hmac / sha2 / rand_core** — MIT OR Apache-2.0 (RustCrypto).
- **reed-solomon-erasure** — MIT.
- **gpui / gpui_platform** (`0.3.0`) — Apache-2.0 (Zed Industries).
- **image / ico / ab_glyph / qrcode / tray-icon / rfd / clap (derive) / serde / serde_json / toml / notify / pelite / thiserror / ureq / zip / crc32fast / winresource** — MIT / Apache-2.0.
- **windows / windows-core / windows-sys** — MIT OR Apache-2.0 (Microsoft).

## Android Client (`client-android/`)

- **AndroidX / Jetpack Compose / Material 3 / Activity / Lifecycle / Core KTX / CameraX (`camera-*`)** — Apache-2.0 (Google Android Open Source Project).
- **ZXing (`com.google.zxing:core`)** — Apache-2.0 (ZXing Authors), used for offline on-device QR decoding.
- **Kotlin Standard Library / Coroutines / `kotlinx.serialization`** — Apache-2.0 (JetBrains).
- **JUnit 4** — Eclipse Public License 1.0 (test dependency only; not shipped in APKs).

## Optional External Integrations (Not Bundled)

- **Steam** — Valve Corporation (`steam.exe`, `Steam Streaming Speakers`, VDF local config integration).
- **Virtual-Display-Driver (`MttVDD`)** — MIT License, official SignPath-signed Windows `IddCx` virtual display driver (user-installed optionally for full physical monitor-off FOCUS Mode; never installs custom root certificates).
