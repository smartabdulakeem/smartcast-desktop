use crate::capture::region::{fit_letterbox_rect, CropRect};
use std::path::Path;

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
pub const AUDIO_BITS_PER_SAMPLE: u32 = 16;
pub const AUDIO_AAC_BITRATE_BYTES_PER_SEC: u32 = 24_000; // 192 kbps

#[derive(Debug, Clone, Copy)]
pub struct Mp4EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub include_audio: bool,
}

/// Crops `crop` (in monitor-local coordinates) out of `src_bgra` (`src_w x src_h`) and
/// scales/letterboxes it cleanly into `dst_bgra` (`dst_w x dst_h`) using `fit_letterbox_rect`.
/// Guarantees safe bounds even if a tracked window is resized mid-recording.
pub fn blit_crop_letterbox_bgra(
    src_bgra: &[u8],
    src_w: u32,
    src_h: u32,
    crop: CropRect,
    dst_w: u32,
    dst_h: u32,
    dst_bgra: &mut Vec<u8>,
) {
    let dst_len = (dst_w as usize) * (dst_h as usize) * 4;
    if dst_bgra.len() != dst_len {
        dst_bgra.resize(dst_len, 0);
    }

    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        dst_bgra.fill(0);
        return;
    }

    let expected_src = (src_w as usize) * (src_h as usize) * 4;
    if src_bgra.len() < expected_src {
        dst_bgra.fill(0);
        return;
    }

    // Clamp crop defensively inside the actual received frame dimensions
    let cx = (crop.x.max(0) as u32).min(src_w.saturating_sub(1));
    let cy = (crop.y.max(0) as u32).min(src_h.saturating_sub(1));
    let cw = crop.width.clamp(1, src_w.saturating_sub(cx).max(1));
    let ch = crop.height.clamp(1, src_h.saturating_sub(cy).max(1));

    // Fast path: 1:1 full-frame copy
    if cx == 0 && cy == 0 && cw == src_w && ch == src_h && src_w == dst_w && src_h == dst_h {
        dst_bgra.copy_from_slice(&src_bgra[..dst_len]);
        return;
    }

    let fit = fit_letterbox_rect(cw, ch, dst_w, dst_h);
    let fit_x = fit.x.max(0) as u32;
    let fit_y = fit.y.max(0) as u32;
    let fit_w = fit.width.min(dst_w.saturating_sub(fit_x));
    let fit_h = fit.height.min(dst_h.saturating_sub(fit_y));

    // Fill letterbox borders with opaque black only when needed
    if fit_x > 0 || fit_y > 0 || fit_w < dst_w || fit_h < dst_h {
        for px in dst_bgra.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 255;
        }
    }

    // Fast 1:1 cropped region blit when no scaling is required
    if cw == fit_w && ch == fit_h {
        let row_bytes = (cw as usize) * 4;
        for y in 0..ch {
            let src_off = (((cy + y) * src_w + cx) as usize) * 4;
            let dst_off = (((fit_y + y) * dst_w + fit_x) as usize) * 4;
            dst_bgra[dst_off..dst_off + row_bytes]
                .copy_from_slice(&src_bgra[src_off..src_off + row_bytes]);
        }
        return;
    }

    // Fixed-point nearest-neighbor scaling from crop -> fit rect (fast & crisp for desktop UI/text)
    if fit_w == 0 || fit_h == 0 {
        return;
    }
    let step_x: u64 = ((cw as u64) << 16) / (fit_w as u64);
    let step_y: u64 = ((ch as u64) << 16) / (fit_h as u64);

    for dy in 0..fit_h {
        let sy = cy + (((dy as u64 * step_y) >> 16) as u32).min(ch - 1);
        let src_row_base = (sy as usize) * (src_w as usize) * 4;
        let dst_row_base = ((fit_y + dy) as usize) * (dst_w as usize) * 4;
        let mut sx_fp: u64 = 0;

        for dx in 0..fit_w {
            let sx = cx + ((sx_fp >> 16) as u32).min(cw - 1);
            sx_fp += step_x;
            let s_idx = src_row_base + (sx as usize) * 4;
            let d_idx = dst_row_base + ((fit_x + dx) as usize) * 4;
            dst_bgra[d_idx] = src_bgra[s_idx];
            dst_bgra[d_idx + 1] = src_bgra[s_idx + 1];
            dst_bgra[d_idx + 2] = src_bgra[s_idx + 2];
            dst_bgra[d_idx + 3] = 255;
        }
    }
}

/// Converts top-down tightly packed BGRA (`width * height * 4`) to top-down NV12
/// (`width * height * 3 / 2`) using BT.601 studio-swing integer arithmetic.
/// NV12 avoids Media Foundation RGB32 bottom-up orientation quirks and works universally
/// with NVIDIA NVENC, Intel QuickSync, AMD AMF, and Windows software H.264 encoders.
pub fn bgra_to_nv12(bgra: &[u8], width: u32, height: u32, nv12_out: &mut Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let y_size = w * h;
    let uv_size = y_size / 2;
    let total = y_size + uv_size;
    if nv12_out.len() != total {
        nv12_out.resize(total, 128);
    }

    let (y_plane, uv_plane) = nv12_out.split_at_mut(y_size);
    let row_stride = w * 4;

    // Process 2x2 macroblocks so both Y and 4:2:0 UV are computed in a single cache-friendly pass
    let mut y = 0usize;
    while y + 1 < h {
        let row0 = &bgra[y * row_stride..(y + 1) * row_stride];
        let row1 = &bgra[(y + 1) * row_stride..(y + 2) * row_stride];
        let (y_row0, y_row1) = y_plane[y * w..(y + 2) * w].split_at_mut(w);
        let uv_row = &mut uv_plane[(y / 2) * w..(y / 2 + 1) * w];

        let mut x = 0usize;
        while x + 1 < w {
            let p00 = x * 4;
            let p01 = p00 + 4;

            let b00 = row0[p00] as i32;
            let g00 = row0[p00 + 1] as i32;
            let r00 = row0[p00 + 2] as i32;

            let b01 = row0[p01] as i32;
            let g01 = row0[p01 + 1] as i32;
            let r01 = row0[p01 + 2] as i32;

            let b10 = row1[p00] as i32;
            let g10 = row1[p00 + 1] as i32;
            let r10 = row1[p00 + 2] as i32;

            let b11 = row1[p01] as i32;
            let g11 = row1[p01 + 1] as i32;
            let r11 = row1[p01 + 2] as i32;

            y_row0[x] = (((66 * r00 + 129 * g00 + 25 * b00 + 128) >> 8) + 16).clamp(16, 235) as u8;
            y_row0[x + 1] =
                (((66 * r01 + 129 * g01 + 25 * b01 + 128) >> 8) + 16).clamp(16, 235) as u8;
            y_row1[x] = (((66 * r10 + 129 * g10 + 25 * b10 + 128) >> 8) + 16).clamp(16, 235) as u8;
            y_row1[x + 1] =
                (((66 * r11 + 129 * g11 + 25 * b11 + 128) >> 8) + 16).clamp(16, 235) as u8;

            let r_avg = (r00 + r01 + r10 + r11 + 2) >> 2;
            let g_avg = (g00 + g01 + g10 + g11 + 2) >> 2;
            let b_avg = (b00 + b01 + b10 + b11 + 2) >> 2;

            let u = (((-38 * r_avg - 74 * g_avg + 112 * b_avg + 128) >> 8) + 128).clamp(16, 240);
            let v = (((112 * r_avg - 94 * g_avg - 18 * b_avg + 128) >> 8) + 128).clamp(16, 240);

            uv_row[x] = u as u8;
            uv_row[x + 1] = v as u8;

            x += 2;
        }
        y += 2;
    }
}

#[cfg(target_os = "windows")]
mod win_mf {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaType, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM,
        MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup,
        MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
        MFSTARTUP_NOSOCKET, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
        MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
        MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING, MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    #[inline]
    fn pack_u64(high: u32, low: u32) -> u64 {
        ((high as u64) << 32) | (low as u64)
    }

    pub struct MediaFoundationEncoder {
        sink_writer: Option<IMFSinkWriter>,
        video_stream_idx: u32,
        audio_stream_idx: Option<u32>,
        width: u32,
        height: u32,
        hardware_encoder: bool,
        nv12_scratch: Vec<u8>,
        mf_started: bool,
        com_initialized: bool,
    }

    impl MediaFoundationEncoder {
        pub fn create(output_path: &Path, config: Mp4EncoderConfig) -> Result<Self, String> {
            if config.width < 64 || config.height < 64 || config.width % 2 != 0 || config.height % 2 != 0
            {
                return Err(format!(
                    "H.264 requires even dimensions >= 64x64, got {}x{}",
                    config.width, config.height
                ));
            }

            if let Some(parent) = output_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create output directory {}: {e}", parent.display())
                })?;
            }

            let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

            if let Err(err) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) } {
                if com_initialized {
                    unsafe { CoUninitialize() };
                }
                return Err(format!("MFStartup failed: {err}"));
            }

            // Try hardware-accelerated H.264 first, then fall back cleanly to Windows software H.264
            let init_attempt = Self::init_sink_writer(output_path, config, true)
                .map(|(sw, v, a)| (sw, v, a, true))
                .or_else(|hw_err| {
                    // Clean up partial file before software fallback
                    let _ = std::fs::remove_file(output_path);
                    Self::init_sink_writer(output_path, config, false)
                        .map(|(sw, v, a)| (sw, v, a, false))
                        .map_err(|sw_err| {
                            format!(
                                "Media Foundation encoder failed (HW: {hw_err}; SW fallback: {sw_err})"
                            )
                        })
                });

            match init_attempt {
                Ok((sink_writer, video_stream_idx, audio_stream_idx, hardware_encoder)) => {
                    let nv12_len = (config.width as usize) * (config.height as usize) * 3 / 2;
                    Ok(Self {
                        sink_writer: Some(sink_writer),
                        video_stream_idx,
                        audio_stream_idx,
                        width: config.width,
                        height: config.height,
                        hardware_encoder,
                        nv12_scratch: vec![0u8; nv12_len],
                        mf_started: true,
                        com_initialized,
                    })
                }
                Err(err) => {
                    unsafe {
                        let _ = MFShutdown();
                        if com_initialized {
                            CoUninitialize();
                        }
                    }
                    Err(err)
                }
            }
        }

        fn init_sink_writer(
            output_path: &Path,
            config: Mp4EncoderConfig,
            enable_hardware: bool,
        ) -> Result<(IMFSinkWriter, u32, Option<u32>), String> {
            unsafe {
                let mut attrs: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs, 2)
                    .map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
                let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned null".to_string())?;
                attrs
                    .SetUINT32(
                        &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                        if enable_hardware { 1 } else { 0 },
                    )
                    .map_err(|e| format!("SetUINT32 HW transforms failed: {e}"))?;
                let _ = attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);

                let wide_path: Vec<u16> = output_path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();

                let sink_writer = MFCreateSinkWriterFromURL(
                    PCWSTR(wide_path.as_ptr()),
                    None,
                    &attrs,
                )
                .map_err(|e| format!("MFCreateSinkWriterFromURL failed: {e}"))?;

                // 1. Video output type (H.264)
                let video_out: IMFMediaType =
                    MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
                video_out
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(|e| format!("Set video major type failed: {e}"))?;
                video_out
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                    .map_err(|e| format!("Set H264 subtype failed: {e}"))?;
                video_out
                    .SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_bps)
                    .map_err(|e| format!("Set bitrate failed: {e}"))?;
                video_out
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(|e| format!("Set interlace mode failed: {e}"))?;
                video_out
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(config.width, config.height))
                    .map_err(|e| format!("Set frame size failed: {e}"))?;
                video_out
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(config.fps.max(1), 1))
                    .map_err(|e| format!("Set frame rate failed: {e}"))?;
                video_out
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .map_err(|e| format!("Set PAR failed: {e}"))?;

                let video_stream_idx = sink_writer
                    .AddStream(&video_out)
                    .map_err(|e| format!("AddStream(video) failed: {e}"))?;

                // 2. Video input type (NV12 top-down)
                let video_in: IMFMediaType =
                    MFCreateMediaType().map_err(|e| format!("MFCreateMediaType(in) failed: {e}"))?;
                video_in
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(|e| format!("Set video in major failed: {e}"))?;
                video_in
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                    .map_err(|e| format!("Set NV12 subtype failed: {e}"))?;
                video_in
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(|e| format!("Set in interlace failed: {e}"))?;
                video_in
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(config.width, config.height))
                    .map_err(|e| format!("Set in frame size failed: {e}"))?;
                video_in
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(config.fps.max(1), 1))
                    .map_err(|e| format!("Set in frame rate failed: {e}"))?;
                video_in
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .map_err(|e| format!("Set in PAR failed: {e}"))?;
                video_in
                    .SetUINT32(&MF_MT_DEFAULT_STRIDE, config.width)
                    .map_err(|e| format!("Set NV12 default stride failed: {e}"))?;

                sink_writer
                    .SetInputMediaType(video_stream_idx, &video_in, None)
                    .map_err(|e| format!("SetInputMediaType(video NV12) failed: {e}"))?;

                // 3. Optional Audio stream (AAC 48kHz stereo 192kbps, PCM16 input)
                let audio_stream_idx = if config.include_audio {
                    let audio_out: IMFMediaType = MFCreateMediaType()
                        .map_err(|e| format!("MFCreateMediaType(audio out) failed: {e}"))?;
                    audio_out
                        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                        .map_err(|e| format!("Set audio major failed: {e}"))?;
                    audio_out
                        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
                        .map_err(|e| format!("Set AAC subtype failed: {e}"))?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE)
                        .map_err(|e| format!("Set AAC bits failed: {e}"))?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
                        .map_err(|e| format!("Set AAC sample rate failed: {e}"))?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)
                        .map_err(|e| format!("Set AAC channels failed: {e}"))?;
                    audio_out
                        .SetUINT32(
                            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                            AUDIO_AAC_BITRATE_BYTES_PER_SEC,
                        )
                        .map_err(|e| format!("Set AAC bitrate failed: {e}"))?;

                    let a_idx = sink_writer
                        .AddStream(&audio_out)
                        .map_err(|e| format!("AddStream(audio) failed: {e}"))?;

                    let block_align = AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8);
                    let pcm_bytes_per_sec = AUDIO_SAMPLE_RATE * block_align;

                    let audio_in: IMFMediaType = MFCreateMediaType()
                        .map_err(|e| format!("MFCreateMediaType(audio in) failed: {e}"))?;
                    audio_in
                        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                        .map_err(|e| format!("Set audio in major failed: {e}"))?;
                    audio_in
                        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                        .map_err(|e| format!("Set PCM subtype failed: {e}"))?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE)
                        .map_err(|e| format!("Set PCM bits failed: {e}"))?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
                        .map_err(|e| format!("Set PCM rate failed: {e}"))?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)
                        .map_err(|e| format!("Set PCM channels failed: {e}"))?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)
                        .map_err(|e| format!("Set PCM block align failed: {e}"))?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, pcm_bytes_per_sec)
                        .map_err(|e| format!("Set PCM avg bytes/s failed: {e}"))?;

                    sink_writer
                        .SetInputMediaType(a_idx, &audio_in, None)
                        .map_err(|e| format!("SetInputMediaType(audio PCM) failed: {e}"))?;

                    Some(a_idx)
                } else {
                    None
                };

                sink_writer
                    .BeginWriting()
                    .map_err(|e| format!("BeginWriting failed: {e}"))?;

                Ok((sink_writer, video_stream_idx, audio_stream_idx))
            }
        }

        pub fn is_hardware_accelerated(&self) -> bool {
            self.hardware_encoder
        }

        pub fn width(&self) -> u32 {
            self.width
        }

        pub fn height(&self) -> u32 {
            self.height
        }

        pub fn write_bgra_frame(
            &mut self,
            bgra: &[u8],
            pts_100ns: i64,
            duration_100ns: i64,
        ) -> Result<(), String> {
            let expected = (self.width as usize) * (self.height as usize) * 4;
            if bgra.len() < expected {
                return Err(format!(
                    "BGRA buffer too small: got {}, expected {}",
                    bgra.len(),
                    expected
                ));
            }
            bgra_to_nv12(bgra, self.width, self.height, &mut self.nv12_scratch);
            self.write_raw_sample(
                self.video_stream_idx,
                &self.nv12_scratch,
                pts_100ns,
                duration_100ns,
            )
        }

        pub fn write_audio_pcm_stereo(
            &mut self,
            pcm_interleaved: &[i16],
            pts_100ns: i64,
        ) -> Result<(), String> {
            let Some(audio_idx) = self.audio_stream_idx else {
                return Ok(());
            };
            if pcm_interleaved.is_empty() {
                return Ok(());
            }

            let frames = (pcm_interleaved.len() / 2) as i64;
            let duration_100ns = (frames * 10_000_000) / AUDIO_SAMPLE_RATE as i64;
            let byte_slice = unsafe {
                std::slice::from_raw_parts(
                    pcm_interleaved.as_ptr() as *const u8,
                    pcm_interleaved.len() * 2,
                )
            };

            self.write_raw_sample(audio_idx, byte_slice, pts_100ns, duration_100ns)
        }

        fn write_raw_sample(
            &self,
            stream_idx: u32,
            data: &[u8],
            pts_100ns: i64,
            duration_100ns: i64,
        ) -> Result<(), String> {
            let writer = self
                .sink_writer
                .as_ref()
                .ok_or_else(|| "Encoder already finalized".to_string())?;
            unsafe {
                let buffer = MFCreateMemoryBuffer(data.len() as u32)
                    .map_err(|e| format!("MFCreateMemoryBuffer failed: {e}"))?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                buffer
                    .Lock(&mut ptr, None, None)
                    .map_err(|e| format!("IMFMediaBuffer::Lock failed: {e}"))?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
                buffer
                    .Unlock()
                    .map_err(|e| format!("IMFMediaBuffer::Unlock failed: {e}"))?;
                buffer
                    .SetCurrentLength(data.len() as u32)
                    .map_err(|e| format!("SetCurrentLength failed: {e}"))?;

                let sample =
                    MFCreateSample().map_err(|e| format!("MFCreateSample failed: {e}"))?;
                sample
                    .AddBuffer(&buffer)
                    .map_err(|e| format!("IMFSample::AddBuffer failed: {e}"))?;
                sample
                    .SetSampleTime(pts_100ns.max(0))
                    .map_err(|e| format!("SetSampleTime failed: {e}"))?;
                sample
                    .SetSampleDuration(duration_100ns.max(1))
                    .map_err(|e| format!("SetSampleDuration failed: {e}"))?;

                writer
                    .WriteSample(stream_idx, &sample)
                    .map_err(|e| format!("WriteSample(stream={stream_idx}) failed: {e}"))?;
            }
            Ok(())
        }

        pub fn finish(mut self) -> Result<(), String> {
            if let Some(writer) = self.sink_writer.take() {
                unsafe {
                    writer
                        .Finalize()
                        .map_err(|e| format!("IMFSinkWriter::Finalize failed: {e}"))?;
                }
                drop(writer);
            }
            Ok(())
        }
    }

    impl Drop for MediaFoundationEncoder {
        fn drop(&mut self) {
            // Drop IMFSinkWriter BEFORE MFShutdown / CoUninitialize
            let _ = self.sink_writer.take();
            if self.mf_started {
                unsafe {
                    let _ = MFShutdown();
                }
                self.mf_started = false;
            }
            if self.com_initialized {
                unsafe {
                    CoUninitialize();
                }
                self.com_initialized = false;
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use win_mf::MediaFoundationEncoder;

#[cfg(not(target_os = "windows"))]
pub struct MediaFoundationEncoder;

#[cfg(not(target_os = "windows"))]
impl MediaFoundationEncoder {
    pub fn create(_output_path: &Path, _config: Mp4EncoderConfig) -> Result<Self, String> {
        Err("Media Foundation encoder is only supported on Windows".to_string())
    }
    pub fn is_hardware_accelerated(&self) -> bool {
        false
    }
    pub fn width(&self) -> u32 {
        0
    }
    pub fn height(&self) -> u32 {
        0
    }
    pub fn write_bgra_frame(
        &mut self,
        _bgra: &[u8],
        _pts_100ns: i64,
        _duration_100ns: i64,
    ) -> Result<(), String> {
        Err("Media Foundation encoder is only supported on Windows".to_string())
    }
    pub fn write_audio_pcm_stereo(
        &mut self,
        _pcm_interleaved: &[i16],
        _pts_100ns: i64,
    ) -> Result<(), String> {
        Err("Media Foundation encoder is only supported on Windows".to_string())
    }
    pub fn finish(self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn test_media_foundation_h264_aac_smoke_encode() {
        let out_path = std::env::temp_dir().join(format!("smartcast-smoke-{}.mp4", Uuid::new_v4()));
        let width = 320u32;
        let height = 240u32;
        let fps = 30u32;

        let mut enc = MediaFoundationEncoder::create(
            &out_path,
            Mp4EncoderConfig {
                width,
                height,
                fps,
                bitrate_bps: 1_500_000,
                include_audio: true,
            },
        )
        .expect("create Media Foundation H.264/AAC encoder");

        let frame_dur_100ns = 10_000_000i64 / fps as i64;
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        let audio_samples_per_frame = 48_000usize / fps as usize; // 1600 stereo frames

        for i in 0..10u32 {
            // Fill deterministic gradient BGRA pattern
            for y in 0..height {
                for x in 0..width {
                    let idx = ((y * width + x) * 4) as usize;
                    bgra[idx] = ((x + i * 16) % 256) as u8;
                    bgra[idx + 1] = ((y + i * 12) % 256) as u8;
                    bgra[idx + 2] = 180;
                    bgra[idx + 3] = 255;
                }
            }
            let pts_100ns = i as i64 * frame_dur_100ns;
            enc.write_bgra_frame(&bgra, pts_100ns, frame_dur_100ns)
                .expect("write video frame");

            // 48 kHz stereo sine tone
            let mut pcm = Vec::with_capacity(audio_samples_per_frame * 2);
            for s in 0..audio_samples_per_frame {
                let t = (i as usize * audio_samples_per_frame + s) as f64 / 48_000.0;
                let sample = ((t * 440.0 * 2.0 * std::f64::consts::PI).sin() * 8000.0) as i16;
                pcm.push(sample);
                pcm.push(sample);
            }
            enc.write_audio_pcm_stereo(&pcm, pts_100ns)
                .expect("write audio frame");
        }

        enc.finish().expect("finalize mp4");

        let bytes = fs::read(&out_path).expect("read encoded mp4");
        let _ = fs::remove_file(&out_path);

        assert!(
            bytes.len() > 4096,
            "expected > 4 KB valid MP4, got {} bytes",
            bytes.len()
        );
        assert!(
            bytes.len() >= 12 && &bytes[4..8] == b"ftyp",
            "expected ISO BMFF 'ftyp' box header, got {:?}",
            &bytes[..bytes.len().min(12)]
        );
    }

    #[test]
    fn test_blit_crop_letterbox_and_nv12_dimensions() {
        // Source 400x300, crop 200x100, letterbox into 128x128
        let src = vec![0x80u8; 400 * 300 * 4];
        let mut dst = Vec::new();
        blit_crop_letterbox_bgra(
            &src,
            400,
            300,
            CropRect {
                x: 50,
                y: 40,
                width: 200,
                height: 100,
            },
            128,
            128,
            &mut dst,
        );
        assert_eq!(dst.len(), 128 * 128 * 4);

        // Top border (row 0) should be black letterbox (0,0,0,255)
        assert_eq!(&dst[0..4], &[0, 0, 0, 255]);
        // Center pixel should carry source gray 0x80
        let mid = (64 * 128 + 64) * 4;
        assert_eq!(&dst[mid..mid + 3], &[0x80, 0x80, 0x80]);

        let mut nv12 = Vec::new();
        bgra_to_nv12(&dst, 128, 128, &mut nv12);
        assert_eq!(nv12.len(), 128 * 128 * 3 / 2);
    }
}
