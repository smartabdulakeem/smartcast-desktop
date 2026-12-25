import { describe, expect, it } from 'vitest';
import {
  DEFAULT_SPLIT_FRACTION,
  MAX_SPLIT_FRACTION,
  MIN_SPLIT_FRACTION,
  adjustSplitFractionByDrag,
  clampSplitFraction,
  computeCameraRect,
  nextToggleCameraLayout,
} from '../camera-geometry';

describe('CameraLayoutGeometry', () => {
  it('exports exact Android split fraction constants and clamps non-finite/out-of-range values', () => {
    expect(MIN_SPLIT_FRACTION).toBeCloseTo(0.3, 5);
    expect(MAX_SPLIT_FRACTION).toBeCloseTo(0.65, 5);
    expect(DEFAULT_SPLIT_FRACTION).toBeCloseTo(0.45, 5);

    expect(clampSplitFraction(0.1)).toBeCloseTo(0.3, 5);
    expect(clampSplitFraction(0.9)).toBeCloseTo(0.65, 5);
    expect(clampSplitFraction(0.5)).toBeCloseTo(0.5, 5);
    expect(clampSplitFraction(Number.NaN)).toBeCloseTo(0.45, 5);
    expect(clampSplitFraction(Number.POSITIVE_INFINITY)).toBeCloseTo(0.45, 5);
  });

  it('returns null for bubble mode', () => {
    expect(computeCameraRect('bubble', 0.45, 1920, 1080, 1)).toBeNull();
  });

  it('computes clamped half_top and half_bottom rects', () => {
    const topDefault = computeCameraRect('half_top', 0.45, 1920, 1080, 1);
    expect(topDefault).toEqual({ x: 0, y: 0, width: 1920, height: 486 });

    const topClampedLow = computeCameraRect('half_top', 0.05, 1920, 1000, 1);
    expect(topClampedLow).toEqual({ x: 0, y: 0, width: 1920, height: 300 });

    const bottomClampedHigh = computeCameraRect('half_bottom', 0.99, 1920, 1000, 1);
    expect(bottomClampedHigh).toEqual({ x: 0, y: 350, width: 1920, height: 650 });
  });

  it('computes corner_large bounds clamped to screen and DPR limits', () => {
    // Desktop 1920x1080 @ 1x DPR: width capped at maxW=340, height=round(1080*0.36)=389 (within 200..420)
    const desktop = computeCameraRect('corner_large', 0.45, 1920, 1080, 1);
    expect(desktop).toEqual({
      x: 16,
      y: 1080 - 389 - 16,
      width: 340,
      height: 389,
    });

    // Very small screen: rect must still stay completely inside [0..screenW] x [0..screenH]
    const tiny = computeCameraRect('corner_large', 0.45, 120, 150, 2);
    expect(tiny).not.toBeNull();
    if (tiny) {
      expect(tiny.x).toBeGreaterThanOrEqual(0);
      expect(tiny.y).toBeGreaterThanOrEqual(0);
      expect(tiny.x + tiny.width).toBeLessThanOrEqual(120);
      expect(tiny.y + tiny.height).toBeLessThanOrEqual(150);
    }
  });

  it('adjusts split fraction in opposite drag directions for half_top vs half_bottom', () => {
    // Dragging down (+100px on 1000px screen) expands half_top (+0.10)
    expect(adjustSplitFractionByDrag('half_top', 0.45, 100, 1000)).toBeCloseTo(0.55, 5);
    // Dragging down (+100px) shrinks half_bottom (-0.10)
    expect(adjustSplitFractionByDrag('half_bottom', 0.45, 100, 1000)).toBeCloseTo(0.35, 5);
    // Dragging up (-100px) expands half_bottom (+0.10)
    expect(adjustSplitFractionByDrag('half_bottom', 0.45, -100, 1000)).toBeCloseTo(0.55, 5);

    // Clamps to [0.30, 0.65]
    expect(adjustSplitFractionByDrag('half_top', 0.6, 500, 1000)).toBeCloseTo(0.65, 5);
    expect(adjustSplitFractionByDrag('half_bottom', 0.35, 500, 1000)).toBeCloseTo(0.3, 5);

    // Non-split modes and invalid screenH preserve clamped fraction
    expect(adjustSplitFractionByDrag('bubble', 0.45, 200, 1000)).toBeCloseTo(0.45, 5);
    expect(adjustSplitFractionByDrag('corner_large', 0.45, 200, 1000)).toBeCloseTo(0.45, 5);
    expect(adjustSplitFractionByDrag('half_top', 0.45, 200, 0)).toBeCloseTo(0.45, 5);
  });

  it('toggles between bubble and last reaction layout', () => {
    expect(nextToggleCameraLayout('bubble')).toBe('half_top');
    expect(nextToggleCameraLayout('bubble', 'bubble')).toBe('half_top');
    expect(nextToggleCameraLayout('bubble', 'half_bottom')).toBe('half_bottom');
    expect(nextToggleCameraLayout('bubble', 'corner_large')).toBe('corner_large');

    expect(nextToggleCameraLayout('half_top', 'half_bottom')).toBe('bubble');
    expect(nextToggleCameraLayout('half_bottom', 'half_bottom')).toBe('bubble');
    expect(nextToggleCameraLayout('corner_large', 'corner_large')).toBe('bubble');
  });
});
