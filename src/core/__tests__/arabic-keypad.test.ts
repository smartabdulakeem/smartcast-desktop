import { describe, expect, it } from 'vitest';
import {
  ARABIC_LETTER_ROWS,
  HARAKAT_STRIP,
  TAJWEED_PRESETS,
  backspaceAtCursor,
  insertAtCursor,
  wrapSelectionWithFocus,
} from '../arabic-keypad';

describe('ArabicKeypadLayout', () => {
  it('exposes exact 12 harakat, 4 Tajweed presets, and 3 Arabic letter rows', () => {
    expect(HARAKAT_STRIP).toHaveLength(12);
    expect(HARAKAT_STRIP.map((k) => k.insertText)).toEqual([
      '\u064E', // Fatha
      '\u0650', // Kasra
      '\u064F', // Damma
      '\u064B', // Fathatan
      '\u064D', // Kasratan
      '\u064C', // Dammatan
      '\u0651', // Shadda
      '\u0652', // Sukun
      '\u06E1', // Quranic Open Sukun
      '\u0670', // Small Alif
      '\u0653', // Maddah
      '\u0640', // Tatweel
    ]);

    expect(TAJWEED_PRESETS).toHaveLength(4);
    expect(TAJWEED_PRESETS.map((k) => k.insertText)).toEqual([
      'ن\u06E1',
      'ب\u064B ب\u064D ب\u064C',
      'م\u0651',
      'ا\u0670',
    ]);

    expect(ARABIC_LETTER_ROWS).toHaveLength(3);
    expect(ARABIC_LETTER_ROWS[0]).toHaveLength(13);
    expect(ARABIC_LETTER_ROWS[1]).toHaveLength(12);
    expect(ARABIC_LETTER_ROWS[2]).toHaveLength(12);
  });

  it('insertAtCursor inserts at caret, replaces reversed selections, and clamps out-of-range indices', () => {
    const inserted = insertAtCursor('ن', 1, 1, '\u06E1');
    expect(inserted).toEqual({
      text: 'ن\u06E1',
      selectionStart: 2,
      selectionEnd: 2,
    });

    const replaced = insertAtCursor('Hello World', 11, 6, 'SmartCast');
    expect(replaced).toEqual({
      text: 'Hello SmartCast',
      selectionStart: 15,
      selectionEnd: 15,
    });

    const clamped = insertAtCursor('ab', -5, 99, 'X');
    expect(clamped).toEqual({
      text: 'X',
      selectionStart: 1,
      selectionEnd: 1,
    });
  });

  it('backspaceAtCursor removes a single combining harakah or full emoji code point without lone surrogates (Review Focus #4)', () => {
    // Stacked harakah: deletes ONLY the Quranic open sukun (\u06E1), preserving base 'ن'
    const afterHarakah = backspaceAtCursor('ن\u06E1', 2, 2);
    expect(afterHarakah).toEqual({
      text: 'ن',
      selectionStart: 1,
      selectionEnd: 1,
    });

    // Multiple stacked harakat on Arabic base letter: peels one mark at a time
    const stacked = 'ب\u0651\u064E'; // Ba + Shadda + Fatha
    const step1 = backspaceAtCursor(stacked, stacked.length, stacked.length);
    expect(step1).toEqual({
      text: 'ب\u0651',
      selectionStart: 2,
      selectionEnd: 2,
    });
    const step2 = backspaceAtCursor(step1.text, step1.selectionStart, step1.selectionEnd);
    expect(step2).toEqual({
      text: 'ب',
      selectionStart: 1,
      selectionEnd: 1,
    });

    // Emoji surrogate pair: deletes full supplementary code point, never leaving a lone surrogate
    const emojiText = 'A😀';
    expect(emojiText.length).toBe(3);
    const afterEmoji = backspaceAtCursor(emojiText, emojiText.length, emojiText.length);
    expect(afterEmoji).toEqual({
      text: 'A',
      selectionStart: 1,
      selectionEnd: 1,
    });

    // Non-empty selection deletes the selection
    const deleteSel = backspaceAtCursor('SmartCast Pro', 5, 9);
    expect(deleteSel).toEqual({
      text: 'Smart Pro',
      selectionStart: 5,
      selectionEnd: 5,
    });

    // Cursor at 0 is a no-op
    expect(backspaceAtCursor('abc', 0, 0)).toEqual({
      text: 'abc',
      selectionStart: 0,
      selectionEnd: 0,
    });
  });

  it('wrapSelectionWithFocus inserts **** when empty, wraps selection, and unwraps idempotently', () => {
    // Empty selection inserts **** with caret centered
    const empty = wrapSelectionWithFocus('Hello ', 6, 6);
    expect(empty).toEqual({
      text: 'Hello ****',
      selectionStart: 8,
      selectionEnd: 8,
    });

    // Wrap selected Arabic word
    const base = 'بِسْمِ اللَّهِ الرَّحْمَٰنِ';
    const wordStart = 'بِسْمِ '.length;
    const wordEnd = wordStart + 'اللَّهِ'.length;

    const wrapped = wrapSelectionWithFocus(base, wordStart, wordEnd);
    expect(wrapped.text).toBe('بِسْمِ **اللَّهِ** الرَّحْمَٰنِ');
    expect(
      wrapped.text.slice(wrapped.selectionStart, wrapped.selectionEnd),
    ).toBe('اللَّهِ');

    // Calling again with inner word still selected unwraps surrounding **...**
    const unwrappedInner = wrapSelectionWithFocus(
      wrapped.text,
      wrapped.selectionStart,
      wrapped.selectionEnd,
    );
    expect(unwrappedInner).toEqual({
      text: base,
      selectionStart: wordStart,
      selectionEnd: wordEnd,
    });

    // Calling with markers included inside the selection also unwraps cleanly
    const unwrappedOuter = wrapSelectionWithFocus(
      wrapped.text,
      wrapped.selectionStart - 2,
      wrapped.selectionEnd + 2,
    );
    expect(unwrappedOuter).toEqual({
      text: base,
      selectionStart: wordStart,
      selectionEnd: wordEnd,
    });
  });
});
