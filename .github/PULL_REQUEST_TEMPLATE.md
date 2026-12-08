## Summary

- What does this PR change and why?
- Related issue / phase:

## Clean-Room & Safety Checklist

- [ ] **Clean-Room verified:** 100% original code — no code copied/ported from GPLv3 projects (`Sunshine`, `Apollo`, `moonlight-android`, `Artemis`, `SGDBoop`, `BoilR`, `GlosSI`).
- [ ] **Windows zero-driver default preserved:** Standard Mode requires only Steam (no mandatory `ViGEmBus` or custom root CAs).
- [ ] **Safe FOCUS / Registry / VDF rules upheld:** Never passes `SDC_SAVE_TO_DATABASE`; write-ahead snapshots & SHA-256 shim journal preserved.
- [ ] **Zero battery polling on Android:** Controller path uses `requestUnbufferedDispatch` without polling `InputDevice.getBattery()`.

## Verification Evidence

- [ ] Windows Host: `.\scripts\build-host.ps1` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`)
- [ ] Android Client: `.\scripts\build-android.ps1` (`:core-proto:test`, `testDebugUnitTest`, `assembleDebug`)
- [ ] Cross-language protocol vectors (`shared/test-vectors/protocol_vectors.json`) pass on both Rust and Kotlin (if protocol touched).
