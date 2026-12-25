import type { StrokePoint, TrailFeel } from './types';

/**
 * Exponential smoothing filter for trailing live pen/pointer motion behind the cursor
 * without overshoot, parameterized by `TrailFeel` (`off`: 0ms, `subtle`: 45ms, `silky`: 110ms).
 *
 * 1:1 port of Android `SpringTrailFilter.kt` — pure TypeScript, zero DOM dependencies.
 */
export class SpringTrailFilter {
  private readonly feel: TrailFeel;
  private initialized = false;
  private currentX = 0;
  private currentY = 0;
  private lastTimeMs = 0;

  constructor(feel: TrailFeel) {
    this.feel = feel;
  }

  private get tauMs(): number {
    switch (this.feel) {
      case 'off':
        return 0;
      case 'subtle':
        return 45;
      case 'silky':
        return 110;
    }
  }

  reset(x: number, y: number, timeMs: number): void {
    this.currentX = Number.isFinite(x) ? x : 0;
    this.currentY = Number.isFinite(y) ? y : 0;
    this.lastTimeMs = Number.isFinite(timeMs) ? timeMs : 0;
    this.initialized = true;
  }

  advance(targetX: number, targetY: number, nowMs: number): StrokePoint {
    const safeTargetX = Number.isFinite(targetX) ? targetX : this.currentX;
    const safeTargetY = Number.isFinite(targetY) ? targetY : this.currentY;
    const safeNowMs = Number.isFinite(nowMs) ? nowMs : this.lastTimeMs;

    if (!this.initialized) {
      this.reset(safeTargetX, safeTargetY, safeNowMs);
      return { x: this.currentX, y: this.currentY, timeMs: safeNowMs };
    }

    const tau = this.tauMs;
    if (tau <= 0) {
      this.currentX = safeTargetX;
      this.currentY = safeTargetY;
      this.lastTimeMs = safeNowMs;
      return { x: this.currentX, y: this.currentY, timeMs: safeNowMs };
    }

    const dtMs = safeNowMs - this.lastTimeMs;
    if (dtMs <= 0) {
      return { x: this.currentX, y: this.currentY, timeMs: safeNowMs };
    }

    const rawAlpha = 1 - Math.exp(-dtMs / tau);
    const alpha = Math.min(1, Math.max(0, rawAlpha));
    this.currentX += (safeTargetX - this.currentX) * alpha;
    this.currentY += (safeTargetY - this.currentY) * alpha;
    this.lastTimeMs = safeNowMs;
    return { x: this.currentX, y: this.currentY, timeMs: safeNowMs };
  }
}
