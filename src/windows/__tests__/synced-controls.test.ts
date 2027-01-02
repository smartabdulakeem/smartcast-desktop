import { describe, expect, it } from 'vitest';
import {
  computeCameraWaitingBadgeRect,
  computeSyncedCameraHandleRect,
  computeSyncedWordBarRect,
  stripFocusMarkersForPreview,
  type RectBox,
} from '../presenter-hud/synced-controls';

describe('synced-controls coordinate geometry', () => {
  it('test_word_bar_places_above_callout_and_flips_below_near_top_edge', () => {
    const screenW = 1920;
    const screenH = 1080;

    // Centered callout in middle of screen -> word bar sits directly above it
    const midCallout: RectBox = { x: 700, y: 420, width: 520, height: 96 };
    const above = computeSyncedWordBarRect(midCallout, screenW, screenH, 280, 36);
    expect(above.width).toBe(280);
    expect(above.height).toBe(36);
    expect(above.y + above.height).toBeLessThanOrEqual(midCallout.y);
    expect(above.y).toBe(midCallout.y - 36 - 8);
    expect(above.x).toBe(Math.round(midCallout.x + (midCallout.width - 280) / 2));

    // Callout near the top edge -> not enough room above, so flips below the callout
    const topCallout: RectBox = { x: 700, y: 18, width: 520, height: 84 };
    const below = computeSyncedWordBarRect(topCallout, screenW, screenH, 280, 36);
    expect(below.y).toBeGreaterThanOrEqual(topCallout.y + topCallout.height);
    expect(below.y).toBe(topCallout.y + topCallout.height + 8);
    expect(below.y + below.height).toBeLessThanOrEqual(screenH - 8);
  });

  it('test_word_bar_clamps_horizontally_within_viewport', () => {
    const screenW = 1280;
    const screenH = 720;

    // Far-left callout -> clamps to left margin (8px)
    const leftCallout: RectBox = { x: -40, y: 300, width: 140, height: 80 };
    const leftBar = computeSyncedWordBarRect(leftCallout, screenW, screenH, 280, 36);
    expect(leftBar.x).toBeGreaterThanOrEqual(8);
    expect(leftBar.x + leftBar.width).toBeLessThanOrEqual(screenW - 8);

    // Far-right callout -> clamps to right margin (screenW - barWidth - 8)
    const rightCallout: RectBox = { x: 1180, y: 300, width: 160, height: 80 };
    const rightBar = computeSyncedWordBarRect(rightCallout, screenW, screenH, 280, 36);
    expect(rightBar.x).toBeGreaterThanOrEqual(8);
    expect(rightBar.x + rightBar.width).toBeLessThanOrEqual(screenW - 8);
    expect(rightBar.x).toBe(screenW - 280 - 8);
  });

  it('test_camera_handle_returns_corner_resize_for_bubble_and_split_bar_for_half_modes', () => {
    const screenW = 1920;
    const screenH = 1080;

    // Bubble mode -> corner resize handle anchored at bottom-right, no split handle
    const bubbleRect: RectBox = { x: 1640, y: 780, width: 200, height: 200 };
    const bubbleHandles = computeSyncedCameraHandleRect(
      bubbleRect,
      'bubble',
      screenW,
      screenH,
    );
    expect(bubbleHandles.resizeHandle).not.toBeNull();
    expect(bubbleHandles.splitHandle).toBeNull();
    expect(bubbleHandles.resizeHandle!.x).toBeGreaterThanOrEqual(4);
    expect(bubbleHandles.resizeHandle!.y).toBeGreaterThanOrEqual(4);
    expect(
      bubbleHandles.resizeHandle!.x + bubbleHandles.resizeHandle!.width,
    ).toBeLessThanOrEqual(screenW - 4);
    expect(
      bubbleHandles.resizeHandle!.y + bubbleHandles.resizeHandle!.height,
    ).toBeLessThanOrEqual(screenH - 4);

    // Corner-large mode -> also returns corner resize handle, no split handle
    const cornerRect: RectBox = { x: 16, y: 680, width: 320, height: 380 };
    const cornerHandles = computeSyncedCameraHandleRect(
      cornerRect,
      'corner_large',
      screenW,
      screenH,
    );
    expect(cornerHandles.resizeHandle).not.toBeNull();
    expect(cornerHandles.splitHandle).toBeNull();

    // Half-top mode -> horizontal split drag pill anchored on bottom edge of camera
    const halfTopRect: RectBox = { x: 0, y: 0, width: 1920, height: 486 };
    const topHandles = computeSyncedCameraHandleRect(
      halfTopRect,
      'half_top',
      screenW,
      screenH,
    );
    expect(topHandles.resizeHandle).toBeNull();
    expect(topHandles.splitHandle).not.toBeNull();
    expect(topHandles.splitHandle!.x).toBe(
      Math.round((screenW - topHandles.splitHandle!.width) / 2),
    );
    expect(
      Math.abs(
        topHandles.splitHandle!.y +
          topHandles.splitHandle!.height / 2 -
          halfTopRect.height,
      ),
    ).toBeLessThanOrEqual(2);

    // Half-bottom mode -> horizontal split drag pill anchored on top edge of camera
    const halfBottomRect: RectBox = { x: 0, y: 594, width: 1920, height: 486 };
    const bottomHandles = computeSyncedCameraHandleRect(
      halfBottomRect,
      'half_bottom',
      screenW,
      screenH,
    );
    expect(bottomHandles.resizeHandle).toBeNull();
    expect(bottomHandles.splitHandle).not.toBeNull();
    expect(
      Math.abs(
        bottomHandles.splitHandle!.y +
          bottomHandles.splitHandle!.height / 2 -
          halfBottomRect.y,
      ),
    ).toBeLessThanOrEqual(2);
  });

  it('test_camera_waiting_badge_centers_over_camera_slot_and_clamps_to_viewport', () => {
    const badge = computeCameraWaitingBadgeRect(
      { x: 1680, y: 840, width: 200, height: 200 },
      1920,
      1080,
      236,
      40,
    );
    expect(badge.x).toBeGreaterThanOrEqual(8);
    expect(badge.x + badge.width).toBeLessThanOrEqual(1920 - 8);
    expect(badge.y).toBeGreaterThanOrEqual(8);
    expect(badge.y + badge.height).toBeLessThanOrEqual(1080 - 8);

    // Strip raw ** focus markers cleanly for deck preview buttons
    expect(stripFocusMarkersForPreview('Welcome to **SmartCast** Desktop')).toBe(
      'Welcome to SmartCast Desktop',
    );
    expect(stripFocusMarkersForPreview('بِسْمِ **اللّٰهِ** الرَّحْمٰنِ')).toBe(
      'بِسْمِ اللّٰهِ الرَّحْمٰنِ',
    );
  });
});
