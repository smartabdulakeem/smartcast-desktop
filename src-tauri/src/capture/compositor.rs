//! Pure-Rust BGRA/RGBA compositors for:
//! 1. Dual-WGC App-Locked Window Recording (`blend_stage_overlay_onto_window_bgra`)
//! 2. Native Split-Screen React / Podcast Studio (`compute_split_panes`, `composite_split_frame_bgra`)
//!
//! Zero external dependencies, deterministic fixed-point blitting, 100% unit-testable.

use crate::capture::region::{fit_letterbox_rect, CropRect};
use crate::storage::settings::{ReactContentFit, ReactLayout, VideoResolution};

/// Deep studio charcoal backdrop (`#0B1120`) in BGRA byte order.
const STUDIO_BG_BGRA: [u8; 4] = [32, 17, 11, 255];
/// Slightly lifted slate (`#0F172A`) for an unconnected camera pane (zero ugly error text).
const CAMERA_IDLE_BGRA: [u8; 4] = [42, 23, 15, 255];
/// Crisp 2px studio divider (`#1E293B`) between Content and Camera panes.
const DIVIDER_BGRA: [u8; 4] = [59, 41, 30, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitPaneLayout {
    pub content_rect: CropRect,
    pub camera_rect: CropRect,
    pub divider_rect: CropRect,
}

#[inline]
fn even_down(v: u32) -> u32 {
    v & !1
}

/// Resolves locked H.264 output dimensions for React / Podcast split-screen layouts.
pub fn resolve_react_output_dimensions(layout: ReactLayout, preset: VideoResolution) -> (u32, u32) {
    match layout {
        ReactLayout::SideBySide => match preset {
            VideoResolution::P720 => (1280, 720),
            VideoResolution::P1080 | VideoResolution::Native => (1920, 1080),
        },
        ReactLayout::StackedVertical => match preset {
            VideoResolution::P720 => (720, 1280),
            VideoResolution::P1080 | VideoResolution::Native => (1080, 1920),
        },
        ReactLayout::OverlayPip => match preset {
            VideoResolution::P720 => (1280, 720),
            VideoResolution::P1080 | VideoResolution::Native => (1920, 1080),
        },
    }
}

/// Computes non-overlapping Content, Camera, and 2px Divider rects for `SideBySide` (16:9)
/// or `StackedVertical` (9:16) split-screen layouts.
pub fn compute_split_panes(
    layout: ReactLayout,
    split_fraction: f32,
    swap_panes: bool,
    out_w: u32,
    out_h: u32,
) -> SplitPaneLayout {
    let frac = if split_fraction.is_finite() {
        split_fraction.clamp(0.30, 0.70)
    } else {
        0.50
    };
    let div_size = 2u32;

    match layout {
        ReactLayout::StackedVertical => {
            let usable_h = out_h.saturating_sub(div_size);
            let mut primary_h = even_down((usable_h as f32 * frac).round() as u32)
                .clamp(64.min(usable_h), usable_h.saturating_sub(64).max(1));
            if primary_h == 0 {
                primary_h = usable_h / 2;
            }
            let secondary_h = usable_h.saturating_sub(primary_h);

            let top_rect = CropRect {
                x: 0,
                y: 0,
                width: out_w,
                height: primary_h,
            };
            let divider_rect = CropRect {
                x: 0,
                y: primary_h as i32,
                width: out_w,
                height: div_size.min(out_h.saturating_sub(primary_h)),
            };
            let bottom_rect = CropRect {
                x: 0,
                y: (primary_h + divider_rect.height) as i32,
                width: out_w,
                height: secondary_h,
            };

            if swap_panes {
                // Camera on Top, Content on Bottom (keeping Content share == frac)
                let cam_h = secondary_h;
                let div_y = cam_h as i32;
                let content_y = (cam_h + div_size) as i32;
                SplitPaneLayout {
                    camera_rect: CropRect {
                        x: 0,
                        y: 0,
                        width: out_w,
                        height: cam_h,
                    },
                    divider_rect: CropRect {
                        x: 0,
                        y: div_y,
                        width: out_w,
                        height: div_size.min(out_h.saturating_sub(cam_h)),
                    },
                    content_rect: CropRect {
                        x: 0,
                        y: content_y,
                        width: out_w,
                        height: out_h.saturating_sub(cam_h + div_size),
                    },
                }
            } else {
                SplitPaneLayout {
                    content_rect: top_rect,
                    camera_rect: bottom_rect,
                    divider_rect,
                }
            }
        }
        ReactLayout::SideBySide | ReactLayout::OverlayPip => {
            let usable_w = out_w.saturating_sub(div_size);
            let mut primary_w = even_down((usable_w as f32 * frac).round() as u32)
                .clamp(64.min(usable_w), usable_w.saturating_sub(64).max(1));
            if primary_w == 0 {
                primary_w = usable_w / 2;
            }
            let secondary_w = usable_w.saturating_sub(primary_w);

            if swap_panes {
                let cam_w = secondary_w;
                let div_x = cam_w as i32;
                let content_x = (cam_w + div_size) as i32;
                SplitPaneLayout {
                    camera_rect: CropRect {
                        x: 0,
                        y: 0,
                        width: cam_w,
                        height: out_h,
                    },
                    divider_rect: CropRect {
                        x: div_x,
                        y: 0,
                        width: div_size.min(out_w.saturating_sub(cam_w)),
                        height: out_h,
                    },
                    content_rect: CropRect {
                        x: content_x,
                        y: 0,
                        width: out_w.saturating_sub(cam_w + div_size),
                        height: out_h,
                    },
                }
            } else {
                SplitPaneLayout {
                    content_rect: CropRect {
                        x: 0,
                        y: 0,
                        width: primary_w,
                        height: out_h,
                    },
                    divider_rect: CropRect {
                        x: primary_w as i32,
                        y: 0,
                        width: div_size.min(out_w.saturating_sub(primary_w)),
                        height: out_h,
                    },
                    camera_rect: CropRect {
                        x: (primary_w + div_size) as i32,
                        y: 0,
                        width: secondary_w,
                        height: out_h,
                    },
                }
            }
        }
    }
}

/// Premultiplied BGRA alpha-blends `viewer-stage` (`stage_bgra`) onto a target App-Locked
/// window capture (`window_bgra`), aligned at monitor-local offset `(win_local_x, win_local_y)`.
///
/// Pixels with `alpha <= 2` are skipped cleanly so zero faint tinting or shield artifacts leak.
#[allow(clippy::too_many_arguments)]
pub fn blend_stage_overlay_onto_window_bgra(
    window_bgra: &[u8],
    win_w: u32,
    win_h: u32,
    stage_bgra: &[u8],
    stage_w: u32,
    stage_h: u32,
    win_local_x: i32,
    win_local_y: i32,
    out_bgra: &mut Vec<u8>,
) {
    let expected_win = (win_w as usize) * (win_h as usize) * 4;
    if expected_win == 0 || window_bgra.len() < expected_win {
        out_bgra.clear();
        return;
    }

    if out_bgra.len() != expected_win {
        out_bgra.resize(expected_win, 0);
    }
    out_bgra.copy_from_slice(&window_bgra[..expected_win]);

    let expected_stage = (stage_w as usize) * (stage_h as usize) * 4;
    if expected_stage == 0 || stage_bgra.len() < expected_stage {
        return;
    }

    let win_w_i = win_w as i32;
    let win_h_i = win_h as i32;
    let stage_w_i = stage_w as i32;
    let stage_h_i = stage_h as i32;

    // Intersection range in window-local coordinates
    let y_start = (0 - win_local_y).max(0).min(win_h_i);
    let y_end = (stage_h_i - win_local_y).max(0).min(win_h_i);
    let x_start = (0 - win_local_x).max(0).min(win_w_i);
    let x_end = (stage_w_i - win_local_x).max(0).min(win_w_i);

    if x_start >= x_end || y_start >= y_end {
        return;
    }

    for wy in y_start..y_end {
        let sy = (wy + win_local_y) as usize;
        let stage_row_base = sy * (stage_w as usize) * 4;
        let dst_row_base = (wy as usize) * (win_w as usize) * 4;

        for wx in x_start..x_end {
            let sx = (wx + win_local_x) as usize;
            let s_idx = stage_row_base + sx * 4;
            let a = stage_bgra[s_idx + 3];
            if a <= 2 {
                continue;
            }
            let d_idx = dst_row_base + (wx as usize) * 4;
            if a >= 253 {
                out_bgra[d_idx] = stage_bgra[s_idx];
                out_bgra[d_idx + 1] = stage_bgra[s_idx + 1];
                out_bgra[d_idx + 2] = stage_bgra[s_idx + 2];
                out_bgra[d_idx + 3] = 255;
            } else {
                let inv_a = (255 - a) as u16;
                let sb = stage_bgra[s_idx] as u16;
                let sg = stage_bgra[s_idx + 1] as u16;
                let sr = stage_bgra[s_idx + 2] as u16;

                let db = out_bgra[d_idx] as u16;
                let dg = out_bgra[d_idx + 1] as u16;
                let dr = out_bgra[d_idx + 2] as u16;

                out_bgra[d_idx] = (sb + ((db * inv_a + 127) / 255)).min(255) as u8;
                out_bgra[d_idx + 1] = (sg + ((dg * inv_a + 127) / 255)).min(255) as u8;
                out_bgra[d_idx + 2] = (sr + ((dr * inv_a + 127) / 255)).min(255) as u8;
                out_bgra[d_idx + 3] = 255;
            }
        }
    }
}

fn fill_rect_bgra(dst: &mut [u8], dst_w: u32, dst_h: u32, rect: CropRect, color: [u8; 4]) {
    let x0 = rect.x.max(0) as u32;
    let y0 = rect.y.max(0) as u32;
    let x1 = (x0.saturating_add(rect.width)).min(dst_w);
    let y1 = (y0.saturating_add(rect.height)).min(dst_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        let row_base = (y as usize) * (dst_w as usize) * 4;
        for x in x0..x1 {
            let idx = row_base + (x as usize) * 4;
            dst[idx..idx + 4].copy_from_slice(&color);
        }
    }
}

/// Computes a centered source sub-crop inside `(src_w, src_h)` that matches the destination aspect
/// ratio (`dst_w / dst_h`) for edge-to-edge `cover` / `fill` blitting with zero distortion.
fn compute_cover_source_crop(
    crop_x: u32,
    crop_y: u32,
    crop_w: u32,
    crop_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> (u32, u32, u32, u32) {
    if crop_w == 0 || crop_h == 0 || dst_w == 0 || dst_h == 0 {
        return (crop_x, crop_y, crop_w, crop_h);
    }
    let src_ratio = crop_w as f64 / crop_h as f64;
    let dst_ratio = dst_w as f64 / dst_h as f64;

    if src_ratio > dst_ratio {
        // Source is wider than destination -> trim left & right equally
        let new_w = ((crop_h as f64 * dst_ratio).round() as u32).clamp(1, crop_w);
        let dx = (crop_w - new_w) / 2;
        (crop_x + dx, crop_y, new_w, crop_h)
    } else {
        // Source is taller than destination -> trim top & bottom equally
        let new_h = ((crop_w as f64 / dst_ratio).round() as u32).clamp(1, crop_h);
        let dy = (crop_h - new_h) / 2;
        (crop_x, crop_y + dy, crop_w, new_h)
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_scaled_rect(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    sx0: u32,
    sy0: u32,
    sw: u32,
    sh: u32,
    src_is_rgba: bool,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dx0: u32,
    dy0: u32,
    dw: u32,
    dh: u32,
) {
    if src_w == 0 || src_h == 0 || sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return;
    }
    let clamped_dw = dw.min(dst_w.saturating_sub(dx0));
    let clamped_dh = dh.min(dst_h.saturating_sub(dy0));
    if clamped_dw == 0 || clamped_dh == 0 {
        return;
    }

    let step_x: u64 = ((sw as u64) << 16) / (clamped_dw as u64);
    let step_y: u64 = ((sh as u64) << 16) / (clamped_dh as u64);

    for dy in 0..clamped_dh {
        let sy = (sy0 + (((dy as u64 * step_y) >> 16) as u32).min(sh - 1)).min(src_h - 1);
        let src_row_base = (sy as usize) * (src_w as usize) * 4;
        let dst_row_base = ((dy0 + dy) as usize) * (dst_w as usize) * 4;
        let mut sx_fp: u64 = 0;

        for dx in 0..clamped_dw {
            let sx = (sx0 + ((sx_fp >> 16) as u32).min(sw - 1)).min(src_w - 1);
            sx_fp += step_x;
            let s_idx = src_row_base + (sx as usize) * 4;
            let d_idx = dst_row_base + ((dx0 + dx) as usize) * 4;

            if src_is_rgba {
                // RGBA -> BGRA
                dst[d_idx] = src[s_idx + 2];
                dst[d_idx + 1] = src[s_idx + 1];
                dst[d_idx + 2] = src[s_idx];
                dst[d_idx + 3] = 255;
            } else {
                dst[d_idx] = src[s_idx];
                dst[d_idx + 1] = src[s_idx + 1];
                dst[d_idx + 2] = src[s_idx + 2];
                dst[d_idx + 3] = 255;
            }
        }
    }
}

/// Composes a React / Podcast split-screen BGRA frame combining:
/// - `content_bgra` (monitor/region/app-locked WGC capture, cropped to `content_crop`) into `panes.content_rect`
/// - `camera_rgba` (optional live RGBA camera frame from `/split-cam-ingest`) into `panes.camera_rect` (edge-to-edge `cover`)
/// - Crisp 2px divider into `panes.divider_rect`
#[allow(clippy::too_many_arguments)]
pub fn composite_split_frame_bgra(
    content_bgra: &[u8],
    content_w: u32,
    content_h: u32,
    content_crop: CropRect,
    content_fit: ReactContentFit,
    camera_rgba: Option<(&[u8], u32, u32)>,
    panes: SplitPaneLayout,
    out_w: u32,
    out_h: u32,
    out_bgra: &mut Vec<u8>,
) {
    let dst_len = (out_w as usize) * (out_h as usize) * 4;
    if out_bgra.len() != dst_len {
        out_bgra.resize(dst_len, 0);
    }
    if dst_len == 0 {
        return;
    }

    // 1. Studio dark charcoal background
    for px in out_bgra.chunks_exact_mut(4) {
        px.copy_from_slice(&STUDIO_BG_BGRA);
    }

    // 2. Content pane (Fit letterbox or Fill edge-to-edge cover)
    let expected_content = (content_w as usize) * (content_h as usize) * 4;
    if expected_content > 0 && content_bgra.len() >= expected_content {
        let cx = (content_crop.x.max(0) as u32).min(content_w.saturating_sub(1));
        let cy = (content_crop.y.max(0) as u32).min(content_h.saturating_sub(1));
        let cw = content_crop.width.clamp(1, content_w.saturating_sub(cx).max(1));
        let ch = content_crop.height.clamp(1, content_h.saturating_sub(cy).max(1));

        let pr = panes.content_rect;
        let px0 = pr.x.max(0) as u32;
        let py0 = pr.y.max(0) as u32;

        match content_fit {
            ReactContentFit::Fit => {
                let fitted = fit_letterbox_rect(cw, ch, pr.width, pr.height);
                blit_scaled_rect(
                    content_bgra,
                    content_w,
                    content_h,
                    cx,
                    cy,
                    cw,
                    ch,
                    false,
                    out_bgra,
                    out_w,
                    out_h,
                    px0 + fitted.x.max(0) as u32,
                    py0 + fitted.y.max(0) as u32,
                    fitted.width,
                    fitted.height,
                );
            }
            ReactContentFit::Fill => {
                let (sx, sy, sw, sh) =
                    compute_cover_source_crop(cx, cy, cw, ch, pr.width, pr.height);
                blit_scaled_rect(
                    content_bgra,
                    content_w,
                    content_h,
                    sx,
                    sy,
                    sw,
                    sh,
                    false,
                    out_bgra,
                    out_w,
                    out_h,
                    px0,
                    py0,
                    pr.width,
                    pr.height,
                );
            }
        }
    }

    // 3. Camera pane (always edge-to-edge cover when live, clean dark slate when waiting/muted)
    let cr = panes.camera_rect;
    fill_rect_bgra(out_bgra, out_w, out_h, cr, CAMERA_IDLE_BGRA);
    if let Some((cam_bytes, cam_w, cam_h)) = camera_rgba {
        let expected_cam = (cam_w as usize) * (cam_h as usize) * 4;
        if expected_cam > 0 && cam_bytes.len() >= expected_cam {
            let (sx, sy, sw, sh) =
                compute_cover_source_crop(0, 0, cam_w, cam_h, cr.width, cr.height);
            blit_scaled_rect(
                cam_bytes,
                cam_w,
                cam_h,
                sx,
                sy,
                sw,
                sh,
                true,
                out_bgra,
                out_w,
                out_h,
                cr.x.max(0) as u32,
                cr.y.max(0) as u32,
                cr.width,
                cr.height,
            );
        }
    }

    // 4. Crisp 2px divider
    fill_rect_bgra(out_bgra, out_w, out_h, panes.divider_rect, DIVIDER_BGRA);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_stage_overlay_premultiplied_and_shield_skip() {
        // 4x4 opaque blue window (BGRA = 200, 100, 50, 255)
        let mut win = vec![0u8; 4 * 4 * 4];
        for px in win.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 100, 50, 255]);
        }

        // 8x8 stage positioned so window sits at monitor-local (2, 2)
        let mut stage = vec![0u8; 8 * 8 * 4];
        // Pixel (2, 2) -> window (0, 0): alpha=1 (hit shield) MUST be skipped cleanly!
        let idx_shield = (2 * 8 + 2) * 4;
        stage[idx_shield..idx_shield + 4].copy_from_slice(&[1, 1, 1, 1]);

        // Pixel (3, 2) -> window (1, 0): opaque red annotation (BGRA = 0, 0, 255, 255)
        let idx_opaque = (2 * 8 + 3) * 4;
        stage[idx_opaque..idx_opaque + 4].copy_from_slice(&[0, 0, 255, 255]);

        // Pixel (4, 3) -> window (2, 1): 50% premultiplied green (BGRA = 0, 128, 0, 128)
        let idx_semi = (3 * 8 + 4) * 4;
        stage[idx_semi..idx_semi + 4].copy_from_slice(&[0, 128, 0, 128]);

        let mut out = Vec::new();
        blend_stage_overlay_onto_window_bgra(&win, 4, 4, &stage, 8, 8, 2, 2, &mut out);

        // Shield pixel stays bit-identical to original window pixel
        assert_eq!(&out[0..4], &[200, 100, 50, 255]);
        // Opaque red annotation overwrites cleanly
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
        // Semi-transparent green blends smoothly over blue window
        let semi_dst = (1 * 4 + 2) * 4;
        assert!(out[semi_dst + 1] > 170 && out[semi_dst + 1] < 185);
        assert!(out[semi_dst] > 95 && out[semi_dst] < 105);
        assert_eq!(out[semi_dst + 3], 255);
    }

    #[test]
    fn test_split_pane_geometry_and_compositor() {
        assert_eq!(
            resolve_react_output_dimensions(ReactLayout::SideBySide, VideoResolution::P1080),
            (1920, 1080)
        );
        assert_eq!(
            resolve_react_output_dimensions(ReactLayout::StackedVertical, VideoResolution::P1080),
            (1080, 1920)
        );
        assert_eq!(
            resolve_react_output_dimensions(ReactLayout::StackedVertical, VideoResolution::P720),
            (720, 1280)
        );

        // 16:9 Side-by-Side 50/50 non-overlapping
        let sbs = compute_split_panes(ReactLayout::SideBySide, 0.50, false, 1920, 1080);
        assert_eq!(sbs.content_rect.x, 0);
        assert_eq!(sbs.divider_rect.x as u32, sbs.content_rect.width);
        assert_eq!(
            sbs.camera_rect.x as u32,
            sbs.content_rect.width + sbs.divider_rect.width
        );
        assert_eq!(
            sbs.content_rect.width + sbs.divider_rect.width + sbs.camera_rect.width,
            1920
        );

        // Swapped 9:16 Stacked Vertical (60% content on Bottom, 40% camera on Top)
        let stacked_swap = compute_split_panes(ReactLayout::StackedVertical, 0.60, true, 1080, 1920);
        assert_eq!(stacked_swap.camera_rect.y, 0);
        assert!(stacked_swap.content_rect.y > 0);
        assert!(stacked_swap.content_rect.height > stacked_swap.camera_rect.height);
        assert_eq!(
            stacked_swap.camera_rect.height
                + stacked_swap.divider_rect.height
                + stacked_swap.content_rect.height,
            1920
        );

        // Composite a small 160x100 Side-by-Side frame: green content BGRA + red camera RGBA
        let panes = compute_split_panes(ReactLayout::SideBySide, 0.50, false, 160, 100);
        let mut content = vec![0u8; 80 * 80 * 4];
        for px in content.chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 220, 0, 255]); // Green in BGRA
        }
        let mut cam_rgba = vec![0u8; 64 * 48 * 4];
        for px in cam_rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[240, 20, 10, 255]); // Red in RGBA -> BGRA (10, 20, 240, 255)
        }

        let mut out = Vec::new();
        composite_split_frame_bgra(
            &content,
            80,
            80,
            CropRect {
                x: 0,
                y: 0,
                width: 80,
                height: 80,
            },
            ReactContentFit::Fill,
            Some((&cam_rgba, 64, 48)),
            panes,
            160,
            100,
            &mut out,
        );

        assert_eq!(out.len(), 160 * 100 * 4);
        // Left pane center should be Green BGRA
        let left_px = (50 * 160 + 30) * 4;
        assert_eq!(&out[left_px..left_px + 4], &[0, 220, 0, 255]);
        // Right pane center should be Red converted from RGBA -> BGRA
        let right_px = (50 * 160 + 120) * 4;
        assert_eq!(&out[right_px..right_px + 4], &[10, 20, 240, 255]);

        // Missing camera falls back cleanly to dark studio slate (zero garbage/text)
        composite_split_frame_bgra(
            &content,
            80,
            80,
            CropRect {
                x: 0,
                y: 0,
                width: 80,
                height: 80,
            },
            ReactContentFit::Fit,
            None,
            panes,
            160,
            100,
            &mut out,
        );
        assert_eq!(&out[right_px..right_px + 4], &CAMERA_IDLE_BGRA);
    }
}
