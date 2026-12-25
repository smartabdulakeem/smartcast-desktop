import { describe, expect, it } from 'vitest';
import {
  computeFocusHighlightIntensity,
  computeSpotlightWordIndex,
  computeTypewriterVisibleLength,
  containsArabic,
  containsHarakat,
  parseFocusSpans,
  recommendedLineHeightMultiplier,
  resolveEffectiveAnimation,
  resolveEffectiveTheme,
} from '../callout-animator';
import type { CalloutCard } from '../types';

function makeCard(overrides: Partial<CalloutCard> = {}): CalloutCard {
  return {
    id: 'card-1',
    text: 'Sample callout',
    position: 'bottom',
    theme: 'dark_glass',
    holdSeconds: 5,
    badge: null,
    animation: 'pop',
    loopAnimation: false,
    ...overrides,
  };
}

describe('CalloutTextAnimator', () => {
  it('detects Arabic script, harakat, and harakat-safe line-height multipliers', () => {
    expect(containsArabic('Hello World')).toBe(false);
    expect(containsArabic('بِسْمِ اللَّهِ')).toBe(true);
    expect(containsArabic('Mixed نۡ text')).toBe(true);

    expect(containsHarakat('Hello')).toBe(false);
    expect(containsHarakat('بسم الله')).toBe(false);
    expect(containsHarakat('بِسْمِ')).toBe(true);
    expect(containsHarakat('ن\u06E1')).toBe(true);

    expect(recommendedLineHeightMultiplier('Hello World')).toBeCloseTo(1.2, 5);
    expect(recommendedLineHeightMultiplier('بِسْمِ اللَّهِ')).toBeCloseTo(1.48, 5);
  });

  it('parseFocusSpans preserves combining harakat inside focus spans and keeps malformed markers literal', () => {
    const parsed = parseFocusSpans('بِسْمِ **اللَّهِ** الرَّحْمَٰنِ');
    expect(parsed.displayText).toBe('بِسْمِ اللَّهِ الرَّحْمَٰنِ');
    expect(parsed.isArabic).toBe(true);
    expect(parsed.focusRanges).toHaveLength(1);
    const focusSlice = parsed.displayText.slice(
      parsed.focusRanges[0].start,
      parsed.focusRanges[0].end,
    );
    expect(focusSlice).toBe('اللَّهِ');
    expect(parsed.wordRanges.map((r) => parsed.displayText.slice(r.start, r.end))).toEqual([
      'بِسْمِ',
      'اللَّهِ',
      'الرَّحْمَٰنِ',
    ]);

    // Unclosed ** and empty **** are kept literal
    const unclosed = parseFocusSpans('Keep **unclosed intact');
    expect(unclosed.displayText).toBe('Keep **unclosed intact');
    expect(unclosed.focusRanges).toEqual([]);

    const emptyFocus = parseFocusSpans('Empty **** marker');
    expect(emptyFocus.displayText).toBe('Empty **** marker');
    expect(emptyFocus.focusRanges).toEqual([]);
  });

  it('computeTypewriterVisibleLength snaps Arabic strictly to whole-word boundaries (Review Focus #4)', () => {
    const parsed = parseFocusSpans('بِسْمِ **اللَّهِ** الرَّحْمَٰنِ الرَّحِيمِ');
    const validEndpoints = new Set([
      0,
      ...parsed.wordRanges.map((r) => r.end),
      parsed.displayText.length,
    ]);

    for (let step = 0; step <= 40; step++) {
      const progress = step / 40;
      const len = computeTypewriterVisibleLength(parsed, progress);
      expect(validEndpoints.has(len)).toBe(true);
    }

    expect(computeTypewriterVisibleLength(parsed, 0)).toBe(0);
    expect(computeTypewriterVisibleLength(parsed, 1)).toBe(parsed.displayText.length);
    expect(computeTypewriterVisibleLength(parsed, Number.NaN)).toBe(0);
  });

  it('computeTypewriterVisibleLength never splits UTF-16 emoji surrogate pairs (Review Focus #4)', () => {
    const parsed = parseFocusSpans('Hi 😀!');
    expect(parsed.isArabic).toBe(false);
    // 'H' (0), 'i' (1), ' ' (2), high surrogate (3), low surrogate (4), '!' (5)
    expect(parsed.displayText.length).toBe(6);

    for (let step = 0; step <= 50; step++) {
      const progress = step / 50;
      const len = computeTypewriterVisibleLength(parsed, progress);
      // Index 4 would slice between high surrogate (index 3) and low surrogate (index 4)
      expect(len).not.toBe(4);
      const visible = parsed.displayText.slice(0, len);
      // Verify no trailing lone high surrogate
      if (visible.length > 0) {
        const lastCode = visible.charCodeAt(visible.length - 1);
        expect(lastCode < 0xd800 || lastCode > 0xdbff).toBe(true);
      }
    }
  });

  it('computeSpotlightWordIndex supports looping, clamping, and empty word counts', () => {
    expect(computeSpotlightWordIndex(0, 500)).toBe(-1);
    expect(computeSpotlightWordIndex(-3, 500)).toBe(-1);

    // Looping
    expect(computeSpotlightWordIndex(3, 0, 500, true)).toBe(0);
    expect(computeSpotlightWordIndex(3, 500, 500, true)).toBe(1);
    expect(computeSpotlightWordIndex(3, 1000, 500, true)).toBe(2);
    expect(computeSpotlightWordIndex(3, 1500, 500, true)).toBe(0);

    // Clamped (loop = false)
    expect(computeSpotlightWordIndex(3, 5000, 500, false)).toBe(2);
    expect(computeSpotlightWordIndex(3, -100, 500, false)).toBe(0);
  });

  it('computeFocusHighlightIntensity returns smooth sinusoidal values in [0, 1]', () => {
    expect(computeFocusHighlightIntensity(0, 1000)).toBeCloseTo(0, 5);
    expect(computeFocusHighlightIntensity(250, 1000)).toBeCloseTo(0.5, 5);
    expect(computeFocusHighlightIntensity(500, 1000)).toBeCloseTo(1, 5);
    expect(computeFocusHighlightIntensity(750, 1000)).toBeCloseTo(0.5, 5);
    expect(computeFocusHighlightIntensity(1000, 1000)).toBeCloseTo(0, 5);

    for (let ms = 0; ms <= 2200; ms += 73) {
      const val = computeFocusHighlightIntensity(ms, 1100);
      expect(val).toBeGreaterThanOrEqual(0);
      expect(val).toBeLessThanOrEqual(1);
    }
  });

  it('resolveEffectiveAnimation and resolveEffectiveTheme enforce Pro gating degradation', () => {
    const proCard = makeCard({
      animation: 'typewriter',
      theme: 'tajweed_gold',
    });
    const popCard = makeCard({
      animation: 'pop',
      theme: 'light_card',
    });

    // When isPro = false, ALL animations degrade to 'pop' and 'tajweed_gold' degrades to 'dark_glass'
    expect(
      resolveEffectiveAnimation(proCard, { defaultCalloutAnimation: 'focus_part' }, false),
    ).toBe('pop');
    expect(
      resolveEffectiveTheme(proCard, { defaultCardTheme: 'tajweed_gold' }, false),
    ).toBe('dark_glass');
    // Non-Pro themes remain intact when isPro = false
    expect(
      resolveEffectiveTheme(popCard, { defaultCardTheme: 'dark_glass' }, false),
    ).toBe('light_card');

    // When isPro = true, card overrides win, and 'pop' falls back to settings default
    expect(
      resolveEffectiveAnimation(proCard, { defaultCalloutAnimation: 'focus_part' }, true),
    ).toBe('typewriter');
    expect(
      resolveEffectiveAnimation(popCard, { defaultCalloutAnimation: 'word_spotlight' }, true),
    ).toBe('word_spotlight');
    expect(
      resolveEffectiveTheme(proCard, { defaultCardTheme: 'dark_glass' }, true),
    ).toBe('tajweed_gold');
  });
});
