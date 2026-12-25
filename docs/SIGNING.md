# Signing, Checksums & Integrity Verification

WarpStation enforces end-to-end integrity across **release artifacts**, **third-party virtual drivers**, **local runtime file mutations**, and **network transport**.

---

## 1. Verifying Official Downloads (`Tiendat99/WarpStation`)

Every tagged release (`v*`) published by [`.github/workflows/release.yml`](../.github/workflows/release.yml) includes:

- `warp-station-windows-x64.zip` — Portable standalone `WarpStation/` bundle (`warp-station.exe` with embedded x64 & x86 `warp-xinput-shim` DLLs + icons, `README.txt`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, `windows-sig.txt`, inner `SHA256SUMS.txt`, and pre-seeded `./data/config.toml`)
- `WarpStation-android.apk` — R8-minified Android Client APK (`APK Signature Scheme v2/v3`)
- `SHA256SUMS.txt` — SHA-256 digests for all release assets
- **GitHub Artifact Build Provenance Attestations** (cryptographically bound to the GitHub Actions workflow & commit SHA)

### Windows Verification (PowerShell)

```powershell
# 1. Verify ZIP & extracted binary SHA-256 checksums against SHA256SUMS.txt
Get-FileHash .\warp-station-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
# After extracting WarpStation\:
Get-FileHash .\WarpStation\warp-station.exe -Algorithm SHA256
Get-Content .\WarpStation\SHA256SUMS.txt

# 2. Verify GitHub Build Provenance Attestation (requires GitHub CLI `gh`)
gh attestation verify .\warp-station-windows-x64.zip --owner Tiendat99

# 3. Inspect Authenticode signature (when signed via maintainer EV/OV cert)
Get-AuthenticodeSignature .\WarpStation\warp-station.exe | Format-List
```

### Android APK Verification

```bash
# 1. Verify SHA-256 digest
sha256sum -c SHA256SUMS.txt

# 2. Verify APK Signature Scheme v2/v3 & print signer certificate SHA-256
apksigner verify --verbose --print-certs WarpStation-android.apk

# 3. Verify GitHub Build Provenance Attestation
gh attestation verify WarpStation-android.apk --owner Tiendat99
```

---

## 2. Maintainer Release Signing Setup (GitHub Secrets)

Configure these Repository Secrets under **Settings -> Secrets and variables -> Actions** on `Tiendat99/WarpStation`:

### Android Release Keystore (Strongly Recommended for Persistent App Upgrades)

```bash
# Generate a dedicated 4096-bit RSA release keystore (keep this private & backed up offline!)
keytool -genkeypair -v \
  -keystore warpstation-release.jks \
  -alias warpstation \
  -keyalg RSA -keysize 4096 -validity 10000

# Base64-encode for GitHub Secret `ANDROID_KEYSTORE_BASE64`
base64 -w 0 warpstation-release.jks
```

| Secret Name | Value |
| :--- | :--- |
| `ANDROID_KEYSTORE_BASE64` | Base64 contents of `warpstation-release.jks` |
| `ANDROID_KEYSTORE_PASSWORD` | Store password |
| `ANDROID_KEY_ALIAS` | Key alias (e.g., `warpstation`) |
| `ANDROID_KEY_PASSWORD` | Key password |

*(Status: Persistent `ANDROID_KEYSTORE_*` secrets are configured on `Tiendat99/WarpStation` starting with `v1.1.0`, enabling seamless in-place Android upgrades across all future releases. Users upgrading from `v1.0.1` or earlier CI-key builds need a one-time reinstall before switching to the persistent release certificate. If omitted in forks, `.github/workflows/release.yml` automatically falls back to an ephemeral CI v2/v3 certificate so APKs remain directly installable.)*

### Windows Authenticode Code Signing (Optional)

| Secret Name | Value |
| :--- | :--- |
| `WINDOWS_CERT_PFX_BASE64` | Base64-encoded `.pfx` code-signing certificate |
| `WINDOWS_CERT_PASSWORD` | Certificate password |

> **Policy on Self-Signed Windows Root CAs:** WarpStation **never** installs self-signed root certificates into Windows' Trusted Root Certification Authorities store (unlike insecure automated VDD/signing scripts). When optional Authenticode secrets are omitted, `warp-station-windows-x64.zip` ships with verified `SHA256SUMS.txt` and GitHub SLSA Build Provenance Attestations.

---

## 3. Runtime Security & Integrity Signatures Inside WarpStation

1. **TLS 1.3 Pairing & Pinning:** Host generates a persistent self-signed ECDSA identity in `./data/certs/`. QR-only pairing (`warpstation://pair/v1`, `120s` single-use token) binds `client_nonce`, `host_nonce`, and both TLS certificate SHA-256 fingerprints with HMAC-SHA256 (`warpstation-pair-v1`). Subsequent sessions authenticate paired devices before accepting control commands.
2. **Self-Update Verification (`updater.rs` / `GitHubReleaseUpdater.kt`):** Both PC and Android downloaders verify assets against `SHA256SUMS.txt` (plus signing-certificate match on Android, fail-closed) before applying (`--apply-update` preserves `./data/`, Android installs via `FileProvider`).
3. **UDP Media/Input Encryption:** Every video shard, audio packet, telemetry report, and input packet is sealed using per-session 256-bit **ChaCha20-Poly1305 AEAD** with directional nonces and a 64-packet sliding-window anti-replay filter.
4. **Write-Ahead Shim Journal (`./data/active_shims.json`):** Before placing `xinput*.dll`, WarpStation records its SHA-256 digest and backs up any pre-existing DLL (`*.warp.bak`). Cleanup deletes the temporary DLL **only** when the on-disk SHA-256 still matches WarpStation's shim.
5. **Steam Config Backups (`./data/backups/`):** Stores 20 rolling snapshots with `.sha256` verification and atomic `.warp.tmp` -> round-trip parse -> `MoveFileExW` replacement.
6. **Optional FOCUS Virtual Display Driver (`IddCx`):** Only recommends official MIT SignPath-signed `Virtual-Display-Driver` (`MttVDD`) with mandatory SHA-256 check (`provision_online_vdd`).
