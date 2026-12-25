# WarpStation Wire Protocol (`warp-proto` / `:core-proto`)

Specification derived from [PLAN.md](PLAN.md), implemented in Rust (`host-rust/crates/warp-proto/`) and Kotlin (`client-android/core-proto/`).

## Channels

1. **Discovery (`_warpstation._udp.local.`) & Wake-on-LAN:**
   - mDNS TXT keys: `ver`, `uuid`, `name`, `ctrl`, `media`, `mac`, `busy` (`DiscoveredHost`).
   - Wake-on-LAN: 102-byte magic packet (`6 x 0xFF` + `16 x MAC`) targeting UDP port `9`.

2. **Pairing (`QrPairingPayload` / `warp-proto::pairing`):**
   - **100% QR-Only Pairing (`warpstation://pair/v1`):** Encodes query parameters `id` (`host_uuid`), `name` (`host_name`), `addrs` (comma-separated LAN + VPN IPv4s), `port` (`control_port`), `fp` (SHA-256 TLS cert hex), `mac`, `tok` (`QR_TOKEN_TTL_SECS = 120` single-use ephemeral token), and `ttl`.
   - **Cryptographic Proof:** SHA-256 X.509 DER certificate fingerprints (`CertFingerprint`) and HMAC-SHA256 proof binding `"warpstation-pair-v1" || client_nonce(16) || host_nonce(16) || client_fp(32) || host_fp(32)` (server strictly rejects pairing unless an active QR token exists; manual IP/PIN UI is removed).

3. **Control Channel (`TCP + TLS 1.3`, default port `48100`):**
   - Frame layout: `[u32 BE payload_len][UTF-8 JSON]` (`MAX_CONTROL_FRAME_BYTES = 4 MiB`).
   - Tagged JSON (`"type"` discriminator, `snake_case`) covering `Hello` / `HelloAck` (includes `host_version`), `ListGames` / `GameLibrary` (includes `art_sha256`), `GetArtwork` / `ArtworkData`, `StartSession` (carrying `ClientDisplayProfile` and `FocusModeConfig`), `StartSessionAck` (delivering the 256-bit `aead_session_key_hex`, accurate `focus_active` reflecting real virtual display isolation, and aspect-preserving `negotiated_width`/`negotiated_height` when mirroring a physical monitor), `StopSession`, `RequestIdr`, `Heartbeat` / `HeartbeatAck`, `ClipboardSync`, `HostTelemetry`, `RumbleEvent`, `PointerShape` (`shape_id`, `width`, `height`, `hotspot_x`, `hotspot_y`, `bgra_hex` — reliable hardware cursor bitmap pushed over TLS so large cursors never truncate on UDP), `SessionResumeCheck` / `SessionResumeAvailable`, `CheckHostUpdate` / `TriggerHostUpdate` / `HostUpdateStatus` (`UpdatePhase`), and `Error`.

4. **Media & Input Channel (`UDP + ChaCha20-Poly1305 AEAD`, default port `48101`):**
   - **16-byte Big-Endian UDP Header (also used as AEAD AAD):**
     - `[magic=0x57 (1B) | version=1 (1B) | packet_type (1B) | flags (1B) | session_id (4B) | packet_seq (8B)]`
     - `packet_type`: `1=VideoShard`, `2=AudioFrame`, `3=PointerUpdate`, `4=InputEvent`, `5=TelemetryFeedback`.
     - `flags`: `0x01=KEYFRAME`, `0x02=PARITY`, `0x04=HAS_PREV_AUDIO`, `0x08=ACK_REQUESTED`.
   - **12-byte AEAD Nonce:** `[direction_u32_be (4B: 1=HostToClient, 2=ClientToHost) || packet_seq_u64_be (8B)]`.
   - **Anti-Replay:** 64-packet sliding bitmap (`ReplayWindow`).
   - **Video Shards + Reed-Solomon FEC (`GF(2^8)`):**
     - 24-byte `VideoShardHeader`: `[frame_id (4B) | shard_index (2B) | data_shards (2B) | parity_shards (2B) | shard_payload_len (2B) | frame_byte_len (4B) | capture_timestamp_us (8B)]`.
     - `GF(2^8)` primitive polynomial `0x1D` (`0x11D`) + Vandermonde matrix matching `reed-solomon-erasure 6.0` (Rust) and `ReedSolomonGf256` (Kotlin) byte-for-byte.
     - Colorimetry: SDR streams use **BT.709 Limited/Studio range (`16–235`)** end-to-end (`DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709`, MF `MFNominalRange_16_235`, Android `COLOR_RANGE_LIMITED`); HDR10 streams use **BT.2020 `ST.2084 PQ` Limited (`16–235`)** only when the host monitor genuinely has Windows HDR active (`is_output_hdr_active`) and the client sets `enableHdr = true`.
   - **Audio Redundancy (`Opus 10ms` + In-Band FEC + `N-1` Piggyback):**
     - 16-byte `AudioFramePacket` header: `[frame_seq (4B) | timestamp_ms (4B) | current_len (2B) | prev_len (2B) | inband_fec_enabled (1B) | channels (1B) | sample_rate_div100 (2B)]` followed by `current_opus` and `prev_opus`.
   - **Pointer, Input & Telemetry:**
     - `PointerUpdate` (21B header + optional BGRA pixels; position-only UDP updates merge with the cached TLS `PointerShape`), `InputPacket` (13B header + `Gamepad`/`MouseMove`/`MouseButton`/`MouseWheel`/`KeyboardKey`/`GyroAim`; absolute `MouseMove` coordinates `0..65535` map directly to the streamed primary/FOCUS display without `MOUSEEVENTF_VIRTUALDESK`), and 24-byte `TelemetryFeedback` (200ms cadence).
   - **Adaptive UDP Micro-Pacing & Windows qWave QoS:**
     - `AdaptivePacer`: `0ms` delay for `<= 6` packets; linear micro-pacing window `500us..=1500us` for larger frames; `PrioritizedMediaQueue` always dequeues Audio ahead of Pointer and Video.
     - `attach_qwave_flow` binds Windows `QOSCreateHandle` / `QOSAddSocketToFlow(QOSTrafficTypeAudioVideo)` after `bind()` with graceful degradation when `QWAVE` is stopped.

## Cross-Language Test Vectors

All canonical golden vectors live in [shared/test-vectors/protocol_vectors.json](../shared/test-vectors/protocol_vectors.json) and are verified byte-for-byte by both `warp-proto` (`cargo test -p warp-proto`) and `:core-proto` (`./gradlew :core-proto:test`).
