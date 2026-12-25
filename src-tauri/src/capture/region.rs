use crate::storage::settings::{BitratePreset, VideoResolution};
use serde::{Deserialize, Serialize};

pub const MIN_ENCODE_DIM: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectSnap {
    Free,
    Ratio16x9,
    Ratio9x16,
    Ratio1x1,
}

#[inline]
fn even_down(v: u32) -> u32 {
    v & !1
}

/// Clamps `target` (in virtual desktop screen coordinates, which may be negative on
/// monitors left/above primary) strictly inside `monitor`, converts to monitor-local
/// `(offset_x, offset_y, width, height)`, and snaps width & height to even H.264
/// dimensions `>= 64` (bounded by the monitor's own even dimensions).
pub fn resolve_even_crop(target: CropRect, monitor: CropRect) -> CropRect {
    let max_even_w = even_down(monitor.width);
    let max_even_h = even_down(monitor.height);
    if max_even_w < 2 || max_even_h < 2 {
        return CropRect {
            x: 0,
            y: 0,
            width: max_even_w,
            height: max_even_h,
        };
    }

    let mon_left = monitor.x as i64;
    let mon_top = monitor.y as i64;
    let mon_right = mon_left + monitor.width as i64;
    let mon_bottom = mon_top + monitor.height as i64;

    let tgt_left = target.x as i64;
    let tgt_top = target.y as i64;
    let tgt_right = tgt_left + target.width as i64;
    let tgt_bottom = tgt_top + target.height as i64;

    let clamped_left = tgt_left.clamp(mon_left, mon_right);
    let clamped_top = tgt_top.clamp(mon_top, mon_bottom);
    let clamped_right = tgt_right.clamp(mon_left, mon_right);
    let clamped_bottom = tgt_bottom.clamp(mon_top, mon_bottom);

    let raw_w = (clamped_right - clamped_left).max(0) as u32;
    let raw_h = (clamped_bottom - clamped_top).max(0) as u32;

    let min_w = MIN_ENCODE_DIM.min(max_even_w);
    let min_h = MIN_ENCODE_DIM.min(max_even_h);

    let w = even_down(raw_w).max(min_w).min(max_even_w);
    let h = even_down(raw_h).max(min_h).min(max_even_h);

    let local_x = (clamped_left - mon_left).max(0) as u32;
    let local_y = (clamped_top - mon_top).max(0) as u32;

    let offset_x = local_x.min(monitor.width.saturating_sub(w));
    let offset_y = local_y.min(monitor.height.saturating_sub(h));

    CropRect {
        x: offset_x as i32,
        y: offset_y as i32,
        width: w,
        height: h,
    }
}

/// Resolves H.264-safe even output dimensions from a crop size and user preset.
/// Caps height to 720 (`P720`) or 1080 (`P1080`) preserving aspect ratio without upscaling,
/// or keeps native even dimensions for `VideoResolution::Native`.
pub fn resolve_output_dimensions(crop_w: u32, crop_h: u32, preset: VideoResolution) -> (u32, u32) {
    let src_w = even_down(crop_w).max(MIN_ENCODE_DIM);
    let src_h = even_down(crop_h).max(MIN_ENCODE_DIM);

    let max_h = match preset {
        VideoResolution::P720 => 720,
        VideoResolution::P1080 => 1080,
        VideoResolution::Native => return (src_w, src_h),
    };

    if src_h <= max_h {
        return (src_w, src_h);
    }

    let scale = max_h as f64 / src_h as f64;
    let out_h = even_down(max_h).max(MIN_ENCODE_DIM);
    let out_w = even_down((src_w as f64 * scale).round().max(0.0) as u32).max(MIN_ENCODE_DIM);
    (out_w, out_h)
}

/// Computes an aspect-preserving centered destination rectangle strictly inside `(dst_w, dst_h)`.
/// Prevents encoder crashes when a tracked single-app window is resized mid-recording.
pub fn fit_letterbox_rect(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> CropRect {
    if dst_w == 0 || dst_h == 0 {
        return CropRect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
    }
    if src_w == 0 || src_h == 0 {
        return CropRect {
            x: 0,
            y: 0,
            width: dst_w,
            height: dst_h,
        };
    }

    let scale_x = dst_w as f64 / src_w as f64;
    let scale_y = dst_h as f64 / src_h as f64;
    let scale = scale_x.min(scale_y);

    let fit_w = ((src_w as f64 * scale).round() as u32).clamp(1, dst_w);
    let fit_h = ((src_h as f64 * scale).round() as u32).clamp(1, dst_h);
    let x = ((dst_w - fit_w) / 2) as i32;
    let y = ((dst_h - fit_h) / 2) as i32;

    CropRect {
        x,
        y,
        width: fit_w,
        height: fit_h,
    }
}

/// Snaps a virtual-screen `rect` to an aspect ratio preset while keeping it strictly inside
/// `monitor` with even H.264-aligned dimensions `>= 64`.
pub fn snap_crop_aspect(rect: CropRect, snap: AspectSnap, monitor: CropRect) -> CropRect {
    let max_even_w = even_down(monitor.width);
    let max_even_h = even_down(monitor.height);
    if max_even_w < 2 || max_even_h < 2 {
        return monitor;
    }

    let local = resolve_even_crop(rect, monitor);
    let (mut w, mut h) = (local.width, local.height);

    let target_ratio = match snap {
        AspectSnap::Free => None,
        AspectSnap::Ratio16x9 => Some(16.0_f64 / 9.0_f64),
        AspectSnap::Ratio9x16 => Some(9.0_f64 / 16.0_f64),
        AspectSnap::Ratio1x1 => Some(1.0_f64),
    };

    if let Some(ratio) = target_ratio {
        let min_w = MIN_ENCODE_DIM.min(max_even_w);
        let min_h = MIN_ENCODE_DIM.min(max_even_h);
        let cur_ratio = w as f64 / h.max(1) as f64;

        if cur_ratio > ratio {
            // Too wide: shrink width to match height
            w = even_down((h as f64 * ratio).round().max(0.0) as u32)
                .max(min_w)
                .min(max_even_w);
            h = even_down((w as f64 / ratio).round().max(0.0) as u32)
                .max(min_h)
                .min(max_even_h);
        } else {
            // Too tall: shrink height to match width
            h = even_down((w as f64 / ratio).round().max(0.0) as u32)
                .max(min_h)
                .min(max_even_h);
            w = even_down((h as f64 * ratio).round().max(0.0) as u32)
                .max(min_w)
                .min(max_even_w);
        }
    }

    // Center inside the original local rect, then clamp strictly inside monitor bounds.
    let cx = local.x as i64 + (local.width as i64) / 2;
    let cy = local.y as i64 + (local.height as i64) / 2;
    let local_x = (cx - (w as i64) / 2).clamp(0, monitor.width.saturating_sub(w) as i64);
    let local_y = (cy - (h as i64) / 2).clamp(0, monitor.height.saturating_sub(h) as i64);

    CropRect {
        x: monitor.x.saturating_add(local_x as i32),
        y: monitor.y.saturating_add(local_y as i32),
        width: w,
        height: h,
    }
}

/// Resolves target H.264 average bitrate in bits/sec.
/// Base 1080p@30fps presets: `Light` ~4 Mbps, `Balanced` ~8 Mbps, `Crisp` ~14 Mbps,
/// scaled smoothly for resolution (720p vs 1080p vs native 1440p/4K) and frame rate (30 vs 60 fps).
pub fn resolve_bitrate_bps(preset: BitratePreset, width: u32, height: u32, fps: u32) -> u32 {
    let base_1080p30: f64 = match preset {
        BitratePreset::Light => 4_000_000.0,
        BitratePreset::Balanced => 8_000_000.0,
        BitratePreset::Crisp => 14_000_000.0,
    };

    let pixels = (width.max(MIN_ENCODE_DIM) as f64) * (height.max(MIN_ENCODE_DIM) as f64);
    let pixel_scale = (pixels / (1920.0 * 1080.0)).sqrt().clamp(0.45, 2.0);
    let fps_scale = if fps >= 55 {
        1.35
    } else if fps <= 24 {
        0.85
    } else {
        1.0
    };

    let bps = (base_1080p30 * pixel_scale * fps_scale).round() as u32;
    bps.clamp(1_500_000, 35_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_crop_enforces_even_h264_dims_and_clamps_monitor() {
        let neg_monitor = CropRect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let off_monitor_odd_target = CropRect {
            x: -2000,
            y: -10,
            width: 1281,
            height: 721,
        };

        let crop = resolve_even_crop(off_monitor_odd_target, neg_monitor);
        assert!(crop.x >= 0);
        assert!(crop.y >= 0);
        assert!(crop.width >= 64 && crop.width % 2 == 0);
        assert!(crop.height >= 64 && crop.height % 2 == 0);
        assert!(crop.x as u32 + crop.width <= neg_monitor.width);
        assert!(crop.y as u32 + crop.height <= neg_monitor.height);
        assert_eq!(crop.x, 0);
        assert_eq!(crop.y, 0);
        assert_eq!(crop.width, 1200);
        assert_eq!(crop.height, 710);

        // Completely tiny / out-of-bounds target still produces >= 64x64 even crop strictly inside monitor
        let tiny_oob = CropRect {
            x: 5000,
            y: 5000,
            width: 15,
            height: 17,
        };
        let tiny_crop = resolve_even_crop(tiny_oob, neg_monitor);
        assert!(tiny_crop.width >= 64 && tiny_crop.width % 2 == 0);
        assert!(tiny_crop.height >= 64 && tiny_crop.height % 2 == 0);
        assert!(tiny_crop.x >= 0 && tiny_crop.y >= 0);
        assert!(tiny_crop.x as u32 + tiny_crop.width <= neg_monitor.width);
        assert!(tiny_crop.y as u32 + tiny_crop.height <= neg_monitor.height);

        // Mid-recording window resizes fit cleanly inside locked 1920x1080 encoder surface
        for (sw, sh) in [(1920, 1080), (400, 900), (2560, 400), (65, 65), (1280, 720)] {
            let fitted = fit_letterbox_rect(sw, sh, 1920, 1080);
            assert!(fitted.x >= 0 && fitted.y >= 0);
            assert!(fitted.width > 0 && fitted.height > 0);
            assert!(fitted.x as u32 + fitted.width <= 1920);
            assert!(fitted.y as u32 + fitted.height <= 1080);
        }

        // Output dimensions enforce even H.264 alignment across P720, P1080, Native
        let (w720, h720) = resolve_output_dimensions(1920, 1080, VideoResolution::P720);
        assert_eq!((w720, h720), (1280, 720));

        let (w1080, h1080) = resolve_output_dimensions(2560, 1440, VideoResolution::P1080);
        assert_eq!((w1080, h1080), (1920, 1080));

        let (wnat, hnat) = resolve_output_dimensions(1367, 769, VideoResolution::Native);
        assert_eq!(wnat % 2, 0);
        assert_eq!(hnat % 2, 0);
        assert!(wnat >= 64 && hnat >= 64);

        // Aspect snapping stays within negative monitor with even dims
        let snapped = snap_crop_aspect(
            CropRect {
                x: -1600,
                y: 100,
                width: 900,
                height: 900,
            },
            AspectSnap::Ratio16x9,
            neg_monitor,
        );
        assert!(snapped.width % 2 == 0 && snapped.height % 2 == 0);
        assert!(snapped.x >= neg_monitor.x && snapped.y >= neg_monitor.y);
        assert!(snapped.x + snapped.width as i32 <= neg_monitor.x + neg_monitor.width as i32);
        assert!(snapped.y + snapped.height as i32 <= neg_monitor.y + neg_monitor.height as i32);

        // Bitrate scaling orders Light < Balanced < Crisp
        let b_light = resolve_bitrate_bps(BitratePreset::Light, 1920, 1080, 30);
        let b_bal = resolve_bitrate_bps(BitratePreset::Balanced, 1920, 1080, 30);
        let b_crisp = resolve_bitrate_bps(BitratePreset::Crisp, 1920, 1080, 30);
        assert!(b_light < b_bal && b_bal < b_crisp);
    }
}
