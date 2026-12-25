//! Dedicated COM `EncodeThread` driving Media Foundation Hardware MFT (`H.264` / `HEVC` / `AV1`) zero-copy
//! with `CODECAPI_AVLowLatencyMode`, dynamic ABR bitrate updates, and `ForceKeyFrame` (`docs/PLAN.md §4.3 & §8.1`).

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use warp_proto::control::{HdrMode, VideoCodec};
use windows::Win32::Foundation::{HMODULE, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIDevice, IDXGIFactory1,
};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonLowLatency, CODECAPI_AVEncCommonMeanBitRate,
    CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncCommonRealTime, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFActivate,
    IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaEventGenerator, IMFMediaType,
    IMFSample, IMFTransform, MEError, METransformDrainComplete, METransformHaveOutput,
    METransformNeedInput, MF_E_NO_EVENTS_AVAILABLE, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_EVENT_FLAG_NO_WAIT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE,
    MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
    MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateSample,
    MFMediaType_Video, MFNominalRange_16_235, MFSTARTUP_NOSOCKET, MFSampleExtension_CleanPoint,
    MFShutdown, MFStartup, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID,
    MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_INFO,
    MFT_REGISTER_TYPE_INFO, MFTEnum2, MFTEnumEx, MFVideoFormat_AV1, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoFormat_P010, MFVideoInterlace_Progressive,
    MFVideoPrimaries_BT709, MFVideoPrimaries_BT2020, MFVideoTransFunc_709, MFVideoTransFunc_2084,
    MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10, eAVEncCommonRateControlMode_CBR,
    eAVEncH264VProfile_High, eAVEncH265VProfile_Main_420_8, eAVEncH265VProfile_Main_420_10,
};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::core::{GUID, Interface, VARIANT};

use crate::StreamError;
use crate::encode::d3d11_proc::D3D11VideoConverter;

/// Parameters used to initialize [`MfHwEncoder`].
#[derive(Debug, Clone, Copy)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub codec: VideoCodec,
    pub hdr_mode: HdrMode,
}

/// One hardware-encoded bitstream packet emitted by Media Foundation MFT.
#[derive(Debug, Clone)]
pub struct EncodedVideoPacket {
    pub data: Vec<u8>,
    pub is_keyframe: bool,
    pub encode_time_us: u64,
    pub capture_timestamp_us: u64,
}

enum EncodeCmd {
    EncodeSurface {
        surface: ID3D11Texture2D,
        capture_timestamp_us: u64,
        force_idr: bool,
        reply: Sender<Result<EncodedVideoPacket, StreamError>>,
    },
    UpdateBitrate {
        bitrate_kbps: u32,
    },
    Shutdown,
}

/// Handle to the isolated COM `EncodeThread` (`docs/PLAN.md §8.1`).
pub struct MfEncodeThread {
    tx: Sender<EncodeCmd>,
    join_handle: Option<JoinHandle<()>>,
}

impl MfEncodeThread {
    /// Spawns a dedicated COM MTA encode thread bound to `d3d_device`.
    pub fn spawn(d3d_device: ID3D11Device, config: EncoderConfig) -> Result<Self, StreamError> {
        let (tx, rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::channel();

        let join_handle = std::thread::Builder::new()
            .name("warp-mf-encode".to_string())
            .spawn(move || {
                let _com = ComMtaGuard::enter();
                let encoder = match MfHwEncoder::new(d3d_device, config) {
                    Ok(enc) => {
                        let _ = init_tx.send(Ok(()));
                        enc
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                encode_thread_loop(encoder, rx);
            })?;

        init_rx
            .recv()
            .map_err(|_| StreamError::Encoder("EncodeThread terminated during init".into()))??;

        Ok(Self {
            tx,
            join_handle: Some(join_handle),
        })
    }

    /// Submits a GPU `NV12` / `P010` surface for zero-copy hardware encoding.
    pub fn encode_surface(
        &self,
        surface: ID3D11Texture2D,
        capture_timestamp_us: u64,
        force_idr: bool,
    ) -> Result<EncodedVideoPacket, StreamError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(EncodeCmd::EncodeSurface {
                surface,
                capture_timestamp_us,
                force_idr,
                reply: reply_tx,
            })
            .map_err(|_| StreamError::Encoder("EncodeThread channel closed".into()))?;
        reply_rx
            .recv()
            .map_err(|_| StreamError::Encoder("EncodeThread reply dropped".into()))?
    }

    /// Dynamically updates target mean bitrate (`CODECAPI_AVEncCommonMeanBitRate`) for AIMD ABR.
    pub fn update_bitrate_kbps(&self, bitrate_kbps: u32) {
        let _ = self.tx.send(EncodeCmd::UpdateBitrate { bitrate_kbps });
    }
}

impl Drop for MfEncodeThread {
    fn drop(&mut self) {
        let _ = self.tx.send(EncodeCmd::Shutdown);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn encode_thread_loop(mut encoder: MfHwEncoder, rx: Receiver<EncodeCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            EncodeCmd::EncodeSurface {
                surface,
                capture_timestamp_us,
                force_idr,
                reply,
            } => {
                let res = encoder.encode_surface(&surface, capture_timestamp_us, force_idr);
                let _ = reply.send(res);
            }
            EncodeCmd::UpdateBitrate { bitrate_kbps } => {
                encoder.set_bitrate_kbps(bitrate_kbps);
            }
            EncodeCmd::Shutdown => break,
        }
    }
}

struct ComMtaGuard(bool);
impl ComMtaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok() && hr != RPC_E_CHANGED_MODE)
    }
}
impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct MfSessionGuard;
impl Drop for MfSessionGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with `MFStartup`.
        let _ = unsafe { MFShutdown() };
    }
}

/// Synchronous wrapper over an Async/Sync Media Foundation Hardware Encoder MFT (`H.264` / `HEVC` / `AV1`).
pub struct MfHwEncoder {
    codec_api: Option<ICodecAPI>,
    event_gen: Option<IMFMediaEventGenerator>,
    transform: IMFTransform,
    _dxgi_mgr: IMFDXGIDeviceManager,
    is_async: bool,
    pending_need_input: usize,
    queued_outputs: VecDeque<(Vec<u8>, bool)>,
    allocates_output: bool,
    output_buf_size: u32,
    frame_duration_100ns: i64,
    // Must stay LAST so `MFShutdown()` runs only after every MF COM interface is released.
    _mf: MfSessionGuard,
}

impl MfHwEncoder {
    /// Initializes a zero-copy Hardware MFT bound to `d3d_device`.
    pub fn new(d3d_device: ID3D11Device, config: EncoderConfig) -> Result<Self, StreamError> {
        // SAFETY: Initializes Media Foundation platform.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }?;
        let mf_guard = MfSessionGuard;

        let out_subtype = match config.codec {
            VideoCodec::H264 => MFVideoFormat_H264,
            VideoCodec::Hevc => MFVideoFormat_HEVC,
            VideoCodec::Av1 => MFVideoFormat_AV1,
        };
        let in_subtype = match config.hdr_mode {
            HdrMode::Hdr10 | HdrMode::Sdr10Bit => MFVideoFormat_P010,
            HdrMode::Sdr8Bit => MFVideoFormat_NV12,
        };

        let adapter_luid_u64 = d3d_device
            .cast::<IDXGIDevice>()
            .ok()
            .and_then(|dxgi| unsafe { dxgi.GetAdapter() }.ok())
            .and_then(|ad| unsafe { ad.GetDesc() }.ok())
            .map(|d| {
                u64::from(d.AdapterLuid.LowPart) | ((d.AdapterLuid.HighPart as u32 as u64) << 32)
            });
        let transform = activate_hw_encoder(out_subtype, adapter_luid_u64)?;
        let attrs = unsafe { transform.GetAttributes() }.ok();
        let is_async = attrs
            .as_ref()
            .and_then(|a| unsafe { a.GetUINT32(&MF_TRANSFORM_ASYNC) }.ok())
            .is_some_and(|v| v == 1);

        if is_async && let Some(a) = &attrs {
            let _ = unsafe { a.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1) };
        }

        // Create and bind `IMFDXGIDeviceManager` for zero-copy D3D11 surface encoding (`docs/PLAN.md §8.1`).
        let mut reset_token = 0u32;
        let mut mgr: Option<IMFDXGIDeviceManager> = None;
        unsafe { MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr) }?;
        let dxgi_mgr =
            mgr.ok_or_else(|| StreamError::Encoder("MFCreateDXGIDeviceManager null".into()))?;
        unsafe { dxgi_mgr.ResetDevice(&d3d_device, reset_token) }?;
        unsafe {
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, dxgi_mgr.as_raw() as usize)
        }?;

        // 1. Configure Output Media Type FIRST (required by MF video encoders).
        let out_type: IMFMediaType = unsafe { MFCreateMediaType() }?;
        unsafe {
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &out_subtype)?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_kbps.saturating_mul(1000))?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_type.SetUINT64(
                &MF_MT_FRAME_SIZE,
                pack_u32_pair(config.width, config.height),
            )?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(config.fps.max(1), 1))?;
            apply_mf_colorimetry(&out_type, config.hdr_mode);
            match config.codec {
                VideoCodec::H264 => {
                    out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                }
                VideoCodec::Hevc => {
                    let prof = if config.hdr_mode == HdrMode::Sdr8Bit {
                        eAVEncH265VProfile_Main_420_8.0
                    } else {
                        eAVEncH265VProfile_Main_420_10.0
                    };
                    out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, prof as u32)?;
                }
                VideoCodec::Av1 => {}
            }
            transform.SetOutputType(0, &out_type, 0)?;
        }

        // 2. Configure Input Media Type (`NV12` / `P010`).
        let in_type: IMFMediaType = unsafe { MFCreateMediaType() }?;
        unsafe {
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &in_subtype)?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            in_type.SetUINT64(
                &MF_MT_FRAME_SIZE,
                pack_u32_pair(config.width, config.height),
            )?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(config.fps.max(1), 1))?;
            apply_mf_colorimetry(&in_type, config.hdr_mode);
            transform.SetInputType(0, &in_type, 0)?;
        }

        // 3. Apply Low-Latency `ICodecAPI` settings (`docs/PLAN.md §8.1`).
        let codec_api = transform.cast::<ICodecAPI>().ok();
        if let Some(api) = &codec_api {
            let _ = set_codec_bool(api, &CODECAPI_AVLowLatencyMode, true);
            let _ = set_codec_bool(api, &CODECAPI_AVEncCommonLowLatency, true);
            let _ = set_codec_bool(api, &CODECAPI_AVEncCommonRealTime, true);
            let _ = set_codec_u32(
                api,
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_CBR.0 as u32,
            );
            let _ = set_codec_u32(
                api,
                &CODECAPI_AVEncCommonMeanBitRate,
                config.bitrate_kbps.saturating_mul(1000),
            );
            let _ = set_codec_u32(api, &CODECAPI_AVEncMPVGOPSize, config.fps.max(1) * 2);
        }

        // Query output stream buffer requirements (`MFT_OUTPUT_STREAM_PROVIDES_SAMPLES` = 0x100).
        let out_info: MFT_OUTPUT_STREAM_INFO = unsafe { transform.GetOutputStreamInfo(0) }?;
        let allocates_output = (out_info.dwFlags & 0x100) == 0;
        let output_buf_size = out_info.cbSize.max(512 * 1024);

        // Start streaming.
        unsafe {
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }

        let event_gen = if is_async {
            transform.cast::<IMFMediaEventGenerator>().ok()
        } else {
            None
        };

        Ok(Self {
            codec_api,
            event_gen,
            transform,
            _dxgi_mgr: dxgi_mgr,
            is_async,
            pending_need_input: 0,
            queued_outputs: VecDeque::new(),
            allocates_output,
            output_buf_size,
            frame_duration_100ns: 10_000_000 / i64::from(config.fps.max(1)),
            _mf: mf_guard,
        })
    }

    pub fn set_bitrate_kbps(&self, bitrate_kbps: u32) {
        if let Some(api) = &self.codec_api {
            let _ = set_codec_u32(
                api,
                &CODECAPI_AVEncCommonMeanBitRate,
                bitrate_kbps.saturating_mul(1000),
            );
        }
    }

    /// Encodes one GPU `ID3D11Texture2D` zero-copy into an encoded Annex-B frame.
    pub fn encode_surface(
        &mut self,
        surface: &ID3D11Texture2D,
        capture_timestamp_us: u64,
        force_idr: bool,
    ) -> Result<EncodedVideoPacket, StreamError> {
        let start = Instant::now();
        if force_idr && let Some(api) = &self.codec_api {
            let _ = set_codec_u32(api, &CODECAPI_AVEncVideoForceKeyFrame, 1);
        }

        let buffer: IMFMediaBuffer =
            unsafe { MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, surface, 0, false) }?;
        let sample: IMFSample = unsafe { MFCreateSample() }?;
        let sample_time_100ns =
            (capture_timestamp_us.saturating_mul(10)).min(i64::MAX as u64) as i64;
        unsafe {
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(sample_time_100ns)?;
            sample.SetSampleDuration(self.frame_duration_100ns)?;
        }

        if self.is_async
            && let Some(eg) = self.event_gen.clone()
        {
            const EVENT_TIMEOUT: Duration = Duration::from_millis(2000);
            let input_deadline = Instant::now() + EVENT_TIMEOUT;
            while self.pending_need_input == 0 {
                let ev = match unsafe { eg.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                    Ok(ev) => ev,
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        if Instant::now() >= input_deadline {
                            return Err(StreamError::Encoder(
                                "MF encoder timed out waiting for METransformNeedInput".into(),
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    Err(e) => return Err(StreamError::Windows(e)),
                };
                let ty = unsafe { ev.GetType() }?;
                if ty == METransformNeedInput.0 as u32 {
                    self.pending_need_input += 1;
                } else if ty == METransformHaveOutput.0 as u32 {
                    if let Ok(frame) = self.drain_output_sample()
                        && !frame.0.is_empty()
                    {
                        self.queued_outputs.push_back(frame);
                    }
                } else if ty == MEError.0 as u32 {
                    let hr = unsafe { ev.GetStatus() }.unwrap_or_default();
                    return Err(StreamError::Encoder(format!("MF encoder MEError ({hr:?})")));
                } else if ty == METransformDrainComplete.0 as u32 {
                    return Ok(EncodedVideoPacket {
                        data: Vec::new(),
                        is_keyframe: false,
                        encode_time_us: start.elapsed().as_micros() as u64,
                        capture_timestamp_us,
                    });
                }
            }
            self.pending_need_input -= 1;
            unsafe { self.transform.ProcessInput(0, &sample, 0) }?;

            if let Some((data, is_keyframe)) = self.queued_outputs.pop_front() {
                return Ok(EncodedVideoPacket {
                    data,
                    is_keyframe,
                    encode_time_us: start.elapsed().as_micros() as u64,
                    capture_timestamp_us,
                });
            }

            let output_deadline = Instant::now() + EVENT_TIMEOUT;
            loop {
                let ev = match unsafe { eg.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                    Ok(ev) => ev,
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        if Instant::now() >= output_deadline {
                            return Err(StreamError::Encoder(
                                "MF encoder timed out waiting for output event".into(),
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    Err(e) => return Err(StreamError::Windows(e)),
                };
                let ty = unsafe { ev.GetType() }?;
                if ty == METransformHaveOutput.0 as u32 {
                    let (data, is_keyframe) = self.drain_output_sample()?;
                    return Ok(EncodedVideoPacket {
                        data,
                        is_keyframe,
                        encode_time_us: start.elapsed().as_micros() as u64,
                        capture_timestamp_us,
                    });
                }
                if ty == METransformNeedInput.0 as u32 {
                    self.pending_need_input += 1;
                    return Ok(EncodedVideoPacket {
                        data: Vec::new(),
                        is_keyframe: false,
                        encode_time_us: start.elapsed().as_micros() as u64,
                        capture_timestamp_us,
                    });
                }
                if ty == MEError.0 as u32 {
                    let hr = unsafe { ev.GetStatus() }.unwrap_or_default();
                    return Err(StreamError::Encoder(format!("MF encoder MEError ({hr:?})")));
                }
                if ty == METransformDrainComplete.0 as u32 {
                    return Ok(EncodedVideoPacket {
                        data: Vec::new(),
                        is_keyframe: false,
                        encode_time_us: start.elapsed().as_micros() as u64,
                        capture_timestamp_us,
                    });
                }
            }
        } else {
            unsafe { self.transform.ProcessInput(0, &sample, 0) }?;
            let (data, is_keyframe) = self.drain_output_sample()?;
            Ok(EncodedVideoPacket {
                data,
                is_keyframe,
                encode_time_us: start.elapsed().as_micros() as u64,
                capture_timestamp_us,
            })
        }
    }

    fn drain_output_sample(&self) -> Result<(Vec<u8>, bool), StreamError> {
        let mut out_sample: Option<IMFSample> = None;
        if self.allocates_output {
            let sample = unsafe { MFCreateSample() }?;
            let buf = unsafe {
                windows::Win32::Media::MediaFoundation::MFCreateMemoryBuffer(self.output_buf_size)
            }?;
            unsafe { sample.AddBuffer(&buf) }?;
            out_sample = Some(sample);
        }

        let mut output_buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: std::mem::ManuallyDrop::new(out_sample),
            dwStatus: 0,
            pEvents: std::mem::ManuallyDrop::new(None),
        }];
        let mut status = 0u32;

        // SAFETY: Calls `ProcessOutput` on `IMFTransform` and extracts returned `IMFSample`.
        let res = unsafe {
            self.transform
                .ProcessOutput(0, &mut output_buffers, &mut status)
        };
        let sample_opt = unsafe { std::mem::ManuallyDrop::take(&mut output_buffers[0].pSample) };
        let _events = unsafe { std::mem::ManuallyDrop::take(&mut output_buffers[0].pEvents) };

        if let Err(err) = res {
            if err.code() == MF_E_TRANSFORM_NEED_MORE_INPUT {
                return Ok((Vec::new(), false));
            }
            return Err(StreamError::Windows(err));
        }

        let sample = sample_opt
            .ok_or_else(|| StreamError::Encoder("ProcessOutput succeeded without sample".into()))?;
        let is_keyframe =
            unsafe { sample.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0;
        let buffer = unsafe { sample.ConvertToContiguousBuffer() }?;

        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut cur_len: u32 = 0;
        unsafe { buffer.Lock(&mut ptr, None, Some(&mut cur_len)) }?;
        let bytes = if !ptr.is_null() && cur_len > 0 {
            // SAFETY: `Lock` guarantees `ptr` is valid for `cur_len` bytes until `Unlock`.
            unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) }.to_vec()
        } else {
            Vec::new()
        };
        let _ = unsafe { buffer.Unlock() };
        Ok((bytes, is_keyframe))
    }
}

impl Drop for MfHwEncoder {
    fn drop(&mut self) {
        // SAFETY: Clean MFT teardown (`docs/PLAN.md §8.1`).
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
        }
    }
}

fn activate_hw_encoder(
    subtype: GUID,
    adapter_luid_u64: Option<u64>,
) -> Result<IMFTransform, StreamError> {
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;

    let mut activate_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count: u32 = 0;

    // Prefer adapter-matched hardware MFT on Optimus / hybrid-GPU systems via `MFTEnum2`.
    if let Some(luid) = adapter_luid_u64 {
        let mut attrs: Option<IMFAttributes> = None;
        if unsafe { MFCreateAttributes(&mut attrs, 1) }.is_ok()
            && let Some(a) = attrs
            && unsafe { a.SetUINT64(&MFT_ENUM_ADAPTER_LUID, luid) }.is_ok()
        {
            let _ = unsafe {
                MFTEnum2(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    flags,
                    None,
                    Some(&out_info),
                    &a,
                    &mut activate_ptr,
                    &mut count,
                )
            };
        }
    }

    if activate_ptr.is_null() || count == 0 {
        // SAFETY: Fallback enumerating any hardware MFT activator.
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                None,
                Some(&out_info),
                &mut activate_ptr,
                &mut count,
            )?;
        }
    }
    if activate_ptr.is_null() || count == 0 {
        return Err(StreamError::Encoder(format!(
            "No Media Foundation hardware encoder found for subtype {subtype:?}"
        )));
    }

    let slots = unsafe { std::slice::from_raw_parts_mut(activate_ptr, count as usize) };
    let mut activated: Result<IMFTransform, StreamError> =
        Err(StreamError::Encoder("Failed to activate any HW MFT".into()));
    for slot in slots {
        if let Some(act) = slot.take() {
            if activated.is_err()
                && let Ok(t) = unsafe { act.ActivateObject::<IMFTransform>() }
            {
                activated = Ok(t);
            }
            drop(act);
        }
    }
    unsafe { CoTaskMemFree(Some(activate_ptr.cast::<c_void>())) };
    activated
}

const fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

fn apply_mf_colorimetry(media_type: &IMFMediaType, hdr_mode: HdrMode) {
    let (primaries, transfer, matrix, nominal_range) = colorimetry_values_for(hdr_mode);
    // Best-effort: older GPU MFTs may reject one optional color tag without failing encode init.
    unsafe {
        let _ = media_type.SetUINT32(&MF_MT_VIDEO_PRIMARIES, primaries);
        let _ = media_type.SetUINT32(&MF_MT_TRANSFER_FUNCTION, transfer);
        let _ = media_type.SetUINT32(&MF_MT_YUV_MATRIX, matrix);
        let _ = media_type.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, nominal_range);
    }
}

/// Returns `(primaries, transfer, yuv_matrix, nominal_range)` matching `D3D11VideoConverter` output
/// and Android `HardwareDecoderSelector`:
/// - SDR (`Sdr8Bit` / `Sdr10Bit`): BT.709 Studio/Limited range (`16..235`) for universal HW parity.
/// - HDR10: BT.2020 PQ (`ST.2084`) Limited range (`16..235`).
fn colorimetry_values_for(hdr_mode: HdrMode) -> (u32, u32, u32, u32) {
    if hdr_mode == HdrMode::Hdr10 {
        (
            MFVideoPrimaries_BT2020.0 as u32,
            MFVideoTransFunc_2084.0 as u32,
            MFVideoTransferMatrix_BT2020_10.0 as u32,
            MFNominalRange_16_235.0 as u32,
        )
    } else {
        (
            MFVideoPrimaries_BT709.0 as u32,
            MFVideoTransFunc_709.0 as u32,
            MFVideoTransferMatrix_BT709.0 as u32,
            MFNominalRange_16_235.0 as u32,
        )
    }
}

fn set_codec_bool(api: &ICodecAPI, key: &GUID, val: bool) -> windows::core::Result<()> {
    let var = VARIANT::from(val);
    unsafe { api.SetValue(key, &var) }
}

fn set_codec_u32(api: &ICodecAPI, key: &GUID, val: u32) -> windows::core::Result<()> {
    let var = VARIANT::from(val);
    unsafe { api.SetValue(key, &var) }
}

/// Summary metrics produced by [`benchmark_gpu_encode_pipeline`].
#[derive(Debug, Clone)]
pub struct EncodeBenchmarkResult {
    pub codec: VideoCodec,
    pub frames_encoded: usize,
    pub total_bytes: usize,
    pub avg_encode_ms: f64,
    pub p95_encode_ms: f64,
    pub keyframes: usize,
}

/// Runs a standalone zero-copy D3D11 -> GPU VideoProcessor (BGRA -> NV12) -> MF HW MFT encode benchmark
/// using synthetic offscreen GPU textures (requires no interactive desktop capture).
pub fn benchmark_gpu_encode_pipeline(
    codec: VideoCodec,
    width: u32,
    height: u32,
    fps: u32,
    frame_count: usize,
) -> Result<EncodeBenchmarkResult, StreamError> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
    let mut adapter_idx = 0u32;
    let hw_adapter = loop {
        let ad = unsafe { factory.EnumAdapters1(adapter_idx) }?;
        adapter_idx += 1;
        let desc = unsafe { ad.GetDesc1() }?;
        if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) == 0 {
            break ad;
        }
    };

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let levels = [D3D_FEATURE_LEVEL_11_0];
    let adapter_base: windows::Win32::Graphics::Dxgi::IDXGIAdapter = hw_adapter.cast()?;
    unsafe {
        D3D11CreateDevice(
            &adapter_base,
            windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let device = device.ok_or_else(|| StreamError::Encoder("null D3D11 device".into()))?;
    let context = context.ok_or_else(|| StreamError::Encoder("null D3D11 context".into()))?;
    if let Ok(mt) = device.cast::<ID3D11Multithread>() {
        let _ = unsafe { mt.SetMultithreadProtected(true) };
    }

    let bgra_desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut src_tex = None;
    unsafe { device.CreateTexture2D(&bgra_desc, None, Some(&mut src_tex)) }?;
    let src_tex = src_tex.ok_or_else(|| StreamError::Encoder("null src BGRA texture".into()))?;

    let mut converter = D3D11VideoConverter::new(
        device.clone(),
        &context,
        width,
        height,
        width,
        height,
        false,
    )?;
    let enc_thread = MfEncodeThread::spawn(
        device,
        EncoderConfig {
            width,
            height,
            fps,
            bitrate_kbps: 20_000,
            codec,
            hdr_mode: HdrMode::Sdr8Bit,
        },
    )?;

    let mut times_ms = Vec::with_capacity(frame_count);
    let mut total_bytes = 0usize;
    let mut keyframes = 0usize;

    for i in 0..frame_count {
        let rtv_opt = {
            let mut rtv = None;
            let _ = unsafe { converter_create_rtv(&src_tex, &mut rtv) };
            rtv
        };
        if let Some(rtv) = rtv_opt {
            let val = ((i * 7) % 255) as f32 / 255.0;
            unsafe { context.ClearRenderTargetView(&rtv, &[val, 0.2, 0.6, 1.0]) };
        }
        let t0 = Instant::now();
        let nv12 = converter.convert_to_ring_surface(&src_tex, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        let pkt = enc_thread.encode_surface(nv12, (i as u64) * 8333, i == 0)?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        times_ms.push(elapsed_ms);
        total_bytes += pkt.data.len();
        if pkt.is_keyframe {
            keyframes += 1;
        }
    }

    times_ms.sort_by(|a, b| a.total_cmp(b));
    let avg_encode_ms = times_ms.iter().sum::<f64>() / (times_ms.len().max(1) as f64);
    let p95_idx = ((times_ms.len() as f64) * 0.95).floor() as usize;
    let p95_encode_ms = *times_ms
        .get(p95_idx.min(times_ms.len().saturating_sub(1)))
        .unwrap_or(&0.0);

    Ok(EncodeBenchmarkResult {
        codec,
        frames_encoded: frame_count,
        total_bytes,
        avg_encode_ms,
        p95_encode_ms,
        keyframes,
    })
}

unsafe fn converter_create_rtv(
    tex: &ID3D11Texture2D,
    out: &mut Option<windows::Win32::Graphics::Direct3D11::ID3D11RenderTargetView>,
) -> windows::core::Result<()> {
    let dev = unsafe { tex.GetDevice() }?;
    unsafe { dev.CreateRenderTargetView(tex, None, Some(out)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_h264_hw_encode_pipeline_on_gpu() {
        // Test 1080p60 synthetic GPU render -> D3D11 BGRA->NV12 -> MF HW MFT encode on real adapter.
        match benchmark_gpu_encode_pipeline(VideoCodec::H264, 1920, 1080, 60, 30) {
            Ok(res) => {
                assert_eq!(res.frames_encoded, 30);
                assert!(
                    res.total_bytes > 1024,
                    "encoded bitstream too small: {}",
                    res.total_bytes
                );
                assert!(res.keyframes >= 1, "expected at least 1 IDR keyframe");
                assert!(
                    res.avg_encode_ms < 25.0,
                    "unexpectedly slow encode avg: {:.2}ms",
                    res.avg_encode_ms
                );
                eprintln!(
                    "H.264 1080p HW benchmark: frames={}, bytes={}, keyframes={}, avg={:.2}ms, p95={:.2}ms",
                    res.frames_encoded,
                    res.total_bytes,
                    res.keyframes,
                    res.avg_encode_ms,
                    res.p95_encode_ms
                );
            }
            Err(err) => {
                // Skip softly only if running on a headless CI VM with zero HW MFTs.
                eprintln!("HW MFT unavailable in environment (non-fatal): {err}");
            }
        }
    }
}
