# PLAN.md — WarpStation Final Version (`v1.0.0`) Master Plan

> **Trạng thái:** Đã phát hành **Final Version (`v1.0.0`)** dựa trên kết quả **audit từng dòng 100% mã nguồn & cấu trúc repo** (từ commit `079142e`, `v0.4.0`). Đã chốt 2 quyết định: **(1) Ngôn ngữ mặc định tự động theo ngôn ngữ hệ điều hành** (`VI` nếu hệ thống tiếng Việt, ngược lại `EN`), và **(2) Dời `PLAN.md` vào `docs/PLAN.md`** cho thư mục gốc gọn nhất.

---

## 1. Tầm nhìn Bản Cuối (`v1.0.0`) & Phạm vi Đã Audit

### 1.1. Tôn chỉ sản phẩm (Zero Friction • Zero Jargon • Zero Bloat)
- **Độc lập & sạch sẽ:** Ứng dụng ngoài duy nhất cần cài trên Windows là **Steam** — không Sunshine/Apollo, không SGDBoop/BoilR, mặc định **0 driver ngoài** (chế độ `Standard`); `FOCUS Mode` (`IddCx` Virtual Display Driver) chỉ là tùy chọn bật 1 chạm có kiểm tra SHA-256.
- **Mở là chơi (100% QR-Only):** Không ô nhập IP/Port, không mã PIN 6 số, không màn hình cấu hình phức tạp ở luồng chính. Quét QR 1 lần -> tự cập nhật IP ngầm qua mDNS -> lần sau mở app tự nối PC và sẵn sàng bấm `Chơi ngay`.
- **Tối giản thân thiện tuyệt đối:** Mỗi màn hình chỉ có **1 hành động chính**, không lặp CTA, không thuật ngữ kỹ thuật lộ ra UI gamer, đồng bộ ngôn ngữ hình ảnh giữa Windows GPUI và Android Jetpack Compose.
- **Repo chuẩn production:** Không file rác, không ảnh/icon/code mồ côi, tài liệu & bản quyền chính xác 100%, build artifact nằm gọn ngoài repo (`CARGO_TARGET_DIR=E:\Caches\cargo-target`).

### 1.2. Phạm vi audit từng dòng đã hoàn tất (100% file trong repo)
| Phân khu | Số file đã đọc hết từng dòng | Trọng tâm kiểm tra |
| :--- | :---: | :--- |
| `host-rust/crates/warp-app/src/gui/` | **10 / 10** (`mod.rs` 2416L, `library_view.rs`, `components.rs`, `station_view.rs`, `settings_view.rs`, `theme.rs`, `qr_view.rs`, `sync_view.rs`, `tray.rs`, `gamepad_nav.rs`) | Crash/freeze/lifecycle, GPUI ergonomics, UX tối giản, Vi/En copy, code trùng |
| `host-rust/crates/warp-app/` (non-GUI), `warp-proto/`, `warp-xinput-shim/`, `host-rust/Cargo.toml` | **28 / 28** | Bảo mật TLS/auth, UDP/AEAD/FEC, updater, logger, clipboard, shared memory, legacy PIN |
| `host-rust/crates/warp-steam/`, `warp-win/`, `warp-stream/` | **40 / 40** (`9` + `10` + `21`) | COM/Win32 leaks, Drop order, VDF safety, storefronts, DXGI/WGC/MF/WASAPI/VDD |
| `client-android/app/` | **30 / 30** text files + kiểm tra 10 mipmap PNG | Races, lifecycle, leaks, R8, responsive `360dp`/landscape, a11y, UX/UI minimalism |
| `client-android/{core-proto,core-media,core-input,gradle}`, `scripts/`, `.github/`, `docs/`, `assets/`, `shared/`, root docs | **100%** | Hiệu năng/FEC/MediaCodec/input, CI/CD, scripts, license, orphan assets, docs drift |

*(Ghi chú tích cực: Toàn bộ production Rust không có bare `.unwrap()`/`.expect()` nguy hiểm trừ 1 chỗ dễ bỏ ở `shim_backend.rs:140` và `build.rs`.)*

---

## 2. Kiến trúc Cuối cùng & Giao thức Tối giản

```mermaid
flowchart LR
    subgraph Android["Android Client (Kotlin + Compose)"]
        QR["QR Scan (warpstation://pair/v1)"] --> CTRL["TLS 1.3 mTLS Control + Pinning"]
        DISC["Silent mDNS IP Refresh + WoL"] -.-> CTRL
        CTRL --> DEC["MediaCodec HW + AudioTrack + Cursor"]
        INP["Gamepad / Gyro / Touch / Haptics"] --> UDP["UDP ChaCha20-Poly1305 + RS FEC"]
        UDP --> DEC
    end

    subgraph Windows["Windows Host (warp-station.exe — Rust + GPUI)"]
        SV["TLS 1.3 Server (Authenticated Gate)"] <--> CTRL
        SV --> LIB["Storefronts + Steam VDF + SGDB Art"]
        SV --> FOCUS["FOCUS Engine (Verified VDD + Guardian)"]
        TX["Single Prioritized UDP TX Thread"] <--> UDP
        CAP["DXGI/WGC -> D3D11 -> MF HW MFT"] --> TX
        AUD["WASAPI (Process/Default) -> Opus 10ms FEC"] --> TX
        GUI["Compact GPUI Console + Working Tray"] --> SV
        XIN["Zero-Driver XInput Shim + SendInput"] --> GAME["Game / Steam Big Picture / Desktop"]
    end
```

### Nguyên tắc kiến trúc chốt cho `v1.0.0`
1. **Bảo mật kênh Control thực sự (`mTLS` / `authenticated` gate):** Không chấp nhận bất kỳ lệnh post-pairing hay push telemetry nào khi chưa xác thực danh tính thiết bị đã ghép nối; chỉ owner của session mới được trigger `pause_for_grace()`.
2. **Hợp nhất luồng gửi UDP (Single Prioritized TX Thread):** Đưa Video, Audio, Pointer qua 1 thread gửi duy nhất sử dụng `PrioritizedMediaQueue` + `AdaptivePacer::compute_offsets` + tái sử dụng 1 instance `ChaCha20Poly1305` (xóa race replay window 64-packet, xóa `thread::sleep(<1ms)` giật 15.6ms/shard, xóa chi phí tạo lại key schedule mỗi gói).
3. **An toàn tài nguyên & vòng đời GPU/COM:** Khắc phục triệt để leak COM `ID3D11VideoProcessorInputView`, drop order `MFShutdown`, use-after-close `WASAPI` async event, wrong-monitor blanking ở `FOCUS Mode`, và `VirtualGamepadOverlay`/camera cleanup trên Android.
4. **Hợp nhất nguồn sự thật (Single Source of Truth):**
   - `strings.xml` + `values-vi/strings.xml` trên Android; `UiStrings` tập trung ở `theme.rs` trên PC (mặc định theo locale OS, fallback `EN` cho người dùng quốc tế).
   - 1 script đóng gói duy nhất dùng chung giữa local và `.github/workflows/release.yml`, tôn trọng `$env:CARGO_TARGET_DIR`.

---

## 3. Chuẩn UX/UI Tối giản & Thân thiện Tối đa (`PC GPUI ↔ Android Compose`)

### 3.1. Quy tắc thiết kế bắt buộc
| Nguyên tắc | Yêu cầu cụ thể |
| :--- | :--- |
| **1 màn hình = 1 CTA chính** | Xóa tình trạng lặp 4 nút "Liên kết điện thoại" ở Home khi chưa pair; gom về 1 hero CTA rõ ràng, gọn mắt. |
| **0 thuật ngữ kỹ thuật (Zero Jargon)** | Loại bỏ hoàn toàn chữ còn sót: `URI`, `FOCUS Mode`, `virtual display`, `HEVC`/`AV1` trần không giải thích, `Standard mode`, `"Local/Orbital"`, `"invalid PIN proof"`, raw error `{e}`/`err.message`, badge `"Notice"`/`"QR READY"` mơ hồ. |
| **Đồng nhất tên gọi & hành vi** | Không dùng cùng nhãn `"Quét lại"` cho 2 hành động khác nhau (Library = quét read-only, Steam = `"Đồng bộ Steam"`). Không dùng cùng nhãn `"Tắt màn hình PC khi chơi"` cho 2 setting khác nhau. |
| **Ô nhập liệu thật sự thân thiện** | PC `orbital_text_input` có caret `|` khi focus rỗng, dán `Ctrl+V`, `Ctrl+A`, `Ctrl+Backspace`, nút xóa `✕`, nhãn cố định phía trên (không biến mất khi gõ). |
| **Trạng thái đầy đủ (Empty / Loading / Error)** | Luôn có trạng thái rỗng cho *search không khớp* (kèm nút "Xóa lọc"), spinner/progress % khi tải update/tìm ảnh/kết nối, thông báo lỗi ngắn gọn kèm cách xử lý khi QR rỗng/camera bị từ chối vĩnh viễn/SGDB lỗi key/stream thất bại. |
| **An toàn cho hành động nhạy cảm** | Xác nhận trước khi: **Hủy ghép nối PC**, **Khôi phục Backup Steam**, **Thoát game đang stream**. |
| **Responsive & Accessibility chuẩn** | Android: touch target `>= 48dp`, `displayCutoutPadding()` / `safeDrawingPadding()`, `verticalScroll` cho sheet ở landscape thấp, độ tương phản WCAG AA (`>= 4.5:1` — nâng sáng `TextMuted`), focus ring D-pad rõ ràng, TalkBack không đọc lặp `contentDescription`, tắt/giảm animation nền vô hạn để tiết kiệm pin. |
| **Màu sắc thống nhất (`WarpOrbitalTokens`)** | Giữ bảng màu sạch đã định hình (`#07090F` nền sâu, `#0F1420` rail/header, `#171F30` card, `#1E2940` hover, `#23304A` viền mảnh, `#34D399` xanh mint hành động chính, `#38BDF8` xanh cyan điểm nhấn, `#FBBF24` cảnh báo, `#FB7185` nguy hiểm, `#F3F6FA` chữ chính, nâng `TextMuted` đạt WCAG AA). |

### 3.2. Thiết kế tối giản từng màn hình (Parity 1:1)
| Màn hình | Windows PC (`GPUI 0.3.0`) | Android (`Jetpack Compose`) |
| :--- | :--- | :--- |
| **Shell & Điều hướng** | Header tối giản + Left Rail 5 tab gọn (bỏ badge `0` và dòng tagline thừa) + Hint Bar chỉ hiện phím thực sự dùng khi có tay cầm/đúng ngữ cảnh + ellipsis cho `status_banner`. | Landscape Rail / Portrait Bottom Pill `>= 48dp` + cutout padding + giữ nguyên scroll/filter/search khi đổi tab; `KeyLegend` chỉ hiện khi có tay cầm kết nối; bỏ card footer tĩnh trông như nút bấm. |
| **1. Trang chủ (`Home`)** | 1 Hero nổi bật (tên có ellipsis, logo giữ tỉ lệ, badge tương thích) + 1 nút chính + Carousel đồng bộ max card/auto-scroll. Chưa ghép máy -> đúng 1 banner/CTA gọn. | Khi chưa ghép máy -> hiện `EmptyStationPrompt` thanh lịch với 1 nút **"Quét mã QR"** (không nhảy thẳng popup xin quyền camera gây sốc lúc mới mở app). Thống nhất 1 chạm mở game giữa Home & Library. |
| **2. Thư viện (`Library`)** | Toolbar wrap mượt ở `900px` + nút xóa `✕` + empty-search state + đếm kết quả. Drawer **Thêm game** có label, cuộn dọc, báo lỗi ngay, có công tắc **Đồng bộ Steam**. **Inspector** ẩn mục không áp dụng (Launch Options cho Steam/URI) và hiện chip chọn **matches[0..5]** của SteamGridDB. | Hero tự co giãn trên landscape thấp (`<= 360dp`), thêm long-press/nút `i` để mở **GameDetailSheet** bằng cảm ứng, empty-search state + "Xóa bộ lọc", `GameDetailSheet` cuộn được, không lặp tên game, giải thích rõ badge lưu ý chống gian lận. |
| **3. Kết nối (`Connect / QR`)** | Không làm mới QR token đang quét khi click tab; hiện lỗi/nút thử lại nếu QR không render được; báo rõ nếu thu hồi thiết bị thất bại. | **QrScannerSheet**: nền tối ngoài khung quét, nút bật **Đèn pin**, xử lý từ chối quyền vĩnh viễn (mở Cài đặt ứng dụng), tự ẩn lỗi quét QR lạ sau `2.5s`, bỏ chữ nhắc trùng. **HostsScreen**: xếp dọc khi hẹp, confirm trước khi Hủy ghép, ẩn nút Bật PC khi đang Online, spinner từng thẻ. |
| **4. Steam Sync / Quick Tune** | Đổi nhãn nút thành **"Đồng bộ Steam"** (tách rõ khỏi **"Quét lại"**), bỏ cạnh tranh 2 nút primary, đường dẫn dài cắt ellipsis để giữ nút `✕`, hiện `"+N mục nữa"` thay vì cắt im lặng, confirm khi Restore backup. | **StreamTuneSheet**: đặt tiêu đề rõ từng nhóm (`Tốc độ hình ảnh`, `Cách hiển thị`, `Độ mượt`), giải thích chế độ màn hình bằng ngôn ngữ đời thường, disable/chú thích codec không hỗ trợ (VD: `AV1`), tách `FramePacing` rõ ràng. |
| **5. Cài đặt (`Settings`)** | Bố cục **Label trái / Switch phải** thay vì pill wrap rối; gom đúng nhóm (Chung / Màn hình chơi game / Kết nối & Cập nhật / Nâng cao: SGDB + Tài khoản Steam + nút hướng dẫn lấy key miễn phí); VDD hiển thị `"Sẵn sàng"` / `"Chưa cài"` kèm trạng thái rõ ràng; progress % khi tải bản cập nhật. | Nhãn ngắn gọn không lặp với Quick Tune, dùng 2 cột `Row(weight(1f))` chuẩn thay `0.47f`, disable nút trong lúc check/download, báo màu đỏ khi lỗi update, accordion Nâng cao `>= 48dp` kèm chevron, slider lưu khi thả tay (`onValueChangeFinished`), tách rõ nhóm Điều khiển vs Video, thêm slider `Độ nhạy Gyro`. |
| **6. In-Stream Quick Menu (Android)** | — | Scrim chặn chạm xuyên và bấm ngoài để đóng; **confirm trước khi Thoát game**; đổi nhãn `"Dán"` -> `"Gửi bộ nhớ tạm"` (chính xác hành vi); đổi `"Hiện FPS"` -> `"Hiện thanh thông số"`; thêm label cho slider **Cỡ nút ảo**; giữ `BACK`/`START` `>= 48dp`; sửa `VirtualGamepad` tràn landscape & thêm reset neutral khi đóng. |

---

## 4. Tổng hợp Toàn bộ Phát hiện Audit Từng Dòng (`v1.0.0` Fix Backlog)

### 4.1. Mức `P0` — Bảo mật, Crash, Leak, Hỏng dữ liệu (Bắt buộc vá 100% trước khi phát hành)
| # | Vị trí (`path:line`) | Lỗi gốc | Giải pháp |
| :-: | :--- | :--- | :--- |
| 1 | `warp-app/src/server/mod.rs:562-878`, `tls.rs:75-77` | **Auth bypass toàn bộ control server**: `with_no_client_auth()` và thiếu cờ `authenticated`; máy lạ cùng LAN có thể gọi `StartSession`, `StopSession`, `ListGames`, `ClipboardSync`, `TriggerHostUpdate` và nhận push telemetry/rumble. | Bật mTLS / xác thực fingerprint chứng chỉ đã ghép nối; gate 100% lệnh & push sau pairing bằng `authenticated: bool`; đóng socket nếu unauthorized. |
| 2 | `warp-app/src/server/mod.rs:881-885` | Bất kỳ TCP socket nào ngắt kết nối (kể cả máy lạ/scan) đều gọi `pause_for_grace()` làm tạm dừng/ngắt phiên game đang chạy. | Lưu `owns_session_id` theo từng kết nối; chỉ pause khi đúng chủ phiên ngắt. |
| 3 | `warp-app/src/gui/tray.rs:106-115,175-198` | **System Tray chết hoàn toàn**: đăng ký `set_event_handler` làm `tray-icon`/`muda` ngừng đẩy event vào `receiver()`, click Tray/menu không phản hồi -> đóng cửa sổ bị kẹt process nền. | Forward `TrayIconEvent`/`MenuEvent` qua `mpsc::channel` trong handler (hoặc bỏ `set_event_handler` và poll sạch). |
| 4 | `warp-app/src/gui/mod.rs:2361,2379-2384`, `gamepad_nav.rs:43,71` | Tay cầm bị poll toàn cục kể cả khi cửa sổ không focus -> bấm `A` trong app khác/Steam lại điều khiển/launch game trong WarpStation. | Kiểm tra `window.is_window_active()`; reset `prev_buttons`/`prev_stick_dir` khi mất focus. |
| 5 | `warp-stream/src/encode/d3d11_proc.rs:213,229` | **Leak COM mỗi frame** (`ManuallyDrop::new(Some(input_view.clone()))` không bao giờ drop -> 60–120 input view/s tràn VRAM). | `ManuallyDrop::drop(&mut stream.pInputSurface)` sau `VideoProcessorBlt`. |
| 6 | `warp-stream/src/encode/mf_mft.rs:201-213` | **Drop order UAF**: `_mf: MfSessionGuard` đặt đầu struct -> gọi `MFShutdown()` trước khi release các COM interface MF. | Chuyển `_mf` xuống field **cuối cùng** của `MfHwEncoder`. |
| 7 | `warp-stream/src/display/mod.rs:386,563` | **Tắt nhầm màn hình chính**: bỏ qua lỗi attach VDD và giả định phần tử cuối `QDC_ONLY_ACTIVE_PATHS` là màn ảo. | Hủy isolation nếu attach lỗi; khớp đúng đường hiển thị ảo theo GDI/adapter name từ `DisplayConfigGetDeviceInfo`. |
| 8 | `warp-steam/src/sync.rs:227-234,394-396,432-447` | **Vòng lặp tắt/mở Steam vô hạn** khi thiếu `localconfig.vdf` (`None != Some("0")` luôn đánh dấu dirty). | Chỉ set `localconfig_changed = true` khi `localconfig_text.is_some()`. |
| 9 | `warp-steam/src/sync.rs:138-154,182-191,269` | Trùng entry trong `shortcuts.vdf` & chiếm quyền sở hữu khi user đã có shortcut trùng `quoted_exe`. | Bảo toàn shortcut của user không append bản trùng, hoặc skip rõ ràng. |
| 10 | `warp-stream/src/audio/wasapi.rs:306-346` | Async `ActivateAudioInterfaceAsync` timeout đóng `event` + giải phóng stack `params` trong khi callback COM vẫn có thể gọi `SetEvent`. | Bọc `event` (cờ hủy) & `params` trong `Arc`/heap-pin dùng chung với `ActivationCompletion`. |
| 11 | `warp-stream/src/input/shim_backend.rs:91-102,112` | Ghi đè `original_sha256` sai khi đã có `.warp.bak` cũ; ghi `game_pid = host_pid` nên không tự dọn orphan shim khi host còn chạy. | Lưu đúng game PID; bảo toàn SHA-256 của `.bak` gốc khi đã tồn tại. |
| 12 | `client-android/app/.../WarpClientController.kt:118-558` | Lost-update race trên `StateFlow` (`_state.value.copy(...)` từ nhiều IO coroutine + main thread). | Đổi toàn bộ mutation sang `_state.update { ... }`. |
| 13 | `client-android/app/.../stream/StreamActivity.kt:427-503,697-718` | (a) `onDestroy()` gọi `scope.cancel()` ngay sau `scope.launch { stopSession }` -> rơi lệnh dừng & leak TLS; (b) không check `shuttingDown` sau `connect`/`startSession` -> crash trên surface đã hủy. | Dùng cleanup scope / `NonCancellable` có timeout; check `shuttingDown.get() && holder.surface.isValid` trước khi khởi tạo decoder/audio/media. |
| 14 | `client-android/app/.../update/GitHubReleaseUpdater.kt:168-170,186-198`, `WarpClientController.kt:417-423` | **Kiểm tra chữ ký APK fail-open & bị bỏ qua** (`.getOrDefault(true)` và vẫn launch installer dù `!signingCertMatches`). | Đổi `.getOrDefault(false)`, xóa `apkFile` và từ chối cài nếu không khớp cert. |
| 15 | `client-android/core-media/.../video/LowLatencyVideoDecoder.kt:82-84,172-175` | (a) `getInputBuffer == null` làm mất vĩnh viễn input buffer index & cắt cụt frame lớn; (b) drop frame ở `>= 8` không đợi IDR tiếp theo -> vỡ chuỗi P-frame. | Chỉ poll frame khi lấy được buffer; frame quá dung lượng -> drop + `onRequestIdr()`; khi tràn queue phải đợi keyframe + xin IDR. |

### 4.2. Mức `P1` — Lỗi chức năng, hiệu năng, treo/crash, rò rỉ tài nguyên
- **`warp-app/src/gui/`:**
  - `spawn_worker` an toàn: chỉ tăng `active_workers`/`doctor_checking`/`scan_in_flight` khi `spawn()` thành công (`mod.rs:300-350,422-484,1017-1169`).
  - Tránh app zombie khi `HostTray::new()` lỗi & đồng nhất logic `allow_exit` ở nút close titlebar (`mod.rs:204-210,1483-1495,2002-2014`).
  - Sửa `Escape` trong ô tìm SGDB đang bắn request mạng (`mod.rs:1344-1352`).
  - Debounce `save_config()` 400ms thay vì ghi disk mỗi lần gõ phím (`mod.rs:1357-1412`).
  - Hỗ trợ `Ctrl+V` / `Ctrl+A` / `Ctrl+Backspace` + caret `|` cho `orbital_text_input` (`mod.rs:1342-1429`).
  - Bỏ kênh `fw_rx` race, đưa vào `worker_tx` + khóa `firewall_checking` (`mod.rs:363-395,2113-2123,2227`).
  - Dùng chung `filtered_library_games()` giữa render và keyboard/gamepad nav (`mod.rs:1230-1289`).
  - `InspectGame` đóng `manual_form` & reset `sgdb_picker` (`mod.rs:1552-1555`); chỉ tắt `sgdb_picker.is_loading` khi khớp `game_id`/request ID (`mod.rs:2128-2135,2228-2269`); khởi tạo `SgdbQuery` từ `effective_game_name` (`mod.rs:1592-1605`); render chip chọn `sgdb_picker.matches` (`library_view.rs:835-1015`).
  - Báo lỗi & log rõ khi `execute_staged_update_and_exit` thất bại (`mod.rs:1188-1197,2073-2081`).
  - `apply_hwnd_app_icon`: match HWND theo `GetCurrentProcessId()` & giới hạn retry (`mod.rs:1945-1966,2051-2068`).
  - Giảm polling khi thu gọn xuống Tray (từ 75ms liên tục về 500ms–1s/async wakeup, `mod.rs:2055-2088`).
  - Đẩy `list_backups()` ra background thread (`mod.rs:201,1800-1802`).
  - Giới hạn `thumb_cache` + cache ảnh theo `(path, mtime)` + đổi key `poster_cache` sang `game_id: String` (`mod.rs:82-84,143-146,852-858,2175-2263`).
  - Đồng bộ giới hạn focus carousel Home (không để chạy quá 16 card, `mod.rs:1249-1258`, `station_view.rs:58,343,492`).
- **`warp-app/` (non-GUI), `warp-proto/`, `warp-xinput-shim/`:**
  - `server/mod.rs`: sửa `clipboard.sequence` luôn `0` (dùng `AtomicU64`); dừng session cũ/chuẩn bị port trước khi launch game mới (tránh `EADDRINUSE`); khóa nguyên tử tiêu thụ QR token 1 lần + giới hạn retry + trả error JSON; chạy HTTP check/download update trên background worker có in-flight guard; sửa TOCTOU `active_clients` bằng `fetch_update` + truyền `stop_flag` để thoát sạch; log lỗi accept/discovery loop.
  - `server/session.rs`: sửa drop I-frame lớn (`>= 255` RS shards); tạo lại `D3D11VideoConverter`/encoder khi fallback DXGI -> WGC; thêm backoff sleep 16–50ms chống busy-spin khi lỗi capture/Secure Desktop; log rõ lỗi khởi tạo audio/video/guardian/shim; thay sub-ms `thread::sleep` bằng **Single Prioritized TX Thread** + `AdaptivePacer`; set `idr_requested = true` & reattach qWave khi UDP roaming resume.
  - `server/clipboard.rs`: allocate/lock/copy *trước* `EmptyClipboard()`, `GlobalFree` khi lỗi, chỉ cập nhật `last_digest` khi `Ok(())`, không cắt đôi cặp UTF-16 surrogate.
  - `server/tls.rs`: deadline idle cho partial frame, shrink `read_buf`, kiểm tra `MAX_CONTROL_FRAME_BYTES` khi ghi, không ghi đè im lặng `paired_clients.json` hỏng.
  - `config.rs`: backup + log cảnh báo thay vì xóa trắng `config.toml` hỏng (`unwrap_or_default()`).
  - `logger.rs`: dùng `try_lock()` trong panic hook tránh self-deadlock & `Once` tránh đăng ký lặp hook.
  - `updater.rs`: giới hạn kích thước giải nén ZIP (chống ZIP bomb), verify `https://` + giới hạn dung lượng JSON/sums, dọn `staging/` khi lỗi, kiểm tra kết quả `WaitForSingleObject` / `rename` / `relaunch.spawn()`, hỗ trợ cả `/` và `\`.
  - `warp-proto/src/media.rs`: validate `total_shards <= 255`, sửa eviction khi `frame_id` wraparound `u32`, sửa `compute_parity_shards` nhất quán, tái sử dụng cipher AEAD.
  - `warp-proto/src/qos.rs`: **xóa fallback `CloseHandle` sai trên qWave handle**; không trả `Some(guard)` khi `QOSAddSocketToFlow` lỗi.
  - `warp-xinput-shim/src/{shm.rs,lib.rs}`: hiện thực seqlock thật trong `read_state()` + khởi tạo atomic (xóa torn reads & UB `write_bytes`); throttle reconnect slot 250–500ms chống syscall storm khi host chưa nối.
  - `warp-app/build.rs`: tôn trọng `$env:CARGO_TARGET_DIR`; không im lặng nhúng DLL 0-byte.
- **`warp-steam/`, `warp-win/`, `warp-stream/`:**
  - `warp-steam`: sửa `vdf.rs` chèn block 1 dòng `"apps" { }` + bảo toàn raw non-UTF8 bytes/escaped UTF-8; sửa `is_inside_steam_library` thiếu ranh giới `\`; chạy `inspect_pe_executable` cho Ubisoft/EA/Battle.net; dùng `ShellAppId` cho Xbox & lọc Riot Client dir; quét động `%PROGRAMDATA%` + mọi ổ đĩa `A-Z`; dùng chung skip-list `redist`/`easyanticheat` cho `find_best_exe_shallow`; sửa dedup collision; báo lỗi slot lạ ở `artwork.rs` & chỉ tải slot còn thiếu; rollback + bật lại Steam khi `sync.rs` lỗi; giữ metadata game ẩn khi sync; sửa `clean_game_title` cắt nhầm `"Win64 Simulator"`; sửa `scanner.rs` đệ quy toàn thư mục khi có `.exe` rời + false positive substring `setup`/`a.exe`; kiểm tra path-traversal trong `backup.rs`.
  - `warp-win`: `atomic_write_bytes` dùng temp filename duy nhất & xóa khi lỗi; `lnk.rs` expand `%ENV_VAR%`; `network.rs` chain `&&` + chờ exit code `ShellExecuteExW`; căn lề buffer `Vec<u64>` cho `IP_ADAPTER_ADDRESSES_LH`/`QUERY_SERVICE_CONFIGW`; `pe.rs` quét `delay_imports()` & sửa false-positive `api-ms-win-core-winrt-*`; `power.rs` sửa timeout `HighResTimer::sleep` (>1s), khôi phục đúng `ControlMask` khi drop `OsPerfTunerGuard`; `process.rs` `ReleaseMutex`, ranh giới `\` + đọc `libraryfolders.vdf` khi check Steam running; `watchdog.rs` giữ journal khi lỗi hash, chỉ xóa focus snapshot sau khi `SetDisplayConfig` thành công, bọc RAII `clean_event` handle.
  - `warp-stream`: `mf_mft.rs` xử lý `MEError`/`METransformDrainComplete` + timeout + không bỏ `METransformHaveOutput` + check `MF_TRANSFORM_ASYNC` + khớp adapter LUID (Optimus/hybrid); `display/mod.rs` check `!DeviceString.is_empty()`, lưu snapshot power/WLAN thật, poll sau khi attach VDD & luôn detach khi teardown; `display/vdd.rs` bắt buộc verify SHA-256 + lọc đúng asset + giới hạn unzip + clean `extract_dir` + xác minh IOCTL/path `SudoVDA`/`ParsecVda`; `capture/dxgi.rs` ring pool 2–4 texture + giữ target output + skip `CopyResource` khi `AccumulatedFrames == 0` + giới hạn `PointerShapeBufferSize`; `capture/wgc.rs` bật `SetMultithreadProtected(true)` + tái sử dụng texture + revoke token/close session; `audio/wasapi.rs` RAII event handle + đọc `WAVEFORMATEXTENSIBLE::SubFormat` (24/32-bit PCM, surround downmix, resampler có state) + restore audio endpoint khi lỗi + không bịa frame im lặng mỗi `WAIT_TIMEOUT`; `input/shim_backend.rs` cleanup đúng DLL của `self` & rollback khi deploy dở; `input/sendinput.rs` thêm `MOUSEEVENTF_VIRTUALDESK`, delta-time look & log lỗi UIPI; `input/vigem_optional.rs` `LOAD_LIBRARY_SEARCH_SYSTEM32` + state theo slot.
- **`client-android/app/`:**
  - `MainActivity.kt`: chuyển `mdns.start()/stop()` sang `onStart()/onStop()`; giữ `showTuneSheet`/`inspectedGame` qua `rememberSaveable`.
  - `MdnsDiscoveryManager.kt`: hủy/tạo lại scope khi stop, `@Volatile`/sync listener & lock, queue `resolveService` nối tiếp (hoặc API 34+ callback), expire host offline theo `lastSeenMs`.
  - `WarpClientController.kt`: cooldown chống spam reconnect 2.5s; xóa state/art khi đổi/xóa host + kiểm tra `hostUuid`; ghi art cache atomic `.tmp` + dọn file cũ; guard chống bấm đúp update; lọc `!isSoftwareOnly` trên IO thread; race `pairWithQrUri` trả kết quả đầu tiên thay vì chờ `.awaitAll()`.
  - `StreamActivity.kt`: `@Volatile` các trường dùng đa luồng; không kết thúc phiên vội khi `surfaceDestroyed` thoáng qua; tạm dừng `gyroController` ở `onPause()`; dời tạo `ImageBitmap` cursor khỏi thân composition + scale đúng hotspot; chỉ pad cutout cho surface/HUD (không chừa viền đen quanh scrim); chặn chạm xuyên qua scrim reconnect.
  - `DisplayProfileProbe.kt`: reset `setSustainedPerformanceMode(false)` ở `release()`; chọn mode theo diện tích `width * height`; guard `!isDestroyed && !isFinishing`.
  - `GitHubReleaseUpdater.kt`: check HTTP `200..299`, `disconnect()`, HTTPS allowlist + timeout + max APK size, tải `.tmp` atomic & xóa khi lỗi.
  - `QrScannerSheet.kt`: gọi `provider.unbindAll()` trong `onDispose`, tái sử dụng buffer + sửa lỗi stride dòng cuối trong `ZxingQrAnalyzer`.
  - `WarpTheme.kt`: `ArtworkBitmapCache` override `sizeOf` theo KB + `inSampleSize` (tránh ăn 0.5–1 GB RAM!); tiết giảm/bỏ animation nebula vô hạn.
  - `QuickMenuOverlay.kt`: thêm `DisposableEffect` gửi `GamepadState()` trung tính khi đóng; bọc `try { tryAwaitRelease() } finally`; đổi `stickRadiusPx` sang `dp.toPx()`.
- **`client-android/core-*` & CI/Scripts:**
  - `core-proto`: dùng JCA `ChaCha20-Poly1305` (API 28+) thay pure-Kotlin `BigInteger`; cache `ReedSolomonGf256` & bỏ qua tái tạo khi đủ data shard; validate `frameByteLen` & giữ ring `completedFrameIds`; chặn overflow `width * height * 4` cho cursor; đóng `SSLSocket` khi handshake lỗi & khóa TLS 1.3/1.2 AEAD.
  - `core-media`: guard startup codec ladder & backoff cuối ladder; chỉ bật `Choreographer` ở chế độ `BALANCED`; hỗ trợ metadata `HDR10` (`BT.2020`/`PQ`); đo `unrecoveredFrames` & RTT thật + tích lũy `_stats` đúng cửa sổ 1s; dời hole-punch ra khỏi `init`; tăng `txSeq` trong `txLock` + zero `aeadKey` khi close; guard `AudioTrack`/`opusCodec` + `CONTENT_TYPE_MUSIC` + `ArrayBlockingQueue`.
  - `core-input`: xử lý `ACTION_POINTER_UP` & `ACTION_CANCEL` ở `TouchTrackpadHandler`; `stopAll()` hủy rung cả tay cầm rời; prune tay cầm disconnect + `AtomicReferenceArray` ở `GamepadInputMapper`; lật trục `GyroAimController` khi `ROTATION_270`.
  - `.github/workflows/release.yml`: sửa fallback `WARP_VERSION_NAME` từ `'0.3.0'` -> `'1.0.0'` (đọc động từ `Cargo.toml`/tag); **cấu hình `ANDROID_KEYSTORE_*` secrets cố định** (bỏ fallback keystore tạm làm mất khả năng update APK tại chỗ).
  - `scripts/build-host.ps1` & `scripts/package-release.ps1`: tôn trọng `$env:CARGO_TARGET_DIR`.

### 4.3. Mức `P2` & `UX` — Hoàn thiện cạnh biên, R8, Test & Copy
- **Android R8 & Config:** Bổ sung keep rule cho enum trong `ClientSettings` ở `proguard-rules.pro`; bật `isShrinkResources = true`; chuyển `ui.tooling.preview` sang `debugImplementation`; fail rõ nếu thiếu signing env khi build release; mặc định ngôn ngữ theo locale máy (`VI` nếu hệ thống tiếng Việt, ngược lại `EN`); đồng bộ `fpsTier` với preset; sửa `DisplayOrientation.Portrait` trong `DisplayProfileProbe`; giữ `windowBackground="#07090F"` ở `themes.xml` chống chớp sáng lúc khởi động.
- **Locale & Copy sạch:** Chuyển toàn bộ chữ hardcode `if (isVi) ... else ...` trên Android sang `res/values/strings.xml` + `res/values-vi/strings.xml`; gom ~20 banner inline ở `gui/mod.rs` vào `theme.rs::UiStrings`; dịch toàn bộ badge nguồn (`Custom`, `Shortcut`, `PC`) sang cả Vi/En; thống nhất format số (`Locale.US` cho thông số kỹ thuật); đổi default `config.toml` sang auto-detect Windows locale (hoặc `en` cho repo quốc tế).
- **Bug nhỏ đáng vá cùng đợt:** `qr_view` BGRA dark color `#07090F`; `SelectSteamUser` rescan lại; `SaveManualGame` dùng stable ID (không dùng `crc32fast` tên+target); `QrPairingPayload` kiểm tra `startsWith("$SCHEME_PREFIX?")`, `port in 1..65535`, `ttl > 0`; `pairing.rs` check `port > 0`, `ttl > 0`; `abr.rs` reset `clean_streak` sau khi tăng; `mf_mft.rs` dùng `capture_timestamp_us` thật; `d3d11_proc.rs` phân biệt `Sdr10Bit` vs `Hdr10`; `wgc.rs` tôn trọng timeout & resize; `sendinput.rs` sửa điều kiện `clipped`; `opus.rs` lọc `NaN`/`Inf`; `steamgriddb.rs` cập nhật UA `WarpStation/1.0`, chạy HTTP song song, fallback `library_600x900.jpg`, báo lỗi nếu key không hợp lệ; `backup.rs` bỏ tạo snapshot rỗng; `inspector.rs` bound slice + sửa báo lỗi `WlanOpenHandle`; `vdd.rs` sửa thông báo lỗi `pnputil` & ghi XML sau khi download xong; `ci.yml` chạy thật `warp-station.exe doctor --json`; `release.yml` đổi `$args` -> `$stArgs`.
- **Bổ sung Test tự động:** Thêm golden vectors cho `PointerUpdate` & `QrPairingPayload` vào `shared/test-vectors/protocol_vectors.json`; thêm test unit thực sự cho `logger` rotation, `clipboard`, `WarpClientController`, `ClientPrefsStore`, `ZxingQrAnalyzer` stride, storefront parsers, `vdf` single-line block, `shim_backend` backup hash, `sync` missing `localconfig`.

### 4.4. Mức `CLEANUP` — Xóa code thừa, tối giản cấu trúc & tách file lớn
1. **Tách `host-rust/crates/warp-app/src/gui/mod.rs` (2416L -> ~400L):**
   - `gui/worker.rs` (`WorkerEvent` + `spawn_worker`)
   - `gui/catalog.rs` (scan + dedup + manual games + launch; gộp 3 đoạn lặp 40L trong `spawn_scan_and_optional_sync`)
   - `gui/input.rs` (keyboard/clipboard/gamepad nav)
   - `gui/platform_win.rs` (`apply_hwnd_app_icon`)
   - Thêm helper `orbital_text_input(...)` vào `components.rs` thay 7 đoạn copy-paste.
2. **Tách gọn các file Android quá lớn:** `StreamActivity.kt` (727L), `WarpClientController.kt` (574L), `LibraryScreen.kt` (574L), `SettingsScreen.kt` (549L), `QuickMenuOverlay.kt` (483L), `QrScannerSheet.kt` (481L); gom shared chip selectors dùng chung cho `StreamTuneSheet` / `SettingsScreen` / `QuickMenuOverlay`.
3. **Xóa toàn bộ dead code & legacy PIN leftovers:**
   - `warp-proto`: `HelloAckMeta`, `write_control_frame`, `read_control_frame`, `PIN_DIGITS`, `generate_pairing_pin`, `is_valid_pin_format`, `compute_pin_proof`, `verify_pin_proof` (đồng bộ gỡ `pin_ttl_secs` / `performPinPairing` ở `client-android/core-proto`).
   - `warp-app`: `gui/mod.rs` (`_start_minimized`, `VddXmlWritten`, `fw_rx`, slot unreachable `"grid"`/`"icons"`), `station_view.rs` (`compatibility_label`, duplicate `logo_cache.get`), `server/session.rs` (`NativeProcessTracker` struct -> free functions, `long_app_id`), `server/tls.rs` (duplicate `cert_fingerprint` field), `config.rs` (`auto_check_updates`, `_steam_path`).
   - `warp-steam/win/stream`: bỏ `let _ = std::ptr::null::<c_void>()`, `dxgi.rs::format`, `wgc.rs` dead `let _ =`, `d3d11_proc.rs` dead `let _ =`, `shim_backend.rs` `.expect(...)`, `GameLaunchSpec::ShellAppId` (dùng thật cho Xbox thay vì xóa), gom helper trùng (`from_wide_nul`, `format_guid`, `MMDeviceEnumerator`, `tokenize_text_vdf`).
   - `client-android`: xóa `WarpIcons.FocusVisor`, `MdnsDiscoveryManager.probeNow()`, `StreamActivity.hostEncodeMsState`, `DisplayFramingMode.STRETCH` (hoặc expose nếu cần), wire `negotiatedSummary` (báo lỗi thật) + `gyroSensitivity` + `changelog`, thay `Color(0xFFFB7185)` hardcode bằng `WarpColors.Error`.
4. **Gỡ dependency / feature thừa:**
   - `warp-steam/Cargo.toml`: gỡ `sha2`
   - `warp-stream/Cargo.toml`: gỡ `windows-core`
   - `warp-win/Cargo.toml`: gỡ `Win32_System_Memory`
   - `warp-xinput-shim/Cargo.toml`: gỡ `Win32_Security`
   - `client-android/app/build.gradle.kts`: chuyển `ui.tooling.preview` -> `debugImplementation`
5. **Dọn comment cũ** nhắc `egui`, `Phase 0/1/3/4`, `v0.1`/`v0.2.1`, `PLAN.md §...` lỗi thời.

---

## 5. Kế hoạch Dọn dẹp Toàn bộ Thư mục Repo (Gọn Gàng & Tối Giản)

### 5.1. Rác build cục bộ (đã kiểm chứng trên ổ đĩa — an toàn xóa sau khi cấu hình `CARGO_TARGET_DIR`)
| Đường dẫn | Trạng thái | Dung lượng | Hành động |
| :--- | :---: | ---: | :--- |
| `host-rust/target/` | Gitignored | **23.8 GB** | **XÓA** và chuyển toàn bộ artifact Rust sang `E:\Caches\cargo-target` (cập nhật `build-host.ps1`, `package-release.ps1`, `warp-app/build.rs`). |
| `dist/` | Gitignored | **18.5 MB** | **XÓA** sau khi xác nhận/đóng gói bản release mới. |
| `client-android/**/build/` | Gitignored | **195.5 MB** | Chạy `.\gradlew.bat clean` khi hoàn tất đóng gói. |
| `client-android/.gradle/` | Gitignored | 9.5 MB | Giữ lại để build nhanh (hoặc clean nếu lưu trữ lạnh). |
| `.agents/`, `GEMINI.md` | Gitignored | ~12 KB | Giữ local-only (không commit). |

### 5.2. Xử lý file được Git theo dõi
| Hành động | File | Lý do |
| :--- | :--- | :--- |
| **Xóa** | `assets/icons/ui_doctor.png` | Icon mồ côi, không được tham chiếu ở đâu trong mã nguồn. |
| **Thêm** | `assets/fonts/OFL.txt` | Giấy phép SIL OFL-1.1 bắt buộc đi kèm `BeVietnamPro-Medium.ttf` (được nhúng vào `warp-station.exe` và đóng gói vào ZIP). |
| **Thêm** | `docs/images/` | Lưu banner `1280×640` + ảnh chụp thật (PC GPUI, QR Connect, Android Home/Library, In-Stream Quick Menu) phục vụ `README.md` & Social Preview. |
| **Gộp / Sửa** | `.github/workflows/release.yml` ↔ `scripts/package-release.ps1` | Dùng chung 1 nguồn logic đóng gói ZIP/SHA256 tránh lệch version/config giữa CI và local; sửa fallback `'0.3.0'`. |
| **Cập nhật** | `THIRD_PARTY_NOTICES.md` | Thay `eframe`/`egui` -> `gpui` (`0.3.0`, Apache-2.0) + `gpui_platform`; bổ sung `crc32fast`, `windows-core`, `OFL-1.1`; xóa mục thừa không có trong `Cargo.lock`. |
| **Cập nhật** | `SECURITY.md`, `docs/SIGNING.md` | Xóa mô tả cũ `"6-digit PIN fallback (60s TTL)"` -> đúng thực tế **100% QR-Only (120s TTL)**; sửa đánh số lặp `2.` ở `SIGNING.md`. |
| **Cập nhật** | `docs/protocol.md`, `docs/architecture.md`, `docs/development.md` | Sửa đúng query keys của `warpstation://pair/v1` (`id, name, addrs, port, fp, mac, tok, ttl`), cập nhật luồng `Single TX Thread` & `mTLS auth`, làm rõ TLS 1.3 vs `tls12` cho `ureq`. |
| **Cập nhật** | `CONTRIBUTING.md`, `.gitignore`, `libs.versions.toml` | Đổi `egui` -> `GPUI`, tag `v0.1.0` -> `v1.0.0`; xóa dòng trùng `*.jks`/`*.keystore` và `!shared/test-vectors/*.json` thừa ở `.gitignore`; xóa comment `Phase 0/4`. |
| **Cập nhật** | `README.md`, `CHANGELOG.md` | Chỉnh lại gọn sắc nét cho bản Final `v1.0.0`: banner, screenshot thật, badges, hướng dẫn 3 bước tối giản, link tải & xác minh chữ ký. |

### 5.3. Cây thư mục đích (gọn nhất có thể)
```text
WarpStation/
├── .github/
│   ├── ISSUE_TEMPLATE/ (bug_report.yml, feature_request.yml, config.yml)
│   ├── workflows/ (ci.yml, release.yml)
│   ├── PULL_REQUEST_TEMPLATE.md
│   └── dependabot.yml
├── assets/
│   ├── fonts/ (BeVietnamPro-Medium.ttf, OFL.txt)
│   └── icons/ (warpstation_logo.svg, warpstation.ico, app_icon_256.png, tray_*.png, ui_*.png [9 active])
├── client-android/ (app/, core-proto/, core-media/, core-input/, gradle/, gradlew*, build.gradle.kts, settings.gradle.kts, gradle.properties)
├── docs/ (images/, architecture.md, development.md, PLAN.md, protocol.md, SIGNING.md)
├── host-rust/ (Cargo.toml, Cargo.lock, crates/{warp-proto,warp-win,warp-steam,warp-xinput-shim,warp-stream,warp-app})
├── scripts/ (README.md, build-host.ps1, build-android.ps1, package-release.ps1)
├── shared/test-vectors/ (protocol_vectors.json)
├── .editorconfig
├── .gitattributes
├── .gitignore
├── CHANGELOG.md
├── CONTRIBUTING.md
├── LICENSE
├── README.md
├── SECURITY.md
└── THIRD_PARTY_NOTICES.md
```

---

## 6. Kế hoạch Hoàn thiện GitHub Repo như Bản Final qua `/browser`

Sau khi code, QA và push tag `v1.0.0` xanh toàn bộ CI/Release, mở `/browser` tại `https://github.com/Tiendat99/WarpStation` và hoàn thiện lần lượt:

1. **About (góc phải trang repo):**
   - **Description:** `Clean-room low-latency Windows PC → Android game streaming (Rust/GPUI + Kotlin/Compose). Zero-driver XInput shim, Steam auto-artwork, QR-only TLS 1.3 pairing.`
   - **Website:** `https://github.com/Tiendat99/WarpStation/releases/latest`
   - **Topics:** `game-streaming`, `rust`, `gpui`, `android`, `jetpack-compose`, `kotlin`, `windows`, `steam`, `xinput`, `low-latency`, `media-foundation`, `mediacodec`, `opus`, `chacha20-poly1305`, `reed-solomon`
2. **Social Preview (`Settings → General → Social preview`):**
   - Upload ảnh `1280×640` thiết kế đồng bộ (nền `#07090F`, logo `warpstation_logo.svg`, tagline ngắn gọn, nhãn `Windows` + `Android`).
3. **Trang chủ `README.md`:**
   - Kiểm tra tất cả badges xanh (`CI`, `Release`, `Downloads`, `License`, `Windows`, `Android`).
   - Kiểm tra banner + gallery screenshots thật hiển thị sắc nét trên cả Desktop & Mobile GitHub, light/dark mode.
   - Bấm thử mọi link direct download (`warp-station-windows-x64.zip`, `WarpStation-android.apk`, `SHA256SUMS.txt`) đảm bảo không 404.
4. **Release `v1.0.0` (`Releases`):**
   - Xác nhận đủ 3 asset chính + attestation/checksums.
   - Trình bày release notes sạch đẹp (bảng tính năng chính, hướng dẫn nâng cấp, SHA-256, lưu ý chữ ký nếu còn dùng CI keystore tạm), đánh dấu **Set as latest release**.
5. **Tính năng cộng đồng (`Settings → General`):**
   - Bật **Issues** (đã có template) & **Discussions** (Q&A / tương thích GPU / VDD).
   - Tắt **Wiki** (mọi tài liệu đã versioned trong `docs/`).
6. **Bảo mật & Signing (`Settings → Code security` & `Actions Secrets`):**
   - Bật **Private vulnerability reporting** (khớp `SECURITY.md` & `config.yml`).
   - Bật **Dependabot alerts** & **security updates**.
   - Bật **Secret scanning** + **Push protection**.
   - Kiểm tra/thêm secrets **`ANDROID_KEYSTORE_*`** cố định để các bản update APK sau cài đè không mất dữ liệu (và tùy chọn `WINDOWS_CERT_PFX_BASE64`).
7. **Bảo vệ nhánh (`Settings → Rules → Rulesets` cho `main`):**
   - Bắt buộc status checks (`Windows Host`, `Android Client`) xanh trước khi merge.
   - Chặn force push & xóa nhánh `main`.

---

## 7. Lộ trình Thực thi Theo Gate (Chờ Duyệt — Chưa Bắt Đầu)

### Gate 1 — Vá toàn bộ lỗi `P0` & `P1` (Bảo mật, Ổn định, Hiệu năng)
- Vá 15 mục **`P0`** ở §4.1 (mTLS/auth gate, tray event forwarding, gamepad focus gate, COM leak, MFShutdown drop order, VDD monitor match, Steam sync loops/duplicates, WASAPI async arc, XInput shim backup/PID, Android `StateFlow.update`, `StreamActivity` lifecycle, APK fail-closed cert verify, `LowLatencyVideoDecoder` buffer/IDR).
- Vá toàn bộ **`P1`** ở §4.2 (GUI thread/spawn/input/cache, `Single Prioritized UDP TX Thread`, clipboard/logger/updater/TLS hardening, `warp-proto`/`qos`/`xinput-shim`, `warp-steam`/`win`/`stream`, Android `app`/`core-*`).
- **Verify:** `cargo check --workspace --all-targets`, `cargo test --workspace`, `.\gradlew.bat testDebugUnitTest compileDebugKotlin`.

### Gate 2 — UX/UI Tối giản & Thân thiện Tối đa (PC GPUI ↔ Android Compose)
- Áp dụng đầy đủ §3.1 & §3.2 cho mọi màn hình trên cả Windows GPUI và Android Compose (1 CTA chính, 0 jargon, `orbital_text_input` có caret/paste, `strings.xml` + `values-vi/strings.xml`, locale auto-detect, empty/loading/error/confirm states, `>= 48dp`, WCAG AA, cutout padding, focus rings, VirtualGamepad reset & label).
- **Verify:** Real-User QA trên **Windows (`real_user_windows`)** + **Android (`real_user_android`)** cả Portrait `360dp`, Landscape thấp `360dp`, và Tablet width — chụp ảnh kiểm tra từng màn hình (lưu ảnh đẹp vào `docs/images/` cho `README.md`).

### Gate 3 — Refactor, Dọn dẹp Code Thừa, Repo & CI/CD
- Tách `gui/mod.rs` và các file Android lớn; xóa toàn bộ dead code/PIN cũ/dependency thừa (§4.4).
- Thực hiện dọn dẹp repo (§5): xóa `assets/icons/ui_doctor.png`, thêm `assets/fonts/OFL.txt`, cập nhật `THIRD_PARTY_NOTICES.md`, `SECURITY.md`, `CONTRIBUTING.md`, `docs/*`, `.gitignore`, gộp logic `release.yml` ↔ `package-release.ps1`, sửa `CARGO_TARGET_DIR`, xóa **23.8 GB** `host-rust/target/` + `dist/` cũ + `gradlew clean`.
- Bổ sung unit test & golden test vectors còn thiếu (§4.3).

### Gate 4 — Verification Tổng thể Final (`Zero-Defect Gate`)
- `host-rust`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --workspace --release`, smoke test `warp-station.exe doctor --json` & `--help`.
- `client-android`: `.\gradlew.bat :core-proto:test testDebugUnitTest lint assembleDebug assembleRelease` (kiểm tra R8/shrinkResources chạy sạch không mất enum).
- Real-User E2E QA: nối PC GPUI thật ↔ Android thật (QR pairing, library sync, artwork, launch game, stream video/audio/cursor/gamepad, tray minimize/reopen/language switch 10 chu kỳ, `crash.log` trống).
- Đóng gói & kiểm tra `warp-station-windows-x64.zip`, `WarpStation-android.apk`, `SHA256SUMS.txt`.

### Gate 5 — Final Release & Hoàn thiện GitHub Repo qua `/browser`
- Bump version `1.0.0`, cập nhật `CHANGELOG.md`, `README.md`, commit & push tag `v1.0.0`, đợi CI/Release xanh.
- Mở `/browser` lên `https://github.com/Tiendat99/WarpStation` và hoàn tất toàn bộ checklist §6.

---

## 8. Checklist Theo dõi Thực thi (`v1.0.0`)

- `[x]` **Gate 1A:** Vá toàn bộ `P0` & `P1` trong `host-rust` (`warp-app`, `warp-proto`, `warp-xinput-shim`, `warp-steam`, `warp-win`, `warp-stream`).
- `[x]` **Gate 1B:** Vá toàn bộ `P0` & `P1` trong `client-android` (`app`, `core-proto`, `core-media`, `core-input`).
- `[x]` **Gate 2A:** Tối giản hóa & hoàn thiện UX/UI PC GPUI (bỏ CTA trùng, `UiStrings` sạch, OS locale auto-detect, `Escape`/caret fixes, ellipsis, tray & gamepad focus fixes).
- `[x]` **Gate 2B:** Tối giản hóa & hoàn thiện UX/UI Android Compose (`strings.xml` + `values-vi/strings.xml`, OS locale auto-detect, WCAG AA, `>= 48dp`, cutouts, empty/loading/error/confirm states, QuickMenu & VirtualGamepad).
- `[x]` **Gate 3A:** Xóa dead code, legacy PIN helpers (`HelloAckMeta`, `write/read_control_frame`, `generate_pairing_pin`, `is_valid_pin_format`, `performPinPairing`, `FocusVisor`, `probeNow`) & unused deps (`sha2`, `ui.tooling.preview` -> `debugImplementation`).
- `[x]` **Gate 3B:** Dọn dẹp repo (`PLAN.md` -> `docs/PLAN.md`, xóa `assets/icons/ui_doctor.png`, thêm `assets/fonts/OFL.txt`, cập nhật `THIRD_PARTY_NOTICES.md`/`SECURITY.md`/`CONTRIBUTING.md`/`docs/*`/CI/scripts/`CARGO_TARGET_DIR`, xóa 23.8 GB `host-rust/target/` + `dist/`).
- `[x]` **Gate 3C:** Bổ sung unit test checks (rotation logger, OS locale default, `QualityPreset.CUSTOM`, spoofed QR prefix/port/TTL/token checks).
- `[x]` **Gate 4 (Build/Test/Lint/R8):** Pass 100% `cargo clippy -- -D warnings`, `59/59` Rust tests, `cargo build --release`, Android `:core-proto:test`, `testDebugUnitTest`, `lintDebug`, `assembleDebug`, `assembleRelease` (`R8` + `shrinkReleaseRes`). *(Real-User GUI E2E QA & chụp screenshot thật `docs/images/` chờ thực thi trên thiết bị/desktop tương tác.)*
- `[x]` **Gate 5 (CI/CD & GitHub API Polish):** Tag `v1.0.0` xanh cả **CI** (`#50855517692`) & **Release** (`#50855525408`), đủ 3 asset (`warp-station-windows-x64.zip` 5.52 MB, `WarpStation-android.apk` 2.47 MB, `SHA256SUMS.txt` — tất cả trả HTTP 200), release notes `v1.0.0 — Final Release` đã đánh dấu Latest, About/Topics (15)/Website/Issues/Discussions/Wiki OFF, branch protection `main`, **Private vulnerability reporting**, **Dependabot alerts**, **Dependabot security updates**, **Secret scanning + push protection** đều đã bật. *(Còn tùy chọn thủ công cho người dùng: upload banner Social Preview `1280×640`, chụp screenshot thật `docs/images/`, cấu hình secrets `ANDROID_KEYSTORE_*` cố định, và kiểm tra giao diện trực tiếp qua trình duyệt nếu cần.)*
