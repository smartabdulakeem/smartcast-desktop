import {
  computeFocusHighlightIntensity,
  computeSpotlightWordIndex,
  computeTypewriterVisibleLength,
  containsArabic,
  parseFocusSpans,
  recommendedLineHeightMultiplier,
  type ParsedCalloutText,
} from '../core/callout-animator';
import type {
  ArabicFontStyle,
  CalloutAnimation,
  CardTheme,
} from '../core/types';
import { fontFamilyForArabicStyle } from './ipc';

export interface CalloutRenderConfig {
  text: string;
  badge?: string | null;
  theme: CardTheme;
  animation: CalloutAnimation;
  loop: boolean;
  arabicFontStyle: ArabicFontStyle;
}

/**
 * Pure 60fps `requestAnimationFrame` + `performance.now()` renderer for all 7 SmartCast
 * callout animations (`pop`, `typewriter`, `word_spotlight`, `pulse_loop`, `float_bounce`,
 * `kinetic_drop`, `focus_part`) with full Arabic RTL & Harakat ligature preservation.
 *
 * Shared between `viewer-stage` (broadcast output) and `dashboard` (Settings live preview).
 */
export class CalloutCardAnimator {
  readonly cardEl: HTMLDivElement;
  private readonly badgeEl: HTMLDivElement;
  private readonly textEl: HTMLDivElement;

  private config: CalloutRenderConfig;
  private parsed: ParsedCalloutText;
  private startTimeMs = 0;
  private rafId: number | null = null;
  private lastTypewriterLen = -1;
  private lastSpotlightIdx = -2;
  private wordSpanEls: HTMLSpanElement[] = [];
  private focusSpanEls: HTMLSpanElement[] = [];

  constructor(initial: CalloutRenderConfig) {
    this.config = { ...initial };
    this.parsed = parseFocusSpans(initial.text);

    this.cardEl = document.createElement('div');
    this.cardEl.className = `sc-callout-card theme-${initial.theme}`;

    this.badgeEl = document.createElement('div');
    this.badgeEl.className = 'sc-callout-badge';

    this.textEl = document.createElement('div');
    this.textEl.className = 'sc-callout-text';
    this.textEl.setAttribute('dir', 'auto');

    this.cardEl.append(this.badgeEl, this.textEl);
    this.applyStaticStructure();
    this.replay();
  }

  update(next: CalloutRenderConfig): void {
    this.config = { ...next };
    this.parsed = parseFocusSpans(next.text);
    this.applyStaticStructure();
    this.replay();
  }

  replay(): void {
    this.startTimeMs = performance.now();
    this.lastTypewriterLen = -1;
    this.lastSpotlightIdx = -2;
    this.stopLoop();
    this.renderFrame(this.startTimeMs);
    this.scheduleNextFrame();
  }

  destroy(): void {
    this.stopLoop();
  }

  private stopLoop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  private scheduleNextFrame(): void {
    this.rafId = requestAnimationFrame((now) => {
      this.rafId = null;
      const keepRunning = this.renderFrame(now);
      if (keepRunning) {
        this.scheduleNextFrame();
      }
    });
  }

  private applyStaticStructure(): void {
    this.cardEl.className = `sc-callout-card theme-${this.config.theme}`;

    const badge = this.config.badge?.trim() ?? '';
    if (badge.length > 0) {
      this.badgeEl.style.display = 'inline-block';
      this.badgeEl.textContent = badge;
    } else {
      this.badgeEl.style.display = 'none';
      this.badgeEl.textContent = '';
    }

    const isArabic = this.parsed.isArabic || containsArabic(this.config.text);
    this.textEl.classList.toggle('is-arabic', isArabic);
    this.textEl.setAttribute('dir', 'auto');
    this.textEl.style.lineHeight = String(
      recommendedLineHeightMultiplier(this.parsed.displayText),
    );
    this.textEl.style.fontFamily = isArabic
      ? fontFamilyForArabicStyle(this.config.arabicFontStyle)
      : 'var(--font-ui)';

    this.wordSpanEls = [];
    this.focusSpanEls = [];
    this.textEl.innerHTML = '';

    if (this.config.animation === 'word_spotlight') {
      this.buildWordSpotlightDom();
    } else if (
      this.config.animation === 'focus_part' &&
      this.parsed.focusRanges.length > 0
    ) {
      this.buildFocusPartDom();
    } else if (this.config.animation === 'typewriter') {
      this.textEl.textContent = '';
    } else {
      this.textEl.textContent = this.parsed.displayText;
    }
  }

  private buildWordSpotlightDom(): void {
    const text = this.parsed.displayText;
    const words = this.parsed.wordRanges;
    let cursor = 0;
    for (const w of words) {
      if (w.start > cursor) {
        this.textEl.appendChild(document.createTextNode(text.slice(cursor, w.start)));
      }
      const span = document.createElement('span');
      span.className = 'sc-callout-spotlight-word';
      span.textContent = text.slice(w.start, w.end);
      this.textEl.appendChild(span);
      this.wordSpanEls.push(span);
      cursor = w.end;
    }
    if (cursor < text.length) {
      this.textEl.appendChild(document.createTextNode(text.slice(cursor)));
    }
  }

  private buildFocusPartDom(): void {
    const text = this.parsed.displayText;
    let cursor = 0;
    for (const r of this.parsed.focusRanges) {
      if (r.start > cursor) {
        const plain = document.createElement('span');
        plain.className = 'sc-callout-dimmed';
        plain.textContent = text.slice(cursor, r.start);
        plain.style.opacity = '0.68';
        this.textEl.appendChild(plain);
      }
      const focus = document.createElement('span');
      focus.className = 'sc-callout-focus';
      focus.textContent = text.slice(r.start, r.end);
      this.textEl.appendChild(focus);
      this.focusSpanEls.push(focus);
      cursor = r.end;
    }
    if (cursor < text.length) {
      const tail = document.createElement('span');
      tail.className = 'sc-callout-dimmed';
      tail.textContent = text.slice(cursor);
      tail.style.opacity = '0.68';
      this.textEl.appendChild(tail);
    }
  }

  private renderFrame(nowMs: number): boolean {
    const elapsed = Math.max(0, nowMs - this.startTimeMs);
    const { animation, loop, theme } = this.config;

    // Reset base transform/opacity before computing active animation
    let scale = 1;
    let translateY = 0;
    let opacity = 1;
    let keepRunning = false;

    switch (animation) {
      case 'pop': {
        const dur = 320;
        const t = Math.min(1, elapsed / dur);
        // Spring ease-out overshoot
        const overshoot = 1 + Math.sin(t * Math.PI) * 0.08 * (1 - t);
        scale = 0.82 + 0.18 * (1 - Math.pow(1 - t, 3)) * overshoot;
        opacity = Math.min(1, t * 2.2);
        keepRunning = t < 1;
        break;
      }

      case 'typewriter': {
        const textLen = Math.max(1, this.parsed.displayText.length);
        const dur = this.parsed.isArabic
          ? Math.max(700, this.parsed.wordRanges.length * 280)
          : Math.max(700, Math.min(3400, textLen * 48));
        const cycleDur = dur + 900;
        const effElapsed = loop ? elapsed % cycleDur : elapsed;
        const progress = Math.min(1, effElapsed / dur);
        const visibleLen = computeTypewriterVisibleLength(this.parsed, progress);
        if (visibleLen !== this.lastTypewriterLen) {
          this.lastTypewriterLen = visibleLen;
          this.textEl.textContent = this.parsed.displayText.slice(0, visibleLen);
        }
        const entryT = Math.min(1, elapsed / 220);
        opacity = entryT;
        scale = 0.94 + 0.06 * entryT;
        keepRunning = loop || progress < 1;
        break;
      }

      case 'word_spotlight': {
        const idx = computeSpotlightWordIndex(
          this.wordSpanEls.length,
          elapsed,
          520,
          loop,
        );
        if (idx !== this.lastSpotlightIdx) {
          this.lastSpotlightIdx = idx;
          this.wordSpanEls.forEach((el, i) => {
            el.classList.toggle('active', i === idx);
          });
        }
        const entryT = Math.min(1, elapsed / 240);
        opacity = entryT;
        keepRunning =
          loop ||
          this.wordSpanEls.length === 0 ||
          elapsed < this.wordSpanEls.length * 520 + 100;
        break;
      }

      case 'pulse_loop': {
        const entryT = Math.min(1, elapsed / 240);
        opacity = entryT;
        const phase = (elapsed % 1400) / 1400;
        const wave = Math.sin(phase * Math.PI * 2);
        scale = 1 + wave * 0.036;
        keepRunning = loop || elapsed < 1400;
        break;
      }

      case 'float_bounce': {
        const entryT = Math.min(1, elapsed / 260);
        opacity = entryT;
        const phase = (elapsed % 1800) / 1800;
        translateY = Math.sin(phase * Math.PI * 2) * -8;
        keepRunning = loop || elapsed < 1800;
        break;
      }

      case 'kinetic_drop': {
        const dur = 560;
        const cycleDur = 2100;
        const effElapsed = loop ? elapsed % cycleDur : elapsed;
        const t = Math.min(1, effElapsed / dur);
        // Damped bounce drop from -48px
        const decay = Math.exp(-5.2 * t);
        const bounce = Math.abs(Math.cos(t * Math.PI * 2.5));
        translateY = -46 * decay * bounce;
        scale = 0.92 + 0.08 * Math.min(1, t * 2);
        opacity = Math.min(1, t * 3.5);
        keepRunning = loop || t < 1;
        break;
      }

      case 'focus_part': {
        const entryT = Math.min(1, elapsed / 240);
        opacity = entryT;
        const intensity = computeFocusHighlightIntensity(elapsed, 1100);
        const isGold = theme === 'tajweed_gold';
        const isLight = theme === 'light_card';
        const bgAlpha = 0.16 + intensity * 0.34;
        const glowPx = Math.round(6 + intensity * 14);
        const bgColor = isGold
          ? `rgba(246, 196, 83, ${bgAlpha.toFixed(3)})`
          : isLight
            ? `rgba(79, 70, 229, ${(bgAlpha * 0.7).toFixed(3)})`
            : `rgba(99, 102, 241, ${bgAlpha.toFixed(3)})`;
        const textColor = isGold
          ? '#fde68a'
          : isLight
            ? '#312e81'
            : '#ffffff';
        for (const el of this.focusSpanEls) {
          el.style.background = bgColor;
          el.style.color = textColor;
          el.style.boxShadow = `0 0 ${glowPx}px ${bgColor}`;
        }
        if (this.focusSpanEls.length === 0) {
          // Graceful subtle glow when user hasn't added `**...**` markers yet
          scale = 1 + intensity * 0.024;
        }
        keepRunning = loop || elapsed < 2200;
        break;
      }
    }

    this.cardEl.style.opacity = opacity.toFixed(3);
    this.cardEl.style.transform = `translate3d(0, ${translateY.toFixed(2)}px, 0) scale(${scale.toFixed(4)})`;
    return keepRunning;
  }
}
