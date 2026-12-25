import type { CameraLayoutMode, CameraWindowRect } from './types';

/**
 * Pure-TypeScript geometry and split-state calculations for Social-Media Reaction Camera modes
 * (`half_top`, `half_bottom`, `corner_large`) and 1-tap expand/shrink toggling.
 * 1:1 port of Android `CameraLayoutGeometry.kt` — zero DOM dependencies.
 */

export const MIN_SPLIT_FRACTION = 0.3;
export const MAX_SPLIT_FRACTION = 0.65;
export const DEFAULT_SPLIT_FRACTION = 0.45;

const CORNER_LARGE_WIDTH_FRACTION = 0.46;
const CORNER_LARGE_HEIGHT_FRACTION = 0.36;
const CORNER_LARGE_MIN_WIDTH_DP = 160;
const CORNER_LARGE_MAX_WIDTH_DP = 340;
const CORNER_LARGE_MIN_HEIGHT_DP = 200;
const CORNER_LARGE_MAX_HEIGHT_DP = 420;
const CORNER_LARGE_MARGIN_DP = 16;

function clamp(value: number, minVal: number, maxVal: number): number {
  return Math.min(maxVal, Math.max(minVal, value));
}

export function clampSplitFraction(fraction: number): number {
  if (!Number.isFinite(fraction)) {
    return DEFAULT_SPLIT_FRACTION;
  }
  return clamp(fraction, MIN_SPLIT_FRACTION, MAX_SPLIT_FRACTION);
}

export function computeCameraRect(
  mode: CameraLayoutMode,
  splitFraction: number,
  screenW: number,
  screenH: number,
  dpr: number,
): CameraWindowRect | null {
  if (mode === 'bubble') return null;

  const safeW = Number.isFinite(screenW) ? Math.max(1, Math.round(screenW)) : 1;
  const safeH = Number.isFinite(screenH) ? Math.max(1, Math.round(screenH)) : 1;
  const safeDpr = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  const clampedFraction = clampSplitFraction(splitFraction);

  switch (mode) {
    case 'half_top': {
      const height = clamp(Math.round(safeH * clampedFraction), 1, safeH);
      return {
        x: 0,
        y: 0,
        width: safeW,
        height,
      };
    }
    case 'half_bottom': {
      const height = clamp(Math.round(safeH * clampedFraction), 1, safeH);
      return {
        x: 0,
        y: Math.max(0, safeH - height),
        width: safeW,
        height,
      };
    }
    case 'corner_large': {
      const minW = Math.min(Math.round(CORNER_LARGE_MIN_WIDTH_DP * safeDpr), safeW);
      const maxW = Math.max(
        minW,
        Math.min(Math.round(CORNER_LARGE_MAX_WIDTH_DP * safeDpr), safeW),
      );
      const width = clamp(
        clamp(Math.round(safeW * CORNER_LARGE_WIDTH_FRACTION), minW, maxW),
        1,
        safeW,
      );

      const minH = Math.min(Math.round(CORNER_LARGE_MIN_HEIGHT_DP * safeDpr), safeH);
      const maxH = Math.max(
        minH,
        Math.min(Math.round(CORNER_LARGE_MAX_HEIGHT_DP * safeDpr), safeH),
      );
      const height = clamp(
        clamp(Math.round(safeH * CORNER_LARGE_HEIGHT_FRACTION), minH, maxH),
        1,
        safeH,
      );

      const margin = Math.max(0, Math.round(CORNER_LARGE_MARGIN_DP * safeDpr));
      const maxX = Math.max(0, safeW - width);
      const maxY = Math.max(0, safeH - height);
      const x = clamp(margin, 0, maxX);
      const y = clamp(safeH - height - margin, 0, maxY);
      return { x, y, width, height };
    }
  }
}

export function adjustSplitFractionByDrag(
  mode: CameraLayoutMode,
  currentFraction: number,
  dyPx: number,
  screenH: number,
): number {
  const clampedCurrent = clampSplitFraction(currentFraction);
  if (!Number.isFinite(screenH) || screenH <= 0 || !Number.isFinite(dyPx)) {
    return clampedCurrent;
  }
  const delta = dyPx / screenH;
  switch (mode) {
    case 'half_top':
      return clampSplitFraction(clampedCurrent + delta);
    case 'half_bottom':
      return clampSplitFraction(clampedCurrent - delta);
    case 'bubble':
    case 'corner_large':
      return clampedCurrent;
  }
}

export function nextToggleCameraLayout(
  current: CameraLayoutMode,
  lastReactionLayout: CameraLayoutMode = 'half_top',
): CameraLayoutMode {
  if (current === 'bubble') {
    return lastReactionLayout === 'bubble' ? 'half_top' : lastReactionLayout;
  }
  return 'bubble';
}
