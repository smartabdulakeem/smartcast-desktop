pub mod compositor;
pub mod encoder;
pub mod pause_clock;
pub mod region;
pub mod split_cam;
pub mod wgc;

use crate::audio::mixer::PcmAudioMixer;
use crate::audio::sfx::SAMPLE_RATE;
use crate::audio::wasapi::{WasapiCapturePipeline, CHUNK_FRAMES_20MS};
use crate::capture::compositor::{
    blend_stage_overlay_onto_window_bgra, composite_split_frame_bgra, compute_split_panes,
    resolve_react_output_dimensions,
};
use crate::capture::encoder::{blit_crop_letterbox_bgra, MediaFoundationEncoder, Mp4EncoderConfig};
use crate::capture::pause_clock::PauseOffsetClock;
use crate::capture::region::{
    resolve_bitrate_bps, resolve_even_crop, resolve_output_dimensions, CropRect,
};
use crate::capture::split_cam::{SplitCameraFeedManager, SplitCameraFrame};
use crate::capture::wgc::WgcMonitorCapture;
use crate::storage::settings::{
    AppSettings, AudioMode, CaptureTargetMode, ReactContentFit, ReactLayout, StudioMode,
};
use crate::win32::monitors::{
    enumerate_monitors, get_window_live_rect, is_window_minimized, is_window_valid, MonitorInfo,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const EVENT_RECORDING_STATUS: &str = "smartcast://recording-status";
pub const EVENT_MIC_RMS: &str = "smartcast://mic-rms";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    Idle,
    Recording,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRecordingRequest {
    pub monitor_id: Option<String>,
    pub target_mode: CaptureTargetMode,
    pub window_hwnd: Option<isize>,
    pub custom_region: Option<CropRect>,
    #[serde(default)]
    pub studio_mode: Option<StudioMode>,
    #[serde(default)]
    pub react_layout: Option<ReactLayout>,
    #[serde(default)]
    pub react_split_fraction: Option<f32>,
    #[serde(default)]
    pub react_swap_panes: Option<bool>,
    #[serde(default)]
    pub react_content_fit: Option<ReactContentFit>,
}

/// Live-mutable React / Podcast split layout controls read per frame during an active split recording.
#[derive(Debug, Clone, Copy)]
pub struct ReactLiveLayout {
    pub split_fraction: f32,
    pub swap_panes: bool,
    pub content_fit: ReactContentFit,
}

impl Default for ReactLiveLayout {
    fn default() -> Self {
        Self {
            split_fraction: 0.50,
            swap_panes: false,
            content_fit: ReactContentFit::Fit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatusPayload {
    pub state: RecordingState,
    pub elapsed_ms: u64,
    pub output_path: Option<String>,
    pub hardware_encoder: bool,
    #[serde(default)]
    pub target_notice: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicRmsPayload {
    pub rms: f32,
}

/// Resolves the output recordings directory: uses `configured_dir` when non-empty,
/// otherwise defaults to `%USERPROFILE%\Videos\SmartCast`.
pub fn resolve_recordings_dir(configured_dir: &str) -> PathBuf {
    let trimmed = configured_dir.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile).join("Videos").join("SmartCast");
        }
    }
    std::env::temp_dir().join("SmartCast")
}

/// Generates a timestamped filename `SmartCast_YYYYMMDD_HHMMSS.mp4`.
pub fn build_recording_filename() -> String {
    Local::now()
        .format("SmartCast_%Y%m%d_%H%M%S.mp4")
        .to_string()
}

/// Computes how many `chunk_frames`-sized audio chunks should be written to keep
/// `audio_samples_written` locked to `PauseOffsetClock::elapsed_active_us` across
/// startup, pause/resume intervals, and transient CPU stalls.
pub fn compute_pending_audio_chunks(
    active_elapsed_us: i64,
    audio_samples_written: i64,
    sample_rate: u32,
    chunk_frames: usize,
) -> usize {
    if active_elapsed_us <= 0 || sample_rate == 0 || chunk_frames == 0 {
        return 0;
    }
    let target_samples = ((active_elapsed_us as i128) * (sample_rate as i128) / 1_000_000) as i64;
    let deficit = target_samples.saturating_sub(audio_samples_written);
    if deficit < chunk_frames as i64 {
        return 0;
    }
    (deficit / chunk_frames as i64) as usize
}

/// Decides whether `play_sfx` should inject procedural SFX directly into `PcmAudioMixer`.
///
/// In `AudioMode::MicInternalSfx`, local WASAPI render playback is already captured by
/// WASAPI loopback whenever `loopback_active` is true — skipping direct mixer injection
/// prevents a doubled SFX echo while falling back to direct injection if loopback is inactive.
pub fn should_inject_direct_sfx(
    mode: AudioMode,
    include_sfx: bool,
    recording_active: bool,
    paused: bool,
    loopback_active: bool,
) -> bool {
    if !include_sfx || !recording_active || paused {
        return false;
    }
    match mode {
        AudioMode::MicSfx | AudioMode::MicInternalSfx => !loopback_active,
        AudioMode::MicOnly | AudioMode::InternalOnly | AudioMode::Mute => false,
    }
}

struct ActiveSession {
    stop_flag: Arc<AtomicBool>,
    pause_clock: Arc<PauseOffsetClock>,
    origin_instant: Instant,
    output_path: PathBuf,
    hardware_encoder: bool,
    worker: Option<JoinHandle<Result<(), String>>>,
}

/// Manages active recording lifecycle (WGC screen capture + Media Foundation H.264/AAC encoding
/// + WASAPI mic/loopback + procedural SFX mixing + pause/resume PTS excision).
pub struct RecordingController {
    state: RecordingState,
    active_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    loopback_active_flag: Arc<AtomicBool>,
    mixer: Arc<PcmAudioMixer>,
    session: Option<ActiveSession>,
    last_output_path: Option<PathBuf>,
}

impl Default for RecordingController {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingController {
    pub fn new() -> Self {
        Self {
            state: RecordingState::Idle,
            active_flag: Arc::new(AtomicBool::new(false)),
            paused_flag: Arc::new(AtomicBool::new(false)),
            loopback_active_flag: Arc::new(AtomicBool::new(false)),
            mixer: Arc::new(PcmAudioMixer::new()),
            session: None,
            last_output_path: None,
        }
    }

    pub fn active_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.active_flag)
    }

    pub fn paused_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.paused_flag)
    }

    pub fn loopback_active_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.loopback_active_flag)
    }

    pub fn mixer_handle(&self) -> Arc<PcmAudioMixer> {
        Arc::clone(&self.mixer)
    }

    pub fn push_sfx_samples(&self, samples: Vec<i16>, gain: f32) {
        self.mixer.enqueue_sfx(samples, gain);
    }

    pub fn status(&self) -> RecordingStatusPayload {
        if let Some(session) = &self.session {
            let now_us = session.origin_instant.elapsed().as_micros() as i64;
            RecordingStatusPayload {
                state: self.state,
                elapsed_ms: session.pause_clock.elapsed_active_ms(now_us),
                output_path: Some(session.output_path.to_string_lossy().to_string()),
                hardware_encoder: session.hardware_encoder,
                target_notice: None,
            }
        } else {
            RecordingStatusPayload {
                state: RecordingState::Idle,
                elapsed_ms: 0,
                output_path: self
                    .last_output_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string()),
                hardware_encoder: false,
                target_notice: None,
            }
        }
    }

    pub fn start(
        &mut self,
        app: &AppHandle,
        request: StartRecordingRequest,
        settings: AppSettings,
        stage_hwnd: isize,
        split_cam_frame: Arc<Mutex<Option<SplitCameraFrame>>>,
        react_live_layout: Arc<Mutex<ReactLiveLayout>>,
    ) -> Result<RecordingStatusPayload, String> {
        if self.session.is_some() {
            return Err("A recording session is already active".to_string());
        }

        let monitors = enumerate_monitors();
        if monitors.is_empty() {
            return Err("No active display monitor detected".to_string());
        }

        // Resolve target monitor (for Window mode, pick the monitor containing the window center)
        let target_monitor = resolve_capture_monitor(&monitors, &request)?;
        let monitor_rect = CropRect {
            x: target_monitor.x,
            y: target_monitor.y,
            width: target_monitor.width,
            height: target_monitor.height,
        };

        // Compute initial local crop & locked H.264 output dimensions
        let initial_local_crop = match request.target_mode {
            CaptureTargetMode::Monitor => resolve_even_crop(monitor_rect, monitor_rect),
            CaptureTargetMode::Region => {
                let raw = request.custom_region.unwrap_or(monitor_rect);
                resolve_even_crop(raw, monitor_rect)
            }
            CaptureTargetMode::Window => {
                let hwnd = request.window_hwnd.ok_or_else(|| {
                    "Window capture mode requires a target window HWND".to_string()
                })?;
                let win_rect = get_window_live_rect(hwnd).ok_or_else(|| {
                    "Selected target window is no longer visible or valid".to_string()
                })?;
                resolve_even_crop(
                    CropRect {
                        x: win_rect.x,
                        y: win_rect.y,
                        width: win_rect.width,
                        height: win_rect.height,
                    },
                    monitor_rect,
                )
            }
        };

        let studio_mode = request.studio_mode.unwrap_or(settings.studio_mode);
        let react_layout = request.react_layout.unwrap_or(settings.react_layout);
        let is_split_react =
            studio_mode == StudioMode::ReactPodcast && react_layout != ReactLayout::OverlayPip;

        if let Ok(mut live) = react_live_layout.lock() {
            live.split_fraction = request
                .react_split_fraction
                .unwrap_or(settings.react_split_fraction)
                .clamp(0.30, 0.70);
            live.swap_panes = request
                .react_swap_panes
                .unwrap_or(settings.react_swap_panes);
            live.content_fit = request
                .react_content_fit
                .unwrap_or(settings.react_content_fit);
        }

        let fps = (settings.video_fps as u32).clamp(24, 60);
        let (out_w, out_h) = if is_split_react {
            resolve_react_output_dimensions(react_layout, settings.video_resolution)
        } else {
            resolve_output_dimensions(
                initial_local_crop.width,
                initial_local_crop.height,
                settings.video_resolution,
            )
        };
        let bitrate_bps = resolve_bitrate_bps(settings.bitrate_preset, out_w, out_h, fps);
        let include_audio = settings.audio_mode != AudioMode::Mute;

        let recordings_dir = resolve_recordings_dir(&settings.recordings_dir);
        std::fs::create_dir_all(&recordings_dir).map_err(|e| {
            format!(
                "Failed to create recordings directory {}: {e}",
                recordings_dir.display()
            )
        })?;
        let output_path = recordings_dir.join(build_recording_filename());

        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_clock = Arc::new(PauseOffsetClock::new());
        let origin_instant = Instant::now();
        // NOTE: `pause_clock.start(...)` is called inside `run_recording_worker` strictly AFTER
        // WGC, Media Foundation, and WASAPI finish initializing so video PTS 0 and audio sample 0
        // begin together with zero startup lip-sync offset.
        self.paused_flag.store(false, Ordering::Release);
        self.loopback_active_flag.store(false, Ordering::Release);
        self.mixer.clear_sfx();

        // Channel to report encoder & WGC initialization result synchronously before returning
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<bool, String>>(1);

        let worker_stop = Arc::clone(&stop_flag);
        let worker_clock = Arc::clone(&pause_clock);
        let worker_mixer = Arc::clone(&self.mixer);
        let worker_loopback_active = Arc::clone(&self.loopback_active_flag);
        let worker_output = output_path.clone();
        let worker_app = app.clone();
        let hmonitor = target_monitor.hmonitor;
        let audio_mode = settings.audio_mode;
        let include_sfx = settings.include_app_sfx_in_recording;
        let selected_mic = if settings.selected_mic_device_id.trim().is_empty() {
            None
        } else {
            Some(settings.selected_mic_device_id.clone())
        };

        let worker = thread::Builder::new()
            .name("smartcast-recorder".to_string())
            .spawn(move || {
                run_recording_worker(WorkerParams {
                    app: worker_app,
                    hmonitor,
                    monitor_rect,
                    target_mode: request.target_mode,
                    window_hwnd: request.window_hwnd,
                    stage_hwnd,
                    is_split_react,
                    react_layout,
                    split_cam_frame,
                    react_live_layout,
                    initial_local_crop,
                    encoder_config: Mp4EncoderConfig {
                        width: out_w,
                        height: out_h,
                        fps,
                        bitrate_bps,
                        include_audio,
                    },
                    output_path: worker_output,
                    audio_mode,
                    include_sfx,
                    selected_mic,
                    stop_flag: worker_stop,
                    pause_clock: worker_clock,
                    origin_instant,
                    mixer: worker_mixer,
                    loopback_active: worker_loopback_active,
                    init_tx,
                })
            })
            .map_err(|e| format!("Failed to spawn recording thread: {e}"))?;

        let hardware_encoder = match init_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(hw)) => hw,
            Ok(Err(err)) => {
                stop_flag.store(true, Ordering::Release);
                let _ = worker.join();
                return Err(err);
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Release);
                let _ = worker.join();
                return Err("Timed out initializing native recording pipeline".to_string());
            }
        };

        self.state = RecordingState::Recording;
        self.active_flag.store(true, Ordering::Release);
        self.session = Some(ActiveSession {
            stop_flag,
            pause_clock,
            origin_instant,
            output_path: output_path.clone(),
            hardware_encoder,
            worker: Some(worker),
        });
        self.last_output_path = Some(output_path);

        let payload = self.status();
        let _ = app.emit(EVENT_RECORDING_STATUS, payload.clone());
        Ok(payload)
    }

    pub fn pause(&mut self, app: &AppHandle) -> Result<RecordingStatusPayload, String> {
        let Some(session) = &self.session else {
            return Err("No active recording to pause".to_string());
        };
        if self.state == RecordingState::Paused {
            return Ok(self.status());
        }
        let now_us = session.origin_instant.elapsed().as_micros() as i64;
        session.pause_clock.pause(now_us);
        self.paused_flag.store(true, Ordering::Release);
        self.mixer.clear_sfx();
        self.state = RecordingState::Paused;
        let payload = self.status();
        let _ = app.emit(EVENT_RECORDING_STATUS, payload.clone());
        let _ = app.emit(EVENT_MIC_RMS, MicRmsPayload { rms: 0.0 });
        Ok(payload)
    }

    pub fn resume(&mut self, app: &AppHandle) -> Result<RecordingStatusPayload, String> {
        let Some(session) = &self.session else {
            return Err("No active recording to resume".to_string());
        };
        if self.state != RecordingState::Paused {
            return Ok(self.status());
        }
        self.mixer.clear_sfx();
        let now_us = session.origin_instant.elapsed().as_micros() as i64;
        session.pause_clock.resume(now_us);
        self.paused_flag.store(false, Ordering::Release);
        self.state = RecordingState::Recording;
        let payload = self.status();
        let _ = app.emit(EVENT_RECORDING_STATUS, payload.clone());
        Ok(payload)
    }

    pub fn stop(&mut self, app: &AppHandle) -> Result<PathBuf, String> {
        let Some(mut session) = self.session.take() else {
            return Err("No active recording to stop".to_string());
        };

        session.stop_flag.store(true, Ordering::Release);
        let worker_result = if let Some(handle) = session.worker.take() {
            handle
                .join()
                .map_err(|_| "Recording worker thread panicked".to_string())?
        } else {
            Ok(())
        };

        self.state = RecordingState::Idle;
        self.active_flag.store(false, Ordering::Release);
        self.paused_flag.store(false, Ordering::Release);
        self.loopback_active_flag.store(false, Ordering::Release);
        self.mixer.clear_sfx();
        self.last_output_path = Some(session.output_path.clone());
        let _ = app.emit(EVENT_RECORDING_STATUS, self.status());
        let _ = app.emit(EVENT_MIC_RMS, MicRmsPayload { rms: 0.0 });

        worker_result?;
        Ok(session.output_path)
    }

    pub fn stop_silently(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.stop_flag.store(true, Ordering::Release);
            if let Some(handle) = session.worker.take() {
                let _ = handle.join();
            }
        }
        self.state = RecordingState::Idle;
        self.active_flag.store(false, Ordering::Release);
        self.paused_flag.store(false, Ordering::Release);
        self.loopback_active_flag.store(false, Ordering::Release);
        self.mixer.clear_sfx();
    }
}

impl Drop for RecordingController {
    fn drop(&mut self) {
        self.stop_silently();
    }
}

fn resolve_capture_monitor(
    monitors: &[MonitorInfo],
    request: &StartRecordingRequest,
) -> Result<MonitorInfo, String> {
    // If Window mode with a valid HWND, prefer the monitor containing the window center
    if request.target_mode == CaptureTargetMode::Window {
        if let Some(hwnd) = request.window_hwnd {
            if let Some(rect) = get_window_live_rect(hwnd) {
                let cx = rect.x + (rect.width as i32) / 2;
                let cy = rect.y + (rect.height as i32) / 2;
                if let Some(found) = monitors.iter().find(|m| {
                    cx >= m.x
                        && cx < m.x + m.width as i32
                        && cy >= m.y
                        && cy < m.y + m.height as i32
                }) {
                    return Ok(found.clone());
                }
            }
        }
    }

    // If Region mode with a custom_region and no explicit monitor_id, match the region center
    if request.target_mode == CaptureTargetMode::Region && request.monitor_id.is_none() {
        if let Some(rect) = request.custom_region {
            let cx = rect.x + (rect.width as i32) / 2;
            let cy = rect.y + (rect.height as i32) / 2;
            if let Some(found) = monitors.iter().find(|m| {
                cx >= m.x
                    && cx < m.x + m.width as i32
                    && cy >= m.y
                    && cy < m.y + m.height as i32
            }) {
                return Ok(found.clone());
            }
        }
    }

    if let Some(id) = request
        .monitor_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(found) = monitors.iter().find(|m| m.id == id) {
            return Ok(found.clone());
        }
    }

    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
        .ok_or_else(|| "No monitor available for capture".to_string())
}

struct WorkerParams {
    app: AppHandle,
    hmonitor: isize,
    monitor_rect: CropRect,
    target_mode: CaptureTargetMode,
    window_hwnd: Option<isize>,
    stage_hwnd: isize,
    is_split_react: bool,
    react_layout: ReactLayout,
    split_cam_frame: Arc<Mutex<Option<SplitCameraFrame>>>,
    react_live_layout: Arc<Mutex<ReactLiveLayout>>,
    initial_local_crop: CropRect,
    encoder_config: Mp4EncoderConfig,
    output_path: PathBuf,
    audio_mode: AudioMode,
    include_sfx: bool,
    selected_mic: Option<String>,
    stop_flag: Arc<AtomicBool>,
    pause_clock: Arc<PauseOffsetClock>,
    origin_instant: Instant,
    mixer: Arc<PcmAudioMixer>,
    loopback_active: Arc<AtomicBool>,
    init_tx: std::sync::mpsc::SyncSender<Result<bool, String>>,
}

fn run_recording_worker(params: WorkerParams) -> Result<(), String> {
    let mut wgc = if params.target_mode == CaptureTargetMode::Window {
        let hwnd = params
            .window_hwnd
            .ok_or_else(|| "App-Locked Window mode requires a valid target window".to_string())?;
        match WgcMonitorCapture::start_for_window(hwnd, true) {
            Ok(c) => c,
            Err(err) => {
                let _ = params.init_tx.send(Err(err.clone()));
                return Err(err);
            }
        }
    } else {
        match WgcMonitorCapture::start_for_monitor(params.hmonitor) {
            Ok(c) => c,
            Err(err) => {
                let _ = params.init_tx.send(Err(err.clone()));
                return Err(err);
            }
        }
    };

    // Dual-WGC secondary capture for transparent `viewer-stage` ONLY in App-Locked Window mode
    // (Monitor & Region modes already capture `viewer-stage` via DWM — zero double-rendering).
    let mut stage_wgc = if params.target_mode == CaptureTargetMode::Window && params.stage_hwnd != 0
    {
        WgcMonitorCapture::start_for_window(params.stage_hwnd, false).ok()
    } else {
        None
    };

    let mut encoder = match MediaFoundationEncoder::create(&params.output_path, params.encoder_config)
    {
        Ok(e) => e,
        Err(err) => {
            let _ = params.init_tx.send(Err(err.clone()));
            return Err(err);
        }
    };

    let mut wasapi = if params.encoder_config.include_audio {
        Some(WasapiCapturePipeline::start(
            params.audio_mode,
            params.selected_mic,
            Arc::clone(&params.loopback_active),
        ))
    } else {
        params.loopback_active.store(false, Ordering::Release);
        None
    };

    // Discard any pre-start audio captured during pipeline initialization and start the
    // shared PauseOffsetClock right now so video frame 0 and audio sample 0 lock to t = 0.
    if let Some(audio) = &wasapi {
        audio.flush_buffers();
    }
    params.mixer.clear_sfx();
    let start_us = params.origin_instant.elapsed().as_micros() as i64;
    params.pause_clock.start(start_us);

    let hardware_encoder = encoder.is_hardware_accelerated();
    let _ = params.init_tx.send(Ok(hardware_encoder));

    let fps = params.encoder_config.fps.max(1);
    let frame_interval = Duration::from_nanos(1_000_000_000u64 / fps as u64);
    let frame_dur_100ns = 10_000_000i64 / fps as i64;
    let rms_interval = Duration::from_millis(50); // ~20 Hz
    let status_interval = Duration::from_secs(1);

    let mut raw_frame_bgra: Vec<u8> = Vec::new();
    let mut raw_frame_size: (u32, u32) = (0, 0);
    let mut stage_frame_bgra: Vec<u8> = Vec::new();
    let mut stage_frame_size: (u32, u32) = (0, 0);
    let mut composed_window_bgra: Vec<u8> = Vec::new();
    let mut cam_rgba_scratch: Vec<u8> = Vec::new();
    let mut encoded_bgra: Vec<u8> =
        vec![0u8; (params.encoder_config.width * params.encoder_config.height * 4) as usize];
    let current_local_crop = params.initial_local_crop;
    let mut target_notice: Option<String> = None;

    let mut next_video_tick = Instant::now();
    let mut next_rms_emit = Instant::now();
    let mut next_status_emit = Instant::now() + status_interval;

    let mut audio_samples_written: i64 = 0;
    let mut video_frames_written: u64 = 0;
    let mut latest_mic_rms: f32 = 0.0;
    let mut was_paused = false;

    let output_path_str = params.output_path.to_string_lossy().to_string();

    while !params.stop_flag.load(Ordering::Acquire) {
        let now = Instant::now();
        let paused = params.pause_clock.is_paused();

        // Drain audio + queued SFX while paused so stale mic/loopback/SFX never burst on resume
        if paused {
            if !was_paused {
                was_paused = true;
            }
            if let Some(audio) = &wasapi {
                audio.flush_buffers();
            }
            params.mixer.clear_sfx();
            // Still drain WGC frames so the pool doesn't stall
            if let Ok(Some(sz)) = wgc.poll_frame(&mut raw_frame_bgra) {
                raw_frame_size = sz;
            }
            if let Some(swgc) = &mut stage_wgc {
                if let Ok(Some(sz)) = swgc.poll_frame(&mut stage_frame_bgra) {
                    stage_frame_size = sz;
                }
            }
            if now >= next_status_emit {
                let now_us = params.origin_instant.elapsed().as_micros() as i64;
                let _ = params.app.emit(
                    EVENT_RECORDING_STATUS,
                    RecordingStatusPayload {
                        state: RecordingState::Paused,
                        elapsed_ms: params.pause_clock.elapsed_active_ms(now_us),
                        output_path: Some(output_path_str.clone()),
                        hardware_encoder,
                        target_notice: target_notice.clone(),
                    },
                );
                next_status_emit = now + status_interval;
            }
            thread::sleep(Duration::from_millis(10));
            continue;
        } else if was_paused {
            was_paused = false;
            next_video_tick = now;
        }

        // 1. Poll primary WGC (and optional viewer-stage WGC in App-Locked mode)
        let mut window_held_state = false;
        if params.target_mode == CaptureTargetMode::Window {
            if let Some(hwnd) = params.window_hwnd {
                if !is_window_valid(hwnd) {
                    window_held_state = true;
                    target_notice =
                        Some("Target app closed — holding last frame until Stop".to_string());
                } else if is_window_minimized(hwnd) {
                    window_held_state = true;
                    target_notice =
                        Some("Target app minimized — holding last frame".to_string());
                } else {
                    target_notice = None;
                }
            }
        }

        if !window_held_state {
            if let Ok(Some(sz)) = wgc.poll_frame(&mut raw_frame_bgra) {
                raw_frame_size = sz;
            }
        }
        if let Some(swgc) = &mut stage_wgc {
            if let Ok(Some(sz)) = swgc.poll_frame(&mut stage_frame_bgra) {
                stage_frame_size = sz;
            }
        }

        // 2. Encode video frame at target FPS cadence
        if now >= next_video_tick {
            next_video_tick += frame_interval;
            if next_video_tick + frame_interval < now {
                next_video_tick = now + frame_interval;
            }

            let now_us = params.origin_instant.elapsed().as_micros() as i64;
            if let Some(pts_us) = params.pause_clock.adjusted_pts_us(now_us) {
                if raw_frame_size.0 > 0 && raw_frame_size.1 > 0 {
                    // Prepare content pixels (pre-blending viewer-stage in App-Locked Window mode)
                    let (content_slice, content_w, content_h, content_crop): (
                        &[u8],
                        u32,
                        u32,
                        CropRect,
                    ) = if params.target_mode == CaptureTargetMode::Window {
                        let full_win_crop = CropRect {
                            x: 0,
                            y: 0,
                            width: raw_frame_size.0,
                            height: raw_frame_size.1,
                        };
                        if !window_held_state
                            && stage_frame_size.0 > 0
                            && stage_frame_size.1 > 0
                        {
                            let (win_local_x, win_local_y) = params
                                .window_hwnd
                                .and_then(get_window_live_rect)
                                .map(|r| {
                                    (r.x - params.monitor_rect.x, r.y - params.monitor_rect.y)
                                })
                                .unwrap_or((0, 0));
                            blend_stage_overlay_onto_window_bgra(
                                &raw_frame_bgra,
                                raw_frame_size.0,
                                raw_frame_size.1,
                                &stage_frame_bgra,
                                stage_frame_size.0,
                                stage_frame_size.1,
                                win_local_x,
                                win_local_y,
                                &mut composed_window_bgra,
                            );
                            (
                                &composed_window_bgra,
                                raw_frame_size.0,
                                raw_frame_size.1,
                                full_win_crop,
                            )
                        } else {
                            (
                                &raw_frame_bgra,
                                raw_frame_size.0,
                                raw_frame_size.1,
                                full_win_crop,
                            )
                        }
                    } else {
                        (
                            &raw_frame_bgra,
                            raw_frame_size.0,
                            raw_frame_size.1,
                            current_local_crop,
                        )
                    };

                    if params.is_split_react {
                        let live = params
                            .react_live_layout
                            .lock()
                            .map(|g| *g)
                            .unwrap_or_default();
                        let panes = compute_split_panes(
                            params.react_layout,
                            live.split_fraction,
                            live.swap_panes,
                            encoder.width(),
                            encoder.height(),
                        );
                        let cam_opt = SplitCameraFeedManager::read_fresh_frame(
                            &params.split_cam_frame,
                            &mut cam_rgba_scratch,
                        )
                        .map(|(cw, ch)| (cam_rgba_scratch.as_slice(), cw, ch));

                        composite_split_frame_bgra(
                            content_slice,
                            content_w,
                            content_h,
                            content_crop,
                            live.content_fit,
                            cam_opt,
                            panes,
                            encoder.width(),
                            encoder.height(),
                            &mut encoded_bgra,
                        );
                    } else {
                        blit_crop_letterbox_bgra(
                            content_slice,
                            content_w,
                            content_h,
                            content_crop,
                            encoder.width(),
                            encoder.height(),
                            &mut encoded_bgra,
                        );
                    }

                    if encoder
                        .write_bgra_frame(&encoded_bgra, pts_us * 10, frame_dur_100ns)
                        .is_ok()
                    {
                        video_frames_written += 1;
                    }
                }
            }
        }

        // 3. Pace 20 ms WASAPI audio chunks directly against PauseOffsetClock active elapsed time
        // so audio stays tightly locked to video across startup, pauses, and transient CPU stalls.
        if let Some(audio) = &wasapi {
            let now_us = params.origin_instant.elapsed().as_micros() as i64;
            let active_us = params.pause_clock.elapsed_active_us(now_us);
            let pending = compute_pending_audio_chunks(
                active_us,
                audio_samples_written,
                SAMPLE_RATE,
                CHUNK_FRAMES_20MS,
            )
            .min(25); // cap single-iteration burst to 500 ms so video stays responsive

            for _ in 0..pending {
                if params.stop_flag.load(Ordering::Acquire) || params.pause_clock.is_paused() {
                    break;
                }
                let (mic_mono, loopback_stereo) = audio.drain_20ms_chunk();
                let (mixed_stereo, rms) = params.mixer.mix_stereo_with_queued_sfx(
                    &mic_mono,
                    &loopback_stereo,
                    CHUNK_FRAMES_20MS,
                    params.audio_mode,
                    params.include_sfx,
                );
                latest_mic_rms = rms;

                let audio_pts_100ns =
                    (audio_samples_written * 10_000_000) / SAMPLE_RATE as i64;
                if encoder
                    .write_audio_pcm_stereo(&mixed_stereo, audio_pts_100ns)
                    .is_ok()
                {
                    audio_samples_written += CHUNK_FRAMES_20MS as i64;
                } else {
                    break;
                }
            }
        }

        // 4. Emit normalized mic RMS at ~20 Hz for Voice-Reactive Camera Ring
        if now >= next_rms_emit {
            let _ = params.app.emit(
                EVENT_MIC_RMS,
                MicRmsPayload {
                    rms: latest_mic_rms,
                },
            );
            next_rms_emit = now + rms_interval;
        }

        // 5. Emit 1-second recording status tick
        if now >= next_status_emit {
            let now_us = params.origin_instant.elapsed().as_micros() as i64;
            let _ = params.app.emit(
                EVENT_RECORDING_STATUS,
                RecordingStatusPayload {
                    state: RecordingState::Recording,
                    elapsed_ms: params.pause_clock.elapsed_active_ms(now_us),
                    output_path: Some(output_path_str.clone()),
                    hardware_encoder,
                    target_notice: target_notice.clone(),
                },
            );
            next_status_emit = now + status_interval;
        }

        // Sleep briefly until the next video frame or audio chunk
        let sleep_dur = next_video_tick
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(5));
        if !sleep_dur.is_zero() {
            thread::sleep(sleep_dur);
        }
    }

    if let Some(mut audio) = wasapi.take() {
        audio.stop();
    }
    drop(stage_wgc);
    drop(wgc);

    // Ensure at least one video sample is written before Finalize() so an immediate
    // start->stop never fails with MF_E_SINK_NO_SAMPLES_PROCESSED.
    if video_frames_written == 0 {
        for px in encoded_bgra.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 255;
        }
        let _ = encoder.write_bgra_frame(&encoded_bgra, 0, frame_dur_100ns);
    }

    encoder.finish()
}

/// Optional shared state helper for external callers who want to inspect recording state cleanly.
pub type SharedRecordingController = Arc<Mutex<RecordingController>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_recording_paths_and_wire_serialization() {
        let custom = resolve_recordings_dir("D:\\Lessons\\SmartCast");
        assert_eq!(custom, PathBuf::from("D:\\Lessons\\SmartCast"));

        let default_dir = resolve_recordings_dir("   ");
        assert!(
            default_dir.ends_with("SmartCast"),
            "expected default recordings dir to end with SmartCast, got {}",
            default_dir.display()
        );

        let filename = build_recording_filename();
        assert!(filename.starts_with("SmartCast_"));
        assert!(filename.ends_with(".mp4"));
        assert_eq!(filename.len(), "SmartCast_YYYYMMDD_HHMMSS.mp4".len());

        let status = RecordingStatusPayload {
            state: RecordingState::Paused,
            elapsed_ms: 12_345,
            output_path: Some("C:\\Videos\\SmartCast\\test.mp4".to_string()),
            hardware_encoder: true,
            target_notice: None,
        };
        let json = serde_json::to_string(&status).expect("serialize status");
        assert!(json.contains("\"state\":\"paused\""));
        assert!(json.contains("\"elapsedMs\":12345"));
        assert!(json.contains("\"hardwareEncoder\":true"));

        let req_json = r#"{"monitorId":"\\\\.\\DISPLAY1","targetMode":"window","windowHwnd":1234,"customRegion":null}"#;
        let req: StartRecordingRequest = serde_json::from_str(req_json).expect("deserialize req");
        assert_eq!(req.target_mode, CaptureTargetMode::Window);
        assert_eq!(req.window_hwnd, Some(1234));
    }

    #[test]
    fn test_audio_pacing_locks_to_pause_offset_clock_across_startup_pause_and_stall() {
        let clock = PauseOffsetClock::new();
        // Simulate 420 ms spent initializing WGC + Media Foundation + WASAPI before starting clock
        let init_done_us = 420_000i64;
        clock.start(init_done_us);
        assert_eq!(clock.elapsed_active_us(init_done_us), 0);
        assert_eq!(clock.adjusted_pts_us(init_done_us), Some(0));

        let mut samples_written: i64 = 0;

        // 1. After 100 ms of active recording: 5 chunks of 20 ms = 4800 samples
        let t1 = init_done_us + 100_000;
        let c1 = compute_pending_audio_chunks(
            clock.elapsed_active_us(t1),
            samples_written,
            SAMPLE_RATE,
            CHUNK_FRAMES_20MS,
        );
        assert_eq!(c1, 5);
        samples_written += c1 as i64 * CHUNK_FRAMES_20MS as i64;
        assert_eq!(samples_written, 4_800);

        // 2. Pause for 3.0 seconds: zero pending chunks while paused
        let pause_at = init_done_us + 100_000;
        clock.pause(pause_at);
        let c_paused = compute_pending_audio_chunks(
            clock.elapsed_active_us(pause_at + 2_500_000),
            samples_written,
            SAMPLE_RATE,
            CHUNK_FRAMES_20MS,
        );
        assert_eq!(c_paused, 0);

        // 3. Resume at +3.0 s, then experience a 140 ms CPU stall -> 7 chunks needed, zero drift
        let resume_at = pause_at + 3_000_000;
        clock.resume(resume_at);
        let after_stall = resume_at + 140_000;
        let c_stall = compute_pending_audio_chunks(
            clock.elapsed_active_us(after_stall),
            samples_written,
            SAMPLE_RATE,
            CHUNK_FRAMES_20MS,
        );
        assert_eq!(c_stall, 7);
        samples_written += c_stall as i64 * CHUNK_FRAMES_20MS as i64;
        // Total active time = 240 ms -> exactly 11_520 samples @ 48 kHz (PTS matches video!)
        assert_eq!(samples_written, 11_520);
        assert_eq!(clock.adjusted_pts_us(after_stall), Some(240_000));
    }

    #[test]
    fn test_clear_sfx_during_pause_prevents_stale_burst_on_resume() {
        let mixer = PcmAudioMixer::new();
        mixer.enqueue_sfx(vec![12_000i16; 960], 0.8);

        // Pause clears queued SFX so resuming outputs clean silence
        mixer.clear_sfx();

        let (resumed_out, _) = mixer.mix_stereo_with_queued_sfx(
            &[0i16; 960],
            &[0i16; 1920],
            960,
            AudioMode::MicSfx,
            true,
        );
        assert!(
            resumed_out.iter().all(|&s| s == 0),
            "expected zero stale SFX burst after pause clear_sfx()"
        );
    }

    #[test]
    fn test_should_inject_direct_sfx_prevents_double_echo_when_loopback_active() {
        // Default MicInternalSfx with live WASAPI loopback -> skip direct injection (avoid echo)
        assert!(!should_inject_direct_sfx(
            AudioMode::MicInternalSfx,
            true,
            true,
            false,
            true,
        ));
        // MicInternalSfx when loopback failed/inactive -> fall back to direct injection
        assert!(should_inject_direct_sfx(
            AudioMode::MicInternalSfx,
            true,
            true,
            false,
            false,
        ));
        // MicSfx (no loopback) -> inject directly into recording mix
        assert!(should_inject_direct_sfx(
            AudioMode::MicSfx,
            true,
            true,
            false,
            false,
        ));
        // Never inject when paused, idle, include_sfx=false, or non-SFX audio modes
        assert!(!should_inject_direct_sfx(
            AudioMode::MicSfx,
            true,
            true,
            true,
            false,
        ));
        assert!(!should_inject_direct_sfx(
            AudioMode::MicSfx,
            true,
            false,
            false,
            false,
        ));
        assert!(!should_inject_direct_sfx(
            AudioMode::MicSfx,
            false,
            true,
            false,
            false,
        ));
        assert!(!should_inject_direct_sfx(
            AudioMode::MicOnly,
            true,
            true,
            false,
            false,
        ));
        assert!(!should_inject_direct_sfx(
            AudioMode::InternalOnly,
            true,
            true,
            false,
            true,
        ));
        assert!(!should_inject_direct_sfx(
            AudioMode::Mute,
            true,
            true,
            false,
            false,
        ));
    }
}
