//! Integration & cross-language test vector verification for `warp-proto` (Phase 1).

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use warp_proto::control::{
    ClientDisplayProfile, ControlMessage, ControllerMode, DisplayOrientation, FocusModeConfig,
    HdrCapabilities, HdrMode, PerfPreset, RenderScalePreset, SafeInsets, VideoCodec,
    decode_control_frame, encode_control_frame,
};
use warp_proto::discovery::{
    DiscoveredHost, build_wol_magic_packet, format_mac_address, parse_mac_address,
};
use warp_proto::input::{
    GamepadState, InputEventKind, InputPacket, TelemetryFeedback, xinput_buttons,
};
use warp_proto::media::{
    AEAD_KEY_LEN, AudioFramePacket, AudioRedundancyEncoder, AudioRedundancyReceiver,
    EncodedVideoShard, PacketDirection, PacketType, PointerUpdate, ReplayWindow, UdpHeader,
    VideoFrameReassembler, build_aead_nonce, compute_parity_shards, open_udp_packet, packet_flags,
    packetize_video_frame, seal_udp_packet,
};
use warp_proto::pacing::{AdaptivePacer, MediaPriority, PrioritizedMediaQueue};
use warp_proto::pairing::{CertFingerprint, compute_pin_proof, verify_pin_proof};
use warp_proto::qos::{QosAttachStatus, attach_qwave_flow};
use warp_proto::{ProtoError, decode_hex, encode_hex_lower};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ProtocolTestVectors {
    control_start_session: ControlVector,
    pairing_pin_proof: PairingVector,
    udp_aead_packets: Vec<UdpAeadVector>,
    reed_solomon_fec_cases: Vec<RsFecVector>,
    audio_n1_redundancy: AudioRedundancyVector,
    input_and_telemetry: InputTelemetryVector,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ControlVector {
    frame_hex: String,
    expected_game_id: String,
    expected_client_uuid: String,
    expected_native_width: u32,
    expected_native_height: u32,
    expected_fps_tier: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PairingVector {
    pin: String,
    client_nonce_hex: String,
    host_nonce_hex: String,
    client_cert_fp_hex: String,
    host_cert_fp_hex: String,
    expected_proof_hex: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct UdpAeadVector {
    name: String,
    session_key_hex: String,
    direction: u8,
    packet_type: u8,
    flags: u8,
    session_id: u32,
    packet_seq: u64,
    plaintext_hex: String,
    expected_nonce_hex: String,
    expected_header_hex: String,
    expected_datagram_hex: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RsFecVector {
    name: String,
    frame_id: u32,
    capture_timestamp_us: u64,
    max_shard_bytes: usize,
    data_shards: usize,
    parity_shards: usize,
    frame_byte_len: usize,
    frame_bytes_hex: String,
    shards_hex: Vec<String>,
    shard_packets_hex: Vec<String>,
    dropped_indices: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AudioRedundancyVector {
    packets_hex: Vec<String>,
    drop_packet_indices: Vec<usize>,
    expected_emitted_seqs: Vec<u32>,
    expected_opus_hex: Vec<String>,
    expected_recovered_flags: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct InputTelemetryVector {
    gamepad_input_hex: String,
    gyro_input_hex: String,
    telemetry_feedback_hex: String,
}

fn vectors_file_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("shared")
        .join("test-vectors")
        .join("protocol_vectors.json")
}

fn build_golden_vectors() -> ProtocolTestVectors {
    // 1. Control StartSession frame
    let start_msg = ControlMessage::StartSession {
        game_id: "elden_ring_1245620".to_string(),
        display_profile: ClientDisplayProfile {
            client_uuid: "pixel-9-pro-xl-01".to_string(),
            native_width: 2400,
            native_height: 1080,
            render_scale_preset: RenderScalePreset::Native,
            supported_refresh_rates: vec![60.0, 90.0, 120.0],
            preferred_fps: 120,
            hdr_capabilities: HdrCapabilities {
                hdr10: true,
                max_luminance_nits: 1600,
                sdr_10bit: true,
            },
            orientation: DisplayOrientation::Landscape,
            safe_insets: SafeInsets {
                left: 64,
                top: 0,
                right: 0,
                bottom: 0,
            },
        },
        focus_mode: FocusModeConfig {
            enabled: true,
            disable_physical_monitors: true,
            audio_first_isolation: true,
            fps_tier: 120,
        },
        bitrate_kbps: 35_000,
        codec: VideoCodec::Hevc,
        hdr_mode: HdrMode::Hdr10,
        perf_preset: PerfPreset::LowLatency,
        controller_mode: ControllerMode::EmbeddedXInputShim,
    };
    let control_frame = encode_control_frame(&start_msg).expect("encode control frame");

    // 2. Pairing proof
    let pin = "482917".to_string();
    let client_nonce: [u8; 16] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe,
        0x0f,
    ];
    let host_nonce: [u8; 16] = [
        0xf1, 0xe2, 0xd3, 0xc4, 0xb5, 0xa6, 0x97, 0x88, 0x79, 0x6a, 0x5b, 0x4c, 0x3d, 0x2e, 0x1f,
        0x00,
    ];
    let client_fp = CertFingerprint::from_der(b"warpstation-android-test-cert-der");
    let host_fp = CertFingerprint::from_der(b"warpstation-windows-host-cert-der");
    let proof = compute_pin_proof(&pin, &client_nonce, &host_nonce, &client_fp, &host_fp)
        .expect("compute pin proof");

    // 3. UDP AEAD packets
    let session_key: [u8; AEAD_KEY_LEN] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];
    let video_hdr = UdpHeader::new(
        PacketType::VideoShard,
        packet_flags::KEYFRAME,
        0xAABB_CCDD,
        42,
    );
    let video_pt = b"WarpStation-Video-Payload-Vector-0123456789ABCDEF".to_vec();
    let video_dg = seal_udp_packet(
        &session_key,
        PacketDirection::HostToClient,
        &video_hdr,
        &video_pt,
    )
    .expect("seal video packet");

    let gamepad_pkt = InputPacket {
        input_seq: 777,
        timestamp_us: 12_345_678,
        event: InputEventKind::Gamepad(GamepadState {
            controller_index: 0,
            buttons: xinput_buttons::A | xinput_buttons::GUIDE | xinput_buttons::RIGHT_SHOULDER,
            left_trigger: 128,
            right_trigger: 255,
            thumb_lx: -16384,
            thumb_ly: 32767,
            thumb_rx: 1024,
            thumb_ry: -2048,
        }),
    };
    let gamepad_pt = gamepad_pkt.encode();
    let input_hdr = UdpHeader::new(
        PacketType::InputEvent,
        packet_flags::ACK_REQUESTED,
        0xAABB_CCDD,
        99,
    );
    let input_dg = seal_udp_packet(
        &session_key,
        PacketDirection::ClientToHost,
        &input_hdr,
        &gamepad_pt,
    )
    .expect("seal input packet");

    // 4. Reed-Solomon FEC cases
    let fec_case_1 = make_fec_vector(
        "4_data_2_parity_unaligned",
        101,
        987_654_321,
        100,
        (0u16..377).map(|i| ((i * 37 + 11) & 0xFF) as u8).collect(),
        2,
        vec![0, 3],
    );
    let fec_case_2 = make_fec_vector(
        "6_data_2_parity_mtu_like",
        202,
        1_234_567_890,
        256,
        (0usize..1403)
            .map(|i| ((i * 53 + 7) & 0xFF) as u8)
            .collect(),
        2,
        vec![1, 4],
    );

    // 5. Audio N-1 redundancy
    let mut audio_enc = AudioRedundancyEncoder::default();
    let raw_opus: Vec<Vec<u8>> = (0..5).map(|i| vec![0xA0 + i as u8; 40 + i * 3]).collect();
    let audio_pkts: Vec<Vec<u8>> = raw_opus
        .iter()
        .enumerate()
        .map(|(i, opus)| {
            audio_enc
                .wrap_next_frame((i as u32) * 10, opus.clone())
                .encode()
                .expect("encode audio packet")
        })
        .collect();
    let drop_indices = vec![1usize, 3usize];
    let mut audio_rx = AudioRedundancyReceiver::default();
    let mut emitted_seqs = Vec::new();
    let mut emitted_opus_hex = Vec::new();
    let mut recovered_flags = Vec::new();
    for (idx, raw) in audio_pkts.iter().enumerate() {
        if drop_indices.contains(&idx) {
            continue;
        }
        let decoded = AudioFramePacket::decode(raw).expect("decode audio packet");
        for f in audio_rx.push_packet(decoded) {
            emitted_seqs.push(f.frame_seq);
            emitted_opus_hex.push(encode_hex_lower(&f.opus_bytes));
            recovered_flags.push(f.recovered_via_piggyback);
        }
    }

    // 6. Input & Telemetry vectors
    let gyro_pkt = InputPacket {
        input_seq: 778,
        timestamp_us: 12_350_000,
        event: InputEventKind::GyroAim {
            delta_yaw_mdeg: -1450,
            delta_pitch_mdeg: 620,
            ads_active: true,
        },
    };
    let telemetry = TelemetryFeedback {
        interval_ms: 200,
        fec_recovered_shards: 14,
        unrecovered_frames: 0,
        decode_queue_depth: 1,
        avg_decode_time_us: 2350,
        rtt_us: 4100,
        rx_bitrate_kbps: 34_500,
    };

    ProtocolTestVectors {
        control_start_session: ControlVector {
            frame_hex: encode_hex_lower(&control_frame),
            expected_game_id: "elden_ring_1245620".to_string(),
            expected_client_uuid: "pixel-9-pro-xl-01".to_string(),
            expected_native_width: 2400,
            expected_native_height: 1080,
            expected_fps_tier: 120,
        },
        pairing_pin_proof: PairingVector {
            pin,
            client_nonce_hex: encode_hex_lower(&client_nonce),
            host_nonce_hex: encode_hex_lower(&host_nonce),
            client_cert_fp_hex: encode_hex_lower(&client_fp.0),
            host_cert_fp_hex: encode_hex_lower(&host_fp.0),
            expected_proof_hex: encode_hex_lower(&proof),
        },
        udp_aead_packets: vec![
            UdpAeadVector {
                name: "host_to_client_video_shard".to_string(),
                session_key_hex: encode_hex_lower(&session_key),
                direction: PacketDirection::HostToClient as u8,
                packet_type: PacketType::VideoShard as u8,
                flags: packet_flags::KEYFRAME,
                session_id: 0xAABB_CCDD,
                packet_seq: 42,
                plaintext_hex: encode_hex_lower(&video_pt),
                expected_nonce_hex: encode_hex_lower(&build_aead_nonce(
                    PacketDirection::HostToClient,
                    42,
                )),
                expected_header_hex: encode_hex_lower(&video_hdr.to_bytes()),
                expected_datagram_hex: encode_hex_lower(&video_dg),
            },
            UdpAeadVector {
                name: "client_to_host_gamepad_input".to_string(),
                session_key_hex: encode_hex_lower(&session_key),
                direction: PacketDirection::ClientToHost as u8,
                packet_type: PacketType::InputEvent as u8,
                flags: packet_flags::ACK_REQUESTED,
                session_id: 0xAABB_CCDD,
                packet_seq: 99,
                plaintext_hex: encode_hex_lower(&gamepad_pt),
                expected_nonce_hex: encode_hex_lower(&build_aead_nonce(
                    PacketDirection::ClientToHost,
                    99,
                )),
                expected_header_hex: encode_hex_lower(&input_hdr.to_bytes()),
                expected_datagram_hex: encode_hex_lower(&input_dg),
            },
        ],
        reed_solomon_fec_cases: vec![fec_case_1, fec_case_2],
        audio_n1_redundancy: AudioRedundancyVector {
            packets_hex: audio_pkts.iter().map(|b| encode_hex_lower(b)).collect(),
            drop_packet_indices: drop_indices,
            expected_emitted_seqs: emitted_seqs,
            expected_opus_hex: emitted_opus_hex,
            expected_recovered_flags: recovered_flags,
        },
        input_and_telemetry: InputTelemetryVector {
            gamepad_input_hex: encode_hex_lower(&gamepad_pt),
            gyro_input_hex: encode_hex_lower(&gyro_pkt.encode()),
            telemetry_feedback_hex: encode_hex_lower(&telemetry.encode()),
        },
    }
}

fn make_fec_vector(
    name: &str,
    frame_id: u32,
    capture_timestamp_us: u64,
    max_shard_bytes: usize,
    frame_bytes: Vec<u8>,
    parity_shards: usize,
    dropped_indices: Vec<usize>,
) -> RsFecVector {
    let shards = packetize_video_frame(
        frame_id,
        capture_timestamp_us,
        &frame_bytes,
        max_shard_bytes,
        parity_shards,
    )
    .expect("packetize video frame");
    let data_shards = shards[0].header.data_shards as usize;

    RsFecVector {
        name: name.to_string(),
        frame_id,
        capture_timestamp_us,
        max_shard_bytes,
        data_shards,
        parity_shards,
        frame_byte_len: frame_bytes.len(),
        frame_bytes_hex: encode_hex_lower(&frame_bytes),
        shards_hex: shards
            .iter()
            .map(|s| encode_hex_lower(&s.shard_bytes))
            .collect(),
        shard_packets_hex: shards
            .iter()
            .map(|s| encode_hex_lower(&s.to_plaintext_payload()))
            .collect(),
        dropped_indices,
    }
}

#[test]
fn shared_cross_language_protocol_vectors_match() {
    let generated = build_golden_vectors();
    let path = vectors_file_path();

    if std::env::var("WARP_REGEN_VECTORS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create shared/test-vectors dir");
        }
        let json = serde_json::to_string_pretty(&generated).expect("serialize vectors");
        std::fs::write(&path, format!("{json}\n")).expect("write protocol_vectors.json");
    }

    let disk_json =
        std::fs::read_to_string(&path).expect("read shared/test-vectors/protocol_vectors.json");
    let expected: ProtocolTestVectors =
        serde_json::from_str(&disk_json).expect("parse protocol_vectors.json");
    assert_eq!(generated, expected, "golden vector mismatch vs disk");

    // Verify decoding the disk vectors explicitly
    let ctrl_bytes = decode_hex(&expected.control_start_session.frame_hex).expect("hex");
    let (msg, consumed) = decode_control_frame(&ctrl_bytes).expect("decode control frame");
    assert_eq!(consumed, ctrl_bytes.len());
    match msg {
        ControlMessage::StartSession {
            game_id,
            display_profile,
            focus_mode,
            ..
        } => {
            assert_eq!(game_id, expected.control_start_session.expected_game_id);
            assert_eq!(
                display_profile.client_uuid,
                expected.control_start_session.expected_client_uuid
            );
            assert_eq!(
                display_profile.native_width,
                expected.control_start_session.expected_native_width
            );
            assert_eq!(
                display_profile.native_height,
                expected.control_start_session.expected_native_height
            );
            assert_eq!(
                focus_mode.fps_tier,
                expected.control_start_session.expected_fps_tier
            );
        }
        other => panic!("unexpected control message: {other:?}"),
    }

    // Verify RS-FEC recovery from disk vectors
    for case in &expected.reed_solomon_fec_cases {
        let mut reassembler = VideoFrameReassembler::new(4);
        let mut recovered = None;
        for (idx, pkt_hex) in case.shard_packets_hex.iter().enumerate() {
            if case.dropped_indices.contains(&idx) {
                continue;
            }
            let payload = decode_hex(pkt_hex).expect("shard hex");
            let shard = EncodedVideoShard::from_plaintext_payload(&payload).expect("parse shard");
            if let Some(frame) = reassembler.push_shard(shard).expect("push shard") {
                recovered = Some(frame);
            }
        }
        let frame = recovered.expect("FEC should recover missing data shards");
        assert_eq!(encode_hex_lower(&frame.frame_bytes), case.frame_bytes_hex);
        assert!(frame.fec_recovered_shards > 0);
    }
}

#[test]
fn udp_aead_rejects_tampered_aad_wrong_direction_and_replays() {
    let key = [0x42u8; AEAD_KEY_LEN];
    let hdr = UdpHeader::new(PacketType::VideoShard, packet_flags::KEYFRAME, 1001, 50);
    let mut dg = seal_udp_packet(&key, PacketDirection::HostToClient, &hdr, b"hello").unwrap();

    // Tamper header flags (AAD) -> AEAD must reject
    dg[3] ^= 0x01;
    assert!(matches!(
        open_udp_packet(&key, PacketDirection::HostToClient, &dg),
        Err(ProtoError::AeadFailed)
    ));
    dg[3] ^= 0x01;

    // Wrong direction -> nonce mismatch -> AEAD must reject
    assert!(matches!(
        open_udp_packet(&key, PacketDirection::ClientToHost, &dg),
        Err(ProtoError::AeadFailed)
    ));

    // Valid open + ReplayWindow
    let (decoded_hdr, pt) = open_udp_packet(&key, PacketDirection::HostToClient, &dg).unwrap();
    assert_eq!(decoded_hdr, hdr);
    assert_eq!(pt, b"hello");

    let mut win = ReplayWindow::default();
    assert!(win.check_and_record(50).is_ok());
    assert!(matches!(
        win.check_and_record(50),
        Err(ProtoError::ReplayDetected(50))
    ));
    assert!(win.check_and_record(48).is_ok());
    assert!(win.check_and_record(120).is_ok());
    assert!(matches!(
        win.check_and_record(10),
        Err(ProtoError::ReplayDetected(10))
    ));
}

#[test]
fn video_and_audio_recover_over_udp_loopback_with_20_percent_simulated_loss() {
    let session_key = [0x99u8; AEAD_KEY_LEN];
    let tx_sock = UdpSocket::bind("127.0.0.1:0").expect("bind tx");
    let rx_sock = UdpSocket::bind("127.0.0.1:0").expect("bind rx");
    rx_sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set timeout");
    let rx_addr = rx_sock.local_addr().expect("rx addr");

    // Verify Windows qWave attach works cleanly (or degrades gracefully if QWAVE service is stopped)
    let (qos_status, _qos_guard) = attach_qwave_flow(&tx_sock, Some(rx_addr));
    match qos_status {
        QosAttachStatus::Attached { flow_id } => assert_ne!(flow_id, 0),
        QosAttachStatus::Unavailable(msg) => assert!(!msg.is_empty()),
        QosAttachStatus::UnsupportedPlatform => {}
    }

    let mut seq: u64 = 1;
    let mut video_frames_expected = Vec::new();
    let mut audio_frames_expected = Vec::new();
    let mut audio_enc = AudioRedundancyEncoder::default();

    // Send 15 video frames (each ~10KB = 9 data shards + 3 parity shards => tolerates up to 3 drops/frame = 25%)
    // Drop 2 shards per frame (~16.7% loss) + drop every 5th audio packet (20% audio loss)!
    let mut dropped_audio_count = 0usize;
    let mut sent_video_shards = 0usize;
    let mut dropped_video_shards = 0usize;

    // Pre-build all datagrams so we know the exact count, then receive concurrently on a thread
    // to avoid overflowing Windows' default UDP socket receive buffer during burst sends.
    let mut datagrams_to_send = Vec::new();

    for frame_id in 0..15u32 {
        let frame_len = 9500 + (frame_id as usize) * 137;
        let payload: Vec<u8> = (0..frame_len)
            .map(|i| ((i * 31 + frame_id as usize * 17) & 0xFF) as u8)
            .collect();
        video_frames_expected.push((frame_id, payload.clone()));

        let data_est = payload.len().div_ceil(1152);
        let parity = compute_parity_shards(data_est, 30).max(2);
        let shards =
            packetize_video_frame(frame_id, u64::from(frame_id) * 8333, &payload, 1152, parity)
                .unwrap();

        for (s_idx, shard) in shards.into_iter().enumerate() {
            sent_video_shards += 1;
            // Deterministic 2-shard drop per frame (~16.7% loss)
            let drop_a = (frame_id as usize) % shard.header.data_shards as usize;
            let drop_b =
                (drop_a + 3) % (shard.header.data_shards + shard.header.parity_shards) as usize;
            if s_idx == drop_a || s_idx == drop_b {
                dropped_video_shards += 1;
                continue;
            }
            let flags = if shard.is_parity {
                packet_flags::PARITY
            } else {
                0
            };
            let hdr = UdpHeader::new(PacketType::VideoShard, flags, 77, seq);
            seq += 1;
            let dg = seal_udp_packet(
                &session_key,
                PacketDirection::HostToClient,
                &hdr,
                &shard.to_plaintext_payload(),
            )
            .unwrap();
            datagrams_to_send.push(dg);
        }
    }

    // Send 20 Opus audio packets (10ms each) dropping every 5th packet (20% loss, isolated drops)
    for a_idx in 0..20u32 {
        let opus = vec![(a_idx as u8).wrapping_mul(13).wrapping_add(5); 48];
        audio_frames_expected.push((a_idx, opus.clone()));
        let pkt = audio_enc.wrap_next_frame(a_idx * 10, opus);
        if a_idx % 5 == 2 {
            dropped_audio_count += 1;
            continue;
        }
        let flags = if pkt.prev_opus.is_some() {
            packet_flags::HAS_PREV_AUDIO
        } else {
            0
        };
        let hdr = UdpHeader::new(PacketType::AudioFrame, flags, 77, seq);
        seq += 1;
        let dg = seal_udp_packet(
            &session_key,
            PacketDirection::HostToClient,
            &hdr,
            &pkt.encode().unwrap(),
        )
        .unwrap();
        datagrams_to_send.push(dg);
    }

    assert!(dropped_video_shards * 10 >= sent_video_shards); // >= 10% video shard loss
    assert_eq!(dropped_audio_count, 4); // 20% audio packet loss

    let expected_datagrams = datagrams_to_send.len();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let rx_thread = std::thread::spawn(move || {
        let mut rx_buf = [0u8; 2048];
        let mut replay = ReplayWindow::default();
        let mut reassembler = VideoFrameReassembler::new(32);
        let mut audio_rx = AudioRedundancyReceiver::default();
        let mut recovered_video = BTreeMap::new();
        let mut recovered_audio = BTreeMap::new();
        ready_tx.send(()).unwrap();

        for recv_idx in 0..expected_datagrams {
            let (n, _) = rx_sock.recv_from(&mut rx_buf).unwrap_or_else(|e| {
                panic!("recv loopback udp failed at {recv_idx}/{expected_datagrams}: {e}")
            });
            let (hdr, pt) =
                open_udp_packet(&session_key, PacketDirection::HostToClient, &rx_buf[..n])
                    .expect("decrypt loopback packet");
            replay.check_and_record(hdr.packet_seq).expect("replay ok");
            match hdr.packet_type {
                PacketType::VideoShard => {
                    let shard = EncodedVideoShard::from_plaintext_payload(&pt).unwrap();
                    if let Some(frame) = reassembler.push_shard(shard).unwrap() {
                        assert!(frame.fec_recovered_shards > 0);
                        recovered_video.insert(frame.frame_id, frame.frame_bytes);
                    }
                }
                PacketType::AudioFrame => {
                    let pkt = AudioFramePacket::decode(&pt).unwrap();
                    for frame in audio_rx.push_packet(pkt) {
                        recovered_audio.insert(frame.frame_seq, frame.opus_bytes);
                    }
                }
                other => panic!("unexpected packet type {other:?}"),
            }
        }
        (recovered_video, recovered_audio)
    });

    ready_rx.recv().unwrap();
    for (idx, dg) in datagrams_to_send.into_iter().enumerate() {
        tx_sock.send_to(&dg, rx_addr).unwrap();
        if idx % 4 == 3 {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let (recovered_video, recovered_audio) = rx_thread.join().expect("rx thread");

    assert_eq!(recovered_video.len(), video_frames_expected.len());
    for (fid, expected_bytes) in video_frames_expected {
        assert_eq!(recovered_video.get(&fid), Some(&expected_bytes));
    }

    assert_eq!(recovered_audio.len(), audio_frames_expected.len());
    for (aseq, expected_opus) in audio_frames_expected {
        assert_eq!(recovered_audio.get(&aseq), Some(&expected_opus));
    }
}

#[test]
fn adaptive_pacer_zero_delay_for_small_frames_and_micro_pace_for_large_frames() {
    let pacer = AdaptivePacer::default();

    // <= 6 packets -> strictly 0ms delay
    for count in 1..=6 {
        let offsets = pacer.compute_offsets(count);
        assert_eq!(offsets.len(), count);
        assert!(offsets.iter().all(|d| *d == Duration::ZERO));
    }

    // > 6 packets -> monotonic micro-pace inside [500us, 1500us]
    let offsets_10 = pacer.compute_offsets(10);
    assert_eq!(offsets_10.len(), 10);
    assert_eq!(offsets_10[0], Duration::ZERO);
    let last_10 = *offsets_10.last().unwrap();
    assert!(last_10 >= Duration::from_micros(500) && last_10 <= Duration::from_micros(1500));
    assert!(offsets_10.windows(2).all(|w| w[0] < w[1]));

    let offsets_40 = pacer.compute_offsets(40);
    assert_eq!(*offsets_40.last().unwrap(), Duration::from_micros(1500));

    // PrioritizedMediaQueue always delivers Audio ahead of Pointer and Video
    let mut queue = PrioritizedMediaQueue::default();
    queue.push(MediaPriority::Video, vec![1]);
    queue.push(MediaPriority::Pointer, vec![2]);
    queue.push(MediaPriority::Audio, vec![3]);
    assert_eq!(queue.pop_next(), Some((MediaPriority::Audio, vec![3])));
    assert_eq!(queue.pop_next(), Some((MediaPriority::Pointer, vec![2])));
    assert_eq!(queue.pop_next(), Some((MediaPriority::Video, vec![1])));
    assert_eq!(queue.pop_next(), None);
}

#[test]
fn discovery_pairing_pointer_and_input_roundtrips() {
    let mac = parse_mac_address("aa:bb:cc:dd:ee:ff").unwrap();
    assert_eq!(format_mac_address(mac), "AA:BB:CC:DD:EE:FF");
    let wol = build_wol_magic_packet(mac);
    assert_eq!(&wol[..6], &[0xFF; 6]);
    assert_eq!(&wol[6..12], &mac);
    assert_eq!(&wol[96..102], &mac);

    let host = DiscoveredHost {
        host_uuid: "host-1".into(),
        host_name: "GamingPC".into(),
        protocol_version: 1,
        control_port: 48100,
        media_port: 48101,
        mac_address: "AA:BB:CC:DD:EE:FF".into(),
        busy: false,
        addresses: vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50))],
    };
    let txt = host.to_txt_properties();
    let parsed = DiscoveredHost::from_txt_properties(&txt, host.addresses.clone()).unwrap();
    assert_eq!(parsed, host);

    let fp1 = CertFingerprint::from_der(b"cert-1");
    let fp2 = CertFingerprint::from_der(b"cert-2");
    let fp1_round = CertFingerprint::from_hex_str(&fp1.to_colon_hex()).unwrap();
    assert_eq!(fp1, fp1_round);
    let proof = compute_pin_proof("123456", &[1; 16], &[2; 16], &fp1, &fp2).unwrap();
    assert!(verify_pin_proof("123456", &[1; 16], &[2; 16], &fp1, &fp2, &proof).unwrap());
    assert!(!verify_pin_proof("654321", &[1; 16], &[2; 16], &fp1, &fp2, &proof).unwrap());

    let ptr = PointerUpdate {
        visible: true,
        x: 960,
        y: 540,
        hotspot_x: 1,
        hotspot_y: 2,
        shape_id: 77,
        width: 2,
        height: 1,
        bgra_pixels: vec![0, 1, 2, 3, 4, 5, 6, 7],
    };
    assert_eq!(PointerUpdate::decode(&ptr.encode().unwrap()).unwrap(), ptr);
}
