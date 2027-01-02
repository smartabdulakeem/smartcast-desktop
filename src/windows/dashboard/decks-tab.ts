import { containsArabic } from '../../core/callout-animator';
import type {
  AppSettings,
  CalloutAnimation,
  CalloutCard,
  CalloutDeck,
  CardPosition,
  CardTheme,
  ProEntitlements,
} from '../../core/types';
import { createArabicKeypad } from '../../shared/arabic-keypad-ui';
import {
  ALL_CALLOUT_ANIMATIONS,
  api,
  escapeHtml,
  fontFamilyForArabicStyle,
} from '../../shared/ipc';

export interface DecksTabState {
  decks: CalloutDeck[];
  selectedDeckId: string;
  selectedCardId: string;
  settings: AppSettings;
  entitlements: ProEntitlements;
}

export interface DecksTabCallbacks {
  onSelectDeck: (deckId: string) => void;
  onSelectCard: (cardId: string) => void;
  onDecksChanged: (decks: CalloutDeck[], selectDeckId?: string, selectCardId?: string) => void;
  onPopCardLive: (card: CalloutCard) => Promise<void>;
  onToast: (msg: string) => void;
}

function makeDefaultCard(settings: AppSettings): CalloutCard {
  return {
    id: `card-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    text: 'بِسْمِ **اللّٰهِ** الرَّحْمٰنِ الرَّحِيمِ',
    position: settings.defaultCardPosition,
    theme: settings.defaultCardTheme,
    holdSeconds: settings.calloutHoldSeconds,
    badge: null,
    animation: settings.defaultCalloutAnimation,
    loopAnimation: settings.calloutLoopAnimation,
  };
}

export function renderDecksTab(
  container: HTMLElement,
  state: DecksTabState,
  cb: DecksTabCallbacks,
): void {
  const { decks, settings, entitlements } = state;
  const activeDeck =
    decks.find((d) => d.deckId === state.selectedDeckId) ?? decks[0] ?? null;
  const activeCard =
    activeDeck?.cards.find((c) => c.id === state.selectedCardId) ??
    activeDeck?.cards[0] ??
    null;

  container.innerHTML = `
    <div style="display:grid;grid-template-columns:270px minmax(0,1fr);gap:16px;min-height:540px;">
      <!-- Left Sidebar: Decks -->
      <div class="sc-card" style="display:flex;flex-direction:column;gap:10px;">
        <div class="sc-card-title" style="margin-bottom:4px;">
          <span>Callout Decks (${decks.length})</span>
        </div>

        <div style="display:flex;gap:6px;">
          <button type="button" id="deck-new-btn" class="sc-btn sc-btn-sm sc-btn-primary" style="flex:1;">+ New Deck</button>
          <button type="button" id="deck-import-btn" class="sc-btn sc-btn-sm" title="Import Android v1 JSON Deck">📥 Import</button>
          <input type="file" id="deck-import-file" accept=".json,application/json" style="display:none;" />
        </div>

        <div style="display:flex;flex-direction:column;gap:6px;overflow-y:auto;flex:1;">
          ${
            decks.length === 0
              ? `<div class="sc-muted" style="padding:12px 4px;">No decks yet. Create one or import an Android SmartCast v1 JSON deck.</div>`
              : decks
                  .map(
                    (d) => `
                <button type="button" data-select-deck="${escapeHtml(d.deckId)}" class="sc-btn ${
                  d.deckId === activeDeck?.deckId ? 'sc-btn-primary' : ''
                }" style="justify-content:space-between;width:100%;text-align:left;padding:9px 11px;">
                  <span style="overflow:hidden;text-overflow:ellipsis;">${escapeHtml(d.title)}</span>
                  <span class="sc-badge" style="font-size:10px;">${d.cards.length}</span>
                </button>`,
                  )
                  .join('')
          }
        </div>
      </div>

      <!-- Right Main: Deck & Card Editor -->
      <div class="sc-card" style="display:flex;flex-direction:column;gap:14px;">
        ${
          !activeDeck
            ? `<div class="sc-muted" style="padding:40px;text-align:center;">Select or create a Callout Deck to start authoring live teaching cards.</div>`
            : `
              <div style="display:flex;flex-wrap:wrap;align-items:center;gap:8px;">
                <input type="text" id="deck-title-input" class="sc-input" value="${escapeHtml(activeDeck.title)}" style="flex:1;min-width:180px;font-weight:700;" />
                <button type="button" id="deck-add-card-btn" class="sc-btn sc-btn-sm sc-btn-primary">+ Add Card</button>
                <button type="button" id="deck-export-btn" class="sc-btn sc-btn-sm">📤 Export v1 JSON</button>
                <button type="button" id="deck-delete-btn" class="sc-btn sc-btn-sm sc-btn-danger">Delete Deck</button>
              </div>

              <!-- Cards Strip -->
              <div style="display:flex;flex-wrap:wrap;gap:6px;">
                ${activeDeck.cards
                  .map(
                    (c, idx) => `
                  <button type="button" data-select-card="${escapeHtml(c.id)}" dir="auto" class="sc-btn sc-btn-xs ${
                    c.id === activeCard?.id ? 'sc-btn-primary' : ''
                  }" style="max-width:210px;overflow:hidden;text-overflow:ellipsis;">
                    ${idx + 1}. ${escapeHtml(c.text.replace(/\*\*/g, '').slice(0, 26) || 'Empty card')}
                  </button>`,
                  )
                  .join('')}
              </div>

              ${
                !activeCard
                  ? `<div class="sc-muted">This deck has no cards yet. Click "+ Add Card".</div>`
                  : `
                    <div style="display:flex;flex-direction:column;gap:10px;padding-top:8px;border-top:1px solid var(--border-subtle);">
                      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
                        <strong style="font-size:13px;">Card Editor</strong>
                        <div style="display:flex;gap:6px;">
                          <button type="button" id="card-pop-live-btn" class="sc-btn sc-btn-sm sc-btn-ok">✨ Pop Live</button>
                          <button type="button" id="card-save-btn" class="sc-btn sc-btn-sm sc-btn-primary">💾 Save Card</button>
                          <button type="button" id="card-delete-btn" class="sc-btn sc-btn-sm sc-btn-danger">Delete Card</button>
                        </div>
                      </div>

                      <textarea id="card-text-input" class="sc-textarea" rows="3" dir="auto" placeholder="Enter callout text… wrap **focus words** for Focus Part">${escapeHtml(activeCard.text)}</textarea>

                      <div id="deck-arabic-keypad-mount"></div>

                      <div class="sc-grid-3">
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Badge (Optional)</label>
                          <input type="text" id="card-badge-input" class="sc-input" value="${escapeHtml(activeCard.badge ?? '')}" placeholder="e.g., Idgham, Step 1" />
                        </div>
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Position</label>
                          <select id="card-pos-sel" class="sc-select">
                            <option value="top" ${activeCard.position === 'top' ? 'selected' : ''}>Top</option>
                            <option value="center" ${activeCard.position === 'center' ? 'selected' : ''}>Center</option>
                            <option value="bottom" ${activeCard.position === 'bottom' ? 'selected' : ''}>Bottom</option>
                          </select>
                        </div>
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Hold Seconds</label>
                          <input type="number" id="card-hold-input" class="sc-input" min="1" max="30" step="0.5" value="${activeCard.holdSeconds ?? settings.calloutHoldSeconds}" />
                        </div>
                      </div>

                      <div class="sc-grid-3">
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Card Theme</label>
                          <select id="card-theme-sel" class="sc-select">
                            <option value="dark_glass" ${activeCard.theme === 'dark_glass' ? 'selected' : ''}>Dark Glass</option>
                            <option value="light_card" ${activeCard.theme === 'light_card' ? 'selected' : ''}>Light Card</option>
                            <option value="accent_pill" ${activeCard.theme === 'accent_pill' ? 'selected' : ''}>Accent Pill</option>
                            <option value="tajweed_gold" ${activeCard.theme === 'tajweed_gold' ? 'selected' : ''} ${
                              !entitlements.canUseTajweedGoldTheme ? 'disabled' : ''
                            }>Tajweed Gold${!entitlements.canUseTajweedGoldTheme ? ' (Pro ★)' : ''}</option>
                          </select>
                        </div>
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Animation</label>
                          <select id="card-anim-sel" class="sc-select">
                            ${ALL_CALLOUT_ANIMATIONS.map(
                              (a) =>
                                `<option value="${a.id}" ${activeCard.animation === a.id ? 'selected' : ''} ${
                                  a.proOnly && !entitlements.canUseAdvancedTextAnimations ? 'disabled' : ''
                                }>${a.label}${a.proOnly && !entitlements.canUseAdvancedTextAnimations ? ' (Pro ★)' : ''}</option>`,
                            ).join('')}
                          </select>
                        </div>
                        <div class="sc-field" style="margin-bottom:0;justify-content:flex-end;">
                          <label style="display:flex;align-items:center;gap:8px;font-size:13px;padding:8px 0;cursor:pointer;">
                            <input type="checkbox" id="card-loop-chk" ${activeCard.loopAnimation ? 'checked' : ''} ${
                              !entitlements.canUseAdvancedTextAnimations ? 'disabled' : ''
                            } />
                            <span>Loop Animation ${!entitlements.canUseAdvancedTextAnimations ? '(Pro ★)' : ''}</span>
                          </label>
                        </div>
                      </div>
                    </div>
                  `
              }
            `
        }
      </div>
    </div>
  `;

  // Wire Deck list actions
  container.querySelector('#deck-new-btn')?.addEventListener('click', async () => {
    const newCard = makeDefaultCard(settings);
    const newDeck: CalloutDeck = {
      schemaVersion: 1,
      deckId: `deck-${Date.now()}`,
      title: `Teaching Deck ${decks.length + 1}`,
      updatedAt: new Date().toISOString(),
      cards: [newCard],
    };
    const saved = await api.saveDeck(newDeck);
    const nextDecks = await api.listDecks();
    cb.onDecksChanged(nextDecks, saved.deckId, newCard.id);
    cb.onToast(`Created "${saved.title}"`);
  });

  const importInput = container.querySelector<HTMLInputElement>('#deck-import-file');
  container.querySelector('#deck-import-btn')?.addEventListener('click', () => {
    importInput?.click();
  });
  importInput?.addEventListener('change', async () => {
    const file = importInput.files?.[0];
    if (!file) return;
    try {
      const raw = await file.text();
      const imported = await api.importDeckJson(raw);
      const nextDecks = await api.listDecks();
      cb.onDecksChanged(nextDecks, imported.deckId, imported.cards[0]?.id);
      cb.onToast(`Imported "${imported.title}" (${imported.cards.length} cards)`);
    } catch (err) {
      cb.onToast(`Import failed: ${String(err)}`);
    } finally {
      importInput.value = '';
    }
  });

  container.querySelectorAll<HTMLButtonElement>('[data-select-deck]').forEach((btn) => {
    btn.addEventListener('click', () => cb.onSelectDeck(btn.dataset.selectDeck!));
  });

  if (!activeDeck) return;

  container.querySelectorAll<HTMLButtonElement>('[data-select-card]').forEach((btn) => {
    btn.addEventListener('click', () => cb.onSelectCard(btn.dataset.selectCard!));
  });

  const readCurrentCardFromForm = (): CalloutCard | null => {
    if (!activeCard) return null;
    const textEl = container.querySelector<HTMLTextAreaElement>('#card-text-input');
    const badgeEl = container.querySelector<HTMLInputElement>('#card-badge-input');
    const posEl = container.querySelector<HTMLSelectElement>('#card-pos-sel');
    const holdEl = container.querySelector<HTMLInputElement>('#card-hold-input');
    const themeEl = container.querySelector<HTMLSelectElement>('#card-theme-sel');
    const animEl = container.querySelector<HTMLSelectElement>('#card-anim-sel');
    const loopEl = container.querySelector<HTMLInputElement>('#card-loop-chk');
    return {
      ...activeCard,
      text: textEl?.value ?? activeCard.text,
      badge: badgeEl?.value.trim() || null,
      position: (posEl?.value as CardPosition) ?? activeCard.position,
      holdSeconds: Number(holdEl?.value) || settings.calloutHoldSeconds,
      theme: (themeEl?.value as CardTheme) ?? activeCard.theme,
      animation: (animEl?.value as CalloutAnimation) ?? activeCard.animation,
      loopAnimation: Boolean(loopEl?.checked),
    };
  };

  const saveDeckFromForm = async (overrideCards?: CalloutCard[], selectCardId?: string) => {
    const titleEl = container.querySelector<HTMLInputElement>('#deck-title-input');
    const updatedCard = readCurrentCardFromForm();
    const cards =
      overrideCards ??
      activeDeck.cards.map((c) => (updatedCard && c.id === updatedCard.id ? updatedCard : c));
    const nextDeck: CalloutDeck = {
      ...activeDeck,
      title: titleEl?.value.trim() || activeDeck.title,
      updatedAt: new Date().toISOString(),
      cards,
    };
    const saved = await api.saveDeck(nextDeck);
    const nextDecks = await api.listDecks();
    cb.onDecksChanged(nextDecks, saved.deckId, selectCardId ?? activeCard?.id);
  };

  container.querySelector('#deck-add-card-btn')?.addEventListener('click', async () => {
    const newCard = makeDefaultCard(settings);
    await saveDeckFromForm([...activeDeck.cards, newCard], newCard.id);
    cb.onToast('Added card');
  });

  container.querySelector('#deck-export-btn')?.addEventListener('click', async () => {
    try {
      const json = await api.exportDeckJson(activeDeck.deckId);
      const blob = new Blob([json], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `${activeDeck.title.replace(/[^a-zA-Z0-9_-]+/g, '_')}_v1.json`;
      a.click();
      URL.revokeObjectURL(url);
      cb.onToast('Exported portable v1 JSON deck');
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#deck-delete-btn')?.addEventListener('click', async () => {
    await api.deleteDeck(activeDeck.deckId);
    const nextDecks = await api.listDecks();
    cb.onDecksChanged(nextDecks, nextDecks[0]?.deckId, nextDecks[0]?.cards[0]?.id);
    cb.onToast(`Deleted "${activeDeck.title}"`);
  });

  // Mount Arabic + Harakat keypad for card textarea
  const textArea = container.querySelector<HTMLTextAreaElement>('#card-text-input');
  const keypadMount = container.querySelector<HTMLDivElement>('#deck-arabic-keypad-mount');
  if (textArea && keypadMount) {
    const syncFont = () => {
      const isAr = containsArabic(textArea.value);
      textArea.style.fontFamily = isAr
        ? fontFamilyForArabicStyle(settings.arabicFontStyle)
        : 'var(--font-ui)';
      textArea.style.fontSize = isAr ? '22px' : '14px';
    };
    syncFont();
    textArea.addEventListener('input', syncFont);
    keypadMount.appendChild(createArabicKeypad({ target: textArea, onChange: syncFont }));
  }

  container.querySelector('#card-save-btn')?.addEventListener('click', async () => {
    await saveDeckFromForm();
    cb.onToast('Deck saved');
  });

  container.querySelector('#card-pop-live-btn')?.addEventListener('click', async () => {
    const card = readCurrentCardFromForm();
    if (!card || !card.text.trim()) {
      cb.onToast('Enter callout text before popping live');
      return;
    }
    await cb.onPopCardLive(card);
  });

  container.querySelector('#card-delete-btn')?.addEventListener('click', async () => {
    if (!activeCard) return;
    const remaining = activeDeck.cards.filter((c) => c.id !== activeCard.id);
    await saveDeckFromForm(remaining, remaining[0]?.id ?? '');
    cb.onToast('Card removed');
  });
}
