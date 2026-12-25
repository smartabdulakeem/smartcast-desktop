/**
 * Pure-TypeScript layout definitions and cursor-safe text editing primitives for SmartCast's
 * built-in Arabic, Harakat, and Tajweed keypad.
 * 1:1 port of Android `ArabicKeypadLayout.kt` — zero DOM dependencies.
 */

export interface KeypadEditResult {
  text: string;
  selectionStart: number;
  selectionEnd: number;
}

export interface KeypadKey {
  label: string;
  insertText: string;
  description: string;
}

const DOTTED_CIRCLE = '\u25CC';
const FOCUS_MARKER = '**';
const FOCUS_EMPTY_PLACEHOLDER = '****';

function key(glyph: string, description: string): KeypadKey {
  return { label: glyph, insertText: glyph, description };
}

function clampIndex(value: number, maxLen: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(maxLen, Math.max(0, Math.trunc(value)));
}

function isHighSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xd800 && codeUnit <= 0xdbff;
}

function isLowSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xdc00 && codeUnit <= 0xdfff;
}

export const HARAKAT_STRIP: readonly KeypadKey[] = [
  { label: `${DOTTED_CIRCLE}\u064E`, insertText: '\u064E', description: 'Fatha' },
  { label: `${DOTTED_CIRCLE}\u0650`, insertText: '\u0650', description: 'Kasra' },
  { label: `${DOTTED_CIRCLE}\u064F`, insertText: '\u064F', description: 'Damma' },
  { label: `${DOTTED_CIRCLE}\u064B`, insertText: '\u064B', description: 'Fathatan' },
  { label: `${DOTTED_CIRCLE}\u064D`, insertText: '\u064D', description: 'Kasratan' },
  { label: `${DOTTED_CIRCLE}\u064C`, insertText: '\u064C', description: 'Dammatan' },
  { label: `${DOTTED_CIRCLE}\u0651`, insertText: '\u0651', description: 'Shadda' },
  { label: `${DOTTED_CIRCLE}\u0652`, insertText: '\u0652', description: 'Sukun' },
  {
    label: `${DOTTED_CIRCLE}\u06E1`,
    insertText: '\u06E1',
    description: 'Quranic Open Sukun',
  },
  { label: `${DOTTED_CIRCLE}\u0670`, insertText: '\u0670', description: 'Small Alif' },
  { label: `${DOTTED_CIRCLE}\u0653`, insertText: '\u0653', description: 'Maddah' },
  { label: '\u0640', insertText: '\u0640', description: 'Tatweel' },
];

export const TAJWEED_PRESETS: readonly KeypadKey[] = [
  { label: 'ن\u06E1', insertText: 'ن\u06E1', description: 'Noon + Quranic sukun' },
  {
    label: 'ب\u064B ب\u064D ب\u064C',
    insertText: 'ب\u064B ب\u064D ب\u064C',
    description: 'Tanween',
  },
  { label: 'م\u0651', insertText: 'م\u0651', description: 'Meem Mushaddadah' },
  { label: 'ا\u0670', insertText: 'ا\u0670', description: 'Alif Khanjariyyah' },
];

export const ARABIC_LETTER_ROWS: readonly (readonly KeypadKey[])[] = [
  [
    key('ض', 'Dad'),
    key('ص', 'Sad'),
    key('ث', 'Tha'),
    key('ق', 'Qaf'),
    key('ف', 'Fa'),
    key('غ', 'Ghain'),
    key('ع', 'Ain'),
    key('ه', 'Ha'),
    key('خ', 'Kha'),
    key('ح', 'Haa'),
    key('ج', 'Jeem'),
    key('د', 'Dal'),
    key('ذ', 'Dhal'),
  ],
  [
    key('ش', 'Sheen'),
    key('س', 'Seen'),
    key('ي', 'Ya'),
    key('ب', 'Ba'),
    key('ل', 'Lam'),
    key('ا', 'Alif'),
    key('ت', 'Ta'),
    key('ن', 'Noon'),
    key('م', 'Meem'),
    key('ك', 'Kaf'),
    key('ط', 'Tah'),
    key('ة', 'Ta Marbuta'),
  ],
  [
    key('ئ', 'Ya Hamza'),
    key('ء', 'Hamza'),
    key('ؤ', 'Waw Hamza'),
    key('ر', 'Ra'),
    key('لا', 'Lam Alif'),
    key('ى', 'Alif Maksura'),
    key('و', 'Waw'),
    key('ز', 'Zay'),
    key('ظ', 'Zah'),
    key('أ', 'Alif Hamza Above'),
    key('إ', 'Alif Hamza Below'),
    key('آ', 'Alif Madda'),
  ],
];

/**
 * Inserts `insertion` at the normalized selection `[selStart, selEnd)`, replacing any selected
 * slice and placing the cursor immediately after the inserted string.
 */
export function insertAtCursor(
  text: string,
  selStart: number,
  selEnd: number,
  insertion: string,
): KeypadEditResult {
  const start = clampIndex(Math.min(selStart, selEnd), text.length);
  const end = clampIndex(Math.max(selStart, selEnd), text.length);
  const nextText = text.slice(0, start) + insertion + text.slice(end);
  const nextCursor = start + insertion.length;
  return {
    text: nextText,
    selectionStart: nextCursor,
    selectionEnd: nextCursor,
  };
}

/**
 * Deletes the selected range if `selStart !== selEnd`; otherwise deletes a single Unicode code
 * point / combining harakah immediately before the cursor without splitting UTF-16 surrogates.
 */
export function backspaceAtCursor(
  text: string,
  selStart: number,
  selEnd: number,
): KeypadEditResult {
  const start = clampIndex(Math.min(selStart, selEnd), text.length);
  const end = clampIndex(Math.max(selStart, selEnd), text.length);
  if (start !== end) {
    return {
      text: text.slice(0, start) + text.slice(end),
      selectionStart: start,
      selectionEnd: start,
    };
  }
  if (start === 0) {
    return { text, selectionStart: 0, selectionEnd: 0 };
  }

  let charCount = 1;
  if (
    start >= 2 &&
    isLowSurrogate(text.charCodeAt(start - 1)) &&
    isHighSurrogate(text.charCodeAt(start - 2))
  ) {
    charCount = 2;
  }
  const deleteStart = Math.max(0, start - charCount);
  return {
    text: text.slice(0, deleteStart) + text.slice(start),
    selectionStart: deleteStart,
    selectionEnd: deleteStart,
  };
}

/**
 * Toggles `**...**` Focus-Part emphasis around the selection:
 * - If the selection is empty, inserts `****` and centers the cursor at `selStart + 2`.
 * - If the selection is already wrapped (with markers either included or surrounding it), unwraps it.
 * - Otherwise wraps the selected text with `**...**` and keeps the inner text selected.
 */
export function wrapSelectionWithFocus(
  text: string,
  selStart: number,
  selEnd: number,
): KeypadEditResult {
  const start = clampIndex(Math.min(selStart, selEnd), text.length);
  const end = clampIndex(Math.max(selStart, selEnd), text.length);
  if (start === end) {
    const nextText =
      text.slice(0, start) + FOCUS_EMPTY_PLACEHOLDER + text.slice(start);
    const cursor = start + FOCUS_MARKER.length;
    return {
      text: nextText,
      selectionStart: cursor,
      selectionEnd: cursor,
    };
  }

  const selected = text.slice(start, end);
  if (
    selected.startsWith(FOCUS_MARKER) &&
    selected.endsWith(FOCUS_MARKER) &&
    selected.length >= FOCUS_MARKER.length * 2
  ) {
    const inner = selected.slice(
      FOCUS_MARKER.length,
      selected.length - FOCUS_MARKER.length,
    );
    if (!inner.includes(FOCUS_MARKER)) {
      const nextText = text.slice(0, start) + inner + text.slice(end);
      return {
        text: nextText,
        selectionStart: start,
        selectionEnd: start + inner.length,
      };
    }
  }

  if (
    start >= FOCUS_MARKER.length &&
    end + FOCUS_MARKER.length <= text.length &&
    text.slice(start - FOCUS_MARKER.length, start) === FOCUS_MARKER &&
    text.slice(end, end + FOCUS_MARKER.length) === FOCUS_MARKER &&
    !selected.includes(FOCUS_MARKER)
  ) {
    const nextText =
      text.slice(0, start - FOCUS_MARKER.length) +
      selected +
      text.slice(end + FOCUS_MARKER.length);
    const nextStart = start - FOCUS_MARKER.length;
    return {
      text: nextText,
      selectionStart: nextStart,
      selectionEnd: nextStart + selected.length,
    };
  }

  const nextText =
    text.slice(0, start) +
    FOCUS_MARKER +
    selected +
    FOCUS_MARKER +
    text.slice(end);
  const nextStart = start + FOCUS_MARKER.length;
  return {
    text: nextText,
    selectionStart: nextStart,
    selectionEnd: nextStart + selected.length,
  };
}
