import {
  ARABIC_LETTER_ROWS,
  backspaceAtCursor,
  HARAKAT_STRIP,
  insertAtCursor,
  TAJWEED_PRESETS,
  wrapSelectionWithFocus,
} from '../core/arabic-keypad';

export interface ArabicKeypadOptions {
  target: HTMLTextAreaElement | HTMLInputElement;
  onChange?: (nextValue: string) => void;
}

/**
 * Builds the embedded SmartCast Arabic + 12 Harakat + 4 Tajweed Presets + `**Focus**` keypad
 * wired directly to any `<textarea>` or `<input>` without losing caret selection.
 */
export function createArabicKeypad(options: ArabicKeypadOptions): HTMLDivElement {
  const { target, onChange } = options;
  const root = document.createElement('div');
  root.className = 'sc-arabic-keypad';

  const applyEdit = (
    editFn: (
      text: string,
      selStart: number,
      selEnd: number,
    ) => { text: string; selectionStart: number; selectionEnd: number },
  ) => {
    const start = target.selectionStart ?? target.value.length;
    const end = target.selectionEnd ?? target.value.length;
    const res = editFn(target.value, start, end);
    target.value = res.text;
    target.focus();
    try {
      target.setSelectionRange(res.selectionStart, res.selectionEnd);
    } catch {
      // Ignore inputs that disallow selectionRange.
    }
    target.dispatchEvent(new Event('input', { bubbles: true }));
    onChange?.(res.text);
  };

  const preventFocusLoss = (btn: HTMLButtonElement) => {
    btn.addEventListener('pointerdown', (e) => {
      // Keep selection intact inside the input/textarea when clicking keypad buttons.
      e.preventDefault();
    });
  };

  // Row 1: 12 Harakat diacritics
  const harakatStrip = document.createElement('div');
  harakatStrip.className = 'sc-keypad-strip';
  for (const hk of HARAKAT_STRIP) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sc-key-btn is-harakah';
    btn.textContent = hk.label;
    btn.title = hk.description;
    preventFocusLoss(btn);
    btn.addEventListener('click', () => {
      applyEdit((text, s, e) => insertAtCursor(text, s, e, hk.insertText));
    });
    harakatStrip.appendChild(btn);
  }
  root.appendChild(harakatStrip);

  // Row 2: 4 Tajweed presets + Focus (**...**) + Space + Backspace
  const presetStrip = document.createElement('div');
  presetStrip.className = 'sc-keypad-strip';

  for (const preset of TAJWEED_PRESETS) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sc-key-btn is-preset';
    btn.textContent = preset.label;
    btn.title = preset.description;
    preventFocusLoss(btn);
    btn.addEventListener('click', () => {
      applyEdit((text, s, e) => insertAtCursor(text, s, e, preset.insertText));
    });
    presetStrip.appendChild(btn);
  }

  const focusBtn = document.createElement('button');
  focusBtn.type = 'button';
  focusBtn.className = 'sc-key-btn is-action';
  focusBtn.textContent = '**Focus**';
  focusBtn.title = 'Wrap selected text with **...** for Focus Part highlight';
  preventFocusLoss(focusBtn);
  focusBtn.addEventListener('click', () => {
    applyEdit((text, s, e) => wrapSelectionWithFocus(text, s, e));
  });

  const spaceBtn = document.createElement('button');
  spaceBtn.type = 'button';
  spaceBtn.className = 'sc-key-btn is-action';
  spaceBtn.textContent = 'Space';
  preventFocusLoss(spaceBtn);
  spaceBtn.addEventListener('click', () => {
    applyEdit((text, s, e) => insertAtCursor(text, s, e, ' '));
  });

  const bkspBtn = document.createElement('button');
  bkspBtn.type = 'button';
  bkspBtn.className = 'sc-key-btn is-action';
  bkspBtn.textContent = '⌫';
  bkspBtn.title = 'Delete previous letter or harakah';
  preventFocusLoss(bkspBtn);
  bkspBtn.addEventListener('click', () => {
    applyEdit((text, s, e) => backspaceAtCursor(text, s, e));
  });

  presetStrip.append(focusBtn, spaceBtn, bkspBtn);
  root.appendChild(presetStrip);

  // Rows 3-5: Full Arabic letter keyboard
  for (const row of ARABIC_LETTER_ROWS) {
    const rowEl = document.createElement('div');
    rowEl.className = 'sc-keypad-row';
    for (const k of row) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'sc-key-btn';
      btn.textContent = k.label;
      btn.title = k.description;
      preventFocusLoss(btn);
      btn.addEventListener('click', () => {
        applyEdit((text, s, e) => insertAtCursor(text, s, e, k.insertText));
      });
      rowEl.appendChild(btn);
    }
    root.appendChild(rowEl);
  }

  return root;
}
