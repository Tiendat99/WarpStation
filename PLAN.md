# PLAN.md — Hệ sinh thái Dual-App Standalone Thay thế Hoàn toàn Moonlight / Sunshine (Apollo / Artemis) & SGDBoop

> **Trạng thái (v0.3 — Đang triển khai):** Nâng cấp toàn diện lên **v0.3 (`WARP-BOY // ORBITAL CONSOLE` trên GPUI & Jetpack Compose đồng bộ 100%)**:
> - **Ghép nối 100% QR-Only ("Mở là Chơi"):** Xóa bỏ hoàn toàn cơ chế nhập tay IP/Port, mã PIN 6 số và dán link thủ công trên UI; mDNS chỉ chạy ngầm tự cập nhật IP cho PC đã pair; Android tự kết nối PC gần nhất hoặc mở thẳng Camera QR nếu chưa pair.
> - **Đập đi xây lại toàn bộ UI PC bằng GPUI (`gpui 0.3.0`):** Giao diện GPU DirectX 11 siêu mượt với cửa sổ custom frameless không thanh tiêu đề Windows, điều khiển được bằng Chuột + Phím mũi tên + Tay cầm, **đồng bộ tuyệt đối 1:1** với Jetpack Compose phía Android theo chuẩn **Steam Big Screen / SteamOS Gaming Mode** kết hợp mỹ thuật **Game Boy + Space (`WARP-BOY ORBITAL`)**.
> - **Hoàn thiện triệt để các tính năng nền & Kiểm thử toàn diện:** 1-Click Online VDD + điều khiển nóng Named Pipe / IOCTL, Hardware Cursor tách rời (`PointerShape`), Gamepad-to-KB/M & ViGEm optional, Android `StreamActivity` Instant Resume mượt khi rớt Wi-Fi `< 15s`, kèm kiểm thử Unit/Integration & Real-User UI QA trên Windows và Android.
>
> **Ràng buộc môi trường Windows:** **Ứng dụng duy nhất cần cài trên Windows là Steam** — không cài Apollo/Sunshine, không cài SGDBoop, **mặc định KHÔNG yêu cầu cài `ViGEmBus` hay driver ngoài ở chế độ Standard** (`warp-station.exe` chạy portable 1 file duy nhất). Riêng với **FOCUS Mode** (tắt hẳn màn hình vật lý, ngưng GPU scanout lên monitor & giả lập màn hình khớp 100% độ phân giải/Hz điện thoại), app hỗ trợ **1-Click Provisioning có kiểm tra SHA-256** cho `IddCx` Virtual Display Driver chuẩn sạch (vì ràng buộc kỹ thuật của Windows WDDM/DWM — xem §4.4 & §4.5).

---

## 1. Phạm vi Thay thế & Nguyên tắc Clean-Room

### 1.1. Bảng ánh xạ thay thế 1-đối-1

| Thành phần cũ | Vai trò trước đây | Giải pháp mới trong Dual-App |
| :--- | :--- | :--- |
| **SGDBoop / BoilR / Steam ROM Manager** | Tạo non-Steam shortcut (`shortcuts.vdf`), tải ảnh bìa vào `grid/` | **Module Steam & Auto-Artwork (SteamGridDB + Fallback Offline):** Tự quét thư mục game, tìm ảnh trên SteamGridDB / Steam Store / trích PE icon độ phân giải cao + dựng bộ poster/hero/logo đồng bộ; tự sync ngầm khi mở app. |
| **GlosSI / ViGEmBus / Steam Config tweaks** | Giả lập tay cầm XInput hoặc ép Steam Input cho non-Steam game | **Chiến lược Zero-Driver Controller 3 tầng:** Embedded User-Mode `XInput` Shim DLL (`warp-xinput-shim` nhúng trong `.exe`) + `SendInput` KB/Mouse (kèm Gamepad->KB/M mapper) + `localconfig.vdf` (`UseSteamControllerConfig`), không cần cài `ViGEmBus` mặc định (chỉ dùng `ViGEmBus` optional nếu gặp game Anti-Cheat/UWP). |
| **Sunshine / Apollo (+ SudoVDA / libdisplaydevice)** | Streaming host Windows, Virtual Display, tắt monitor vật lý, khớp Res/Hz client | **Module Streaming Host + FOCUS Mode trong `warp-station.exe`:** DXGI Desktop Duplication (`DuplicateOutput1`) + WGC, D3D11 zero-copy (`SetGPUThreadPriority`) -> Media Foundation HW Encoder, WASAPI Loopback + Opus, Zero-Driver Input (`warp-xinput-shim` + `SendInput`), **FOCUS Mode (`IddCx` Pipe/IOCTL + `SetDisplayConfig` ngắt scanout monitor vật lý & khớp Res/Hz/HDR client + OS/Network Performance Tuner)**, Watchdog `--guardian` khôi phục màn hình/âm thanh/power plan. |
| **Moonlight / Artemis (Android)** | Android client nhận stream, `MediaCodec`, `AudioTrack`/Oboe, tay cầm Android, khớp Hz | **Android App viết mới bằng Kotlin:** Compose UI đồng bộ 1:1 với PC GPUI, tự đọc `Display.getSupportedModes()` gửi PC để khớp Res/Hz, `MediaCodec` `SurfaceView` (`KEY_LOW_LATENCY`, `Surface.setFrameRate`, `preferredDisplayModeId`), `GameManager.setGameState`, `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`), `InputDevice` không poll pin (tránh stutter), Instant Resume & Quick Menu overlay. |

### 1.2. Nguyên tắc Clean-Room & Bản quyền (GPLv3 Isolation)
- Các repo tham chiếu (`LizardByte/Sunshine`, `LizardByte/libdisplaydevice`, `ClassicOldSong/Apollo`, `SudoMaker/SudoVDA`, `VirtualDrivers/Virtual-Display-Driver`, `nomi-san/parsec-vdd`, `moonlight-stream/moonlight-android`, `ClassicOldSong/Artemis`, `SteamGridDB/SGDBoop`, `PhilipK/BoilR`, `Alia5/GlosSI`) đa phần dùng giấy phép **GPLv3**, **MIT/MS-PL** (cho driver IddCx), hoặc kiến trúc C/C++/Java cũ.
- Dự án này **chỉ tham khảo nguyên lý kỹ thuật, Windows/Android OS API (`SetDisplayConfig`, `IddCx`, `SetProcessInformation`, `avrt.dll`, `Display.Mode`, `Surface.setFrameRate`), cấu trúc file VDF và các bài học sửa lỗi** từ các repo trên, sau đó **tự thiết kế giao thức và viết mới 100% bằng Rust & Kotlin**. Không copy-paste source code C/C++/Java từ repo gốc.

---

## 2. Kiến trúc Tổng thể & Giao thức Truyền tải

### 2.1. Sơ đồ hệ thống Dual-App

```mermaid
flowchart LR
    subgraph Android["Android Client (Kotlin + Jetpack Compose — WARP-BOY ORBITAL)"]
        QR_A["CameraX + ZXing QR Scan (Zero Manual IP)"] --> NET_A["Control (TLS 1.3) + Media/Input (UDP + AEAD)"]
        DPROBE["Display Probe (Modes / Hz / HDR / Insets)"] --> NET_A
        GP["Tay cầm Bluetooth / USB-C"] --> INP["InputHandler (No Battery Poll + Unbuffered)"]
        INP --> NET_A
        NET_A --> DEC["MediaCodec (SurfaceView LOW_LATENCY) + AudioTrack + Hardware Cursor"]
        DEC --> SCR["Màn hình (setFrameRate + GameState) & Rung + Instant Resume"]
    end

    subgraph Windows["Windows Host (warp-station.exe — Pure Rust GPUI Portable)"]
        NET_W["TLS 1.3 Server + UDP/FEC/Pacing + PointerShape"] <--> NET_A
        NET_W --> FOCUS["FOCUS Engine (IddCx Pipe/IOCTL + SetDisplayConfig + OS/GPU Tuner)"]
        FOCUS --> MON["Tắt Monitor Vật lý (0 Scanout) & Tạo Màn ảo Khớp Client"]
        NET_W --> VIG["Zero-Driver Input: Embedded XInput Shim + SendInput KB/M + Optional ViGEm"]
        CAP["DXGI DDA1 / WGC -> D3D11 NV12/P010 -> MF HW Encode"] --> NET_W
        AUD["WASAPI Loopback (Audio-First Isolate) -> Opus"] --> NET_W
        GUI["GPUI Frameless Console UI (0% GPU khi Tray/Focus) + Tray"] --> STM["Auto Steam Sync (shortcuts.vdf / localconfig.vdf / grid / SGDB)"]
        NET_W --> LAUNCH["Native Process Lifecycle Tracker"]
        LAUNCH --> GAME["Game .exe / steam://rungameid/LONG_ID / Steam Big Picture"]
    end
```

### 2.2. Kiến trúc Giao thức Tự thiết kế (`warp-proto`)
Hệ thống dùng **giao thức 2 kênh gọn nhẹ**, chuẩn hóa dùng chung giữa Rust (`warp-proto`) và Kotlin (`core-proto`):

1. **Ghép nối 100% QR-Only & Cập nhật IP Ngầm (Zero Manual IP / Zero PIN):**
   - **Ghép nối thiết bị mới (100% QR):** Windows Host sinh mã **QR Bootstrap (`warpstation://pair/v1`)** chứa `host_uuid`, `host_name`, danh sách mọi IPv4 LAN/Ethernet/Tailscale/WireGuard (`addrs`), `port`, `fp` (SHA-256 TLS cert), `mac` (WoL), và `token` (128-bit ephemeral secret, TTL 120s). Android quét QR bằng CameraX + ZXing, tự probe song song tất cả IP, kiểm tra SHA-256 cert pinning, thực hiện HMAC-SHA256 proof qua TLS 1.3 và lưu thông tin Host.
   - **Loại bỏ hoàn toàn UI thủ công:** Không có ô nhập tay IP/Port, không có nút ghép nối bằng mã PIN 6 số, và không có hộp thoại dán link thủ công trên bản phát hành (bản `debug` test có thể dùng instrumentation intent nội bộ khi chạy E2E QA trên emulator không có webcam).
   - **Silent Background mDNS IP Refresh + Wake-on-LAN:** UDP Discovery / mDNS (`_warpstation._udp.local`) chỉ chạy âm thầm ở nền để tự cập nhật IP mới cho **PC đã pair** nếu router cấp DHCP IP khác, kết hợp gửi Wake-on-LAN UDP Magic Packet cổng 9 khi PC đang Sleep.
2. **Control Channel (`TCP + TLS 1.3`, port mặc định `48100`):**
   - Dùng `rustls` (Windows) và `javax.net.ssl.SSLSocket` / `TLS 1.3` có sẵn của Android.
   - Truyền message JSON có độ dài frame: danh sách game + artwork (`Poster`, `Grid`, `Hero`, `Logo`), trạng thái phiên đang chạy (**Instant Resume** nếu Wi-Fi vừa đứt `< 15s`), `StartSession(...)`, `StopSession`, `RequestIDR`, `Heartbeat`, `ClipboardSync`, `HostTelemetry`, `RumbleEvent`, `CheckHostUpdate`, `TriggerHostUpdate`.
   - **`ClientDisplayProfile` (phục vụ FOCUS Mode & Auto-Match):** Trước khi vào game, Android gửi thông số màn hình thật gồm `client_uuid`, `native_width`, `native_height`, `render_scale_preset` (`Native` / `Balanced 0.75x` / `1080p Aspect-Matched`), `supported_refresh_rates`, `preferred_fps`, `hdr_capabilities`, `orientation`, và `safe_insets`.
3. **Media & Low-Latency Input Channel (`UDP + ChaCha20-Poly1305 AEAD`, port mặc định `48101`):**
   - Khóa phiên 256-bit trao đổi qua kênh TLS 1.3 mỗi phiên stream.
   - **Host -> Client (Video + Hardware Cursor tách rời + Adaptive Micro-Pacing & qWave QoS):** Cắt frame `H.264`/`HEVC`/`AV1` (`NV12` / `P010`) thành packet MTU (~1200 bytes) + **Reed-Solomon FEC** (`reed-solomon-erasure` Rust / GF(2^8) Kotlin), **Adaptive UDP Micro-Pacing** (`<= 6` packets bắn 0ms; frame lớn rải 0.5–1.5ms), **Windows qWave (`QOSCreateHandle` / `QOSAddSocketToFlow`)**, và gói **`PointerShape` / `PointerPos` tách rời** để vẽ con trỏ chuột trên Android với 0ms trễ nén video.
   - **Host -> Client (Audio + Chống mất gói):** Opus frame **10ms** (48kHz stereo) bật **`OPUS_SET_INBAND_FEC(1)` kèm piggyback frame `N-1`** ưu tiên gửi trước hàng đợi Video.
   - **Client -> Host (Input & Adaptive Bitrate Feedback):** Trạng thái tay cầm, chuột/bàn phím, gyro aim + ack nút rời rạc + `TelemetryFeedback` mỗi 200ms phục vụ thuật toán **AIMD Adaptive Bitrate (ABR)**.

---

## 3. Cấu trúc Monorepo (`WarpStation`)

```text
WarpStation\
├── PLAN.md                      # Tài liệu kế hoạch tổng thể (v0.3)
├── assets\
│   ├── fonts\                   # Be Vietnam Pro + JetBrains Mono / Space Grotesk
│   └── icons\                   # warpstation.ico, app_icon_256.png, SVG/PNG vector icons
├── host-rust\                   # Workspace Rust cho Windows Host
│   ├── Cargo.toml               # gpui 0.3.0, LTO, strip=true, panic="abort", opt-level=3 hot paths
│   └── crates\
│       ├── warp-proto\          # Gói tin, crypto AEAD, Reed-Solomon FEC, QR payload, pacing, qWave
│       ├── warp-steam\          # Scanner, VDF (shortcuts/localconfig/loginusers), SteamGridDB, Artwork, Backup
│       ├── warp-win\            # Registry, PE icon & IAT inspector, Process tracker, Focus OS/WLAN/Power/Display watchdog
│       ├── warp-xinput-shim\    # DLL proxy thuần Rust (x64 & x86) đọc Shared Memory + trả XInput/Rumble
│       ├── warp-stream\         # DXGI/WGC capture, D3D11 NV12/P010, MF HW encode, Focus VDD Pipe/IOCTL engine, WASAPI+Opus, GamepadBackend
│       └── warp-app\            # Binary crate duy nhất: GPUI Console UI + System Tray + Streaming Server + CLI + embedded shims
│           └── src\gui\
│               ├── mod.rs       # GPUI Application lifecycle, custom frameless window, tray bridge, zero-GPU freeze
│               ├── theme.rs     # WARP-BOY // ORBITAL CONSOLE design tokens, fonts, Vi/En strings
│               ├── components.rs# Orbital rail, Big Screen hero, carousel, focus ring, hint bar, badges
│               ├── gamepad_nav.rs# Điều hướng D-pad/Phím mũi tên/Gamepad (A/B/X/Y/LB/RB) cho GPUI
│               ├── station_view.rs# Màn Home (Full-bleed Hero + Logo + Jump Back In + QR Quick Connect)
│               ├── library_view.rs# Màn Library (2:3 Poster Vault + Slide-over Inspector Drawer + SGDB Picker)
│               ├── qr_view.rs   # Màn Link QR (High-contrast Phosphor QR frame + Linked Devices + Revoke)
│               ├── sync_view.rs # Màn Steam Sync (Dry-run diff preview, backup/restore, folder config)
│               ├── settings_view.rs# Màn System (Focus VDD 1-Click, Doctor, Codec/ABR, Self-Update)
│               └── tray.rs      # tray-icon System Tray
└── client-android\              # Project Android Gradle (Kotlin + Jetpack Compose)
    ├── core-proto\              # Silent mDNS refresh, QR-Only TLS 1.3 pairing/control, UDP AEAD + FEC + PointerShape
    ├── core-media\              # Display.Mode probe, Surface.setFrameRate, MediaCodec SurfaceView + AudioTrack/Opus
    ├── core-input\              # Gamepad mapper (no battery-poll stutter), haptics/rumble, gyro, touch trackpad
    └── app\                     # Jetpack Compose UI đồng bộ 1:1 với GPUI (WARP-BOY ORBITAL + Steam Big Screen Mode)
```

### Portable Layout khi chạy trên Windows
Chỉ cần 1 file `warp-station.exe`, mọi dữ liệu nằm gọn trong `./data/` cạnh file `.exe`:
```text
D:\Tools\WarpStation\
├── warp-station.exe
└── data\
    ├── config.toml                # Thư mục quét game, codec/bitrate/port, Focus Mode & Performance preset
    ├── state.json                 # Danh sách game quản lý, AppID Steam, controller profile, thống kê
    ├── active_shims.json          # Write-Ahead Journal khôi phục DLL shim nếu crash
    ├── active_focus_snapshot.json # Write-Ahead Snapshot topology màn hình, audio, power plan, WLAN
    ├── paired_clients.json        # Chứng chỉ & tên thiết bị Android đã pair (kèm client_uuid)
    ├── certs\                     # Host TLS identity cert/key
    ├── backups\<timestamp>\       # Snapshot nguyên bản shortcuts.vdf, localconfig.vdf trước mỗi lần ghi
    ├── cache\art\                 # Artwork PNG/WebP dùng chung cho Steam grid & gửi sang Android
    ├── drivers\                   # Gói driver IddCx đã verify SHA-256 nếu bật 1-Click Focus VDD
    └── logs\                      # app.log, stream.log
```

---

## 4. Thiết kế Chi tiết Windows Host (`host-rust`)

### 4.1. Giao diện GPUI Frameless Console, Chạy Ngầm & Auto-Sync (Thay thế `eframe`/`egui`)
1. **GPUI GPU-Accelerated Custom Frameless UI & System Tray:**
   - Xây dựng lại toàn bộ UI Windows Host bằng **`gpui` (`0.3.0`)** chạy native DirectX 11 GPU-accelerated, cửa sổ **custom frameless** (không viền tiêu đề trắng mặc định của Windows, tích hợp drag region + nút Minimize-to-Tray / Maximize / Close-to-Tray theo phong cách Space Console).
   - **Zero-Terminal & Single-Instance:** `#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]`, dùng `AttachConsole` riêng cho CLI `doctor`, gắn `CREATE_NO_WINDOW` cho mọi tiến trình con, và `Local\WarpStationInstanceMutex` để mở lại cửa sổ đang thu gọn dưới Tray.
   - **0% GPU/VRAM khi thu gọn hoặc FOCUS Mode:** Đóng cửa sổ sẽ ẩn/đóng GPUI view xuống System Tray (`tray-icon`), giải phóng GPU render surface để game dùng 100% tài nguyên; tự động tạm dừng vẽ khi đang stream.
2. **Tự động hóa "Mở là Chơi" & Quét Thư mục Thông minh:**
   - Tự dò đường dẫn Steam, thư viện Steam và các thư mục game phổ biến ngay lần đầu mở; theo dõi nền bằng `notify`, lọc `.exe` phụ trợ, trích PE icon + kiểm tra độ tương thích 3 lớp.
   - **Tích hợp sẵn thẻ `Steam Big Picture` / `Windows Desktop`** để người dùng có thể mở thẳng Steam Big Picture hoặc Desktop từ điện thoại mà không cần thêm game thủ công.
3. **Auto-Artwork 3 Tầng (SteamGridDB + Steam Store + Space-GameBoy Procedural):**
   - Tầng 1: Ảnh cục bộ (`cover.*`, `hero.*`, `logo.*`).
   - Tầng 2A: **SteamGridDB API v2** (`/search/autocomplete`, `/grids`, `/heroes`, `/logos`, `/icons`) + **SteamGridDB Picker** đổi ảnh trực tiếp trong Inspector Drawer.
   - Tầng 2B: **Steam Store Search** (`store.steampowered.com/api/storesearch`) fallback không cần API key.
   - Tầng 3: **Procedural Card Renderer** phong cách WARP-BOY ORBITAL từ PE icon `.exe` + font nhúng.
4. **Cơ chế Background Auto-Sync An toàn với Steam:**
   - So sánh diff với `state.json` & `shortcuts.vdf`; chỉ tác động Steam khi có thay đổi và không có game đang chạy (`steam.exe -shutdown` -> Backup có SHA-256 -> Atomic Write + Round-trip verify -> `steam.exe -silent`).

### 4.2. Controller Engine: Zero-Driver Shim + SendInput KB/M + Optional ViGEmBus
- **Tầng 1 (Mặc định cho Game XInput): Embedded User-Mode `warp-xinput-shim` (`x64` & `x86` DLL)**
  - Nhúng thẳng vào `.exe` bằng `include_bytes!()`, export đầy đủ cả ordinal ẩn `100` (`XInputGetStateEx` mang bit Guide `0x0400`) – `103`, giao tiếp Named Shared Memory (`Local\WarpStationPad_<slot>`) đọc nút/analog/trigger và trả motor rung về Android, tự tắt `UseSteamControllerConfig` trong `localconfig.vdf` để tránh double-input, và dọn sạch bằng Write-Ahead Journal + SHA-256 check.
- **Tầng 2 (`SendInput` KB/Mouse + Gamepad-to-KB/M Mapper):**
  - Ánh xạ chuột/bàn phím (`SendInput` scan codes, relative delta khi `ClipCursor` khóa chuột FPS, absolute cho touch) **và bộ dịch Gamepad -> WASD/Mouse/Shortcuts** (`GamepadToKbMouseMapper`) cho game cũ không hỗ trợ XInput hoặc điều hướng Steam Big Picture / Desktop.
- **Tầng 3 (Optional `ViGEmBus` cho Anti-Cheat/UWP):**
  - Hoàn thiện `OptionalViGemAdapter` nạp động `ViGEmClient.dll` (chỉ kích hoạt khi người dùng tự cài thêm `ViGEmBus` và bật chế độ ViGEm cho game Anti-Cheat/UWP/WGI; mặc định vẫn 0 driver ngoài).

### 4.3. Streaming Capture, Hardware Encode, Hardware Cursor & Audio Engine
1. **Video Capture (`IDXGIOutput5::DuplicateOutput1` + `WGC`) & Hardware Cursor (`PointerShape`):**
   - Bắt frame trực tiếp trên GPU với `SetGPUThreadPriority(7)`, phục hồi `< 100ms` khi gặp `DXGI_ERROR_ACCESS_LOST`, thông báo UAC Secure Desktop lên HUD Android, `SetThreadExecutionState` chặn Sleep.
   - **Tách riêng Con trỏ Chuột (`PointerShape` / `PointerPos`):** Đọc `GetFramePointerShape` (`DXGI_OUTDUPL_POINTER_SHAPE_INFO`) và gửi packet `PointerShapePacket` / `PointerPosPacket` qua UDP AEAD để Android overlay con trỏ sắc nét với 0ms trễ nén video (tự ẩn khi FPS lock cursor).
2. **Color Space, HDR Tone-Mapping & Zero-Copy Hardware Encode (`H.264` / `HEVC` / `AV1`):**
   - GPU `D3D11VideoProcessor` (`BGRA -> NV12` / `P010` + ACES/Reinhard HDR->SDR Tone-Mapping) -> `MFCreateDXGISurfaceBuffer` -> **Media Foundation Hardware MFT** (`AVLowLatencyMode = TRUE`, 0 B-frame, Intra-Refresh, **AIMD Adaptive Bitrate** mỗi 200ms).
3. **Audio Capture & Encode (`WASAPI` 3-Tier Audio-First Isolation + `libopus`):**
   - Chuyển Default Audio Endpoint sang `Steam Streaming Speakers` trước khi tắt màn hình vật lý (hoặc dùng Per-Process Loopback `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`), encode Opus **10ms + In-Band FEC + N-1 piggyback**, ưu tiên gửi trước Video.

### 4.4 & 4.5. `Standard Mode` vs `FOCUS Mode` (`IddCx` VDD Pipe/IOCTL + `--guardian`)
- **`Standard Mode` (Zero-Driver Default):** Chạy 100% portable 1 file, không cần driver ảo.
- **`FOCUS Mode` (Tắt Monitor Vật lý + Ngưng GPU Scanout + Khớp Res/Hz/HDR Android):**
  - **1-Click Online Provisioning (`MttVddBackend`):** Tải gói `VirtualDrivers/Virtual-Display-Driver` (MIT, ký số SignPath) từ GitHub Release chính thức, kiểm tra **SHA-256** nghiêm ngặt, giải nén thuần Rust (`zip`), cài đặt và cấp quyền ghi `vdd_settings.xml` (chọn đúng dGPU adapter trên laptop Optimus).
  - **Điều khiển nóng không cần reboot (`VirtualDisplayBackend`):**
    - `MttVddBackend`: Giao tiếp trực tiếp qua Named Pipe `\\.\pipe\MTTVirtualDisplayPipe` (`DISPLAY_COUNT 1/0`, `HDRPLUS`, `SDR10BIT`, `RELOAD_DRIVER`) + ghi `vdd_settings.xml` (thêm mode khớp `ClientDisplayProfile` `/8` Landscape + Fallback Mode Pool).
    - `SudoVdaBackend`: Giao tiếp trực tiếp `SetupDiGetClassDevs` (`SUVDA_INTERFACE_GUID`) + `DeviceIoControl` (`IOCTL_SET_RENDER_ADAPTER`, `IOCTL_ADD_VIRTUAL_DISPLAY`, `IOCTL_REMOVE_VIRTUAL_DISPLAY`).
    - `ParsecVddBackend`: Giao tiếp registry + IOCTL tương thích.
    - `SoftFocusFallback`: `ChangeDisplaySettingsExW` + DDC/CI VCP `0xD6` khi không có VDD.
  - **Quy trình 7 Bước Nguyên tử + Out-of-Process `--guardian`:** Write-Ahead Snapshot (`active_focus_snapshot.json`) -> spawn `--guardian <pid>` (< 50ms rollback khi crash/End Task kể cả với `panic = "abort"`) -> Audio-First Isolation -> Spawn Virtual Display -> `SetDisplayConfig` (KHÔNG `SDC_SAVE_TO_DATABASE`, `active_paths >= 1`) -> OS Perf Tuner (`SetProcessInformation` tắt `0x1` & `0x4`, MMCSS `"Games"`/`"Pro Audio"`, `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, đóng băng GPUI) -> 15s Instant Resume Grace Period & Panic Hotkey `Ctrl+Alt+Shift+R`.

---

## 5. Thiết kế Chi tiết Android Client (`client-android` — Native Kotlin)

### 5.1. Ngăn xếp Kỹ thuật & Giao diện Đồng bộ Tuyệt đối
- **Kotlin + Jetpack Compose (Material 3)** + Coroutines/Flow, `minSdk = 26`, tối ưu sâu API 29–35 (`WAKE_LOCK`, `WIFI_MODE_FULL_LOW_LATENCY`, `android:appCategory="game"`, `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`).
- **QR-Only & Mở là Chơi:**
  - Nếu chưa có Host nào được lưu -> vào thẳng màn **QR Scanner HUD** (CameraX + ZXing `TRY_HARDER` + `ALSO_INVERTED` + tap-to-focus, không ô nhập IP, không PIN).
  - Nếu đã có Host -> tự kết nối ngay khi mở app (mDNS nền tự cập nhật nếu đổi IP LAN, nút Wake PC nếu Host ngủ), focus ngay thẻ game gần nhất trên Home Hero -> bấm `A` hoặc chạm `WARP IN` là vào game ngay!

### 5.2. Pipeline Video, Hardware Cursor, Audio, Input & Instant Resume
1. **`DisplayProfileProbe`, `SurfaceView` & Refresh Rate Locking:**
   - Gửi `ClientDisplayProfile` chuẩn, khóa Hz qua `preferredDisplayModeId` + `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)`, `MediaCodec` async (`FEATURE_LowLatency`, 500ms stall fallback ladder), `Immediate` (drop stale) / `Balanced` (Choreographer `nextVsyncNs`).
2. **Hardware Cursor Overlay (`PointerShape`):**
   - Nhận gói `PointerShape` / `PointerPos` qua UDP và render lớp con trỏ phần cứng mượt ngay trên khung stream (ẩn khi game lock chuột FPS).
3. **`AudioTrack` Low-Latency + Opus 10ms FEC**, **`GamepadInputMapper` (không poll pin, `requestUnbufferedDispatch`)**, **Haptics/Rung**, **Gyroscope ADS Aim**, **Touch Trackpad & Virtual Gamepad Editor**.
4. **Seamless Instant Resume trong `StreamActivity`:**
   - Khi Wi-Fi chập chờn `< 15s`, `StreamActivity` không thoát vội về Home mà hiện **Orbital Reconnecting HUD** thanh lịch, tự probe lại UDP/TLS (`sessionResumeCheck`) và nối lại video/audio + `RequestIDR` ngay khi có mạng (kèm nút "Thoát phiên" nếu người dùng muốn hủy ngay).

---

## 6. Cơ chế An toàn Dữ liệu & Watchdog ("Zero-Data-Loss Protocol")

| Cơ chế | Áp dụng cho | Cách hoạt động |
| :--- | :--- | :--- |
| **Safe Background Auto-Sync & Lock Guard** | `shortcuts.vdf`, `localconfig.vdf` | Chỉ ghi khi diff thay đổi và không có game đang chạy; `steam.exe -shutdown` -> backup -> atomic write -> `steam.exe -silent`. |
| **Timestamped Backup & Round-trip Check** | Tất cả file config Steam & `./data/` | Copy bản gốc sang `./data/backups/<timestamp>/` (giữ 20 bản kèm `.sha256`); ghi `.warp.tmp` -> `sync_all()` -> parse ngược kiểm tra hợp lệ -> `MoveFileExW`. |
| **Ownership Manifest (`state.json`)** | Non-Steam Shortcuts | Chỉ quản lý shortcut của WarpStation; bảo toàn 100% shortcut và config có sẵn của user. |
| **Write-Ahead Shim & Focus Recovery (`--guardian`)** | `active_shims.json`, `active_focus_snapshot.json` | Phục hồi `< 50ms` khi crash/`End Task`; verify SHA-256 trước khi gỡ `xinput*.dll`; giữ 15s Instant Resume; không dùng `SDC_SAVE_TO_DATABASE`. |
| **Bảo mật mạng & QR-Only** | Kênh điều khiển & Streaming | TLS 1.3 mTLS pinning sau khi quét QR `warpstation://pair/v1`; UDP mã hóa ChaCha20-Poly1305 AEAD. |

---

## 7. Thiết kế Đồng bộ Tuyệt đối UI/UX v0.3: GPUI (PC) ↔ Jetpack Compose (Android)

> **Mục tiêu:** Cả hai nền tảng dùng chung một **Ngôn ngữ Thiết kế `WARP-BOY // ORBITAL CONSOLE`** kết hợp **kiến trúc UX chuẩn Steam Big Screen Mode** — nhìn từ xa hay cầm tay đều nhận ra cùng một hệ sinh thái, thao tác mượt mà 120fps, tối giản số bước bấm ("mở là chơi").

### 7.1. Hệ thống Token Mỹ thuật Thống nhất (`WarpOrbitalTokens`)

| Token | Giá trị Hex | Vai trò trong cả GPUI (`theme.rs`) & Compose (`WarpTheme.kt`) |
| :--- | :--- | :--- |
| `VoidCanvas` | `#07090F` | Nền không gian sâu nhất (window canvas + starfield/nebula vignette) |
| `OrbitalSlate` | `#0F1420` | Thanh điều hướng Rail/Header, Quick Menu, Dock |
| `CartridgeBay` | `#171F30` | Bề mặt card game, panel cài đặt, inspector drawer |
| `SurfaceHover` | `#1E2940` | Trạng thái hover / đang chọn trong danh sách |
| `HairlineBorder` | `#23304A` | Viền mảnh 1px tách lớp tinh tế |
| `PhosphorMint` | `#34D399` | **Game Boy Phosphor** — Viền Focus phát sáng (`FocusRing`), nút `WARP IN / PLAY`, trạng thái Online/Ready |
| `IonCyan` | `#38BDF8` | **Space Telemetry** — Highlight tab active, QR scanner laser, badge tương thích, FOCUS Mode pill |
| `NebulaAmber` | `#FBBF24` | Trạng thái đang kết nối / quét / cảnh báo nhẹ |
| `NovaCoral` | `#FB7185` | Lỗi / Thu hồi thiết bị / Nút dừng phiên |
| `StarlightText` | `#F3F6FA` | Tiêu đề chính & chữ hiển thị độ tương phản cao |
| `NebulaMuted` | `#8A99AD` | Chữ phụ, metadata, telemetry label |

### 7.2. Kiến trúc Màn hình & Tương tác Steam Big Screen Mode (1:1 Parity)

| Màn hình / Thành phần | PC Windows (GPUI `0.3.0` Custom Frameless) | Android (Jetpack Compose) |
| :--- | :--- | :--- |
| **Shell & Navigation** | Custom frameless titlebar (Logo + Host status pill + Quick QR pill + Minimize-to-Tray/Max/Close) + **Left Orbital Rail** (`Home`, `Library`, `Link QR`, `Steam Sync`, `System`) + **Bottom Controller Hint Bar** (`A` Mở/Chọn • `X` Thông tin/Ảnh • `Y` Tinh chỉnh • `LB/RB` Đổi tab • `Esc/B` Quay lại). | **Adaptive Console Shell**: Landscape dùng Top Steam Header / Orbital Rail + Bottom Hint Bar; Portrait tối ưu cầm 1 tay với Bottom Pill Bar; điều hướng 100% bằng D-pad/Shoulder `LB`/`RB` hoặc chạm. |
| **1. Home (`Station`)** | **Full-Bleed Hero Showcase** (`1920×620` crop + gradient vignette + Transparent Logo + Ambient Glow trích từ màu bìa) + nút chính **`WARP IN` (Chơi ngay trên PC / Sẵn sàng cho Mobile)** + **Horizontal "Jump Back In" Carousel** (card focus phóng to `1.06×` với viền `PhosphorMint` phát sáng) + thẻ **QR Quick Connect** gọn nếu chưa có máy pair. | **Full-Bleed Hero Showcase** giống hệt (Hero + Logo + Ambient Glow) + nút **`WARP IN` (1 chạm mở & stream ngay)** + **Horizontal "Jump Back In" Carousel** (card focus spring `1.06×` + viền `PhosphorMint`) + trạng thái PC Live / Wake PC 1 chạm. |
| **2. Library (`Vault`)** | Thanh tìm kiếm tức thì + chip lọc (`Tất cả`, `XInput Ready`, `Steam`, `Đã ẩn`) + **Lưới Poster 2:3** sạch sẽ (hiện tiêu đề/badge khi focus hoặc hover) + **Slide-over Cartridge Inspector Drawer** (đổi tên, args, Steam Input toggle, **SteamGridDB Picker**, ẩn/hiện). | Thanh tìm kiếm + chip lọc giống hệt + **Lưới Poster 2:3** (`2..5` cột thích ứng) + **Cartridge Detail Sheet** (thông số tương thích, đổi preset Focus/FPS riêng cho game hoặc Launch ngay). |
| **3. Link QR (`Dock`)** | Khung **Space Visor QR** lớn tương phản cao (`PhosphorMint` corner brackets + auto-refresh TTL countdown bar) + Danh sách thiết bị Android đã pair + nút 1 chạm **Thu hồi**. *(0 ô nhập PIN, 0 IP thủ công).* | **Mở thẳng CameraX + ZXing Space Visor HUD** nếu chưa từng pair (laser quét `IonCyan`, góc ngắm `PhosphorMint`, chạm lấy nét) + Danh sách PC đã pair (trạng thái Online/Sleep, Wake PC, Hủy ghép). *(0 ô nhập IP/Port/PIN/Paste).* |
| **4. Steam Sync / Quick Tune** | Tab **Steam Sync** hiển thị bảng Dry-Run Diff (`+` Thêm, `~` Sửa, `=` Giữ nguyên), nút Apply Safe Sync, quản lý thư mục quét & 20 bản Backup 1-Click Restore. | **`Y` Stream Tune Sheet** trượt gọn (bật/tắt FOCUS Mode, FPS `60/90/120/144Hz`, Resolution Scale, Codec `Auto/HEVC/H.264/AV1`, Frame Pacing, Gyro ADS). |
| **5. System & Updates** | Nâng cấp phần cứng `doctor` (GPU, NVENC/AMF/QSV, QWAVE, Audio Isolation, Focus VDD 1-Click Provisioning), cấu hình Codec/Bitrate/Language/Auto-Start Tray, kiểm tra & cài **Self-Update**. | Ngôn ngữ Vi/En, Gyro & Touch Gamepad Editor, kiểm tra & cài **Android Self-Update** + nút **Update PC từ xa**. |

---

## 8. Lộ trình Triển khai & Kiểm thử Chặt chẽ (v0.3 Execution Gates)

### Gate 1: QR-Only 100% & Silent mDNS Refresh
- Xóa toàn bộ UI & handler ghép nối bằng nhập tay IP/Port, PIN 6 số, và Paste Link trên Android (`HostsScreen.kt`, `QrScannerSheet.kt`, `WarpClientController.kt`) và PC (`gui/`, giữ `warp-proto` gọn sạch).
- Chuyển mDNS/UDP discovery trên Android thành bộ tự cập nhật IP ngầm cho `pairedHosts` khớp `hostUuid`; thực thi luồng khởi động **Open-and-Play**: chưa có PC pair -> mở thẳng `QrScannerSheet`; đã có PC pair -> tự nối ngay PC gần nhất.
- Thêm instrumentation/debug-only test hook cho E2E QA trên Emulator (compile-stripped ở `release`).
- **Verify:** `.\gradlew.bat lint testDebugUnitTest assembleDebug` + `cargo test -p warp-proto`.

### Gate 2: Đập đi Xây lại Toàn bộ UI PC bằng GPUI (`gpui 0.3.0`)
- Gỡ `eframe` khỏi `host-rust`, tích hợp `gpui = "0.3.0"` (DirectX 11, tắt default `windows-manifest` để không xung đột `winresource`).
- Xây dựng kiến trúc `warp-app/src/gui/` hoàn toàn mới với `WARP-BOY // ORBITAL CONSOLE` tokens, cửa sổ custom frameless, System Tray (`tray-icon`) với 0% GPU freeze khi ẩn, điều hướng bàn phím + tay cầm (`gamepad_nav.rs`), và đầy đủ 5 màn hình (`Home`, `Library` + `Inspector Drawer` + `SteamGridDB Picker`, `Link QR`, `Steam Sync`, `System & Settings`).
- Tự động hóa "Mở là Chơi": mở app tự quét thư mục, tự lấy artwork, tự sync Steam an toàn, tự hiện QR nếu chưa có thiết bị pair.
- **Verify:** `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --workspace --release`, và **Real-User Windows UI QA** (`real_user_windows`: kiểm tra hiển thị cửa sổ frameless GPUI, chuyển các tab bằng click + phím/tay cầm, kiểm tra QR render, Inspector Drawer, Tray minimize/restore, không có terminal window).

### Gate 3: Đồng bộ Tuyệt đối Jetpack Compose Android (`WARP-BOY ORBITAL` + Steam Big Screen Mode)
- Đồng bộ 100% bảng màu `WarpColors` (`VoidCanvas #07090F`, `PhosphorMint #34D399`, `IonCyan #38BDF8`, ...), typography, spacing, focus ring phát sáng, spring `1.06×`, `ConsoleShell`, `StationHomeScreen` (Hero + Logo + Ambient Glow + `WARP IN` + Jump-Back-In Carousel), `LibraryScreen`, `QrScannerSheet` (Space Visor HUD), `StreamTuneSheet`, `QuickMenuOverlay`, `SettingsScreen`.
- **Verify:** `.\gradlew.bat lint testDebugUnitTest assembleDebug` + **Real-User Android UI QA** (`real_user_android` trên `Pixel_RealUser_API35` ở cả Portrait & Landscape: kiểm tra mở app lần đầu vào thẳng QR HUD, dùng debug hook nối với PC Host thật, kiểm tra Home Hero + Carousel + Library + Tune Sheet + Settings + 0 crash logcat).

### Gate 4: Hoàn thiện Toàn bộ Tính năng Streaming & VDD còn thiếu (`[~]` -> `[x]`)
- **FOCUS Mode VDD (`display/vdd.rs`, `display/mod.rs`):** Thêm 1-Click online download + verify SHA-256 cho `Virtual-Display-Driver` (`MttVDD`) và điều khiển nóng thực tế qua Named Pipe `\\.\pipe\MTTVirtualDisplayPipe`, `SudoVDA` IOCTLs, và `ParsecVdd` IOCTL.
- **Hardware Cursor (`PointerShape`) & Input:** Định nghĩa & gửi gói `PointerShape` / `PointerPos` qua UDP AEAD (`warp-proto` + `warp-stream` + `core-proto` + `StreamActivity` cursor overlay); hoàn thiện `OptionalViGemAdapter` dynamic load & `GamepadToKbMouseMapper` trong `SendInputKbMouse`.
- **Android `StreamActivity` Instant Resume:** Overlay tái kết nối tự động trong 15s grace period không thoát stream.
- **Thẻ `Steam Big Picture` / `Windows Desktop` mặc định** trên cả PC & Android.
- **Verify:** `cargo test --workspace`, `.\gradlew.bat testDebugUnitTest`, E2E test luồng nối PC GPUI <-> Android Client (đồng bộ danh sách game, tải artwork thật qua `GetArtwork`, kiểm tra `PointerShape` vector, kiểm tra `--guardian` snapshot rollback, kiểm tra Self-Update staging).

### Gate 5: Đóng gói & Kiểm thử Toàn diện Cuối cùng (Zero-Defect Gate)
- Chạy lại toàn bộ suite `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release`, `.\gradlew.bat lint testDebugUnitTest assembleDebug`, `scripts/package-release.ps1` kiểm tra portable `.zip` & `SHA256SUMS.txt`.
- Chạy Real-User E2E QA cả **Windows (`real_user_windows`)** và **Android (`real_user_android`)** xác nhận không lỗi crash, không cửa sổ terminal, không rò rỉ tài nguyên.

---

## 9. Rủi ro Kỹ thuật Chính & Best-Practice Solution (Tổng hợp)

1. **Tích hợp `gpui 0.3.0` trên Windows Portable (`panic = "abort"` + `winresource` + `tray-icon`):**
   - Tắt feature `windows-manifest` mặc định của `gpui` để tránh xung đột `.rc` resource với `winresource`.
   - Khi ẩn xuống Tray hoặc vào FOCUS Mode, đóng GPUI window handle (giữ tray event loop + tokio/std server threads chạy nền) để VRAM/GPU render về `0%`, và tạo lại GPUI window tức thì khi user click Tray icon hoặc mở instance thứ 2 qua `Local\WarpStationInstanceMutex`.
2. **Media Foundation HW Encoder MFT (`H.264`/`HEVC`/`AV1`):** Cô lập trong 1 `EncodeThread` MTA, `ID3D10Multithread::SetMultithreadProtected(TRUE)`, `MF_TRANSFORM_ASYNC_UNLOCK`, `IMFDXGIDeviceManager` zero-copy, VRAM Ring-Pool 3–4 texture, fallback ladder `MF HW (Matching) -> MF HW (Any) -> OpenH264`.
3. **Zero-Driver `warp-xinput-shim`:** Export đủ 7 hàm chuẩn + ordinal `100..103`, load `System32\xinput*.dll` tuyệt đối chống đệ quy, Write-Ahead Journal + SHA-256 verify cleanup, tự set `"UseSteamControllerConfig" = "0"`.
4. **Android `MediaCodec` đa chip:** Duyệt `MediaCodecList` lọc `!isSoftwareOnly`, kiểm tra `FEATURE_LowLatency`, 500ms stall watchdog tự hạ cấp và lưu profile ổn định theo `Build.MODEL`.
5. **An toàn `FOCUS Mode` & `--guardian`:** Không truyền `SDC_SAVE_TO_DATABASE`, `active_paths >= 1`, Audio-First Isolation (`Steam Streaming Speakers` / Process Loopback) trước khi ngắt monitor, `--guardian <pid>` hồi phục trong `< 50ms`.

---

## 10. Bảng Rà soát Toàn bộ PLAN (Trạng thái Mục tiêu v0.3)

> **Quy ước đánh dấu:** `[x]` Đã hoàn thành & kiểm chứng • `[~]` Đang chuyển tiếp / nâng cấp v0.3 • `[ ]` Sẽ triển khai trong v0.3

### A. Giao thức & Ghép nối QR-Only (`warp-proto`, `core-proto`)
- `[x]` Khung giao thức 2 kênh (`TCP TLS 1.3` + `UDP ChaCha20-Poly1305 AEAD` + `Reed-Solomon FEC` GF(2⁸)) & vector test chéo Rust ↔ Kotlin (`shared/test-vectors/`).
- `[x]` `ClientDisplayProfile`, `FocusModeConfig`, `AudioRedundancyEncoder/Receiver`, `AdaptivePacer`, `qWave` QoS, `CheckHostUpdate` / `TriggerHostUpdate` / `HostUpdateStatus`.
- `[x]` Ghép nối tức thì bằng QR Code (`warpstation://pair/v1`) & token 128-bit + quét đa IP LAN/VPN song song.
- `[x]` **Xóa hoàn toàn ghép nối PIN 6 số & nhập tay IP/Port**; chuyển mDNS/UDP discovery sang chế độ cập nhật IP ngầm cho PC đã pair.
- `[x]` **Gói tin `PointerUpdate` (`PointerShape` & `PointerPos`)** truyền con trỏ chuột tách rời qua UDP AEAD + vector test Rust ↔ Kotlin.

### B. Windows Host — Steam, Quét Game & Artwork (`warp-steam`, `warp-win`)
- `[x]` Quét thư mục game thông minh, `DirectoryWatcher`, phân loại PE/IAT 3 lớp, `shortcuts.vdf` & `localconfig.vdf` atomic write + 20 bản backup SHA-256 + Dry-Run Diff.
- `[x]` SteamGridDB API v2 + Steam Store keyless fallback + Procedural Card Renderer + `ControlMessage::GetArtwork`.
- `[x]` **Thẻ `Steam Big Picture` / `Windows Desktop`** tích hợp sẵn trong danh sách game và luồng tự động "Mở là Chơi" ngay lần khởi động đầu.

### C. Windows Host — Streaming, FOCUS Mode, Audio & Controller (`warp-stream`, `warp-xinput-shim`)
- `[x]` Capture `IDXGIOutput5::DuplicateOutput1` + `WGC` + `SetGPUThreadPriority(7)` + `D3D11VideoConverter` + `MF HW MFT` + `AimdAbrController` + `WASAPI` + static `libopus`.
- `[x]` `warp-xinput-shim` (`x64`/`x86` nhúng, ordinal `100..103`, Shared Memory + Rumble) + `OsPerfTunerGuard` + `--guardian` + Panic Hotkey `Ctrl+Alt+Shift+R` + `InstantResumeState`.
- `[x]` **FOCUS Mode VDD hoàn chỉnh:** 1-Click tải online `Virtual-Display-Driver` (verify SHA-256) + điều khiển nóng Named Pipe (`MTTVirtualDisplayPipe`) / `SudoVDA` IOCTL / `ParsecVdd` IOCTL.
- `[x]` **Hardware Cursor (`PointerUpdate` UDP), `GamepadToKbMouseMapper` & `OptionalViGemAdapter`** hoàn chỉnh.

### D. Windows Host — Giao diện GPUI Mới & Đóng gói (`warp-app`, `scripts`)
- `[x]` **Đập đi xây lại 100% UI PC bằng GPUI (`gpui 0.3.0`):** Cửa sổ custom frameless `WARP-BOY // ORBITAL CONSOLE` + Steam Big Screen Mode UX, điều hướng bàn phím + tay cầm, QR-Only, Inspector Drawer, Steam Sync, System & Updates, ẩn Tray 0% GPU.
- `[x]` Zero-Terminal Binary (`windows_subsystem = "windows"`, `AttachConsole`, `CREATE_NO_WINDOW`, single-instance mutex), Portable `.zip` & Self-Update (`--apply-update`).

### E. Android Client — Jetpack Compose Đồng bộ 1:1 & QR-Only (`client-android`)
- `[x]` `DisplayProfileProbe`, `StreamPowerAndWifiGuard`, `MediaCodec` async + 500ms stall fallback, `AudioTrack` low-latency, `GamepadInputMapper`, Haptics, Gyro, Trackpad, Self-Update + Remote PC Update.
- `[x]` **QR-Only 100% & Open-and-Play:** Xóa hoàn toàn UI nhập tay IP/PIN/Paste link; mở thẳng QR Scanner HUD nếu chưa pair, tự nối PC gần nhất + focus game nếu đã pair (kèm debug-only QA test hook).
- `[x]` **Đồng bộ 100% Design Tokens `WARP-BOY ORBITAL` + Steam Big Screen Mode** với GPUI PC (`WarpTheme.kt`, `ConsoleShell.kt`, `LibraryScreen.kt`, `HostsScreen.kt`, `QrScannerSheet.kt`, `StreamTuneSheet.kt`, `GameDetailSheet.kt`, `SettingsScreen.kt`).
- `[x]` **Instant Resume UX trong `StreamActivity` + Hardware Cursor Overlay** mượt mà không rớt phiên khi Wi-Fi gián đoạn `< 15s`.

### F. Kiểm thử Toàn diện & Real-User QA (Zero-Defect)
- `[x]` `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `.\gradlew.bat lint testDebugUnitTest assembleDebug`.
- `[x]` **Real-User Windows QA (`real_user_windows`)**: kiểm chứng GPUI window, điều hướng tab/keyboard/gamepad, QR code, Inspector, Tray, zero-terminal, portable `.zip`.
- `[x]` **Real-User Android QA (`real_user_android`)**: kiểm chứng `Pixel_RealUser_API35` Portrait & Landscape, QR-Only first launch, auto-connect & E2E stream/library sync với PC Host thật, 0 crash logcat.
