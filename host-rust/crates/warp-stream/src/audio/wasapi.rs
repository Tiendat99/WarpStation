//! WASAPI 3-tier game audio capture and FOCUS Mode audio-first isolation (`PLAN.md §4.4`).
//!
//! Capture priority tiers:
//! 1. **Tier 1 (Preferred)**: Win10 21H2+ / Win11 Application Loopback (`VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`)
//!    isolating the launched game PID tree without disturbing local speakers.
//! 2. **Tier 2 (Audio-First Fallback)**: Temporarily switches the Windows default render endpoint
//!    to `Steam Streaming Speakers` (`AudioIsolationGuard`) and captures it via loopback.
//! 3. **Tier 3 (General Fallback)**: Captures the host default render endpoint in WASAPI loopback mode.

use std::ffi::c_void;
use std::ptr;

use warp_win::watchdog::{get_default_audio_endpoint_id, set_default_audio_endpoint_by_id};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, ActivateAudioInterfaceAsync,
    DEVICE_STATE_ACTIVE, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::core::{HSTRING, Interface, PCWSTR, PROPVARIANT, implement};

use crate::StreamError;
use crate::audio::opus::{OPUS_CHANNELS, OPUS_FRAME_INTERLEAVED_SAMPLES, OPUS_SAMPLE_RATE};

/// Selected WASAPI capture tier active for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCaptureTier {
    /// Win10 21H2+ / Win11 per-process loopback.
    ProcessLoopback { pid: u32 },
    /// `Steam Streaming Speakers` virtual endpoint loopback + host mute isolation.
    SteamStreamingSpeakers,
    /// Host default render endpoint loopback.
    HostDefaultLoopback,
}

/// Capturer target selector passed to [`WasapiLoopbackCapturer::open`].
#[derive(Debug, Clone)]
pub enum WasapiCaptureRequest {
    /// Attempt Tier 1 process loopback on `pid`, falling back automatically to Tier 2/3.
    PreferProcessLoopback {
        pid: u32,
        audio_first_isolation: bool,
    },
    /// Attempt Tier 2 `Steam Streaming Speakers` (with isolation), else Tier 3 default loopback.
    PreferIsolatedEndpoint { audio_first_isolation: bool },
}

/// Discovered Windows active render endpoint metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub friendly_name: String,
    pub is_steam_streaming_speakers: bool,
}

struct ComScope(bool);

impl ComScope {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Enumerates active WASAPI render endpoints to detect `Steam Streaming Speakers`.
pub fn list_active_render_endpoints() -> Result<Vec<AudioEndpointInfo>, StreamError> {
    let _com = ComScope::init();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| StreamError::Wasapi(format!("MMDeviceEnumerator: {e}")))?;
        let collection = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(|e| StreamError::Wasapi(format!("EnumAudioEndpoints: {e}")))?;
        let count = collection
            .GetCount()
            .map_err(|e| StreamError::Wasapi(format!("GetCount: {e}")))?;
        let mut out = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let Ok(dev) = collection.Item(idx) else {
                continue;
            };
            let id = read_device_id(&dev).unwrap_or_default();
            let friendly_name = read_friendly_name(&dev).unwrap_or_default();
            let is_steam_streaming_speakers = friendly_name
                .to_ascii_lowercase()
                .contains("steam streaming speakers");
            out.push(AudioEndpointInfo {
                id,
                friendly_name,
                is_steam_streaming_speakers,
            });
        }
        Ok(out)
    }
}

/// Finds the active `Steam Streaming Speakers` endpoint ID if installed.
pub fn find_steam_streaming_speakers_id() -> Option<String> {
    list_active_render_endpoints()
        .ok()?
        .into_iter()
        .find(|e| e.is_steam_streaming_speakers)
        .map(|e| e.id)
}

unsafe fn read_device_id(dev: &IMMDevice) -> Option<String> {
    let raw = unsafe { dev.GetId().ok()? };
    let s = unsafe { raw.to_string().ok() };
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    s
}

unsafe fn read_friendly_name(dev: &IMMDevice) -> Option<String> {
    let store = unsafe { dev.OpenPropertyStore(STGM_READ).ok()? };
    let val: PROPVARIANT = unsafe { store.GetValue(&PKEY_Device_FriendlyName).ok()? };
    let s = val.to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// RAII guard that switches the default Windows audio output to `Steam Streaming Speakers`
/// during a stream and restores the previous default endpoint on drop.
#[derive(Debug)]
pub struct AudioIsolationGuard {
    previous_default_id: Option<String>,
    isolated_id: Option<String>,
    restored: bool,
}

impl AudioIsolationGuard {
    /// Activates audio-first isolation if enabled and `Steam Streaming Speakers` is present.
    pub fn activate(enabled: bool) -> Self {
        if !enabled {
            return Self {
                previous_default_id: None,
                isolated_id: None,
                restored: true,
            };
        }
        let Some(steam_id) = find_steam_streaming_speakers_id() else {
            return Self {
                previous_default_id: None,
                isolated_id: None,
                restored: true,
            };
        };
        let previous = get_default_audio_endpoint_id();
        if previous.as_deref() == Some(steam_id.as_str()) {
            return Self {
                previous_default_id: previous,
                isolated_id: Some(steam_id),
                restored: true,
            };
        }
        if set_default_audio_endpoint_by_id(&steam_id).is_ok() {
            Self {
                previous_default_id: previous,
                isolated_id: Some(steam_id),
                restored: false,
            }
        } else {
            Self {
                previous_default_id: None,
                isolated_id: None,
                restored: true,
            }
        }
    }

    /// Returns the previous default endpoint ID if isolation switched endpoints.
    #[must_use]
    pub fn previous_default_id(&self) -> Option<&str> {
        self.previous_default_id.as_deref()
    }

    /// Returns the isolated endpoint ID (`Steam Streaming Speakers`) if active.
    #[must_use]
    pub fn isolated_id(&self) -> Option<&str> {
        self.isolated_id.as_deref()
    }

    /// Explicitly restores the original Windows default audio endpoint.
    pub fn restore(&mut self) {
        if self.restored {
            return;
        }
        if let Some(prev) = &self.previous_default_id {
            let _ = set_default_audio_endpoint_by_id(prev);
        }
        self.restored = true;
    }
}

impl Drop for AudioIsolationGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Raw Win10/11 `AUDIOCLIENT_ACTIVATION_PARAMS` layout compatible with `ActivateAudioInterfaceAsync`.
#[repr(C)]
struct RawProcessLoopbackParams {
    target_process_id: u32,
    process_loopback_mode: u32,
}

#[repr(C)]
struct RawAudioClientActivationParams {
    activation_type: u32,
    process_loopback_params: RawProcessLoopbackParams,
}

const AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK: u32 = 1;
const PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE: u32 = 0;

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ActivationCompletion {
    event: HANDLE,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationCompletion_Impl {
    fn ActivateCompleted(
        &self,
        _activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        unsafe {
            let _ = SetEvent(self.event);
        }
        Ok(())
    }
}

/// Live WASAPI loopback capturer producing normalized 48 kHz stereo `f32` frames (`480` samples/ch = 10 ms).
pub struct WasapiLoopbackCapturer {
    tier: AudioCaptureTier,
    audio_client: IAudioClient,
    capture_client: IAudioCaptureClient,
    sample_event: HANDLE,
    mix_sample_rate: u32,
    mix_channels: u16,
    is_float: bool,
    bits_per_sample: u16,
    pcm_accum: Vec<f32>,
    _isolation: Option<AudioIsolationGuard>,
    _com: ComScope,
}

impl WasapiLoopbackCapturer {
    /// Opens a WASAPI loopback stream following Tier 1 -> Tier 2 -> Tier 3 priority.
    pub fn open(request: WasapiCaptureRequest) -> Result<Self, StreamError> {
        let com = ComScope::init();
        match request {
            WasapiCaptureRequest::PreferProcessLoopback {
                pid,
                audio_first_isolation,
            } => {
                if let Ok(capturer) = Self::open_process_loopback(pid) {
                    return Ok(capturer);
                }
                Self::open_endpoint_tier(audio_first_isolation, com)
            }
            WasapiCaptureRequest::PreferIsolatedEndpoint {
                audio_first_isolation,
            } => Self::open_endpoint_tier(audio_first_isolation, com),
        }
    }

    fn open_process_loopback(pid: u32) -> Result<Self, StreamError> {
        if pid == 0 {
            return Err(StreamError::Wasapi(
                "pid=0 invalid for process loopback".into(),
            ));
        }
        let com = ComScope::init();
        unsafe {
            let event = CreateEventW(None, false, false, None)
                .map_err(|e| StreamError::Wasapi(format!("CreateEventW: {e}")))?;
            let completion: IActivateAudioInterfaceCompletionHandler =
                ActivationCompletion { event }.into();

            let mut params = RawAudioClientActivationParams {
                activation_type: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                process_loopback_params: RawProcessLoopbackParams {
                    target_process_id: pid,
                    process_loopback_mode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            };

            // Construct raw `VT_BLOB` (`65`) pointing at `RawAudioClientActivationParams` via `ManuallyDrop`
            // so `PROPVARIANT::drop()` never invokes `CoTaskMemFree` on stack-owned `params`.
            let mut prop = std::mem::ManuallyDrop::new(PROPVARIANT::default());
            #[repr(C)]
            struct PropBlob {
                vt: u16,
                r1: u16,
                r2: u16,
                r3: u16,
                cb_size: u32,
                p_blob_data: *mut u8,
            }
            let blob_ptr = (&mut *prop as *mut PROPVARIANT).cast::<PropBlob>();
            (*blob_ptr).vt = 65; // VT_BLOB
            (*blob_ptr).cb_size = std::mem::size_of::<RawAudioClientActivationParams>() as u32;
            (*blob_ptr).p_blob_data = (&mut params as *mut RawAudioClientActivationParams).cast();

            let op = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*prop as *const PROPVARIANT),
                &completion,
            );

            let op = match op {
                Ok(op) => op,
                Err(e) => {
                    let _ = CloseHandle(event);
                    return Err(StreamError::Wasapi(format!(
                        "ActivateAudioInterfaceAsync: {e}"
                    )));
                }
            };

            let wait = WaitForSingleObject(event, 1500);
            let _ = CloseHandle(event);
            if wait != WAIT_OBJECT_0 {
                return Err(StreamError::Wasapi(
                    "ActivateAudioInterfaceAsync timed out".into(),
                ));
            }

            let mut activate_hr = windows::core::HRESULT(0);
            let mut unknown = None;
            op.GetActivateResult(&mut activate_hr, &mut unknown)
                .map_err(|e| StreamError::Wasapi(format!("GetActivateResult: {e}")))?;
            activate_hr
                .ok()
                .map_err(|e| StreamError::Wasapi(format!("process loopback HR: {e}")))?;
            let audio_client: IAudioClient = unknown
                .ok_or_else(|| StreamError::Wasapi("null IAudioClient".into()))?
                .cast()
                .map_err(|e| StreamError::Wasapi(format!("cast IAudioClient: {e}")))?;

            // Process loopback expects caller-supplied PCM format (`48 kHz 16-bit/float stereo`).
            let wf = WAVEFORMATEX {
                wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
                nChannels: OPUS_CHANNELS as u16,
                nSamplesPerSec: OPUS_SAMPLE_RATE,
                nAvgBytesPerSec: OPUS_SAMPLE_RATE * (OPUS_CHANNELS as u32) * 4,
                nBlockAlign: (OPUS_CHANNELS as u16) * 4,
                wBitsPerSample: 32,
                cbSize: 0,
            };

            Self::init_client(
                audio_client,
                &wf,
                true,
                AudioCaptureTier::ProcessLoopback { pid },
                None,
                com,
            )
        }
    }

    fn open_endpoint_tier(audio_first_isolation: bool, com: ComScope) -> Result<Self, StreamError> {
        let isolation = AudioIsolationGuard::activate(audio_first_isolation);
        let isolated_steam = isolation.isolated_id().is_some();

        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| StreamError::Wasapi(format!("MMDeviceEnumerator: {e}")))?;
            let device = if let Some(id) = isolation.isolated_id() {
                enumerator
                    .GetDevice(PCWSTR(HSTRING::from(id).as_ptr()))
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
            } else {
                enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
            }
            .map_err(|e| StreamError::Wasapi(format!("GetDefaultAudioEndpoint: {e}")))?;

            let audio_client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| StreamError::Wasapi(format!("Activate IAudioClient: {e}")))?;
            let mix_ptr = audio_client
                .GetMixFormat()
                .map_err(|e| StreamError::Wasapi(format!("GetMixFormat: {e}")))?;
            let wf = *mix_ptr;
            let is_float = wf.wFormatTag == 3 || wf.wFormatTag == 0xFFFE;

            let tier = if isolated_steam {
                AudioCaptureTier::SteamStreamingSpeakers
            } else {
                AudioCaptureTier::HostDefaultLoopback
            };

            let res =
                Self::init_client(audio_client, mix_ptr, is_float, tier, Some(isolation), com);
            CoTaskMemFree(Some(mix_ptr.cast()));
            res
        }
    }

    unsafe fn init_client(
        audio_client: IAudioClient,
        wf: *const WAVEFORMATEX,
        is_float: bool,
        tier: AudioCaptureTier,
        isolation: Option<AudioIsolationGuard>,
        com: ComScope,
    ) -> Result<Self, StreamError> {
        unsafe {
            // 20 ms shared buffer in 100ns units (`200_000`) for resilient event wakeup.
            let buffer_duration_100ns = 200_000_i64;
            audio_client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    buffer_duration_100ns,
                    0,
                    wf,
                    None,
                )
                .map_err(|e| StreamError::Wasapi(format!("IAudioClient::Initialize: {e}")))?;

            let event = CreateEventW(None, false, false, None)
                .map_err(|e| StreamError::Wasapi(format!("CreateEventW: {e}")))?;
            audio_client
                .SetEventHandle(event)
                .map_err(|e| StreamError::Wasapi(format!("SetEventHandle: {e}")))?;
            let capture_client: IAudioCaptureClient = audio_client
                .GetService()
                .map_err(|e| StreamError::Wasapi(format!("GetService IAudioCaptureClient: {e}")))?;
            audio_client
                .Start()
                .map_err(|e| StreamError::Wasapi(format!("IAudioClient::Start: {e}")))?;

            let wf_ref = &*wf;
            Ok(Self {
                tier,
                audio_client,
                capture_client,
                sample_event: event,
                mix_sample_rate: wf_ref.nSamplesPerSec,
                mix_channels: wf_ref.nChannels,
                is_float,
                bits_per_sample: wf_ref.wBitsPerSample,
                pcm_accum: Vec::with_capacity(OPUS_FRAME_INTERLEAVED_SAMPLES * 4),
                _isolation: isolation,
                _com: com,
            })
        }
    }

    /// Returns the active WASAPI capture tier.
    #[must_use]
    pub const fn tier(&self) -> AudioCaptureTier {
        self.tier
    }

    /// Waits up to `timeout_ms` for a WASAPI packet and returns complete 10 ms stereo 48 kHz frames (`960` f32 samples each).
    ///
    /// On timeout without device invalidation, produces a single 10 ms silent frame so the client audio ring stays unbroken.
    pub fn read_10ms_frames(&mut self, timeout_ms: u32) -> Result<Vec<Vec<f32>>, StreamError> {
        let wait = unsafe { WaitForSingleObject(self.sample_event, timeout_ms) };
        if wait == WAIT_TIMEOUT {
            if self.pcm_accum.len() < OPUS_FRAME_INTERLEAVED_SAMPLES {
                return Ok(vec![vec![0.0_f32; OPUS_FRAME_INTERLEAVED_SAMPLES]]);
            }
        } else if wait != WAIT_OBJECT_0 {
            return Err(StreamError::Wasapi(format!(
                "WaitForSingleObject returned {wait:?}"
            )));
        }

        loop {
            let packet_len = match unsafe { self.capture_client.GetNextPacketSize() } {
                Ok(n) => n,
                Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                    return Err(StreamError::Wasapi(
                        "WASAPI audio device invalidated".into(),
                    ));
                }
                Err(e) => return Err(StreamError::Wasapi(format!("GetNextPacketSize: {e}"))),
            };
            if packet_len == 0 {
                break;
            }

            let mut data_ptr: *mut u8 = ptr::null_mut();
            let mut frames_available: u32 = 0;
            let mut flags: u32 = 0;
            unsafe {
                self.capture_client
                    .GetBuffer(&mut data_ptr, &mut frames_available, &mut flags, None, None)
                    .map_err(|e| StreamError::Wasapi(format!("GetBuffer: {e}")))?;
            }

            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null() {
                let silent_frames = resample_silent_count(frames_available, self.mix_sample_rate);
                self.pcm_accum.resize(
                    self.pcm_accum.len() + silent_frames * OPUS_CHANNELS,
                    0.0_f32,
                );
            } else {
                append_normalized_stereo_48k(
                    data_ptr.cast::<c_void>(),
                    frames_available as usize,
                    self.mix_sample_rate,
                    self.mix_channels as usize,
                    self.is_float,
                    self.bits_per_sample,
                    &mut self.pcm_accum,
                );
            }

            unsafe {
                self.capture_client
                    .ReleaseBuffer(frames_available)
                    .map_err(|e| StreamError::Wasapi(format!("ReleaseBuffer: {e}")))?;
            }
        }

        let mut frames = Vec::new();
        while self.pcm_accum.len() >= OPUS_FRAME_INTERLEAVED_SAMPLES {
            let chunk: Vec<f32> = self
                .pcm_accum
                .drain(..OPUS_FRAME_INTERLEAVED_SAMPLES)
                .collect();
            frames.push(chunk);
        }
        Ok(frames)
    }
}

impl Drop for WasapiLoopbackCapturer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
            if !self.sample_event.is_invalid() {
                let _ = CloseHandle(self.sample_event);
            }
        }
    }
}

fn resample_silent_count(in_frames: u32, in_rate: u32) -> usize {
    if in_rate == 0 || in_rate == OPUS_SAMPLE_RATE {
        return in_frames as usize;
    }
    ((in_frames as u64 * OPUS_SAMPLE_RATE as u64) / in_rate as u64) as usize
}

fn append_normalized_stereo_48k(
    raw: *const c_void,
    in_frames: usize,
    in_rate: u32,
    channels: usize,
    is_float: bool,
    bits_per_sample: u16,
    out: &mut Vec<f32>,
) {
    if in_frames == 0 || channels == 0 {
        return;
    }

    let read_stereo = |frame_idx: usize| -> [f32; 2] {
        let base = frame_idx * channels;
        if is_float && bits_per_sample == 32 {
            let slice =
                unsafe { std::slice::from_raw_parts(raw.cast::<f32>(), in_frames * channels) };
            let l = slice[base].clamp(-1.0, 1.0);
            let r = if channels > 1 {
                slice[base + 1].clamp(-1.0, 1.0)
            } else {
                l
            };
            [l, r]
        } else if bits_per_sample == 16 {
            let slice =
                unsafe { std::slice::from_raw_parts(raw.cast::<i16>(), in_frames * channels) };
            let l = (slice[base] as f32) / 32768.0_f32;
            let r = if channels > 1 {
                (slice[base + 1] as f32) / 32768.0_f32
            } else {
                l
            };
            [l, r]
        } else {
            [0.0_f32, 0.0_f32]
        }
    };

    if in_rate == 0 || in_rate == OPUS_SAMPLE_RATE {
        out.reserve(in_frames * 2);
        for i in 0..in_frames {
            let [l, r] = read_stereo(i);
            out.push(l);
            out.push(r);
        }
        return;
    }

    let out_frames = ((in_frames as u64 * OPUS_SAMPLE_RATE as u64) / in_rate as u64) as usize;
    if out_frames == 0 {
        return;
    }
    let ratio = (in_frames as f64) / (out_frames as f64);
    out.reserve(out_frames * 2);
    for out_idx in 0..out_frames {
        let pos = (out_idx as f64) * ratio;
        let idx0 = (pos.floor() as usize).min(in_frames - 1);
        let idx1 = (idx0 + 1).min(in_frames - 1);
        let frac = (pos - idx0 as f64) as f32;
        let s0 = read_stereo(idx0);
        let s1 = read_stereo(idx1);
        out.push(s0[0] + (s1[0] - s0[0]) * frac);
        out.push(s0[1] + (s1[1] - s0[1]) * frac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_active_wasapi_render_endpoints_without_panicking() {
        let endpoints = list_active_render_endpoints().expect("enumerate WASAPI endpoints");
        // Verify enumeration succeeds cleanly; headless runners may have 0 active endpoints,
        // while interactive PCs expose Speakers / Steam Streaming Speakers.
        for ep in &endpoints {
            assert!(!ep.id.is_empty());
        }
    }

    #[test]
    fn resamples_pcm16_mono_to_stereo_48k() {
        let pcm = vec![16384_i16; 441]; // ~10ms @ 44.1kHz mono
        let mut out = Vec::new();
        append_normalized_stereo_48k(pcm.as_ptr().cast(), 441, 44_100, 1, false, 16, &mut out);
        assert_eq!(out.len(), 480 * 2);
        assert!((out[0] - 0.5_f32).abs() < 0.01);
    }
}
