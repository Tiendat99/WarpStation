# Security Policy

## Scope & Threat Model

WarpStation ([github.com/Tiendat99/WarpStation](https://github.com/Tiendat99/WarpStation)) is engineered for LAN and private VPN (e.g., WireGuard / Tailscale) game streaming:

- **Authenticated Encrypted Control Channel (TLS 1.3):**
  - 100% QR-only pairing (`warpstation://pair/v1`, `120s` TTL 128-bit single-use ephemeral token) binds client & host nonces and TLS certificate SHA-256 fingerprints using HMAC-SHA256 (`warpstation-pair-v1`).
  - Paired sessions pin the remote X.509 SHA-256 fingerprint in `./data/paired_clients.json` (Windows) and `ClientPrefsStore` (Android). All post-pairing control commands and telemetry pushes require an authenticated paired identity.
- **Release & Self-Update Verification:**
  - Windows (`updater.rs`) and Android (`GitHubReleaseUpdater.kt`) verify downloaded release artifacts against `SHA256SUMS.txt` before extraction or installation.
  - Windows ZIP extraction uses `ZipFile::enclosed_name()` path traversal sanitization and skips `./data/` so local configs, certificates, and backups are never overwritten.
  - Optional SteamGridDB API keys stay strictly local inside `./data/config.toml` and are only sent to `steamgriddb.com` over TLS.
- **Encrypted Media & Input Channel (UDP AEAD):**
  - Every datagram (`VideoShard`, `AudioFrame`, `InputEvent`, `TelemetryFeedback`) is encrypted and authenticated with **ChaCha20-Poly1305** using a fresh per-session 256-bit key, directional nonces, and a 64-packet sliding-window anti-replay filter.
- **Host Filesystem & OS Safety:**
  - Steam config writes (`shortcuts.vdf`, `localconfig.vdf`) create SHA-256 rolling snapshots and perform round-trip parse checks before atomic `MoveFileExW` replacement.
  - Temporary `xinput*.dll` shims are journaled write-ahead in `./data/active_shims.json` and deleted only after SHA-256 match verification.
  - Virtual Display changes avoid `SDC_SAVE_TO_DATABASE` and are guarded by out-of-process `--guardian` crash recovery (`< 500ms`).
  - No custom self-signed root certificates are ever installed into the Windows trust store.

## Supported Versions

Only the latest release on `main` receives security updates.

## Reporting a Vulnerability

Please **do not** disclose security vulnerabilities (authentication bypass, unauthenticated input injection, path traversal in artwork/backup handlers, cryptographic flaws, or unsafe privilege escalation) in public GitHub Issues.

Report issues privately via **[GitHub Security Advisories](https://github.com/Tiendat99/WarpStation/security/advisories/new)** on `Tiendat99/WarpStation` with:
1. Affected component (`warp-proto`, `warp-app`, `warp-win`, `warp-xinput-shim`, `:core-proto`, `:app`) and commit/tag.
2. Reproduction steps or proof-of-concept payload.
3. Observed impact and suggested remediation (if available).
