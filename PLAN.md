# PLAN.md — Hệ sinh thái Dual-App Standalone Thay thế Hoàn toàn Moonlight / Sunshine (Apollo / Artemis) & SGDBoop

> **Trạng thái:** Đã hoàn thành nâng cấp **v0.2 (UX/UI WARP-BOY // ORBITAL CONSOLE, QR Pairing, SteamGridDB + Server Artwork, Icon Pack hoàn chỉnh, Zero-Terminal Execution, Portable Standalone `.zip`, Self-Update PC & Mobile + Remote PC Update)** — xem **§9** và **§10 (Bảng Rà soát Toàn bộ PLAN: `[x]` Đã làm / `[~]` Một phần / `[ ]` Chưa làm)**.  
> **Ràng buộc môi trường Windows:** **Ứng dụng duy nhất cần cài trên Windows là Steam** — không cài Apollo/Sunshine, không cài SGDBoop, **mặc định KHÔNG yêu cầu cài `ViGEmBus` hay driver ngoài ở chế độ Standard** (`warp-station.exe` chạy portable 1 file duy nhất). Riêng với **FOCUS Mode** (tắt hẳn màn hình vật lý, ngưng GPU scanout lên monitor & giả lập màn hình khớp 100% độ phân giải/Hz điện thoại), app hỗ trợ **1-Click Provisioning có kiểm tra SHA-256** cho `IddCx` Virtual Display Driver chuẩn sạch (vì ràng buộc kỹ thuật của Windows WDDM/DWM — xem §4.4 & §4.5).  
> **Mục tiêu cốt lõi:** Xây dựng **1 cặp ứng dụng hoàn toàn mới (clean-room)** gồm:
> 1. **Windows Host (`warp-station.exe`) — Pure Rust, Standalone, Portable (1 file `.exe` duy nhất):** Giao diện Native `eframe`/`egui` tăng tốc GPU siêu nhẹ-mượt + chạy ngầm System Tray; tự động quét thư mục, tự trích icon & dựng ảnh bìa (không cần API key), tự động sync vào Steam khi mở app, tích hợp **Game Streaming Host** cùng **FOCUS Mode & Performance Tuner** tối ưu từng mili-giây cho trải nghiệm chơi game mượt nhất.
> 2. **Android Client (`WarpStation.apk`) — Native Kotlin (Jetpack Compose):** Tự động báo cáo năng lực màn hình (`Display.Mode` độ phân giải/Hz/HDR), duyệt thư viện game từ PC, giải mã video độ trễ cực thấp bằng `MediaCodec`, phát âm thanh độ trễ thấp, gửi input tay cầm Android -> PC kèm rung phản hồi & Quick Menu trong game.

---

## 1. Phạm vi Thay thế & Nguyên tắc Clean-Room

### 1.1. Bảng ánh xạ thay thế 1-đối-1

| Thành phần cũ | Vai trò trước đây | Giải pháp mới trong Dual-App |
| :--- | :--- | :--- |
| **SGDBoop / BoilR / Steam ROM Manager** | Tạo non-Steam shortcut (`shortcuts.vdf`), tải ảnh bìa vào `grid/` | **Module Steam & Auto-Artwork (Zero-API-Key):** Quét thư mục game, tự trích PE icon độ phân giải cao + tìm ảnh cục bộ + tự dựng bộ poster/hero/logo Steam Grid đẹp mắt (không cần API key); tự sync ngầm khi mở app. |
| **GlosSI / ViGEmBus / Steam Config tweaks** | Giả lập tay cầm XInput hoặc ép Steam Input cho non-Steam game | **Chiến lược Zero-Driver Controller 3 tầng:** Embedded User-Mode `XInput` Shim DLL (`warp-xinput-shim` nhúng trong `.exe`) + `SendInput` KB/Mouse + `localconfig.vdf` (`UseSteamControllerConfig`), không cần cài `ViGEmBus` mặc định (chỉ giữ `ViGEmBus` làm backend tùy chọn nếu gặp game Anti-Cheat). |
| **Sunshine / Apollo (+ SudoVDA / libdisplaydevice)** | Streaming host Windows, Virtual Display, tắt monitor vật lý, khớp Res/Hz client | **Module Streaming Host + FOCUS Mode trong `warp-station.exe`:** DXGI Desktop Duplication (`DuplicateOutput1`) + WGC, D3D11 zero-copy (`SetGPUThreadPriority`) -> Media Foundation HW Encoder, WASAPI Loopback + Opus, Zero-Driver Input (`warp-xinput-shim` + `SendInput`), **FOCUS Mode (`IddCx` + `SetDisplayConfig` ngắt scanout monitor vật lý & khớp Res/Hz/HDR client + OS/Network Performance Tuner)**, Watchdog khôi phục màn hình/âm thanh/power plan. |
| **Moonlight / Artemis (Android)** | Android client nhận stream, `MediaCodec`, `AudioTrack`/Oboe, tay cầm Android, khớp Hz | **Android App viết mới bằng Kotlin:** Compose UI, tự đọc `Display.getSupportedModes()` gửi PC để khớp Res/Hz, `MediaCodec` `SurfaceView` (`KEY_LOW_LATENCY`, `Surface.setFrameRate`, `preferredDisplayModeId`), `GameManager.setGameState`, `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`), `InputDevice` không poll pin (tránh stutter), Quick Menu overlay. |

### 1.2. Nguyên tắc Clean-Room & Bản quyền (GPLv3 Isolation)
- Các repo tham chiếu (`LizardByte/Sunshine`, `LizardByte/libdisplaydevice`, `ClassicOldSong/Apollo`, `SudoMaker/SudoVDA`, `VirtualDrivers/Virtual-Display-Driver`, `nomi-san/parsec-vdd`, `moonlight-stream/moonlight-android`, `ClassicOldSong/Artemis`, `SteamGridDB/SGDBoop`, `PhilipK/BoilR`, `Alia5/GlosSI`) đa phần dùng giấy phép **GPLv3**, **MIT/MS-PL** (cho driver IddCx), hoặc kiến trúc C/C++/Java cũ.
- Dự án này **chỉ tham khảo nguyên lý kỹ thuật, Windows/Android OS API (`SetDisplayConfig`, `IddCx`, `SetProcessInformation`, `avrt.dll`, `Display.Mode`, `Surface.setFrameRate`), cấu trúc file VDF và các bài học sửa lỗi** từ các repo trên, sau đó **tự thiết kế giao thức và viết mới 100% bằng Rust & Kotlin**. Không copy-paste source code C/C++/Java từ repo gốc. (Riêng `IddCx` Virtual Display Driver là driver độc lập chạy tách biệt ở tầng hệ điều hành Windows với giấy phép MIT/MS-PL nếu người dùng chọn bật FOCUS Mode).

---

## 2. Kiến trúc Tổng thể & Giao thức Truyền tải

### 2.1. Sơ đồ hệ thống Dual-App

```mermaid
flowchart LR
    subgraph Android["Android Client (Kotlin + Jetpack Compose)"]
        DPROBE["Display Probe (Modes / Hz / HDR / Insets)"] --> NET_A["Control (TLS 1.3) + Media/Input (UDP + AEAD)"]
        GP["Tay cầm Bluetooth / USB-C"] --> INP["InputHandler (No Battery Poll + Unbuffered)"]
        INP --> NET_A
        NET_A --> DEC["MediaCodec (SurfaceView LOW_LATENCY) + AudioTrack"]
        DEC --> SCR["Màn hình (setFrameRate + GameState) & Rung"]
    end

    subgraph Windows["Windows Host (warp-station.exe - Pure Rust Portable)"]
        NET_W["TLS 1.3 Server + UDP/FEC/Pacing"] <--> NET_A
        NET_W --> FOCUS["FOCUS Engine (IddCx VDD + SetDisplayConfig + OS/GPU Tuner)"]
        FOCUS --> MON["Tắt Monitor Vật lý (0 Scanout) & Tạo Màn ảo Khớp Client"]
        NET_W --> VIG["Zero-Driver Input: Embedded XInput Shim + SendInput"]
        CAP["DXGI DDA1 / WGC -> D3D11 NV12/P010 -> MF HW Encode"] --> NET_W
        AUD["WASAPI Loopback (Audio-First Isolate) -> Opus"] --> NET_W
        GUI["eframe/egui GPU UI (Auto-Pause khi Focus) + Tray"] --> STM["Auto Steam Sync (shortcuts.vdf / localconfig.vdf / grid)"]
        NET_W --> LAUNCH["Native Process Lifecycle Tracker"]
        LAUNCH --> GAME["Game .exe / steam://rungameid/LONG_ID"]
    end
```

### 2.2. Kiến trúc Giao thức Tự thiết kế (`warp-proto`)
Thay vì tái hiện giao thức cũ GameStream (HTTP + RTSP + ENet + RTP rời rạc), hệ thống dùng **giao thức 2 kênh gọn nhẹ**, chuẩn hóa dùng chung giữa Rust và Kotlin mà không cần nhúng C++ JNI nặng trên Android:

1. **Discovery (Tìm PC trong LAN & Wake-on-LAN):**
   - mDNS / DNS-SD (`_warpstation._udp.local`) quảng bá tên máy, port TLS, địa chỉ MAC (phục vụ **Wake-on-LAN** UDP Magic Packet cổng 9 khi PC đang Sleep), trạng thái sẵn sàng; hỗ trợ nhập IP/Tailscale/WireGuard thủ công cho mạng khác subnet.
2. **Pairing & Bảo mật (TLS 1.3 + mTLS Pinning):**
   - Lần đầu kết nối: Android hiển thị yêu cầu ghép nối, Windows Host sinh **mã PIN 6 số** (hiệu lực 60 giây).
   - Trao đổi chứng chỉ qua PAKE/PIN verification -> Android lưu fingerprint chứng chỉ của Host + MAC WoL, Host lưu chứng chỉ Client vào `./data/paired_clients.json` (có thể thu hồi 1 chạm trong GUI).
3. **Control Channel (`TCP + TLS 1.3`, port mặc định `48100`):**
   - Dùng `rustls` (Windows) và `javax.net.ssl.SSLSocket` / `TLS 1.3` có sẵn của Android (không cần thư viện QUIC C++ cồng kềnh).
   - Truyền message JSON/Postcard có độ dài frame: danh sách game + artwork PNG/WebP, trạng thái phiên đang chạy (**Instant Resume** nếu Wi-Fi vừa đứt), `StartSession(game_id, display_profile, bitrate, codec, hdr_mode, focus_mode, perf_preset, controller_mode)`, `StopSession`, `RequestIDR`, `Heartbeat`, `ClipboardSync`, `HostTelemetry`, `RumbleEvent`.
   - **`ClientDisplayProfile` (phục vụ FOCUS Mode & Auto-Match):** Trước khi vào game, Android gửi thông số màn hình thật gồm `client_uuid` (để Windows nhớ layout/scaling riêng cho từng thiết bị như Apollo), `native_width`, `native_height`, `render_scale_preset` (`Native` / `Balanced 0.75x` / `1080p Aspect-Matched`), `supported_refresh_rates` (ví dụ `[60.0, 90.0, 120.0, 144.0]`), `preferred_fps`, `hdr_capabilities` (`hdr10`, `max_luminance_nits`, `sdr_10bit`), `orientation`, và `safe_insets`.
4. **Media & Low-Latency Input Channel (`UDP + ChaCha20-Poly1305 AEAD`, port mặc định `48101`):**
   - Khóa phiên 256-bit được sinh và trao đổi qua kênh TLS 1.3 khi bắt đầu mỗi phiên stream.
   - **Host -> Client (Video + Hardware Cursor tách rời + Adaptive Micro-Pacing & qWave QoS):** Cắt frame `H.264`/`HEVC`/`AV1` (SDR `NV12` hoặc 10-bit `P010` HDR) thành packet MTU (~1200 bytes), bổ sung parity shards bằng **Reed-Solomon FEC** (`reed-solomon-erasure` phía Rust, giải mã GF(2^8) phía Kotlin). Áp dụng **Adaptive UDP Micro-Pacing** (frame nhỏ `<= 6` MTU packets gửi ngay lập tức 0ms trễ; chỉ rải đều I-frame/frame lớn trong cửa sổ 0.5–1.5ms để chống bufferbloat trên router Wi-Fi) và ưu tiên lưu lượng qua **Windows qWave (`QOSCreateHandle` / `QOSAddSocketToFlow` sau khi `bind()`)** thay vì `IP_TOS` vốn bị Windows bỏ qua với process non-admin. Con trỏ chuột gửi bằng gói `PointerShape/Pos` tách rời khi hiển thị (0ms độ trễ chuột) và tự ẩn khi FPS lock cursor (`ClipCursor`).
   - **Host -> Client (Audio + Chống mất gói):** Packet Opus (frame **10ms**, 48kHz stereo) bật **`OPUS_SET_INBAND_FEC(1)` kèm piggyback frame `N-1`** trong cùng UDP packet (~96 kbps phụ trội) để triệt tiêu tiếng nổ/rè khi rớt 1 packet trên Wi-Fi mà không thêm độ trễ, luôn gửi ưu tiên trước hàng đợi Video.
   - **Client -> Host (Input & Adaptive Bitrate Feedback):** Gói trạng thái tay cầm (sequence number tăng dần), chuột/bàn phím, gyro aim + ack nhẹ cho nút bấm rời rạc; kèm gói `TelemetryFeedback` mỗi 200ms (`fec_recovered`, `unrecovered_loss`, `decode_queue`, `rtt_us`) để Host chạy thuật toán **AIMD Adaptive Bitrate (ABR)** tự động hạ/nâng bitrate theo sóng Wi-Fi mà không cần khởi động lại encoder.

---

## 3. Cấu trúc Monorepo (`WarpStation`)

```text
WarpStation\
├── PLAN.md                      # Tài liệu kế hoạch này
├── host-rust\                   # Workspace Rust cho Windows Host
│   ├── Cargo.toml               # LTO, strip=true, panic="abort" cho release portable
│   └── crates\
│       ├── warp-proto\            # Định nghĩa gói tin, crypto AEAD, Reed-Solomon FEC, framing (thuần Rust)
│       ├── warp-steam\            # Scanner thư mục, VDF (shortcuts/localconfig/loginusers), AppID, Grid art, Backup
│       ├── warp-win\              # Registry, PE icon & IAT inspector, Process guard/watcher, Focus OS/WLAN/Power/Display watchdog
│       ├── warp-xinput-shim\      # DLL proxy thuần Rust (x64 & x86) đọc Shared Memory + trả XInput/Rumble (nhúng vào warp-app)
│       ├── warp-stream\           # DXGI/WGC capture, D3D11 NV12/P010, MF HW encode, Focus VDD/CCD engine, OS perf tuner, WASAPI+Opus, GamepadBackend
│       └── warp-app\              # Binary crate duy nhất: eframe/egui GPU UI + Streaming Server + CLI + include_bytes!(shims)
└── client-android\              # Project Android Gradle (Kotlin + Jetpack Compose)
    ├── settings.gradle.kts
    ├── build.gradle.kts
    ├── core-proto\              # Discovery mDNS, TLS 1.3 pairing/control (kèm ClientDisplayProfile), UDP AEAD + FEC + QoS
    ├── core-media\              # Display.Mode probe, Surface.setFrameRate, MediaCodec SurfaceView decoder + AudioTrack/Opus low-latency player
    ├── core-input\              # Gamepad mapper (no battery-poll stutter), haptics/rumble, touch trackpad
    └── app\                     # Jetpack Compose UI (Host list, Game Library, Focus Mode toggle, Stream Activity + GameState + Quick Menu)
```

### Portable Layout khi chạy trên Windows
Chỉ cần copy 1 file `warp-station.exe` vào bất kỳ thư mục nào (ví dụ `D:\Tools\WarpStation\warp-station.exe`), mọi dữ liệu sinh ra nằm gọn trong `./data/` cạnh file `.exe`:
```text
D:\Tools\WarpStation\
├── warp-station.exe
└── data\
    ├── config.toml                # Thư mục quét game, codec/bitrate/port, tùy chọn auto-sync, Focus Mode & Performance preset
    ├── state.json                 # Danh sách game quản lý, AppID Steam, controller profile, thống kê
    ├── active_shims.json          # Write-Ahead Journal khôi phục DLL shim nếu crash
    ├── active_focus_snapshot.json # Write-Ahead Snapshot topology màn hình, audio, power plan, WLAN trước khi vào Focus Mode
    ├── paired_clients.json        # Chứng chỉ & tên thiết bị Android đã pair (kèm client_uuid cho màn hình ảo)
    ├── certs\                     # Host TLS identity cert/key
    ├── backups\<timestamp>\       # Snapshot nguyên bản shortcuts.vdf, localconfig.vdf trước mỗi lần ghi
    ├── cache\art\                 # Artwork PNG/WebP dùng chung cho Steam grid & gửi sang Android
    ├── drivers\                   # (Tùy chọn) Gói driver IddCx đã verify SHA-256 nếu bật 1-Click Focus VDD
    └── logs\                      # app.log, stream.log
```

---

## 4. Thiết kế Chi tiết Windows Host (`host-rust`)

### 4.1. Giao diện Portable, Auto-Sync Background & Artwork Không API Key (Thay thế `SGDBoop` + `BoilR`)
1. **Native UI siêu nhẹ & Chạy ngầm System Tray:**
   - Dùng **`eframe` / `egui`** tăng tốc GPU (`glow`/`wgpu`) với theme tối hiện đại, bo góc, nhúng sẵn font hỗ trợ tiếng Việt mượt mà — **1 file `.exe` duy nhất, không cần WebView2**.
   - Tích hợp **`tray-icon`**: Đóng cửa sổ chính sẽ thu gọn nhẹ nhàng xuống khay hệ thống (System Tray, < 15 MB RAM khi chờ) để sẵn sàng nhận kết nối từ Android bất cứ lúc nào; hỗ trợ tùy chọn *Start with Windows* (tạo shortcut trong Startup nếu user bật).
2. **Quét thư mục thông minh & Watch nền:**
   - Tự động quét khi khởi động app (và theo dõi nhẹ bằng `notify` / định kỳ khi chạy ngầm trong tray).
   - Lọc bỏ `.exe` phụ trợ (`unins*.exe`, `*setup*.exe`, `dxsetup.exe`, `vcredist*.exe`, `UnityCrashHandler*.exe`, `CrashReportClient*.exe`, `*updater*.exe`).
   - Ưu tiên `.exe` khớp tên thư mục, kích thước chính, hoặc nằm ở `<Game>\Binaries\Win64\*-Win64-Shipping.exe`, trích `FileDescription`/`ProductName` + Icon độ phân giải cao nhất từ PE resource (`pelite` + `ico` + `image`).
   - Cho phép chỉnh tay tên, `.exe`, tham số khởi chạy, kéo-thả ảnh cover riêng, hoặc ẩn khỏi danh sách trong GUI.
3. **Auto-Artwork 100% Tự động — Không cần API Key:**
   - Quét ưu tiên ảnh có sẵn trong thư mục game (`cover.*`, `poster.*`, `banner.*`, `icon.*`) nếu có.
   - Tự động trích icon từ `.exe` và dùng **Procedural Card Renderer (pure Rust `image` + font nhúng)** để dựng đồng bộ trọn bộ ảnh chất lượng cao (nền blur/gradient trích từ màu chủ đạo của icon + icon nét + tên game):
     - `<id>p.png` (600x900 dọc), `<id>.png` (920x430 ngang), `<id>_hero.png` (1920x620), `<id>_logo.png`, `<id>_icon.png`.
   - Lưu tại `./data/cache/art/` và sync vào `Steam/userdata/<id>/config/grid/`, đồng thời truyền thẳng sang thư viện Android Client — **hoạt động 100% offline, không cần đăng ký hay nhập API key**.
4. **Cơ chế Background Auto-Sync An toàn với Steam:**
   - Khi mở app (hoặc phát hiện game mới), chạy so sánh diff với `./data/state.json` và `shortcuts.vdf`:
     - **Nếu không có thay đổi:** Giữ nguyên, **không chạm tới Steam**.
     - **Nếu có game mới/thay đổi:**
       - Nếu Steam đang tắt -> Backup -> Atomic Write `shortcuts.vdf` + `localconfig.vdf` + `grid/`.
       - Nếu Steam đang mở -> Kiểm tra chính xác xem **có game/phiên stream nào đang chạy không** (kết hợp `HKCU\Software\Valve\Steam\ActiveProcess\pid`, `Apps\*\Running == 1` và quét process con trong `steamapps\common` / thư mục game — không phụ thuộc đơn lẻ `RunningAppID` vốn hay giữ `0` ở Steam mới). Nếu Steam rảnh, tự động thực hiện quy trình êm ái: gửi `steam.exe -shutdown` -> đợi Steam thoát hoàn toàn (timeout 15s, không force-kill thô bạo) -> Backup -> Atomic Write -> mở lại Steam âm thầm vào khay hệ thống (`steam.exe -silent`) để không nhảy cửa sổ làm phiền. Nếu user đang chơi dở game khác -> hoãn sync và thực hiện ngay khi rảnh.
   - Tự động tìm Steam qua Registry (`HKCU\Software\Valve\Steam\SteamPath` / `HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath`) và đọc `loginusers.vdf` xác định `SteamID3` đang dùng; luôn bảo toàn `appid` 32-bit cũ trong `shortcuts.vdf` (game mới tính `crc32(quoted_exe + app_name) | 0x80000000`, `Long AppID = (u64::from(appid_u32) << 32) | 0x02000000`) và điền đủ trường bắt buộc (`AllowDesktopConfig`, `AllowOverlay`, `OpenVR`, `Devkit`, `DevkitGameID`, `tags`).

### 4.2. Controller Engine: Tận dụng Hệ sinh thái Steam & Zero-Driver (Không bắt buộc `ViGEmBus`)

#### Thực tế kỹ thuật cần nắm rõ (Minh bạch 100%)
1. **Tại sao app ngoài không bơm trực tiếp tay cầm vào driver của Steam (`steamxbox.sys`)?**
   - Steam trên Windows dùng driver đóng kín `steamxbox.sys` (Xbox Extended Feature Support) và `GameOverlayRenderer64.dll` nội bộ cho Steam Input / Steam Remote Play. Valve **không cung cấp API/IOCTL công khai** để ứng dụng bên thứ ba bơm trạng thái tay cầm giả vào `steamxbox.sys`, và ta không can thiệp/giả mạo driver độc quyền của Steam.
2. **Tại sao Windows không có API user-mode toàn cục cho XInput (ngoại trừ kernel driver)?**
   - `SendInput` chỉ bơm phím/chuột; `InputInjector.InjectGamepadInput` (WinRT) chỉ tác dụng lên UWP/CoreWindow; Windows `VHF` chỉ tạo HID/DirectInput, không tạo giao diện bus `XInput` (`xusb`).
3. **Giải pháp tối ưu để Windows CHỈ CẦN CÀI DUY NHẤT STEAM mà vẫn chơi mượt trên Android:**
   Thiết kế trait `GamepadBackend` với **chiến lược mặc định 0-driver** (`Zero-Driver Mode`), kết hợp chặt chẽ với cấu hình Steam:

- **Tầng 1 (Mặc định cho Game XInput): Embedded User-Mode `warp-xinput-shim` (`xinput1_4.dll` / `xinput1_3.dll` / `xinput9_1_0.dll`) + Shared Memory**
  - Biên dịch crate `warp-xinput-shim` ra DLL Rust siêu nhẹ (bản `x64` và `x86`), **nhúng thẳng bytes vào `warp-station.exe` bằng `include_bytes!()`** -> vẫn giữ đúng **1 file `.exe` portable duy nhất**.
  - Lúc quét thư mục game, `warp-win` đọc PE Header, Import Table (IAT + Delay-Load) và engine marker (`UnityPlayer.dll`, `SDL2.dll`, `*-Win64-Shipping.exe`) để nhận diện cả trường hợp game gọi `LoadLibrary` động và chọn đúng kiến trúc (`x64`/`x86`) + tên DLL XInput (`xinput1_4.dll`, `xinput1_3.dll`, `xinput9_1_0.dll`).
  - DLL shim export đầy đủ cả hàm chuẩn lẫn **ordinal ẩn `100` (`XInputGetStateEx` hỗ trợ nút Guide `0x0400`)**, `101`–`103`, và forward các slot/hàm không dùng sang `%SystemRoot%\System32\xinput*.dll`.
  - Khi Android bấm Play:
    1. Host tạo vùng Named Shared Memory (`Local\WarpStationPad_<slot>`) ghi liên tục trạng thái nút/analog/trigger từ Android (và đọc byte motor rung từ game gửi ngược về Android!).
    2. Host đặt tạm DLL shim đúng tên vào cạnh `Game.exe` (nếu game folder đã có `xinput*.dll` cũ thì backup trước khi thay và khôi phục sau khi thoát).
    3. Tự động đặt `"UseSteamControllerConfig" = "0"` trong `localconfig.vdf` (tắt lớp bọc Steam Input cho riêng game này để tránh xung đột/double-input với shim, **trong khi vẫn giữ nguyên Steam Overlay, playtime, screenshots và khởi chạy qua `steam://rungameid/<LongAppID>`**!).
    4. Khi game thoát (hoặc Watchdog kích hoạt), DLL shim tạm được dọn sạch ngay lập tức.
  - *Ưu điểm:* **0 driver, 0 quyền Admin, ~0ms độ trễ, hỗ trợ đủ analog + trigger + rung**, chạy tốt trên phần lớn game PC/indie/offline/DRM-free.

- **Tầng 2 (Cho Game KB+M, Game cũ không có XInput, & Điều hướng UI Steam): `SendInput` Mapper + Steam Input Sync**
  - Ánh xạ tay cầm Android sang phím/chuột (`SendInput` scan codes + relative/absolute mouse) cho game không dùng XInput, game chiến thuật, hoặc điều khiển Steam Big Picture / Windows desktop.
  - Khi chạy `Steam Big Picture Hub`, dùng Touch Trackpad + D-pad/Enter/Esc mapping (`SendInput`) từ Android để duyệt thư viện ngay cả khi không cài driver tay cầm ảo.

- **Tầng 3 (Minh bạch giới hạn Anti-Cheat/UWP & Lối thoát Dự phòng):**
  - *Giới hạn của DLL Shim:* Các game online có **Kernel Anti-Cheat** (EAC, BattlEye, Vanguard) hoặc game **Windows Store UWP** chặn load DLL cục bộ từ thư mục game; một số game mới chỉ dùng `Windows.Gaming.Input` (`WGI`) thay vì `XInput`.
  - *2 Lối thoát sạch sẽ ngay trong thiết kế:*
    - **Lối thoát A (Giữ nguyên quy tắc chỉ cài Steam):** Đánh dấu game đó mở bằng chế độ `Steam Remote Play / KB+M`, hoặc dùng **Steam Link** riêng cho các tựa Anti-Cheat nặng đó.
    - **Lối thoát B (Tùy chọn sau này nếu muốn app mình cân cả Anti-Cheat):** Trait `GamepadBackend` vẫn có adapter `ViGEmBus` / `HIDMaestro` ở trạng thái **tùy chọn (mặc định OFF, không bắt buộc cài)** nếu sau này bạn quyết định cài thêm 1 driver duy nhất đó.

- **Quản lý Khởi chạy Steam & Process Lifecycle:**
  - Khi khởi chạy game qua `steam://rungameid/<LongAppID>`, chính `warp-station.exe` đóng vai trò **Native Process Lifecycle Tracker**: quét tiến trình khớp `Game.exe` hoặc tiến trình con trong thư mục game, giữ phiên stream sống cho tới khi game thoát hoàn toàn mới dọn `warp-xinput-shim` và kết thúc stream.

### 4.3. Streaming Capture, Hardware Encode & Audio Engine (Thay thế `Sunshine` / `Apollo`)
1. **Video Capture (`IDXGIOutput5::DuplicateOutput1` + `WGC`) & Phục hồi `DXGI_ERROR_ACCESS_LOST`:**
   - Primary: `IDXGIOutput5::DuplicateOutput1` lấy trực tiếp `ID3D11Texture2D` trên đúng DXGI Adapter sở hữu màn hình đang stream (hỗ trợ native cả `BGRA` SDR lẫn `R10G10B10A2` / `R16G16B16A16F` HDR không tốn bước convert thừa) + tách riêng hình dạng/vị trí con trỏ (`DXGI_OUTDUPL_POINTER_SHAPE_INFO`) để client vẽ chuột mượt 0ms lag.
   - Gọi **`IDXGIDevice::SetGPUThreadPriority(7)`** trên device capture/encode để GPU ưu tiên lệnh sao chép/nén frame ngay lập tức trước hàng đợi render phụ, không bị game 99% GPU làm nghẽn capture.
   - **Event-Driven Encode & Chống sập phiên:** Encode ngay khi `AcquireNextFrame` trả frame mới (không poll lệch pha); khi gặp `DXGI_ERROR_ACCESS_LOST` (`0x887A0026`) do chuyển Focus Display hoặc Exclusive Fullscreen, hủy và tái tạo `IDXGIOutputDuplication` trong < 100ms hoặc chuyển nhanh sang `Windows.Graphics.Capture` (`WGC`).
   - **UAC / Secure Desktop & Chống Sleep:** Khi Windows bật hộp thoại UAC (Secure Desktop bị cách ly với app user-mode), gửi thông báo trạng thái lên HUD Android thay vì treo hình; gọi `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)` giữ PC thức trong suốt phiên chơi.
2. **Color Space, HDR Tone-Mapping & Zero-Copy Hardware Encode (`H.264` / `HEVC` / `AV1`):**
   - Chuyển đổi `BGRA -> NV12` (hoặc `P010` 10-bit cho HDR) ngay trên GPU bằng `ID3D11VideoProcessor` / Compute Shader D3D11; nếu desktop bật Windows HDR mà điện thoại chạy SDR, chạy **D3D11 ACES/Reinhard HDR->SDR Tone-Mapping Shader** ngay trên VRAM để màu không bị xám bệt!
   - Bọc texture qua `MFCreateDXGISurfaceBuffer` -> **Media Foundation Hardware Encoder MFT** (`H.264` / `HEVC` / `AV1` phần cứng NVENC, AMF, QSV) với **`CODECAPI_AVLowLatencyMode = TRUE`** (0 B-frame, 0 reorder), VBV buffer thắt chặt (`LowDelayVBR`/`CBR`), và hỗ trợ **Intra-Refresh** (thay cho IDR khổng lồ định kỳ dễ gây spike Wi-Fi).
   - **AIMD Adaptive Bitrate (ABR):** Tự động điều chỉnh `CODECAPI_AVEncCommonMeanBitRate` mỗi 200ms theo feedback mất gói / decode queue từ Android, kèm `CODECAPI_AVEncVideoForceKeyFrame` khi có `RequestIDR`.
3. **Audio Capture & Encode (Audio-First Isolation cho Focus Mode & Chống câm Loopback):**
   - *Lưu ý kỹ thuật quan trọng:* Trên nhiều driver Realtek/DAC Windows, gọi `IAudioEndpointVolume::SetMute(TRUE)` trực tiếp lên loa mặc định sẽ làm **WASAPI Loopback thu toàn số 0 (mất tiếng)**! Ngoài ra, trong **FOCUS Mode**, nếu loa mặc định của Windows đang là **NVIDIA/AMD HDMI/DisplayPort Audio** gắn với màn hình vật lý, việc ngắt tín hiệu màn hình sẽ làm endpoint âm thanh đó biến mất!
   - **Giải pháp Mute loa PC & Audio-First an toàn 3 tầng:**
     1. Nếu hệ thống có sẵn **`Steam Streaming Speakers`** (do Steam tự cài sẵn), chuyển Default Audio Endpoint sang `Steam Streaming Speakers` **TRƯỚC KHI** tắt màn hình vật lý trong Focus Mode -> loa/monitor PC im hoàn toàn và không bị mất endpoint khi DisplayPort/HDMI ngắt, trong khi WASAPI Loopback thu đủ 100% âm thanh sạch; Watchdog khôi phục loa cũ khi thoát.
     2. Hoặc dùng **Per-Process Audio Loopback** (`ActivateAudioInterfaceAsync` với `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` trên Win10 20348+/Win11+) thu âm trực tiếp trước tầng mute master.
     3. Nếu không tách được sink ảo, giữ master volume hoạt động (tránh mute nhầm) và hiển thị trạng thái minh bạch trên UI.
   - Encode **Opus** (frame **10ms**, 48kHz stereo; ưu tiên gửi trước gói video) bằng `libopus` link tĩnh vào `.exe`.
4. **Input Injection & Gamepad Backend:**
   - Bàn phím/Chuột: Win32 `SendInput` (tự nhận diện `ClipCursor`/ẩn chuột cho FPS để gửi relative raw delta, và absolute mouse cho touch/desktop).
   - Tay cầm: Mặc định dùng **`EmbeddedXInputShim` (`warp-xinput-shim` + Named Shared Memory)** + `SendInput` KB/M mapping (0 driver); tùy chọn mở rộng thêm `dinput8.dll` shim cho game cổ và giữ `ViGEmBus` ở trạng thái optional (OFF mặc định).
5. **Clipboard Sync & Power Actions:** Hỗ trợ đồng bộ clipboard 2 chiều khi đang stream và nhận lệnh WoL / Sleep / Lock từ Android (có xác nhận an toàn).

### 4.4. Chiến lược Không Driver Ngoài (`Standard Mode`) vs Tích hợp `IddCx` cho `FOCUS Mode`
Đáp ứng tối đa yêu cầu **chỉ cần cài duy nhất Steam trên Windows** ở chế độ mặc định, đồng thời giải quyết triệt để rào cản của Windows khi người dùng kích hoạt **FOCUS Mode**:
1. **Tay cầm (Controller):** Mặc định **không cần cài `ViGEmBus`**. `warp-station.exe` tự trích PE/IAT của game để nạp tạm `warp-xinput-shim` (`x64`/`x86`) qua Shared Memory + tắt `UseSteamControllerConfig` tránh xung đột, đồng thời dọn sạch sau khi chơi xong. *(Chỉ khuyến nghị cài thêm `ViGEmBus` nếu người dùng chơi game Kernel Anti-Cheat/UWP).*
2. **Màn hình (Display) — 2 Chế độ Rõ ràng:**
   - **`Standard Mode` (Zero-Driver Default — 100% portable 1 file):** Không cài bất kỳ driver màn hình nào. Capture trực tiếp màn hình chính hiện tại, hỗ trợ tùy chọn chuyển resolution/Hz trong danh sách mode GPU/EDID hỗ trợ (`ChangeDisplaySettingsExW`), và Watchdog tự trả lại màn hình gốc ngay khi dừng stream.
   - **`FOCUS Mode` (Tắt Monitor Vật lý + Ngưng GPU Scanout + Khớp Res/Hz Điện thoại — Xem chi tiết §4.5):**
     - *Thực tế kỹ thuật Windows WDDM/DWM:* Windows **không cho phép** tắt toàn bộ output màn hình (`0` đường dẫn hiển thị) mà vẫn render game hay capture bằng DXGI (`DXGI_ERROR_NOT_FOUND`); còn gửi `WM_SYSCOMMAND(SC_MONITORPOWER, 2)` thì chỉ cần một gói `SendInput` chuột/phím là màn hình bật sáng lại ngay, và DDC/CI (`SetVCPFeature 0xD6`) chỉ tắt đèn nền trong khi GPU **vẫn tiếp tục render & xuất tín hiệu scanout** ở độ phân giải/Hz cứng của monitor (thậm chí làm DisplayPort ngắt HPD gây crash DXGI).
     - Vì vậy, để đạt chuẩn **100% tắt màn hình + GPU ngưng hoàn toàn scanout ra monitor vật lý + xuất đúng độ phân giải/Hz/HDR lạ của điện thoại**, hệ thống sử dụng **`IddCx` Virtual Display Driver** (tham khảo kiến trúc từ `Apollo`/`SudoVDA`, `VirtualDrivers/Virtual-Display-Driver`, `parsec-vdd`) kết hợp API topology **`SetDisplayConfig`**.
     - `warp-station.exe` tự động nhận diện driver `IddCx` có sẵn (`SudoVDA`, `Virtual-Display-Driver`, `Parsec VDD`) **hoặc cung cấp nút 1-Click Provisioning có kiểm tra SHA-256** cài mặc định **`VirtualDrivers/Virtual-Display-Driver` (MIT, ký số SignPath tin cậy sẵn trên Windows 10/11 — không cần nạp chứng chỉ tự ký vào Trusted Root)** kèm cấp quyền ghi cho `vdd_settings.xml` ngay lúc cài UAC; đồng thời hỗ trợ auto-detect `SudoVDA` (MIT/CC0/MS-PL, chứng chỉ tự ký `sudovda.cer`) nếu người dùng đã cài sẵn — hoàn toàn không phải cài Apollo/Sunshine!

### 4.5. Thiết kế Chi tiết Chế độ `FOCUS Mode` (Headless Gaming & Client Display Matching)

#### 4.5.1. Kiến trúc `VirtualDisplayBackend` (3 Driver Adapter + 1 Soft Fallback)
Đóng gói toàn bộ logic màn hình ảo sau trait `VirtualDisplayBackend` trong `warp-stream/src/display/`:
1. **`MttVddBackend` (Mặc định cho 1-Click Provisioning — `VirtualDrivers/Virtual-Display-Driver`, MIT + SignPath Code-Signed):**
   - Ký số chính thức qua **SignPath** -> cài sạch trên Windows 10/11 x64 mà **không cần Test Signing hay cài Root Cert tự ký**.
   - Lúc cài (UAC 1 lần), cấp ACL ghi cho file `vdd_settings.xml` (cấu hình GPU `<gpu><friendlyname>...</friendlyname></gpu>` nhắm thẳng dGPU, không nhầm sang iGPU trên laptop Optimus) và điều khiển nóng **không cần reboot** qua Named Pipe `\\.\pipe\MTTVirtualDisplayPipe` (`DISPLAY_COUNT 1`, `HDRPLUS true/false`, `SDR10BIT`, `LIST_GPUS`, `RELOAD_DRIVER`).
2. **`SudoVdaBackend` (Ưu tiên auto-detect nếu đã cài sẵn — `ClassicOldSong/Apollo` + `SudoMaker/SudoVDA`, MIT/CC0/MS-PL):**
   - Giao tiếp trực tiếp với driver qua `SetupDiGetClassDevs` (`SUVDA_INTERFACE_GUID`) và **`DeviceIoControl`** (không cần sửa XML):
     - `IOCTL_SET_RENDER_ADAPTER`: Ép màn hình ảo gắn thẳng vào **dGPU hiệu năng cao** theo LUID trên laptop Optimus/hybrid.
     - `IOCTL_ADD_VIRTUAL_DISPLAY`: Tạo màn hình ảo on-demand gắn theo **`ClientUuid` (`MonitorGuid`)** cố định cho từng điện thoại/máy tính bảng với chính xác `Width`, `Height`, `RefreshRateNumerator/Denominator` và `sdrBits`/`hdrBits` (10-bit/HDR10).
     - `IOCTL_REMOVE_VIRTUAL_DISPLAY`: Thu hồi màn hình ảo sạch sẽ ngay khi kết thúc phiên.
   - *Lưu ý chứng chỉ:* `SudoVDA` dùng `sudovda.cer` tự ký nên chỉ kích hoạt tự động khi máy đã có sẵn hoặc user chọn chế độ nâng cao trong Settings.
3. **`ParsecVddBackend` (Tương thích sẵn — nếu máy đã có Parsec VDD):**
   - Tự phát hiện và cập nhật mode qua registry `HKLM\SOFTWARE\Parsec\vdd` + IOCTL điều khiển.
4. **`SoftFocusFallback` (Chế độ Tương thích khi user chọn 0-driver hoàn toàn):**
   - Nếu máy không có VDD và user từ chối cài: chuyển mode gần nhất trên màn hình chính bằng `ChangeDisplaySettingsExW` + tùy chọn gửi DDC/CI VCP `0xD6` (tắt đèn nền monitor), kèm cảnh báo rõ trên UI rằng GPU vẫn scanout và không tạo được tỷ lệ 20:9 / Hz ngoài EDID của monitor.

#### 4.5.2. Thuật toán Khớp Độ phân giải, Tỷ lệ & Refresh Rate từ Client (`DisplayNegotiator`)
- Khi nhận `ClientDisplayProfile` từ Android, áp dụng **4 quy tắc chuẩn hóa bắt buộc** trước khi cấp mode cho Virtual Display:
  1. **Chuẩn hóa Landscape, Căn lề Encoder `/8` & Không trừ Notch:**
     - Luôn chuẩn hóa về hướng ngang `max(w, h) x min(w, h)` (trừ khi user bật chế độ Portrait chuyên biệt cho game dọc), **tuyệt đối không trừ `safe_insets`/punch-hole vào kích thước Virtual Display** (chỉ xử lý notch bên UI Android), và làm tròn xuống **chia hết cho 8** (tối thiểu số chẵn) để `NVENC`/`AMF`/`QSV` (`NV12`/`P010`) và `MediaCodec` không bao giờ lỗi `MF_E_INVALIDMEDIATYPE` hay lệch stride.
     - **Chế độ `Native Match`:** Khớp tối đa độ phân giải gốc điện thoại (ví dụ `2400x1080` tỷ lệ 20:9).
     - **Chế độ `Performance Scale`:** Giữ nguyên đúng tỷ lệ khung hình điện thoại ở độ phân giải tối ưu (ví dụ `2400x1080` -> `1920x864` hoặc `1600x720`), giảm 40–55% tải shader GPU mà vẫn tràn khít màn OLED, giữ tối thiểu chiều dọc `>= 720p` để tránh dồn cửa sổ/icon Windows.
  2. **Fallback Mode Pool cho Game cũ:** Bên cạnh mode chính của điện thoại, VDD vẫn giữ sẵn tập mode chuẩn (`1920x1080`, `2560x1440`, `1280x720`) trong danh sách mode của Windows để các game kén tỷ lệ 20:9 không crash khi liệt kê resolution.
  3. **Quantize & Khớp Refresh Rate (`FPS Tier Alignment`):**
     - Chuẩn hóa các tần số lẻ do Android báo về (ví dụ `119.998Hz -> 120`, `59.94Hz -> 60000/1001` hoặc `60`, `166.05Hz -> 165`/`120`) và cung cấp **FPS Tier Preset (`60 / 90 / 120 / 144Hz`)** tương ứng sức mạnh GPU để tránh tụt FPS dưới Hz khóa gây giật nhịp 3:2.
  4. **Khớp HDR & Color Depth:**
     - Chỉ bật Windows HDR / 10-bit trên màn hình ảo khi **cả GPU PC lẫn `ClientDisplayProfile.hdr_capabilities`** hỗ trợ HDR10; ngược lại giữ SDR 8-bit/10-bit chuẩn màu để tránh tốn băng thông hoặc lệch màu.

#### 4.5.3. Quy trình Kích hoạt & Thoát `FOCUS Mode` Nguyên tử (7 Bước + Out-of-Process Guardian)
*Thứ tự thực thi là bắt buộc — kết hợp tiến trình canh gác tách rời (`--guardian`) để chống kẹt màn hình đen kể cả khi host build với `panic = "abort"`:*
1. **Bước 1 — Ghi Write-Ahead Snapshot (`./data/active_focus_snapshot.json`):**
   - Gọi `GetDisplayConfigBufferSizes` + `QueryDisplayConfig(QDC_ALL_PATHS)` lưu toàn bộ topology đang bật, màn hình Primary gốc, DPI scale, Default Audio Endpoint GUID, Power Scheme GUID hiện tại, và `sync_all()` xuống đĩa.
2. **Bước 2 — Spawn Out-of-Process Guardian (`warp-station.exe --guardian <parent_pid>`):**
   - Tạo tiến trình con siêu nhẹ từ chính `.exe` portable (không cần file rời) giữ `WaitForSingleObject` trên handle tiến trình cha + đường dẫn `./data/active_focus_snapshot.json`. Nếu `warp-station.exe` panic (`panic = "abort"`), crash hoặc bị `End Task` giữa chừng khi màn hình vật lý đang tắt, `--guardian` thức dậy trong **< 50ms** để tự động rollback toàn bộ display/audio/power/shim!
3. **Bước 3 — Cách ly Âm thanh trước (`Audio-First Isolation`):**
   - Chuyển Default Audio Endpoint sang `Steam Streaming Speakers` (hoặc kích hoạt Per-Process Loopback) **TRƯỚC** khi động vào màn hình -> tránh việc ngắt màn hình HDMI/DisplayPort làm biến mất thiết bị âm thanh khiến WASAPI lỗi!
4. **Bước 4 — Spawn & Ràng buộc dGPU cho Virtual Display:**
   - Ràng buộc `RenderAdapter` = dGPU chính -> tạo virtual display với `(target_w, target_h, target_hz, hdr, client_uuid)` -> poll `QueryDisplayConfig` tối đa 3s cho tới khi đường dẫn virtual display sẵn sàng (`TARGET_AVAILABLE`).
5. **Bước 5 — Ngắt Monitor Vật lý & Ngưng GPU Scanout bằng `SetDisplayConfig`:**
   - Kiểm tra bất biến an toàn: **tập `active_paths` mới BẮT BUỘC có `>= 1` path là Virtual Display** (tuyệt đối cấm truyền 0 path!).
   - Đặt Virtual Display làm **Primary `(0, 0)`**, gỡ cờ active của **tất cả physical monitor paths**, và gọi:
     `SetDisplayConfig(..., SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES)`
     (**TUYỆT ĐỐI KHÔNG truyền `SDC_SAVE_TO_DATABASE`** — bài học từ `libdisplaydevice`: mọi thay đổi chỉ có hiệu lực trong phiên làm việc, nếu mất điện đột ngột thì khởi động lại Windows là tự khôi phục 100% màn hình vật lý!).
   - *Lưu ý Lock Screen / WoL:* Ở chế độ portable user-mode, `SetDisplayConfig` & `DuplicateOutput1` hoạt động khi Windows đã đăng nhập vào desktop (khi PC vừa WoL và đang ở **Lock Screen `Winlogon`**, Windows UIPI chặn capture/input cho tới khi mở khóa; cần ghi chú cho user hoặc hỗ trợ tùy chọn `--install-service` trong tương lai).
6. **Bước 6 — Kích hoạt OS/GPU Performance Tuner & Tái khởi tạo Capture:**
   - Bật bộ tối ưu hiệu năng (§4.6), tạm dừng render `egui` UI trên Host (0% VRAM/GPU lãng phí), chờ sự kiện `WM_DISPLAYCHANGE` (~150–300ms), khởi tạo `IDXGIOutput5::DuplicateOutput1` trên đúng output màn hình ảo -> phóng game (`steam://rungameid/...`) để game mở thẳng vào Primary Virtual Display ở đúng độ phân giải/Hz điện thoại.
7. **Bước 7 — Thoát êm ái, Instant Resume Grace Period & Panic Recovery:**
   - **Grace Period 15 giây cho `Instant Resume`:** Khi Android rớt Wi-Fi chớp nhoáng (< 15s), **giữ nguyên trạng thái Focus Mode** chờ nối lại thay vì chớp tắt `SetDisplayConfig` liên tục làm game dính `DXGI_ERROR_DEVICE_REMOVED`.
   - Khi game thoát / bấm Disconnect / quá 15s timeout / nhấn hotkey `Ctrl+Alt+Shift+R` / `--guardian` kích hoạt:
     1. Khôi phục physical monitor paths bằng `SetDisplayConfig` từ snapshot (xác nhận màn hình thật sáng lại trước!).
     2. Thu hồi virtual display (`IOCTL_REMOVE_VIRTUAL_DISPLAY` / `DISPLAY_COUNT 0`).
     3. Khôi phục Audio Endpoint, Power Plan, WLAN background scan (nếu đã đổi), `ProcessPowerThrottling`, `timeEndPeriod`, dọn `warp-xinput-shim`, gửi tín hiệu thoát sạch `--guardian`, và xóa `./data/active_focus_snapshot.json`.

### 4.6. Tối ưu Hiệu năng Toàn diện cho Quá trình Chơi game Siêu mượt (End-to-End Micro-Optimization Stack)
Mọi mili-giây trễ và dao động frame-time (`1% low` / micro-stutter) đều được triệt tiêu trên 4 tầng (phân tách rõ tác vụ **chạy ngay không cần Admin** và tác vụ **tùy chọn khi chạy Elevated**):

| Tầng Tối ưu | Kỹ thuật & Windows / Android API | Tác dụng thực tế lên độ mượt & độ trễ |
| :--- | :--- | :--- |
| **1. Windows Scheduler & CPU Hybrid (Non-Admin)** | • `SetProcessInformation(ProcessPowerThrottling)`: tắt **cả `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` (`0x1`) lẫn `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` (`0x4`)**.<br>• `SetPriorityClass(HIGH_PRIORITY_CLASS)` (không dùng `REALTIME` gây nghẽn driver USB/NIC).<br>• MMCSS `AvSetMmThreadCharacteristicsW`: gắn `"Games"` cho Capture/Encode và `"Pro Audio"` cho WASAPI/Opus.<br>• **`Cargo.toml` Hot-Path Override:** `opt-level = 3` riêng cho `warp-proto` & `warp-stream` (giữ `opt-level = "s"` cho binary UI). | **Khắc phục triệt để lỗi đặc trưng của Windows 11:** Khi app thu nhỏ xuống Tray hoặc màn hình tắt, Win11 mặc định ép app chạy lên E-core chậm và bỏ qua `timeBeginPeriod(1)` (rơi về 15.6ms gây giật đều!). Tắt 2 cờ trên giữ timer 1ms và P-core ở mức tối đa. |
| **2. High-Res Timer, Power & UI Isolation** | • `timeBeginPeriod(1)` kết hợp **`CreateWaitableTimerExW(..., CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)`** (~0.5ms không đốt CPU spin-loop).<br>• **Đóng băng vòng lặp vẽ `eframe`/`egui`** khi Host thu nhỏ/vào Focus Mode.<br>• *(Tùy chọn / Kiểm tra quyền):* Tạm chuyển **Power Scheme sang High / Ultimate Performance** suốt phiên game nếu chính sách máy cho phép (trả về cũ khi thoát). | Loại bỏ jitter đánh thức luồng pacing, ngăn CPU tự hạ xung nhịp đột ngột giữa cảnh nhẹ/nặng, và giải phóng 100% GPU/VRAM từ giao diện điều khiển của Host cho game. |
| **3. GPU, DWM & Zero-Copy Encode Pipeline (Non-Admin)** | • Chỉ còn **1 màn hình ảo duy nhất** (ngưng scanout monitor thật -> không còn xung đột DWM mixed-Hz hay multi-monitor memory clock bug).<br>• `IDXGIDevice::SetGPUThreadPriority(7)` + Same-Adapter Affinity.<br>• `DuplicateOutput1` bắt frame trực tiếp + `MF HW MFT` (`AVLowLatencyMode = TRUE`, 0 B-frame, **Intra-Refresh** thay cho IDR lớn định kỳ, VBV buffer chặt).<br>• Khuyến nghị **VSync OFF trong game + In-Game/RTSS Frame Cap = Hz client** giữ GPU `< 95%`; `doctor` kiểm tra **HAGS** (khuyên bật) & **MPO** (`OverlayTestMode = 5` gợi ý tắt nếu gặp đen/nháy). | Tránh hoàn toàn tình trạng game ăn hết 99–100% GPU làm nghẽn NVENC/DWM capture; triệt tiêu input lag của VSync cổ điển và giật khung hình ở 90/120/144Hz. |
| **4. Wi-Fi & UDP Transport (Adaptive Pacing + qWave QoS)** | • **Adaptive UDP Micro-Pacing:** Gói P-frame nhỏ (`<= 6` MTU packets) bắn ngay **0ms trễ**; chỉ rải đều I-frame/frame lớn trong 0.5–1.5ms chống bufferbloat router.<br>• **Opus In-Band FEC + N-1 Piggyback** ưu tiên trước Video.<br>• **Windows qWave (`QOSCreateHandle` / `QOSAddSocketToFlow`):** gắn luồng QoS cho user thường (cần service `QWAVE`); tránh `IP_TOS` bị bỏ qua ở non-admin.<br>• *(Elevated/Optional):* **`WlanSetInterface(..., wlan_intf_opcode_background_scan_enabled, FALSE)`** đòi quyền `WLAN_WRITE_ACCESS`/Admin (nếu chưa elevate -> ghi nhận nhẹ trong `doctor` thay vì lỗi cứng). | Chống giật audio và bufferbloat ở bitrate cao 120fps ngay cả khi chạy không quyền Admin; nếu bật Elevated còn xóa được cú nhảy ping **100–300ms mỗi 30–60 giây** do Windows Wi-Fi quét nền. |

---

## 5. Thiết kế Chi tiết Android Client (`client-android` — Native Kotlin)

### 5.1. Ngăn xếp Kỹ thuật
- **Ngôn ngữ & UI:** 100% **Kotlin** + **Jetpack Compose (Material 3)** + Coroutines/Flow. Hỗ trợ điều hướng UI hoàn toàn bằng **D-pad / A / B của tay cầm** để dùng như console cầm tay.
- **Min SDK / Target SDK:** Đề xuất `minSdk = 26` (Android 8.0, có `AudioTrack.PERFORMANCE_MODE_LOW_LATENCY`), tối ưu chuyên sâu trên API 29–35 (`WifiManager.WIFI_MODE_FULL_LOW_LATENCY` kèm quyền **`WAKE_LOCK`** trong `AndroidManifest.xml`, `MediaFormat.KEY_LOW_LATENCY`, `Surface.setFrameRate` với `CHANGE_FRAME_RATE_ALWAYS`, `VibratorManager`, và **`android:appCategory="game"` + `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`** trên Android 13+ API 33+ để tránh SoC hạ xung giữa trận và vượt giới hạn 60Hz mặc định của Android 15+).

### 5.2. Pipeline Video, Audio, Chống Stutter & Trải nghiệm S-Tier (Bài học từ `Moonlight`, `Artemis`, `chiaki-ng`)
1. **Client Display Negotiation, `SurfaceView` & Refresh Rate Locking (Khớp Focus Mode):**
   - Trước khi khởi tạo stream, kiểm tra **`Display.getSupportedModes()`** (`physicalWidth`, `physicalHeight`, `refreshRate`, `supportedHdrTypes`) và `WindowInsets` (notch/cutout) để gửi `ClientDisplayProfile` sang PC Host; cho phép người dùng chọn nhanh bật/tắt **FOCUS Mode** (tắt màn hình PC), chọn FPS Tier (`60 / 90 / 120 / 144Hz`) và preset độ phân giải (`Native 1:1`, `75% Performance`, `1080p Aspect-Matched`) ngay trên thẻ Launch hoặc trong Quick Menu.
   - Dùng `SurfaceView` trực tiếp (zero-copy hardware composition, tránh `TextureView` thêm 1 bước copy GPU).
   - Hỗ trợ **`H.264` / `HEVC` / `AV1`** và **HDR10 (`P010`)** nếu màn hình điện thoại & GPU PC hỗ trợ.
   - **Khóa chính xác Refresh Rate trên Android (tránh rơi về 60Hz):** Chọn `WindowManager.LayoutParams.preferredDisplayModeId` khớp với `targetFps` (đối với máy MediaTek/ColorOS không hỗ trợ seamless switch) **kết hợp** `Surface.setFrameRate(targetFps, FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, CHANGE_FRAME_RATE_ALWAYS)` (vượt rào giới hạn 60Hz game của Android 15+).
   - Chạy `MediaCodec` Asynchronous `Callback`, tự chọn decoder phần cứng qua `MediaCodecList`, kiểm tra `FEATURE_LowLatency`, thiết lập `KEY_OPERATING_RATE` + `KEY_PRIORITY = 0`.
   - **Android SoC Performance & Low-Latency Wi-Fi Lock:** Khai báo `WAKE_LOCK` + `android:appCategory="game"` trong `AndroidManifest.xml`; kích hoạt `WifiManager.WIFI_MODE_FULL_LOW_LATENCY` (API 29+), gọi `GameManager.setGameState(GameState(false, GameState.MODE_GAMEPLAY_UNINTERRUPTIBLE))` (API 33+) và tùy chọn `Window.setSustainedPerformanceMode(true)` để chip giữ nhịp giải mã ổn định suốt phiên chơi dài.
   - **Display Framing & Notch Safe-Area (học từ `Artemis`):** Chuyển nhanh giữa `Fit` (đủ HUD), `Fill / Crop` (tràn màn hình OLED 20:9), `Stretch`, `Pinch-to-Zoom & Pan`, và tránh vùng khuyết camera (notch cutout offset) hoàn toàn ở tầng client.
   - **Frame Pacing 2 chế độ:** `Immediate (Drop Stale Frames)` (độ trễ đầu vào thấp nhất cho FPS/hành động, khuyên dùng nếu game dao động dưới Hz màn hình) và `Balanced (Choreographer Next-VSYNC Paced)` (bám sát VSYNC kế tiếp chứ không dồn trước 2 VSYNC, mượt tuyệt đối khi **FOCUS Mode** + game cap FPS trùng 100% với màn hình Android).
2. **Audio (`AudioTrack` Low-Latency + Opus):**
   - Dùng `AudioTrack.Builder` với `PERFORMANCE_MODE_LOW_LATENCY` + `USAGE_GAME`, buffer nhỏ adaptive chống nổ tiếng; giải mã Opus qua `MediaCodec` (`"audio/opus"` trên Android 10+) hoặc một JNI `libopus` tối giản duy nhất để tương thích mọi máy Android 8+.
3. **Input, Gyroscope Aiming & Gamepad Handler (Tránh triệt để lỗi Stutter 1 giây):**
   - Gọi `view.requestUnbufferedDispatch(event)` ngay khi nhận `MotionEvent` để bỏ qua bước gom batch theo VSYNC của Android.
   - Đọc tay cầm qua Android `InputManager` / `KeyEvent` / `MotionEvent` chuẩn hệ thống:
     - **KHÔNG** gọi polling pin tay cầm (`InputDevice.getBattery()`) trong vòng lặp game (nguyên nhân gây giật khựng trên Bluetooth Android).
     - **KHÔNG** dùng USB bulk-transfer driver tự chế chặn luồng GC (như lỗi Xbox USB driver cũ trên Moonlight).
   - **Gyroscope Aiming (`SensorManager`):** Hỗ trợ bật luôn hoặc kích hoạt **chỉ khi giữ `L2/LT` (ADS Aim)** chuyển động nghiêng điện thoại/tay cầm thành Right-Stick hoặc Relative Mouse với thanh trượt độ nhạy & deadzone (học từ `Artemis` & `chiaki-ng`).
   - Chuẩn hóa deadzone analog, trigger `L2/R2`, hỗ trợ đồng thời nhiều tay cầm (co-op) + **Rung phản hồi (`VibratorManager` / controller vibrator)**.
   - **Touch Trackpad & Virtual Gamepad Editor:** Hỗ trợ chế độ Trackpad (1 ngón chuột, 2 ngón cuộn/click phải), và trình chỉnh sửa nút cảm ứng ảo trên màn hình (kéo vị trí, đổi kích thước/độ mờ, thêm nút nhanh `Esc`/`F5`/`Alt+Tab`).
   - **In-Stream Quick Menu Overlay & Telemetry HUD:** Nhấn giữ nút Back hoặc combo (`L1+R1+Select+Start`) để mở menu Compose:
     - Bật/tắt **Live Telemetry Pill** (`Res | FPS | Bitrate Mbps | Encode ms | RTT | Decode ms | FEC %`).
     - Chuyển nhanh `Fit/Fill`, `Touch Mode`, `Gyro ADS`, gửi `Alt+Tab`/`Ctrl+Alt+Del`/`Clipboard`, **Instant Resume** nếu đứt mạng, hoặc **Quit Game & Disconnect** sạch sẽ.
   - **Wake-on-LAN (WoL) & Quick Resume:** Nút **Wake PC** từ màn hình danh sách Host (gửi Magic Packet cổng 9), tự đồng bộ kết nối lại ngay vào game đang mở nếu Wi-Fi chập chờn.

---

## 6. Cơ chế An toàn Dữ liệu & Watchdog ("Zero-Data-Loss Protocol")

| Cơ chế | Áp dụng cho | Cách hoạt động |
| :--- | :--- | :--- |
| **Safe Background Auto-Sync & Lock Guard** | `shortcuts.vdf`, `localconfig.vdf` | Chỉ ghi khi diff có thay đổi và không có game đang chạy; tự động đóng Steam nhẹ nhàng (`steam.exe -shutdown`), đợi thoát hẳn, backup + ghi atomic, rồi mở lại âm thầm (`steam.exe -silent`). |
| **Timestamped Backup & Round-trip Check** | Tất cả file config Steam & `./data/` | Trước mỗi lần ghi: copy file gốc sang `./data/backups/<YYYY-MM-DD_HHMMSS>/`. Ghi file mới ra `.tmp`, **parse kiểm tra lại hợp lệ 100%**, rồi mới atomic rename. Hỗ trợ **1-Click Restore** trong GUI. |
| **Ownership Manifest (`state.json`)** | Non-Steam Shortcuts | Chỉ chỉnh sửa/cập nhật các shortcut do WarpStation quản lý; **bảo toàn 100%** các shortcut và cấu hình controller có sẵn của user. |
| **Dry-Run Diff Preview** | Mọi lần Sync | Hiển thị bảng `[+] Thêm`, `[~] Sửa`, `[=] Giữ nguyên`, `[!] Cảnh báo` trước khi bấm Apply. |
| **Session Watchdog & Out-of-Process Guardian (`--guardian`)** | Phiên Streaming & Focus Mode | Bất kể bản release build với `panic = "abort"`, tiến trình con `--guardian` theo dõi handle tiến trình chính để phục hồi trong `< 50ms` nếu Host crash; giữ **15s Instant Resume Grace Period** nếu Wi-Fi chập chờn; quá 15s hoặc nhấn `Ctrl+Alt+Shift+R`: reset Shared Memory tay cầm, **xóa/khôi phục `xinput*.dll` shim tạm** (SHA-256), **khôi phục physical monitors qua `SetDisplayConfig` từ `./data/active_focus_snapshot.json` trước khi gỡ VDD**, và trả Audio/Power/WLAN/Timer. *(Không dùng `SDC_SAVE_TO_DATABASE` nên mất điện vẫn tự phục hồi khi boot lại).* |
| **Bảo mật mạng & Xác thực** | Kênh điều khiển & Streaming | Không mở cổng không mã hóa; mọi kết nối phải qua TLS 1.3 mTLS sau khi nhập PIN ghép nối trên màn hình Windows; UDP media mã hóa AEAD theo session key mới mỗi phiên. |

---

## 7. Lộ trình Triển khai Theo Pha (Phased Plan & Verification Gates)

### Phase 0: Khởi tạo Monorepo & Read-Only System Inspector
- **Việc làm:**
  - Tạo cấu trúc `host-rust/` (bao gồm `warp-proto`, `warp-steam`, `warp-win`, `warp-xinput-shim`, `warp-stream`, `warp-app`) + `client-android/` (Gradle multi-module).
  - Cài đặt bộ đọc cấu hình chỉ-đọc (`doctor`): kiểm tra Steam path, `SteamID3`, khả năng DXGI `DuplicateOutput1` & Media Foundation H.264/HEVC/AV1 MFT, danh sách GPU adapter (phát hiện laptop hybrid Optimus), trạng thái `HAGS` / `MPO` (`OverlayTestMode`), dịch vụ `QWAVE`, quyền elevation cho `WLAN_WRITE_ACCESS`/Power Scheme, và trạng thái `ViGEmBus` / `IddCx` (`Virtual-Display-Driver` / `SudoVDA` / `Parsec VDD`) trên máy hiện tại.
- **Tiêu chí đạt (Verify):** `cargo check --workspace`, `./gradlew tasks` (Android), chạy `warp-station.exe doctor` in ra chính xác thông số phần cứng, adapter, quyền/dịch vụ OS, driver VDD & Steam trên máy mà không sửa bất kỳ file nào.

### Phase 1: Giao thức Chung `warp-proto` & Bộ Test Loopback
- **Việc làm:**
  - Thiết kế binary/JSON framing cho Control (TLS 1.3) gồm `ClientDisplayProfile` / `FocusModeConfig` và Packetizer + `reed-solomon-erasure` FEC + ChaCha20-Poly1305 AEAD + **Opus In-Band FEC & N-1 Piggyback** + **Adaptive UDP Micro-Pacing & Windows qWave QoS**.
  - Viết unit test kiểm chứng khôi phục gói tin video & audio khi giả lập rớt 10–20% packet UDP và kiểm tra Adaptive Pacing (0ms với frame nhỏ `<= 6` packets, micro-pace với frame lớn); viết bản giải mã GF(2^8) tương ứng bên Kotlin (`core-proto`) và kiểm tra cross-test vector Rust <-> Kotlin khớp 100% từng byte!
- **Tiêu chí đạt (Verify):** `cargo test -p warp-proto` + JUnit test trong `:core-proto` pass 100% test vector trao đổi mã hóa, `ClientDisplayProfile`, Audio redundancy & khôi phục FEC.

### Phase 2: Portable Host GUI (Tray + Auto-Sync) + Auto-Artwork (Zero-API-Key) + Steam Sync
- **Việc làm:**
  - Xây dựng giao diện `eframe`/`egui` GPU tối ưu mượt mà (tiếng Việt/Anh) + System Tray chạy ngầm (`tray-icon`).
  - Hoàn thiện Game Scanner, PE Icon Extractor, Procedural Card Renderer (tự dựng đầy đủ bộ poster/hero/logo từ icon `.exe`, không cần API key), và cơ chế Background Auto-Sync (`steam.exe -shutdown` -> backup -> atomic write `shortcuts.vdf` + `grid/` + `localconfig.vdf` -> `steam.exe -silent`) kèm 1-Click Restore.
- **Tiêu chí đạt (Verify):** Unit test round-trip `shortcuts.vdf` & `localconfig.vdf` trên file snapshot thật (diff chỉ đổi đúng block mục tiêu), test khôi phục SHA-256 trùng khớp 100%, test auto-sync chỉ đụng Steam khi thực sự có game mới/thay đổi.

### Phase 3: Windows Streaming Core, Focus Display Engine, OS Perf Tuner & Zero-Driver Shim
- **Việc làm:**
  - Cài đặt `IDXGIOutput5::DuplicateOutput1` + `WGC` fallback + `IDXGIDevice::SetGPUThreadPriority(7)` + `D3D11` Video Processor (`BGRA/R10G10B10A2 -> NV12/P010`) -> **Media Foundation Hardware MFT** (`H.264`/`HEVC`) zero-copy với `AVLowLatencyMode` & VBV chặt.
  - Cài đặt `wasapi` loopback (Audio-First isolation qua `Steam Streaming Speakers` / Process Loopback) -> `Opus` (10ms + In-Band FEC/N-1) + Adaptive UDP Micro-Pacing + qWave (`QOSCreateHandle`/`QOSAddSocketToFlow`).
  - Xây dựng **FOCUS Display & Performance Engine**: trait `VirtualDisplayBackend` (`MttVddBackend` / `SudoVdaBackend` / `ParsecVddBackend` / `SoftFocusFallback`) + `DisplayNegotiator` (căn lề `/8`, Landscape, quantize Hz, Fallback Mode Pool) + chuyển topology qua `SetDisplayConfig` (không `SDC_SAVE_TO_DATABASE`) + **OS Perf Tuner** (`SetProcessInformation` tắt `EXECUTION_SPEED` & `IGNORE_TIMER_RESOLUTION`, MMCSS `"Games"`/`"Pro Audio"`, `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, tạm dừng `egui` repaint, và tùy chọn WLAN/Power khi Elevated).
  - Xây dựng `warp-xinput-shim` (`x64` & `x86` DLL đọc/ghi Shared Memory + pass-through nếu cần) nhúng vào `warp-app`, kết hợp `SendInput` KB/M + **Native Process Tracker** (theo dõi tiến trình game kể cả khi gọi qua `steam://rungameid/...`).
  - Cài đặt **Out-of-Process `--guardian` + Watchdog (15s Instant Resume Grace Period) + Panic Hotkey (`Ctrl+Alt+Shift+R`)** tự reset input, dọn sạch DLL shim tạm (khôi phục file gốc nếu có), và khôi phục **Display Topology -> Virtual Display teardown -> Audio -> Power -> WLAN** từ `./data/active_focus_snapshot.json` ngay cả khi Host bị kill/panic với `panic = "abort"`.
- **Tiêu chí đạt (Verify):** Benchmark capture + HW encode 1080p60/120 trên máy (CPU < 5%, frame encode time < 5ms, frame-time jitter dưới 1ms); test `warp-xinput-shim` trên 1 game XInput thật xác nhận nhận đủ analog/trigger/rung mà không cài `ViGEmBus`; test bật/tắt **FOCUS Mode** + **kill `-9` / TerminateProcess tiến trình Host** xác nhận `--guardian` khôi phục màn hình vật lý trong `< 500ms`!

### Phase 4: Android Kotlin Client MVP & Display Negotiation (`client-android`)
- **Việc làm:**
  - Khai báo `WAKE_LOCK` & `android:appCategory="game"` trong `AndroidManifest.xml`; xây dựng màn hình Jetpack Compose: Quét mDNS / nhập IP, nhập PIN pairing TLS 1.3, hiển thị thư viện game + ảnh bìa lấy từ Windows Host, kèm công tắc **FOCUS Mode**, FPS Tier & chọn preset độ phân giải.
  - Cài đặt **`Display.getSupportedModes()` probe** gửi `ClientDisplayProfile` lên Host và khóa refresh rate bằng `preferredDisplayModeId` + `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)`.
  - Xây dựng `StreamActivity` với `SurfaceView` + `MediaCodec` (`KEY_LOW_LATENCY`, async callback, `RequestIDR`) + `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`) + `WIFI_MODE_FULL_LOW_LATENCY` + `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`.
- **Tiêu chí đạt (Verify):** Chạy trên Android Emulator / máy thật kết nối vào Host Rust: ghép nối PIN thành công, gửi đúng độ phân giải/Hz màn hình Android sang Host, bấm Launch ở FOCUS Mode thấy PC tắt màn hình vật lý & stream ra đúng tỷ lệ/Hz máy Android mượt mà.

### Phase 5: Android Gamepad, Haptics, Trackpad & Quick Menu
- **Việc làm:**
  - Hoàn thiện `ControllerHandler` (không poll pin, `requestUnbufferedDispatch`), hỗ trợ Xbox/PS/Switch/Backbone/Gamesir + rung phản hồi từ Host.
  - Xây dựng Touch Trackpad mode + Virtual On-Screen Overlay + In-Stream Quick Menu (Stats HUD hiển thị thêm trạng thái Focus/Display Hz/Decode ms/Jitter, chuyển nhanh `Fit/Fill`, `Immediate/Balanced` frame pacing, bật/tắt Focus Mode, Quit Game sạch sẽ).
- **Tiêu chí đạt (Verify):** Test trực tiếp trên Android với tay cầm thật: không bị stutter, không bị double input cả ở mode `Embedded XInput Shim` (tắt Steam Input tránh đụng độ) và `SendInput KB/M`, thử ngắt Wi-Fi < 15s (kiểm tra Instant Resume không chớp màn hình PC) và > 15s (kiểm tra Watchdog tự dọn DLL shim & khôi phục màn hình vật lý/âm thanh trên PC).

### Phase 6: Tích hợp S-Tier Polish (ABR, HDR/AV1, Gyro, WoL, Clipboard), 1-Click Focus VDD & Đóng gói Cuối
- **Việc làm:**
  - Hoàn thiện **AIMD Adaptive Bitrate (ABR)** trên Wi-Fi biến động, hỗ trợ **`AV1` HW Encode/Decode**, **D3D11 HDR->SDR Tone-Mapping / HDR10 P010**, **Gyroscope ADS Aiming**, **Display Framing (`Fit`/`Fill`/`Safe-Area`)**, **Wake-on-LAN**, **Clipboard Sync**, và **Instant Resume**.
  - Hoàn thiện **1-Click Focus VDD Provisioning** (tải/cài có kiểm tra SHA-256 driver `Virtual-Display-Driver` MIT SignPath-signed kèm cấp quyền ghi `vdd_settings.xml`, hoặc tự nhận `SudoVDA`/`Parsec VDD` nếu có sẵn) + tinh chỉnh `SoftFocusFallback` (`ChangeDisplaySettingsExW` / DDC-CI).
  - Tối ưu build release `warp-station.exe` (`opt-level = 3` cho `warp-proto` & `warp-stream`, 1 file standalone portable duy nhất đã nhúng sẵn `xinput_shim` x64/x86) + `WarpStation-release.apk`.
  - Chạy toàn bộ bộ test tự động (`cargo test`, `cargo clippy`, Gradle unit/instrumented tests) và Real-User E2E QA trên Windows + Android (đo thực tế 1% low FPS, frame-time pacing, và độ trễ glass-to-glass ở 60/90/120Hz FOCUS Mode).
- **Tiêu chí đạt (Verify):** `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, `./gradlew testDebugUnitTest`, E2E test chơi thực tế game qua Android + tay cầm trên Windows **Standard Mode (chỉ cài Steam)** và **FOCUS Mode (tắt hẳn monitor vật lý, GPU ngưng scanout, khớp 20:9 / 120Hz Android, mượt không rớt nhịp)** kèm test kill-switch (`--guardian`) khôi phục hoàn hảo màn hình, audio, Wi-Fi scan và shim cleanup.

---

## 8. Rủi ro Kỹ thuật Chính, Best-Practice Solution & Recommended Defaults

### 8.1. Độ phức tạp của Media Foundation Hardware Encoder MFT (`H.264`/`HEVC`) bằng COM trong Rust
- **Vấn đề gốc:** Hardware Encoder MFT trên Windows luôn chạy bất đồng bộ (`Async MFT`), phụ thuộc chặt chẽ vào vòng đời COM (`IUnknown`), chia sẻ texture GPU đa luồng, và dễ rò rỉ VRAM hoặc deadlock nếu gọi sai trình tự.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **Luồng thực thi & Ownership cô lập:** Tách toàn bộ COM/MFT vào **1 `EncodeThread` chuyên biệt** khởi tạo `CoInitializeEx(COINIT_MULTITHREADED)`; bật `ID3D10Multithread::SetMultithreadProtected(TRUE)` trên `ID3D11Device` dùng chung với capture; bọc mọi con trỏ COM trong RAII `Drop` guard cho luồng thoát bình thường (gửi `MFT_MESSAGE_COMMAND_FLUSH` -> `UnlockDevice`), và dựa vào **`--guardian`** cho trường hợp panic vì `Cargo.toml` bật `panic = "abort"`.
  2. **Chuỗi cấu hình Zero-Copy chuẩn Microsoft Media Foundation:**
     - Liệt kê encoder phần cứng bằng `MFTEnumEx` với cờ `MFT_ENUM_FLAG_HARDWARE` (ưu tiên adapter khớp với DXGI output đang capture).
     - Mở khóa bất đồng bộ: set `MF_TRANSFORM_ASYNC_UNLOCK = TRUE` trước khi gọi `IMFTransform`.
     - Tạo `IMFDXGIDeviceManager` (`MFCreateDXGIDeviceManager`) -> gửi `MFT_MESSAGE_SET_D3D_MANAGER` để MFT đọc thẳng `ID3D11Texture2D` (NV12) qua `MFCreateDXGISurfaceBuffer` mà không copy về RAM.
     - Cấu hình `ICodecAPI`: `CODECAPI_AVLowLatencyMode = TRUE` (cấm B-frame, ép 1 input -> 1 output ngay lập tức), `CODECAPI_AVEncCommonRateControlMode` = `CBR` hoặc `LowDelayVBR`, và kích hoạt `CODECAPI_AVEncVideoForceKeyFrame` tức thì mỗi khi nhận gói `RequestIDR` từ Android.
  3. **VRAM Ring-Pool & Watchdog:** Cấp phát sẵn pool cố định 3–4 `ID3D11Texture2D` NV12 tái sử dụng xoay vòng; nếu MFT báo `MF_E_TRANSFORM_NEED_MORE_INPUT` / thiết bị GPU reset (`DXGI_ERROR_DEVICE_REMOVED`), tái khởi tạo sạch pipeline trong < 200ms.
- **Recommended Default & Fallback Ladder:**
  - Mặc định dùng **`HEVC` (nếu GPU & Android đều hỗ trợ) hoặc `H.264` High/Constrained Baseline qua `MF Hardware MFT`**.
  - Chuỗi tự động hạ cấp (Fallback Ladder) nếu máy laptop Optimus/driver lỗi: `MF HW MFT (Matching Adapter)` -> `MF HW MFT (Any)` -> `OpenH264 Software Fallback` (đảm bảo không bao giờ đen màn hình). Test độc lập `EncodeThread` với frame pattern mẫu trước khi ghép mạng.

### 8.2. Giới hạn của Zero-Driver `warp-xinput-shim` với Dynamic Load, Anti-Cheat, UWP & `Windows.Gaming.Input`
- **Vấn đề gốc:** Nhiều engine (`SDL2`, `Unity`, `Unreal`) load `xinput*.dll` động bằng `LoadLibrary` + ordinal ẩn thay vì khai báo tĩnh trong PE IAT; trong khi các game có Kernel Anti-Cheat (`EAC`/`BattlEye`/`Vanguard`) hoặc UWP chặn DLL cục bộ, còn game dùng `WGI` bỏ qua XInput.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **ABI hoàn chỉnh & Chống đệ quy System32:** `warp-xinput-shim` (`x64` và `x86`) bắt buộc khai báo `.def` export cả 7 hàm XInput chuẩn **lẫn các ordinal ẩn `100` (`XInputGetStateEx` mang bit `0x0400` cho nút Guide), `101`, `102`, `103`**. Mọi slot/hàm không do Android điều khiển phải gọi bằng đường dẫn tuyệt đối `GetSystemDirectoryW() + "\xinput*.dll"` (tuyệt đối không gọi `LoadLibrary("xinput1_4.dll")` tương đối để tránh tự nạp lại chính mình gây stack overflow).
  2. **Bộ phân loại tương thích 3 lớp (`warp-win`):** Khi quét game, kiểm tra đồng thời: (a) PE IAT + Delay-Load IAT, (b) dấu hiệu engine gọi động (`UnityPlayer.dll`, `SDL2.dll`, `*-Win64-Shipping.exe`), và (c) dấu hiệu chặn shim (`EasyAntiCheat`, `BattlEye`, `vgk`, thư mục bảo vệ `WindowsApps`/`.msixvc`, import `Windows.Gaming.Input`).
  3. **Giao diện cảnh báo minh bạch trước khi chơi:** Gắn badge rõ trên từng game trong UI Windows & Android (`[Zero-Driver XInput Ready]`, `[KB+M / DirectInput Mode]`, `[Anti-Cheat / UWP: Cần Steam Link hoặc Optional ViGEmBus]`).
- **Recommended Default & Escape Hatch:**
  - Mặc định bật **`EmbeddedXInputShim` + `SendInput` KB/M Hybrid** (0 driver ngoài, chỉ cài Steam) kèm tự động set `"UseSteamControllerConfig" = "0"` trong `localconfig.vdf` cho game dùng shim để chặn triệt để double-input.
  - Giữ trait `GamepadBackend` mở rộng sẵn cho **`ViGEmBus` (tùy chọn OFF mặc định)** nếu người dùng về sau muốn cài thêm để chơi game Anti-Cheat/UWP/WGI ngay trong app.

### 8.3. Sự khác biệt `MediaCodec` giữa các hãng chip Android (`Snapdragon` / `MediaTek` / `Exynos` / `Tensor`)
- **Vấn đề gốc:** Cùng 1 cờ `KEY_LOW_LATENCY`, một số chip MediaTek/Exynos đời cũ hoặc TV Box bị đứng hình (slideshow/freeze) hoặc tụt nhịp khung hình, trong khi không chỉnh đúng key thì Snapdragon lại cộng thêm 2–4 frame buffer trễ.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **Chọn Decoder phần cứng có chủ đích:** Duyệt `MediaCodecList(MediaCodecList.REGULAR_CODECS)` thay vì `createDecoderByType()`, lọc `!isSoftwareOnly` (API 29+), ưu tiên bộ giải mã phần cứng vendor (`c2.qti.*`/`OMX.qcom.*`, `c2.mtk.*`/`OMX.MTK.*`, `c2.exynos.*`/`OMX.Exynos.*`, `c2.google.*`).
  2. **Kiểm tra năng lực trước khi ép Low-Latency:**
     - Chỉ set `MediaFormat.KEY_LOW_LATENCY = 1` (API 30+) nếu `codecInfo.getCapabilitiesForType(mime).isFeatureSupported(CodecCapabilities.FEATURE_LowLatency) == true`.
     - Luôn set `MediaFormat.KEY_OPERATING_RATE = targetFps.toFloat()` và `MediaFormat.KEY_PRIORITY = 0` (realtime) để SoC giữ xung nhịp decoder ổn định.
     - Trên Snapdragon Android < 11: bọc `try/catch` thử key `"vendor.qti-ext-dec-low-latency.enable" = 1`.
  3. **Decoder Stall Watchdog & Auto-Fallback theo `Build.MODEL`:** Nếu sau 500ms nhận frame đầu mà decoder không trả `onOutputBufferAvailable` hoặc ném `CodecException`, tự động chuyển nấc an toàn và lưu cấu hình chạy ổn định nhất cho đúng máy đó: `HEVC + LowLatency` -> `HEVC Safe` -> `H.264 + LowLatency` -> `H.264 Safe`.
  4. **Frame Pacing không tích tụ độ trễ (`Zero-Snowball`):**
     - `Immediate` (khuyên dùng cho game hành động/FPS): gọi `releaseOutputBuffer(idx, true)` ngay lập tức; nếu hàng đợi output có >= 2 frame chưa vẽ -> **drop các frame cũ, chỉ vẽ frame mới nhất**.
     - `Balanced` (mượt cho màn hình 60/90/120Hz khi game cap FPS trùng Hz): dùng `Surface.setFrameRate(fps, FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, CHANGE_FRAME_RATE_ALWAYS)` + `Choreographer` căn thời điểm **`nextVsyncNs` kế tiếp** truyền vào `releaseOutputBuffer(idx, renderTimestampNs)` (không đẩy trước 2 VSYNC kẻo tăng trễ 16–33ms).
- **Recommended Default:**
  - Mặc định **Auto-Probe + `Immediate (Drop Stale Frames)` + `H.264` ở phiên ghép nối đầu tiên (tối đa tương thích mọi chip)**, gợi ý bật **HEVC Low-Latency** ngay trong Settings nếu máy hỗ trợ `FEATURE_LowLatency`.

### 8.4. An toàn file Steam (`shortcuts.vdf` / `localconfig.vdf`) & Phục hồi DLL Shim khi Crash / Mất điện
- **Vấn đề gốc:** Steam giữ cấu hình trong RAM và ghi đè lúc thoát; `RunningAppID` trong Registry ở các bản Steam mới không còn phản ánh chuẩn việc game đang chạy; còn nếu PC tắt nguồn đột ngột khi DLL shim đang đặt trong thư mục game, lần sau mở game trực tiếp có thể bị kẹt DLL tạm.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **Phát hiện trạng thái Steam & Game chính xác đa tầng:** Không tin vào `RunningAppID` đơn lẻ. Kết hợp đồng thời: `HKCU\Software\Valve\Steam\ActiveProcess\pid` + kiểm tra các key `Apps\*\Running == 1` + quét process đang chạy có nguồn từ `steamapps\common` hoặc danh sách thư mục game trong `state.json` + khóa `Local\WarpStationSyncMutex`.
  2. **Atomic Write & Round-Trip Verification:** Mọi lần ghi `shortcuts.vdf`, `localconfig.vdf`, `state.json` đều tuân thủ 4 bước:
     - Snapshot bản gốc vào `./data/backups/<timestamp>/` (xoay vòng giữ 20 bản gần nhất, kèm `.sha256`).
     - Ghi ra file `.warp.tmp` cùng thư mục -> `sync_all()` (`FlushFileBuffers` xuống đĩa vật lý).
     - **Parse ngược lại 100% file `.warp.tmp`** để chắc chắn không lỗi cấu trúc VDF/JSON.
     - Đổi tên nguyên tử bằng `MoveFileExW` (`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`).
  3. **Write-Ahead Shim Journal (`./data/active_shims.json`) & Hash-Verified Cleanup:**
     - **TRƯỚC** khi đặt `warp-xinput-shim` vào thư mục game, ghi và `sync_all()` bản ghi `{ target_dll_path, shim_sha256, backup_original_path, original_sha256, game_pid }` vào `./data/active_shims.json`.
     - Khi Watchdog hoặc lần mở `warp-station.exe` kế tiếp phát hiện `game_pid` đã thoát: tính **SHA-256 thực tế của file trên đĩa**; **chỉ xóa khi hash khớp đúng `shim_sha256`** (bảo vệ tuyệt đối trường hợp người dùng tự cập nhật/Verify Integrity game trên Steam), sau đó khôi phục `backup_original_path` nếu trước đó game có DLL gốc, rồi mới xóa entry khỏi journal.
- **Recommended Default:**
  - Mặc định bật **Background Auto-Sync thông minh (chỉ sync khi diff thay đổi & Steam đang rảnh)** + **Write-Ahead Shim Journal** + **20-Snapshot Rolling Backup**.

### 8.5. Lỗi Mute loa làm mất tiếng WASAPI Loopback, `DXGI_ERROR_ACCESS_LOST`, UAC & Sóng Wi-Fi chập chờn
- **Vấn đề gốc:**
  1. Gọi `IAudioEndpointVolume::SetMute(TRUE)` lên loa vật lý làm nhiều driver Realtek/laptop ngắt luôn luồng WASAPI Loopback -> Android bị mất tiếng hoàn toàn.
  2. Chuyển game Exclusive Fullscreen, đổi độ phân giải, hoặc bật UAC làm `DXGI` văng `DXGI_ERROR_ACCESS_LOST` (`0x887A0026`), đứng hình nếu không tái khởi tạo.
  3. Bitrate tĩnh trên Wi-Fi biến động gây trễ dồn khung hình hoặc vỡ hình nặng; Windows bật HDR làm màn hình SDR Android bị xám bệt.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **Audio Isolation không làm mất tiếng:** Ưu tiên chuyển tạm Default Audio Endpoint sang **`Steam Streaming Speakers`** (do Steam cài sẵn) hoặc dùng **Per-Process Loopback (`VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`)** trước tầng mute master -> loa PC im re nhưng Android vẫn nhận âm thanh Opus đủ 100%; Watchdog khôi phục audio endpoint cũ khi ngắt kết nối.
  2. **Tự phục hồi Capture & UAC Notice:** Bắt `DXGI_ERROR_ACCESS_LOST`, giải phóng và tái tạo `IDXGIOutputDuplication` trong < 100ms (hoặc failover tức thời sang `WGC`); nếu phát hiện chuyển sang Secure Desktop (UAC), hiển thị thông báo lên HUD Android thay vì treo im lặng; gọi `SetThreadExecutionState` chặn PC tự ngủ giữa chừng.
  3. **AIMD Adaptive Bitrate (ABR) & GPU HDR Tone-Mapping:** Điều chỉnh `CODECAPI_AVEncCommonMeanBitRate` động mỗi 200ms theo feedback mất gói/queue từ Android; chạy D3D11 ACES HDR->SDR shader nếu PC bật HDR mà client không dùng HDR10 `P010`.
- **Recommended Default:**
  - Mặc định bật **ABR (dải biên độ linh hoạt ví dụ 8–50 Mbps theo Wi-Fi)** + **Auto DXGI/WGC Recovery** + **Auto Audio Endpoint Restore** + **GPU HDR->SDR Tone-Mapping**.

### 8.6. Rủi ro `FOCUS Mode`: `panic = "abort"` khóa đen màn hình, Laptop Hybrid Optimus GPU, Quyền OS & Throttling Win11 / Android 15+
- **Vấn đề gốc:**
  1. Bản release dùng `panic = "abort"` ([Cargo.toml](host-rust/Cargo.toml)): nếu app panic/crash khi monitor vật lý đã tắt mà Watchdog nằm cùng tiến trình, người dùng bị kẹt màn hình đen tại chỗ cho tới khi reboot; còn nếu gọi `SetDisplayConfig` kèm `SDC_SAVE_TO_DATABASE` hoặc đặt 0 path sẽ khóa đen dài hạn.
  2. Trên laptop 2 GPU (Optimus: Intel/AMD iGPU + NVIDIA/AMD dGPU), Virtual Display Driver mặc định có thể gắn vào iGPU -> copy texture qua PCIe làm tụt 15–30% FPS; trong khi độ phân giải lẻ/portrait từ điện thoại làm `NVENC`/`AMF` lỗi hoặc kén game.
  3. Trên **Windows 11**, chạy ẩn dưới Tray bị `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` (rơi về 15.6ms) + đẩy xuống E-core; một số API như `WlanSetInterface` (`WLAN_WRITE_ACCESS`) hay raw `IP_TOS` lại bị chặn ở non-admin; khi PC thức từ WoL tại **Lock Screen (`Winlogon`)**, app user-mode không thể capture/nhập mật khẩu qua UIPI. Phía **Android 15+** khóa game ở 60Hz và `WIFI_MODE_FULL_LOW_LATENCY` lỗi nếu thiếu `WAKE_LOCK`.
- **Best-Practice Solution (Khuyến nghị triển khai):**
  1. **An toàn Topology & Out-of-Process `--guardian`:** Bắt buộc spawn Virtual Display `TARGET_AVAILABLE` trước khi ngắt monitor; `active_paths.len() >= 1`; **KHÔNG** dùng `SDC_SAVE_TO_DATABASE`; spawn **`warp-station.exe --guardian <pid>`** xử lý crash trong `< 50ms` + `./data/active_focus_snapshot.json` + giữ **15s Instant Resume Grace Period** + `Ctrl+Alt+Shift+R` (`Win+Ctrl+Shift+B` dự phòng).
  2. **dGPU Affinity, Audio-First & Chuẩn hóa `DisplayNegotiator`:** Chuyển sang `Steam Streaming Speakers` **trước** khi tắt màn hình; ép dGPU (`IOCTL_SET_RENDER_ADAPTER` cho SudoVDA hoặc `<gpu><friendlyname>` cho `Virtual-Display-Driver`); chuẩn hóa Landscape, làm tròn `/8` (không trừ notch), quantize Hz, và giữ Fallback Mode Pool (`1920x1080`/`2560x1440`).
  3. **Tối ưu Tương thích Quyền & Vượt Throttling:** Windows dùng `SetProcessInformation` (tắt `0x1` & `0x4`), MMCSS, `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, `SetGPUThreadPriority(7)`, `qWave` QoS (`QOSCreateHandle`), Adaptive Pacing, và chỉ gọi `WlanSetInterface`/Power Scheme khi có quyền (`doctor` báo rõ trạng thái, không lỗi cứng). Android khai báo `WAKE_LOCK` + `android:appCategory="game"`, gọi `preferredDisplayModeId` + `Surface.setFrameRate(..., CHANGE_FRAME_RATE_ALWAYS)` + `WIFI_MODE_FULL_LOW_LATENCY` + `GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)`.
- **Recommended Default:**
  - Mặc định app chạy **`Standard Mode` (Zero-Driver, 1 file portable)** cho mọi máy mới; khi người dùng bật công tắc **`FOCUS Mode`** lần đầu, cung cấp **1-Click Provisioning (kiểm tra SHA-256) `Virtual-Display-Driver` (MIT, SignPath-signed — không cài Root Cert tự ký)** kèm cấp quyền ghi `vdd_settings.xml`, hoặc tự nhận **`SudoVDA` / `Parsec VDD`** nếu máy đã có sẵn; ghi chú rõ hạn chế WoL Lock Screen ở chế độ portable non-service.

---

## 9. Kế hoạch Nâng cấp v0.2: QR Pairing, Bộ nhận diện Space Game-Boy, SteamGridDB, Steam Console UI, Zero-Terminal & Portable ZIP

> **Mục tiêu:** Khắc phục triệt để các điểm yếu UX/UI hiện tại của cả Windows Host và Android Client, biến hệ sinh thái thành một **Game Station thực thụ** mang phong cách **Gaming – Space – Futuristic tối giản & thân thiện kiểu Game Boy**, chạy ngầm êm tuyệt đối (không cửa sổ terminal) và đóng gói `.zip` portable standalone.

### 9.1. Tham chiếu Thiết kế từ Các Repo Open-Source Hàng đầu
| Repo / Hệ sinh thái tham chiếu | Điểm mạnh UX/UI | Áp dụng vào WarpStation |
| :--- | :--- | :--- |
| **SteamOS Gaming Mode** (`Decky Loader` + `CSS Loader`: *Art Hero*, *Obsidian*, *Float*) | Giao diện Console chuẩn mực | Full-bleed **Hero Banner (`1920×620`)** + gradient vignette + **Transparent Logo (`640×240`)** + nút **WARP IN (PLAY)** nổi bật + thanh **"Jump Back In"** cuộn ngang (card focus phóng to `1.06×`) + thanh gợi ý nút tay cầm (`A` Play • `X` Art/Info • `Y` Tune). |
| **`kys0ff/OpenArcade` & `kys0ff/PocketDeck`** (Kotlin + Jetpack Compose) | Mượt mà trên handheld Android | Animation `graphicsLayer` không giật GC, trích màu chủ đạo từ ảnh bìa làm ambient glow, disk cache ảnh, điều hướng D-pad/tay cầm toàn diện (`focusGroup`), thanh điều hướng ngang cho máy cầm tay. |
| **`ClassicOldSong/Artemis` & `moonlight-stream/moonlight-android`** | Gọn gàng khi tinh chỉnh stream | Tách toàn bộ chip FPS/Codec/FOCUS/Scale khỏi màn hình thư viện vào **Quick Tune Sheet** trượt lên/sang bên. |
| **`Playnite` Fullscreen Mode & `Daijishō` / `Pegasus Frontend`** | Quản lý thư viện & chi tiết game | Lưới Poster 2:3 sạch sẽ + trang/ngăn **Cartridge Detail** riêng cho thông số, đổi ảnh bìa và tham số khởi chạy. |
| **`PhilipK/BoilR`, `SteamGridDB/steam-rom-manager` & `SGDBoop`** | Tự động hóa ảnh game | **SteamGridDB API v2** (`/search/autocomplete`, `/grids`, `/heroes`, `/logos`, `/icons`) + tùy chọn protocol `sgdb://` + fallback **Steam Store Search** (`store.steampowered.com/api/storesearch`) không cần API key. |
| **`LocalSend`, `RustDesk` & `pairqr`** | Kết nối LAN 1 chạm bằng QR | Mã **QR Bootstrap (`warpstation://pair/v1`)** chứa danh sách mọi IP LAN/VPN, cổng TLS, fingerprint chứng chỉ, MAC WoL và token ghép nối tạm thời -> quét bằng camera Android là kết nối trong `< 1s`. |

### 9.2. Bộ nhận diện & Hệ thống Icon ("WARP-BOY // ORBITAL CONSOLE")
- **Bảng màu thống nhất (Space + Phosphor Game Boy):** `VoidCanvas (#07090F)`, `OrbitalSlate (#0F1420)`, `CartridgeBay (#171F30)`, `HairlineBorder (#23304A)`, `IonCyan (#38BDF8)`, `PhosphorMint (#34D399)`, `NebulaAmber (#FBBF24)`, `NovaCoral (#FB7185)`.
- **Logo & Icon đa nền tảng (`assets/icons/`):**
  - Thiết kế biểu tượng **Orbital Handheld Visor / Space Cartridge** (SVG gốc).
  - **Windows Host:** Tạo `warpstation.ico` (16..256px) nhúng vào `.exe` qua `winresource` trong `warp-app/build.rs`, gắn `ViewportBuilder::with_icon`, nâng cấp System Tray icon `64×64` có chấm trạng thái sống, và nhúng sprite icon PNG vào `egui`.
  - **Android Client:** Bổ sung đầy đủ `mipmap-anydpi-v26/ic_launcher*.xml` (Adaptive Icon) + `mipmap-mdpi..xxxhdpi` + bộ 14+ VectorDrawable/Compose icons thay thế toàn bộ nút chữ thô (`"PC"`, `"PLAY"`, `"CFG"`).

### 9.3. Ghép nối Tức thì bằng QR Code (`warp-proto`, `warp-app`, `client-android`)
- **Payload chuẩn `warpstation://pair/v1`:** Chứa `host_uuid`, `host_name`, `addrs` (liệt kê tất cả IPv4 LAN/Ethernet/Tailscale/WireGuard), `port`, `fp` (SHA-256 TLS Host cert), `mac` (WoL), `token` (128-bit ephemeral secret, TTL 120s).
- **Windows Host:** Sinh QR bằng crate `qrcode` (thuần Rust) vẽ thành `egui::TextureHandle` ngay trên tab **Link Android** & modal nhanh; giữ mã PIN 6 số làm phương án dự phòng.
- **Android Client:** Tích hợp **CameraX + `com.google.zxing:core`** (chạy offline 100%, không phụ thuộc Google Play Services để chạy tốt trên máy handheld AOSP/Odin/Retroid) -> quét QR, probe song song các IP trong payload, xác thực fingerprint TLS chống MITM, hoàn tất HMAC proof và vào thẳng Thư viện Console.

### 9.4. Tự động Tìm Ảnh SteamGridDB (`sdgboob`) & Sửa Lỗi Server Artwork
- **Pipeline 3 tầng (`warp-steam/src/steamgriddb.rs` dùng `ureq` + `rustls`):**
  1. **Tầng 1 (Local):** Ảnh có sẵn trong thư mục game (`cover.*`, `hero.*`, `logo.*`).
  2. **Tầng 2A (SteamGridDB API v2 — có API key miễn phí):** Tự động làm sạch tên game -> gọi `/search/autocomplete` -> tải đủ bộ 5 file (`600×900` Poster, `920×430` Grid, `1920×620` Hero, Transparent Logo, Icon) + cho phép mở **SteamGridDB Picker** chọn lại ảnh ưng ý trong Inspector Drawer (hỗ trợ tùy chọn `sgdb://` SGDBoop protocol).
  3. **Tầng 2B (Keyless Fallback):** Tự động tra `store.steampowered.com/api/storesearch` + Steam CDN nếu chưa nhập SteamGridDB API key.
  4. **Tầng 3 (Offline):** Thẻ procedural phong cách Space-GameBoy.
- **Sửa lỗi đồng bộ ảnh & khởi chạy hiện có:** Cài đặt handler cho `ControlMessage::GetArtwork` trong `warp-app/src/server/mod.rs` (hiện đang rơi vào `_ => {}`), truyền `art_sha256` & `custom_name` thật trong `GameEntry`, sửa `launch_steam_rungameid` tra `long_app_id` từ catalog, và thêm **Disk Cache (`cacheDir/art/`)** trên Android cho đủ `Poster`, `Grid`, `Hero`, `Logo`.

### 9.5. Giao diện Steam Console / Orbital Station (PC + Android)
- **Windows Host (`warp-app/src/gui/`):** Thay top-bar chật chội bằng **Left Orbital Navigation Rail** (`Station`, `Library`, `Link QR`, `Steam Sync`, `System & Settings`); lưới card gọn sạch (chỉ Poster + badge tương thích) kèm **Slide-over Game Inspector Drawer** cho tham số/Steam Input/SteamGridDB Picker.
- **Android Client (`client-android/.../ui/`):** **Adaptive Console Shell** — Landscape hiển thị **Left Orbital Rail + Full-Bleed Hero + Logo + Horizontal Jump-Back-In Carousel + Controller Hint Bar (`A`/`X`/`Y`/`LB`/`RB`)**; Portrait tối ưu cho cầm một tay; toàn bộ FPS/Hz/FOCUS/Codec đưa vào **Stream Tune Sheet**; tự động kết nối lại PC gần nhất khi mở app.

### 9.6. Chạy Ngầm Không Cửa Sổ Terminal & Đóng Gói `.zip` Portable Standalone
- **Zero-Terminal Binary (`main.rs`):**
  - Bật `#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]` để double-click `warp-station.exe` hoặc khởi động `--minimized` **không bao giờ mở cửa sổ terminal/console**.
  - Khi gọi CLI `warp-station.exe doctor` từ PowerShell/cmd, dùng Win32 `AttachConsole(ATTACH_PARENT_PROCESS)` để xuất text ngay trên terminal đang gọi mà không tạo cửa sổ mới.
  - Bổ sung single-instance mutex (`Local\WarpStationInstanceMutex`) để mở lại cửa sổ đang thu gọn dưới Tray thay vì chạy trùng tiến trình.
- **Chặn mọi cửa sổ con khi chạy ngầm (`CREATE_NO_WINDOW = 0x0800_0000`):**
  - Áp dụng `CommandExt::creation_flags(CREATE_NO_WINDOW)` cho mọi `Command::new` trong `warp-win/src/process.rs` (`steam.exe -shutdown` / `-silent`), `warp-win/src/watchdog.rs` (`--guardian`), và `warp-stream/src/display/vdd.rs` (`powershell.exe` / `pnputil.exe`, hoặc giải nén `.zip` VDD thuần Rust).
- **Đóng gói Phát hành Portable `.zip` (`scripts/package-release.ps1` & `.github/workflows/release.yml`):**
  - Đóng gói thành `warp-station-windows-x64.zip` chứa sẵn thư mục `WarpStation/`: `warp-station.exe` (đã ký/attest), `README.txt`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, `SHA256SUMS.txt`, `windows-sig.txt`, và `./data/` (`config.toml` mặc định + `certs/`, `backups/`, `cache/art/`, `drivers/`, `logs/`). Giải nén ở bất kỳ đâu là chạy portable 100% standalone.

### 9.7. Self-Update từ Git/GitHub Releases (PC & Mobile) + Điều khiển Update PC từ Mobile
- **Nguồn phát hành thống nhất:** Kiểm tra `GET https://api.github.com/repos/Tiendat99/WarpStation/releases/latest` (hoặc cấu hình repo/channel trong `config.toml`), so sánh semver (`tag_name` vs `CARGO_PKG_VERSION` / `versionName`), và luôn đối chiếu **SHA-256** với `SHA256SUMS.txt` kèm bản release trước khi cài.
- **1. Windows Host Self-Update (An toàn Portable, Zero-Terminal):**
  - Tải `SHA256SUMS.txt` + `warp-station-windows-x64.zip` vào `./data/updates/staging/<version>/`, kiểm tra SHA-256 khớp 100%, giải nén bằng thư viện `zip` thuần Rust (không gọi `powershell.exe` / không cửa sổ đen).
  - **Bảo toàn dữ liệu người dùng:** Không ghi đè `./data/config.toml`, `state.json`, `paired_clients.json`, `certs/`, `backups/`, `cache/`.
  - **Self-Swap không khóa file:** Bản `.exe` mới trong `staging` được gọi chạy ẩn với cờ `--apply-update --target-dir <exe_dir> --parent-pid <pid>` (`CREATE_NO_WINDOW`) -> bản cũ thoát -> bản mới đợi handle tiến trình cũ đóng bằng `WaitForSingleObject`, đổi tên `.exe` cũ thành `.exe.old`, chép đè `warp-station.exe` + file `README/LICENSE/SHA256SUMS` mới, khởi động lại app (giữ `--minimized` nếu đang chạy ngầm), và dọn `.exe.old` / `staging/`.
- **2. Android Client Self-Update (`REQUEST_INSTALL_PACKAGES` + `FileProvider`):**
  - Android tự kiểm tra `releases/latest` -> hiển thị badge thông báo phiên bản mới & changelog trong màn hình **System / Updates** -> tải `WarpStation-android.apk` + `SHA256SUMS.txt` vào `cacheDir/updates/`.
  - Kiểm tra SHA-256 của `.apk` + đối chiếu chữ ký APK khớp chứng chỉ đang cài (yêu cầu CI thiết lập `ANDROID_KEYSTORE_BASE64` cố định để nâng cấp đè không phải gỡ app) -> mở bộ cài đặt hệ thống qua `FileProvider` (`ACTION_INSTALL_PACKAGE`).
- **3. Mobile Trigger Update cho PC từ xa (qua TLS 1.3 Control Channel):**
  - Mở rộng `ControlMessage` trong `warp-proto` & `core-proto`:
    - `CheckHostUpdate` -> `HostUpdateStatus { current_version, latest_version, update_available, state, progress_pct, changelog, error }` (cùng `host_version` trong `HelloAck`).
    - `TriggerHostUpdate { target_version }` -> Chỉ cho phép từ client **đã pair TLS 1.3** và **không có phiên stream đang chạy** (tránh ngắt game giữa chừng).
  - PC nhận lệnh `TriggerHostUpdate`, tải & verify `SHA256SUMS.txt` + `.zip`, đẩy tiến trình `HostUpdateStatus` live lên màn hình Android (`Downloading -> Verifying -> Restarting Host`), sau đó tự swap & khởi động lại ở chế độ `--minimized`; Android hiển thị trạng thái chờ ngắn và tự động kết nối lại ngay khi PC online phiên bản mới.

---

## 10. Bảng Rà soát Toàn bộ PLAN (Trạng thái Thực tế Codebase Hiện tại)

> **Quy ước đánh dấu:** `[x]` Đã triển khai & có trong mã nguồn • `[~]` Đã làm một phần / khung nền / còn thiếu luồng nối • `[ ]` Chưa làm (cần triển khai)

### A. Giao thức & Bảo mật (`warp-proto`, `core-proto`)
- `[x]` Khung giao thức 2 kênh (`TCP TLS 1.3` + `UDP ChaCha20-Poly1305 AEAD` + `Reed-Solomon FEC` GF(2⁸)) & vector test chéo Rust ↔ Kotlin (`shared/test-vectors/`).
- `[x]` `ClientDisplayProfile`, `FocusModeConfig`, `AudioRedundancyEncoder/Receiver` (Opus 10ms In-Band FEC + `N-1`), `AdaptivePacer` (UDP micro-pacing), `qWave` QoS (`attach_qwave_flow`).
- `[x]` Ghép nối bằng mã PIN 6 số HMAC-SHA256 (`pairing.rs`, `HostTlsClient.kt`).
- `[x]` **Ghép nối tức thì bằng QR Code (`warpstation://pair/v1`)** & token pairing 128-bit + quét đa IP LAN/VPN song song (`QrPairingPayload`, `HostTlsClient.performQrTokenPairing`, `server/mod.rs` roundtrip test & `PairingProtocolTest`).
- `[x]` **Giao thức Remote Update PC (`CheckHostUpdate`, `TriggerHostUpdate`, `HostUpdateStatus`)** trong `warp-proto` & `core-proto`.

### B. Windows Host — Steam, Quét Game & Artwork (`warp-steam`, `warp-win`)
- `[x]` Quét thư mục game thông minh, lọc `.exe` phụ trợ, `DirectoryWatcher` (`notify`), đọc PE/IAT phân loại 3 lớp tương thích (`Zero-Driver XInput Ready`, `KB+M / DirectInput`, `Anti-Cheat / UWP`).
- `[x]` Đọc `loginusers.vdf` / Registry Steam, parser/writer `shortcuts.vdf` & `localconfig.vdf` (`UseSteamControllerConfig = 0`), atomic write + round-trip check + 20 bản backup SHA-256 + Dry-Run Diff Preview + `steam.exe -shutdown` / `-silent`.
- `[x]` Trích icon PE (`pelite` + `ico`) & bộ sinh ảnh procedural 5 file (`600×900`, `920×430`, `1920×620`, `_logo`, `_icon`).
- `[x]` **Tự động lên SteamGridDB (`steamgriddb.rs`) tìm & tải ảnh game** + chọn ảnh trong Inspector (`SgdbPickerState`) + fallback **Steam Store Search** không cần key (`ensure_game_artwork_with_options`, `apply_artwork_bytes_for_slot`).
- `[x]` **Server handler `ControlMessage::GetArtwork`** trong `warp-app/src/server/mod.rs`, `art_sha256` thật trong `GameEntry`, và sửa launch `steam://rungameid/` tra đúng `long_app_id` / `exe_path`.

### C. Windows Host — Streaming, FOCUS Mode, Audio & Controller (`warp-stream`, `warp-xinput-shim`)
- `[x]` Capture `IDXGIOutput5::DuplicateOutput1` + fallback `WGC` + `SetGPUThreadPriority(7)` + `D3D11VideoConverter` (`NV12`/`P010` + HDR→SDR) + `MF HW MFT` (`H.264`/`HEVC`/`AV1` enum, `AVLowLatencyMode`, `AimdAbrController`).
- `[x]` `WASAPI` 3-tier Audio Isolation (`Steam Streaming Speakers` / Process Loopback) + static `libopus` (`10ms` + `N-1`).
- `[x]` `warp-xinput-shim` (`x64` & `x86` DLL nhúng, ẩn ordinal `100..103`, Shared Memory + Rumble) + `SendInput` KB/M + `OsPerfTunerGuard` (`EXECUTION_SPEED` + `IGNORE_TIMER_RESOLUTION`, MMCSS, High-Res Timer) + `--guardian` Watchdog + Panic Hotkey `Ctrl+Alt+Shift+R` + `InstantResumeState` (15s).
- `[~]` **FOCUS Mode Virtual Display (`display/mod.rs`, `display/vdd.rs`):** Đã có `DisplayNegotiator`, `FocusDisplaySession` (`SetDisplayConfig` không `SDC_SAVE_TO_DATABASE`), nhận diện driver `MttVDD`/`SudoVDA`/`ParsecVDD`, xuất `vdd_settings.xml`, và cài gói `.inf`/`.zip` cục bộ. **Chưa làm:** tải online 1-Click `Virtual-Display-Driver` có verify SHA-256, và điều khiển IOCTL/Named Pipe nóng riêng cho `SudoVDA` / `MTTVirtualDisplayPipe` / `ParsecVdd`.
- `[~]` **Hardware Cursor tách rời & `OptionalViGemAdapter`:** `dxgi.rs` đã đọc `GetFramePointerShape`, `vigem_optional.rs` đã dò `ViGEmClient.dll`, nhưng **chưa** truyền gói `PointerShape` qua UDP sang Android, `OptionalViGemAdapter::set_state` mới là stub, và `SendInputKbMouse` trong `session.rs` chưa gắn bộ dịch gamepad → KB/M riêng.
- `[~]` **Kiểm chứng thực địa phần cứng (Phase 3–6):** Đã có unit test mô phỏng/compile; **chưa** đo benchmark/E2E thực tế trên máy thật Windows + Android (latency glass-to-glass, kill `--guardian` trong FOCUS Mode thật, game XInput thật).

### D. Windows Host — UX/UI, Icon, Chạy Ngầm & Đóng Gói (`warp-app`, `scripts`, `.github`)
- `[x]` Khung `eframe`/`egui` GPU + `tray-icon` + đóng băng render khi thu gọn xuống Tray.
- `[x]` **Bộ Icon hoàn chỉnh** (`assets/icons/warpstation.ico` nhúng qua `winresource`, `app_icon_256.png`, Tray `64×64`, 10 sprite UI PNG nhúng trong `IconAtlas`).
- `[x]` **Thiết kế lại UX/UI phong cách WARP-BOY // ORBITAL CONSOLE** (Left Orbital Nav Rail, Station Home, Poster Vault sạch, Slide-over Game Inspector Drawer + SteamGridDB Picker, Link QR Terminal, đã kiểm chứng qua `real_user_windows`).
- `[x]` **Loại bỏ hoàn toàn cửa sổ terminal** (`windows_subsystem = "windows"`, `PE_SUBSYSTEM = 2`, `AttachConsole` cho `doctor`, `command_no_window` với `CREATE_NO_WINDOW` cho mọi child process + `zip` crate giải nén VDD, single-instance mutex).
- `[x]` **Đóng gói `.zip` Portable Standalone** (`warp-station-windows-x64.zip` trong `scripts/package-release.ps1` & `.github/workflows/release.yml`, kèm `README.txt`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, `windows-sig.txt`, `SHA256SUMS.txt`, `./data/config.toml`).
- `[x]` **PC Self-Update từ GitHub Releases (`updater.rs`, `--apply-update`) & Remote Update Handler:** Tải `.zip` + kiểm tra `SHA256SUMS.txt`, giải nén bỏ qua `data/*`, tự swap `.exe` khi chạy ngầm không mở terminal (`CREATE_NO_WINDOW`), và nhận lệnh `CheckHostUpdate` / `TriggerHostUpdate` từ Android.

### E. Android Client (`client-android`)
- `[x]` `DisplayProfileProbe` (`Display.Mode`, `preferredDisplayModeId`, `Surface.setFrameRate`, `HdrCapabilities`, `SafeInsets`) + `StreamPowerAndWifiGuard` (`WAKE_LOCK`, `WIFI_MODE_FULL_LOW_LATENCY`, `GameManager.setGameState`).
- `[x]` `MediaStreamClient` + `LowLatencyVideoDecoder` (`MediaCodec` async, `Immediate`/`Balanced` Choreographer VSYNC, 500ms stall fallback ladder) + `LowLatencyAudioPlayer` (`AudioTrack` low-latency + Opus).
- `[x]` `GamepadInputMapper` (unbuffered, không poll pin, ABXY/BAYX) + `HapticsController` + `GyroAimController` + `TouchTrackpadHandler` + `VirtualGamepadOverlay` + `InStreamQuickMenuOverlay` + `ClipboardSync` + `WakeOnLan`.
- `[x]` **Bộ Icon Android hoàn chỉnh:** Adaptive Icon (`mipmap-anydpi-v26/ic_launcher*.xml`), launcher mipmaps (`mdpi`–`xxxhdpi`), `@mipmap/ic_launcher` trong `AndroidManifest.xml`, vector icon Orbital trong `WarpIcons.kt`.
- `[x]` **Quét QR Code ghép nối nhanh:** CameraX + ZXing (`QrScannerSheet.kt`), TLS 1.3 Pinning token proof, kết nối song song đa IP LAN/VPN (`WarpClientController.kt`).
- `[x]` **Giao diện Steam Console / WARP-BOY ORBITAL:** Adaptive `ConsoleShell` (Landscape Orbital Rail + Portrait Bottom Pill Bar, controller `L1`/`R1`/`Y`), `ConsoleHomeScreen` (Hero + Logo + Carousel + Hint Bar), `StreamTuneSheet`, `GameDetailSheet`, Auto-Connect PC gần nhất, Disk Cache ảnh (`Poster`/`Grid`/`Hero`/`Logo`), đã kiểm chứng trên `Pixel_RealUser_API35` cả Portrait & Landscape với 0 crash logcat.
- `[~]` **Instant Resume UX:** `WarpClientController` đã gọi `sessionResumeCheck`, nhưng `StreamActivity` chưa tự nối lại phiên stream liền mạch khi Wi-Fi rớt `< 15s`.
- `[x]` **Android Self-Update & Nút Update PC từ xa:** `GitHubReleaseUpdater.kt` kiểm tra GitHub Releases (`SHA256SUMS.txt` + `REQUEST_INSTALL_PACKAGES` + `FileProvider`), UI kiểm tra cập nhật & bấm **Update PC** trong `SettingsScreen.kt` + unit test `GitHubReleaseUpdaterTest.kt`.
