import type {
  AppSettings,
  CalloutAnimation,
  CalloutCard,
  CardTheme,
} from './types';

/**
 * Half-open UTF-16 character range `[start, end)` suitable for `displayText.slice(start, end)`.
 */
export interface TextRange {
  start: number;
  end: number;
}

/**
 * Parsed representation of a callout string after extracting `**...**` focus markers,
 * tokenizing word boundaries, and detecting Arabic script.
 */
export interface ParsedCalloutText {
  displayText: string;
  focusRanges: TextRange[];
  wordRanges: TextRange[];
  isArabic: boolean;
}

const FOCUS_MARKER = '**';
const FOCUS_MARKER_LEN = FOCUS_MARKER.length;
const ARABIC_LINE_HEIGHT_MULTIPLIER = 1.48;
const DEFAULT_LINE_HEIGHT_MULTIPLIER = 1.2;

function isHighSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xd800 && codeUnit <= 0xdbff;
}

function isLowSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xdc00 && codeUnit <= 0xdfff;
}

function isWhitespaceChar(ch: string): boolean {
  return /\s/.test(ch);
}

/**
 * Returns true when `text` contains any character in Unicode Arabic or Arabic Presentation blocks.
 * 1:1 port of Android `ArabicTypography.containsArabic`.
 */
export function containsArabic(text: string): boolean {
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (
      (code >= 0x0600 && code <= 0x06ff) ||
      (code >= 0x0750 && code <= 0x077f) ||
      (code >= 0x08a0 && code <= 0x08ff) ||
      (code >= 0xfb50 && code <= 0xfdff) ||
      (code >= 0xfe70 && code <= 0xfeff)
    ) {
      return true;
    }
  }
  return false;
}

/**
 * Returns true when `text` contains Arabic tashkeel / harakat or Quranic annotation diacritics.
 * 1:1 port of Android `ArabicTypography.containsHarakat`.
 */
export function containsHarakat(text: string): boolean {
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (
      (code >= 0x064b && code <= 0x065f) ||
      code === 0x0670 ||
      (code >= 0x06d6 && code <= 0x06ed)
    ) {
      return true;
    }
  }
  return false;
}

/**
 * Returns a generous line-height multiplier (`1.48`) whenever Arabic script or harakat are
 * present so tall stacked marks (`\u0651`, `\u0670`, `\u06E1`) are never clipped, or `1.20` otherwise.
 */
export function recommendedLineHeightMultiplier(text: string): number {
  return containsArabic(text) || containsHarakat(text)
    ? ARABIC_LINE_HEIGHT_MULTIPLIER
    : DEFAULT_LINE_HEIGHT_MULTIPLIER;
}

function computeWordRanges(text: string): TextRange[] {
  if (text.length === 0) return [];
  const ranges: TextRange[] = [];
  let tokenStart = -1;
  for (let i = 0; i < text.length; i++) {
    if (isWhitespaceChar(text[i])) {
      if (tokenStart >= 0) {
        ranges.push({ start: tokenStart, end: i });
        tokenStart = -1;
      }
    } else if (tokenStart < 0) {
      tokenStart = i;
    }
  }
  if (tokenStart >= 0) {
    ranges.push({ start: tokenStart, end: text.length });
  }
  return ranges;
}

/**
 * Strips matched `**...**` pairs from `rawText` and records their exact half-open `[start, end)`
 * spans in `displayText` (preserving combining harakat inside focused Arabic ranges). Unclosed `**`
 * and empty `****` markers are kept literal so text is never lost or malformed.
 */
export function parseFocusSpans(rawText: string): ParsedCalloutText {
  if (rawText.length === 0) {
    return {
      displayText: '',
      focusRanges: [],
      wordRanges: [],
      isArabic: false,
    };
  }

  let out = '';
  const focusRanges: TextRange[] = [];
  let index = 0;

  while (index < rawText.length) {
    if (rawText.startsWith(FOCUS_MARKER, index)) {
      const closeIndex = rawText.indexOf(FOCUS_MARKER, index + FOCUS_MARKER_LEN);
      if (closeIndex < 0) {
        out += FOCUS_MARKER;
        index += FOCUS_MARKER_LEN;
      } else if (closeIndex === index + FOCUS_MARKER_LEN) {
        out += FOCUS_MARKER + FOCUS_MARKER;
        index += FOCUS_MARKER_LEN * 2;
      } else {
        const inner = rawText.slice(index + FOCUS_MARKER_LEN, closeIndex);
        const start = out.length;
        out += inner;
        const end = out.length;
        if (end > start) {
          focusRanges.push({ start, end });
        }
        index = closeIndex + FOCUS_MARKER_LEN;
      }
    } else {
      out += rawText[index];
      index++;
    }
  }

  return {
    displayText: out,
    focusRanges,
    wordRanges: computeWordRanges(out),
    isArabic: containsArabic(out),
  };
}

/**
 * Computes visible UTF-16 length at `progress` (`0..1`).
 *
 * When `parsed.isArabic` is true, reveals strictly on whole-word boundaries so Arabic cursive
 * ligatures and stacked harakat attachments never break mid-word. For non-Arabic text, snaps
 * past UTF-16 surrogate pairs so emoji are never split into lone surrogates.
 */
export function computeTypewriterVisibleLength(
  parsed: ParsedCalloutText,
  progress: number,
): number {
  const text = parsed.displayText;
  if (text.length === 0) return 0;

  const clamped = Number.isFinite(progress) ? Math.min(1, Math.max(0, progress)) : 0;
  if (clamped <= 0) return 0;
  if (clamped >= 1) return text.length;

  if (parsed.isArabic) {
    const words = parsed.wordRanges;
    if (words.length === 0) return 0;
    const visibleWords = Math.min(
      words.length,
      Math.max(0, Math.round(words.length * clamped)),
    );
    if (visibleWords <= 0) return 0;
    if (visibleWords >= words.length) return text.length;
    return words[visibleWords - 1].end;
  }

  let len = Math.min(text.length, Math.max(0, Math.round(text.length * clamped)));
  if (
    len > 0 &&
    len < text.length &&
    isLowSurrogate(text.charCodeAt(len)) &&
    isHighSurrogate(text.charCodeAt(len - 1))
  ) {
    len = Math.min(len + 1, text.length);
  }
  return len;
}

/**
 * Computes the active spotlight word index for `elapsedMs`.
 * Returns `-1` when `wordCount <= 0`; otherwise cycles `0..wordCount - 1` if `loop` is true
 * or clamps at `wordCount - 1` when `loop` is false.
 */
export function computeSpotlightWordIndex(
  wordCount: number,
  elapsedMs: number,
  stepMs = 520,
  loop = true,
): number {
  if (!Number.isFinite(wordCount) || wordCount <= 0) return -1;
  const safeCount = Math.trunc(wordCount);
  if (safeCount <= 0) return -1;
  const safeStep = Number.isFinite(stepMs) ? Math.max(1, stepMs) : 520;
  const safeElapsed = Number.isFinite(elapsedMs) ? Math.max(0, elapsedMs) : 0;
  const stepIndex = Math.floor(safeElapsed / safeStep);
  if (loop) {
    return stepIndex % safeCount;
  }
  return Math.min(stepIndex, safeCount - 1);
}

/**
 * Computes a smooth sinusoidal `0..1` glow intensity over `periodMs`.
 */
export function computeFocusHighlightIntensity(
  elapsedMs: number,
  periodMs = 1100,
): number {
  const safePeriod = Number.isFinite(periodMs) ? Math.max(1, periodMs) : 1100;
  const safeElapsed = Number.isFinite(elapsedMs) ? Math.max(0, elapsedMs) : 0;
  const phase = (safeElapsed % safePeriod) / safePeriod;
  const raw = 0.5 - 0.5 * Math.cos(2 * Math.PI * phase);
  return Number.isFinite(raw) ? Math.min(1, Math.max(0, raw)) : 0;
}

/**
 * Resolves the effective `CalloutAnimation` for `card` and `settings`, degrading all Pro
 * animations to `'pop'` when `isPro` is false.
 */
export function resolveEffectiveAnimation(
  card: CalloutCard,
  settings: Pick<AppSettings, 'defaultCalloutAnimation'>,
  isPro: boolean,
): CalloutAnimation {
  if (!isPro) return 'pop';
  return card.animation && card.animation !== 'pop'
    ? card.animation
    : settings.defaultCalloutAnimation;
}

/**
 * Resolves the effective `CardTheme` for `card` and `settings`, degrading `'tajweed_gold'`
 * to `'dark_glass'` when `isPro` is false.
 */
export function resolveEffectiveTheme(
  card: CalloutCard,
  settings: Pick<AppSettings, 'defaultCardTheme'>,
  isPro: boolean,
): CardTheme {
  const rawTheme: CardTheme =
    typeof card.theme === 'string' && card.theme.trim().length > 0
      ? card.theme
      : settings.defaultCardTheme;
  if (rawTheme === 'tajweed_gold' && !isPro) {
    return 'dark_glass';
  }
  return rawTheme;
}
