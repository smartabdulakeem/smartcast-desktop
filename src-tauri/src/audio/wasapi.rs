use crate::audio::sfx::SAMPLE_RATE;
use crate::storage::settings::AudioMode;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

pub const CHUNK_FRAMES_20MS: usize = (SAMPLE_RATE as usize) / 50; // 960 frames @ 48 kHz
const MAX_RING_FRAMES: usize = (SAMPLE_RATE as usize) / 5; // 200 ms latency cap

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Converts raw WASAPI shared-mode audio bytes (IEEE float32 or Int16 PCM) into interleaved f32
/// samples normalized in `[-1.0, 1.0]`.
pub fn decode_wasapi_packet_to_f32(
    bytes: &[u8],
    channels: usize,
    bits_per_sample: u16,
    is_float: bool,
) -> Vec<f32> {
    if channels == 0 || bytes.is_empty() {
        return Vec::new();
    }

    if is_float && bits_per_sample == 32 {
        let count = bytes.len() / 4;
        let mut out = Vec::with_capacity(count);
        for chunk in bytes.chunks_exact(4) {
            let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            out.push(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
        }
        out
    } else if !is_float && bits_per_sample == 16 {
        let count = bytes.len() / 2;
        let mut out = Vec::with_capacity(count);
        for chunk in bytes.chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]);
            out.push((s as f32) / 32_768.0);
        }
        out
    } else if !is_float && bits_per_sample == 32 {
        let count = bytes.len() / 4;
        let mut out = Vec::with_capacity(count);
        for chunk in bytes.chunks_exact(4) {
            let s = i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            out.push((s as f32) / 2_147_483_648.0);
        }
        out
    } else {
        Vec::new()
    }
}

/// Downmixes interleaved f32 frames to mono and linearly resamples from `src_rate` to `dst_rate`
/// returning Int16 PCM.
pub fn resample_f32_to_mono_i16(
    interleaved: &[f32],
    src_channels: usize,
    src_rate: u32,
    dst_rate: u32,
) -> Vec<i16> {
    if src_channels == 0 || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    let src_frames = interleaved.len() / src_channels;
    if src_frames == 0 {
        return Vec::new();
    }

    let mut mono = Vec::with_capacity(src_frames);
    let inv_ch = 1.0 / src_channels as f32;
    for f in 0..src_frames {
        let base = f * src_channels;
        let mut sum = 0.0_f32;
        for c in 0..src_channels {
            sum += interleaved[base + c];
        }
        mono.push((sum * inv_ch).clamp(-1.0, 1.0));
    }

    if src_rate == dst_rate {
        return mono
            .into_iter()
            .map(|v| (v * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16)
            .collect();
    }

    let dst_frames = ((src_frames as u64 * dst_rate as u64) / src_rate as u64).max(1) as usize;
    let ratio = src_rate as f64 / dst_rate as f64;
    let mut out = Vec::with_capacity(dst_frames);
    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (pos - idx0 as f64) as f32;
        let v = mono[idx0] + (mono[idx1] - mono[idx0]) * frac;
        out.push((v * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16);
    }
    out
}

/// Converts interleaved f32 frames to stereo (preserving L/R when `>= 2` channels, or duplicating
/// mono) and linearly resamples from `src_rate` to `dst_rate`, returning interleaved stereo Int16.
pub fn resample_f32_to_stereo_i16(
    interleaved: &[f32],
    src_channels: usize,
    src_rate: u32,
    dst_rate: u32,
) -> Vec<i16> {
    if src_channels == 0 || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    let src_frames = interleaved.len() / src_channels;
    if src_frames == 0 {
        return Vec::new();
    }

    let mut stereo = Vec::with_capacity(src_frames * 2);
    for f in 0..src_frames {
        let base = f * src_channels;
        let l = interleaved[base].clamp(-1.0, 1.0);
        let r = if src_channels >= 2 {
            interleaved[base + 1].clamp(-1.0, 1.0)
        } else {
            l
        };
        stereo.push(l);
        stereo.push(r);
    }

    if src_rate == dst_rate {
        return stereo
            .into_iter()
            .map(|v| (v * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16)
            .collect();
    }

    let dst_frames = ((src_frames as u64 * dst_rate as u64) / src_rate as u64).max(1) as usize;
    let ratio = src_rate as f64 / dst_rate as f64;
    let mut out = Vec::with_capacity(dst_frames * 2);
    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (pos - idx0 as f64) as f32;
        let l = stereo[idx0 * 2] + (stereo[idx1 * 2] - stereo[idx0 * 2]) * frac;
        let r = stereo[idx0 * 2 + 1] + (stereo[idx1 * 2 + 1] - stereo[idx0 * 2 + 1]) * frac;
        out.push((l * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16);
        out.push((r * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16);
    }
    out
}

fn push_capped(ring: &Mutex<VecDeque<i16>>, samples: &[i16], max_samples: usize) {
    if samples.is_empty() {
        return;
    }
    if let Ok(mut guard) = ring.lock() {
        guard.extend(samples.iter().copied());
        if guard.len() > max_samples {
            let excess = guard.len() - max_samples;
            guard.drain(..excess);
        }
    }
}

fn drain_exact_or_zero(ring: &Mutex<VecDeque<i16>>, count: usize) -> Vec<i16> {
    let mut out = vec![0i16; count];
    if let Ok(mut guard) = ring.lock() {
        let available = guard.len().min(count);
        for slot in out.iter_mut().take(available) {
            if let Some(s) = guard.pop_front() {
                *slot = s;
            }
        }
    }
    out
}

/// Lists active Windows WASAPI capture microphones, sorted with the default microphone first.
pub fn list_capture_microphones() -> Vec<AudioDeviceInfo> {
    #[cfg(target_os = "windows")]
    {
        win_wasapi::list_capture_microphones_impl()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Plays synthesized 48 kHz mono Int16 SFX locally over the default Windows WASAPI render device
/// on a short-lived background thread (works even when not recording!).
pub fn play_sfx_local(samples: Vec<i16>, volume: f32) {
    if samples.is_empty() {
        return;
    }
    let gain = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if gain <= 0.0 {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        let _ = thread::Builder::new()
            .name("smartcast-sfx-play".to_string())
            .spawn(move || {
                let _ = win_wasapi::play_sfx_blocking(&samples, gain);
            });
    }
}

/// Background WASAPI microphone + desktop loopback capture pipeline producing 48 kHz Int16 buffers.
pub struct WasapiCapturePipeline {
    stop: Arc<AtomicBool>,
    loopback_active: Arc<AtomicBool>,
    mic_ring: Arc<Mutex<VecDeque<i16>>>,
    loopback_ring: Arc<Mutex<VecDeque<i16>>>,
    threads: Vec<JoinHandle<()>>,
}

impl WasapiCapturePipeline {
    pub fn start(
        mode: AudioMode,
        selected_mic_id: Option<String>,
        loopback_active: Arc<AtomicBool>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        loopback_active.store(false, Ordering::Release);
        let mic_ring = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_FRAMES)));
        let loopback_ring = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_FRAMES * 2)));
        let mut threads = Vec::new();

        let capture_mic = matches!(
            mode,
            AudioMode::MicOnly | AudioMode::MicSfx | AudioMode::MicInternalSfx
        );
        let capture_loopback = matches!(mode, AudioMode::InternalOnly | AudioMode::MicInternalSfx);

        #[cfg(target_os = "windows")]
        {
            if capture_mic {
                let stop_c = Arc::clone(&stop);
                let ring_c = Arc::clone(&mic_ring);
                let mic_id = selected_mic_id.filter(|s| !s.trim().is_empty());
                if let Ok(handle) = thread::Builder::new()
                    .name("smartcast-wasapi-mic".to_string())
                    .spawn(move || {
                        let _ = win_wasapi::run_capture_loop(
                            false,
                            mic_id.as_deref(),
                            stop_c,
                            ring_c,
                            None,
                            None,
                        );
                    })
                {
                    threads.push(handle);
                }
            }

            if capture_loopback {
                let stop_c = Arc::clone(&stop);
                let ring_c = Arc::clone(&loopback_ring);
                let lb_flag = Arc::clone(&loopback_active);
                let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<bool>(1);
                if let Ok(handle) = thread::Builder::new()
                    .name("smartcast-wasapi-loopback".to_string())
                    .spawn(move || {
                        let _ = win_wasapi::run_capture_loop(
                            true,
                            None,
                            stop_c,
                            ring_c,
                            Some(lb_flag),
                            Some(ready_tx),
                        );
                    })
                {
                    // Wait briefly for WASAPI loopback Start() confirmation so `loopback_active`
                    // is settled before recording begins and before the first `play_sfx` call.
                    let _ = ready_rx.recv_timeout(std::time::Duration::from_millis(250));
                    threads.push(handle);
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (capture_mic, capture_loopback, selected_mic_id);
        }

        Self {
            stop,
            loopback_active,
            mic_ring,
            loopback_ring,
            threads,
        }
    }

    pub fn is_loopback_active(&self) -> bool {
        self.loopback_active.load(Ordering::Acquire)
    }

    /// Drains one 20 ms tick (960 frames @ 48 kHz):
    /// returns `(mic_mono_960, loopback_stereo_1920)`.
    /// Zero-fills smoothly when loopback or mic is silent so A/V timing never stalls.
    pub fn drain_20ms_chunk(&self) -> (Vec<i16>, Vec<i16>) {
        let mic = drain_exact_or_zero(&self.mic_ring, CHUNK_FRAMES_20MS);
        let loopback = drain_exact_or_zero(&self.loopback_ring, CHUNK_FRAMES_20MS * 2);
        (mic, loopback)
    }

    /// Discards accumulated audio while paused so resuming starts cleanly with fresh audio.
    pub fn flush_buffers(&self) {
        if let Ok(mut g) = self.mic_ring.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.loopback_ring.lock() {
            g.clear();
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        self.loopback_active.store(false, Ordering::Release);
    }
}

impl Drop for WasapiCapturePipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(target_os = "windows")]
mod win_wasapi {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows::core::{GUID, PCWSTR, PWSTR};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IAudioRenderClient,
        IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE,
        WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
    };
    use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 0x0003;

    // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = {00000003-0000-0010-8000-00aa00389b71}
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
        GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

    // PKEY_Device_FriendlyName = {a45c254e-df1c-4efd-8020-67d146a850e0}, pid 14
    const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };

    struct ComGuard(bool);
    impl ComGuard {
        fn init_mta() -> Self {
            let ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            Self(ok)
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
        if pwstr.is_null() {
            return String::new();
        }
        let s = unsafe { pwstr.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
        s
    }

    fn parse_wave_format(fmt_ptr: *const WAVEFORMATEX) -> (usize, u32, u16, bool, usize) {
        unsafe {
            let wf = &*fmt_ptr;
            let channels = wf.nChannels as usize;
            let sample_rate = wf.nSamplesPerSec;
            let bits = wf.wBitsPerSample;
            let block_align = wf.nBlockAlign as usize;
            let is_float = if wf.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG {
                true
            } else if wf.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 {
                let ext = &*(fmt_ptr as *const WAVEFORMATEXTENSIBLE);
                let sub = std::ptr::addr_of!(ext.SubFormat).read_unaligned();
                sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            } else if wf.wFormatTag == WAVE_FORMAT_PCM as u16 {
                false
            } else {
                false
            };
            (channels, sample_rate, bits, is_float, block_align)
        }
    }

    pub fn list_capture_microphones_impl() -> Vec<AudioDeviceInfo> {
        let _com = ComGuard::init_mta();
        let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
            (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
        else {
            return Vec::new();
        };

        let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
            .ok()
            .and_then(|dev| unsafe { dev.GetId().ok() })
            .map(pwstr_to_string_and_free)
            .unwrap_or_default();

        let Ok(collection) =
            (unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) })
        else {
            return Vec::new();
        };

        let count = unsafe { collection.GetCount().unwrap_or(0) };
        let mut devices = Vec::with_capacity(count as usize);

        for i in 0..count {
            let Ok(device) = (unsafe { collection.Item(i) }) else {
                continue;
            };
            let id = unsafe { device.GetId().ok() }
                .map(pwstr_to_string_and_free)
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }

            let name = read_device_friendly_name(&device)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| format!("Microphone {}", i + 1));

            devices.push(AudioDeviceInfo {
                is_default: id == default_id,
                id,
                name,
            });
        }

        devices.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        devices
    }

    fn read_device_friendly_name(device: &IMMDevice) -> Option<String> {
        unsafe {
            let store: IPropertyStore = device.OpenPropertyStore(STGM_READ).ok()?;
            let mut prop = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
            let s = prop.to_string();
            let _ = PropVariantClear(&mut prop);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    }

    struct ActiveFlagGuard(Option<Arc<AtomicBool>>);
    impl Drop for ActiveFlagGuard {
        fn drop(&mut self) {
            if let Some(flag) = &self.0 {
                flag.store(false, Ordering::Release);
            }
        }
    }

    pub fn run_capture_loop(
        loopback: bool,
        device_id: Option<&str>,
        stop: Arc<AtomicBool>,
        ring: Arc<Mutex<VecDeque<i16>>>,
        active_flag: Option<Arc<AtomicBool>>,
        ready_tx: Option<std::sync::mpsc::SyncSender<bool>>,
    ) -> Result<(), String> {
        let _active_guard = ActiveFlagGuard(active_flag.clone());
        let _com = ComGuard::init_mta();
        let notify_err = |tx: &Option<std::sync::mpsc::SyncSender<bool>>| {
            if let Some(ch) = tx {
                let _ = ch.send(false);
            }
        };

        let enumerator: IMMDeviceEnumerator =
            match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(e) => e,
                Err(e) => {
                    notify_err(&ready_tx);
                    return Err(format!("MMDeviceEnumerator failed: {e}"));
                }
            };

        let device: IMMDevice = if loopback {
            match unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) } {
                Ok(d) => d,
                Err(e) => {
                    notify_err(&ready_tx);
                    return Err(format!("GetDefaultAudioEndpoint(render) failed: {e}"));
                }
            }
        } else if let Some(id) = device_id {
            let wide: Vec<u16> = std::ffi::OsStr::new(id)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            match unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }
                .or_else(|_| unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) })
            {
                Ok(d) => d,
                Err(e) => {
                    notify_err(&ready_tx);
                    return Err(format!("Failed to open capture mic: {e}"));
                }
            }
        } else {
            match unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) } {
                Ok(d) => d,
                Err(e) => {
                    notify_err(&ready_tx);
                    return Err(format!("GetDefaultAudioEndpoint(capture) failed: {e}"));
                }
            }
        };

        let audio_client: IAudioClient = match unsafe { device.Activate(CLSCTX_ALL, None) } {
            Ok(c) => c,
            Err(e) => {
                notify_err(&ready_tx);
                return Err(format!("IMMDevice::Activate(IAudioClient) failed: {e}"));
            }
        };

        let mix_fmt_ptr = match unsafe { audio_client.GetMixFormat() } {
            Ok(p) => p,
            Err(e) => {
                notify_err(&ready_tx);
                return Err(format!("IAudioClient::GetMixFormat failed: {e}"));
            }
        };
        let (channels, sample_rate, bits, is_float, block_align) = parse_wave_format(mix_fmt_ptr);

        let stream_flags = if loopback {
            AUDCLNT_STREAMFLAGS_LOOPBACK
        } else {
            0
        };
        let buffer_duration_100ns = 1_000_000i64; // 100 ms buffer

        let init_res = unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                buffer_duration_100ns,
                0,
                mix_fmt_ptr,
                None,
            )
        };
        unsafe { CoTaskMemFree(Some(mix_fmt_ptr as *const _)) };
        if let Err(e) = init_res {
            notify_err(&ready_tx);
            return Err(format!("IAudioClient::Initialize failed: {e}"));
        }

        let capture_client: IAudioCaptureClient = match unsafe { audio_client.GetService() } {
            Ok(c) => c,
            Err(e) => {
                notify_err(&ready_tx);
                return Err(format!(
                    "IAudioClient::GetService(IAudioCaptureClient) failed: {e}"
                ));
            }
        };

        if let Err(e) = unsafe { audio_client.Start() } {
            notify_err(&ready_tx);
            return Err(format!("IAudioClient::Start failed: {e}"));
        }

        if let Some(flag) = &active_flag {
            flag.store(true, Ordering::Release);
        }
        if let Some(ch) = &ready_tx {
            let _ = ch.send(true);
        }

        let max_samples = if loopback {
            MAX_RING_FRAMES * 2
        } else {
            MAX_RING_FRAMES
        };

        while !stop.load(Ordering::Acquire) {
            let mut packet_frames = unsafe { capture_client.GetNextPacketSize().unwrap_or(0) };
            if packet_frames == 0 {
                thread::sleep(Duration::from_millis(5));
                continue;
            }

            while packet_frames > 0 && !stop.load(Ordering::Acquire) {
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;

                let res = unsafe {
                    capture_client.GetBuffer(
                        &mut data_ptr,
                        &mut num_frames,
                        &mut flags,
                        None,
                        None,
                    )
                };
                if res.is_err() {
                    break;
                }

                if num_frames > 0 {
                    let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                    if is_silent || data_ptr.is_null() {
                        let out_frames = ((num_frames as u64 * SAMPLE_RATE as u64)
                            / sample_rate.max(1) as u64)
                            .max(1) as usize;
                        let silence = vec![0i16; if loopback { out_frames * 2 } else { out_frames }];
                        push_capped(&ring, &silence, max_samples);
                    } else {
                        let byte_len = (num_frames as usize) * block_align;
                        let bytes = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                        let f32_frames =
                            decode_wasapi_packet_to_f32(bytes, channels, bits, is_float);
                        let converted = if loopback {
                            resample_f32_to_stereo_i16(
                                &f32_frames,
                                channels,
                                sample_rate,
                                SAMPLE_RATE,
                            )
                        } else {
                            resample_f32_to_mono_i16(
                                &f32_frames,
                                channels,
                                sample_rate,
                                SAMPLE_RATE,
                            )
                        };
                        push_capped(&ring, &converted, max_samples);
                    }
                }

                let _ = unsafe { capture_client.ReleaseBuffer(num_frames) };
                packet_frames = unsafe { capture_client.GetNextPacketSize().unwrap_or(0) };
            }
        }

        let _ = unsafe { audio_client.Stop() };
        Ok(())
    }

    pub fn play_sfx_blocking(samples_48k_mono: &[i16], gain: f32) -> Result<(), String> {
        let _com = ComGuard::init_mta();
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;
        let device: IMMDevice = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| format!("GetDefaultAudioEndpoint(render) failed: {e}"))?;
        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| format!("Activate(IAudioClient) failed: {e}"))?;

        let mix_fmt_ptr = unsafe { audio_client.GetMixFormat() }
            .map_err(|e| format!("GetMixFormat failed: {e}"))?;
        let (channels, sample_rate, bits, is_float, block_align) = parse_wave_format(mix_fmt_ptr);

        // Resample 48 kHz mono SFX to device sample rate
        let dst_frames = ((samples_48k_mono.len() as u64 * sample_rate as u64)
            / SAMPLE_RATE as u64)
            .max(1) as usize;
        let buf_duration_100ns = ((dst_frames as i64 * 10_000_000) / sample_rate.max(1) as i64)
            .max(500_000)
            + 500_000;

        let init_res = unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                0,
                buf_duration_100ns,
                0,
                mix_fmt_ptr,
                None,
            )
        };
        unsafe { CoTaskMemFree(Some(mix_fmt_ptr as *const _)) };
        init_res.map_err(|e| format!("Render Initialize failed: {e}"))?;

        let buffer_frame_count = unsafe { audio_client.GetBufferSize() }
            .map_err(|e| format!("GetBufferSize failed: {e}"))? as usize;
        let render_client: IAudioRenderClient = unsafe { audio_client.GetService() }
            .map_err(|e| format!("GetService(IAudioRenderClient) failed: {e}"))?;

        let ratio = SAMPLE_RATE as f64 / sample_rate.max(1) as f64;
        let mut cursor = 0usize;
        let mut started = false;

        while cursor < dst_frames {
            let padding = unsafe { audio_client.GetCurrentPadding().unwrap_or(0) } as usize;
            let available = buffer_frame_count.saturating_sub(padding);
            if available == 0 {
                thread::sleep(Duration::from_millis(5));
                continue;
            }

            let to_write = available.min(dst_frames - cursor);
            let data_ptr = unsafe { render_client.GetBuffer(to_write as u32) }
                .map_err(|e| format!("Render GetBuffer failed: {e}"))?;

            let out_bytes =
                unsafe { std::slice::from_raw_parts_mut(data_ptr, to_write * block_align) };
            for i in 0..to_write {
                let pos = (cursor + i) as f64 * ratio;
                let idx0 = (pos.floor() as usize).min(samples_48k_mono.len() - 1);
                let idx1 = (idx0 + 1).min(samples_48k_mono.len() - 1);
                let frac = (pos - idx0 as f64) as f32;
                let s0 = samples_48k_mono[idx0] as f32 / 32_768.0;
                let s1 = samples_48k_mono[idx1] as f32 / 32_768.0;
                let sample = ((s0 + (s1 - s0) * frac) * gain).clamp(-1.0, 1.0);

                let frame_off = i * block_align;
                if is_float && bits == 32 {
                    let bytes = sample.to_le_bytes();
                    for ch in 0..channels {
                        let off = frame_off + ch * 4;
                        if off + 4 <= out_bytes.len() {
                            out_bytes[off..off + 4].copy_from_slice(&bytes);
                        }
                    }
                } else if !is_float && bits == 16 {
                    let v = (sample * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16;
                    let bytes = v.to_le_bytes();
                    for ch in 0..channels {
                        let off = frame_off + ch * 2;
                        if off + 2 <= out_bytes.len() {
                            out_bytes[off..off + 2].copy_from_slice(&bytes);
                        }
                    }
                }
            }

            let _ = unsafe { render_client.ReleaseBuffer(to_write as u32, 0) };
            cursor += to_write;

            if !started {
                let _ = unsafe { audio_client.Start() };
                started = true;
            }
        }

        // Wait for playback buffer to finish draining
        let play_ms = ((dst_frames as u64 * 1000) / sample_rate.max(1) as u64) + 30;
        thread::sleep(Duration::from_millis(play_ms.min(500)));
        let _ = unsafe { audio_client.Stop() };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wasapi_float_decode_and_resampling() {
        // 48 kHz stereo float32 -> mono & stereo i16
        let mut bytes = Vec::new();
        for _ in 0..48 {
            bytes.extend_from_slice(&0.5_f32.to_le_bytes());
            bytes.extend_from_slice(&(-0.5_f32).to_le_bytes());
        }
        let decoded = decode_wasapi_packet_to_f32(&bytes, 2, 32, true);
        assert_eq!(decoded.len(), 96);

        let mono = resample_f32_to_mono_i16(&decoded, 2, 48_000, 48_000);
        assert_eq!(mono.len(), 48);
        assert_eq!(mono[0], 0); // +0.5 and -0.5 cancel in mono sum

        let stereo = resample_f32_to_stereo_i16(&decoded, 2, 48_000, 48_000);
        assert_eq!(stereo.len(), 96);
        assert!(stereo[0] > 15_000 && stereo[1] < -15_000);

        // 44.1 kHz -> 48 kHz resampling length scales properly
        let resampled = resample_f32_to_mono_i16(&vec![0.25_f32; 441], 1, 44_100, 48_000);
        assert_eq!(resampled.len(), 480);

        // Live Windows WASAPI enumeration smoke check: never panics, valid IDs/names, <= 1 default
        let mics = list_capture_microphones();
        let default_count = mics.iter().filter(|m| m.is_default).count();
        assert!(default_count <= 1);
        for mic in &mics {
            assert!(!mic.id.is_empty());
            assert!(!mic.name.is_empty());
        }
    }
}
