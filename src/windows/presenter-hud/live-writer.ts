import { containsArabic } from '../../core/callout-animator';
import type {
  AppSettings,
  CalloutAnimation,
  CalloutCard,
  CardPosition,
  CardTheme,
  ProEntitlements,
} from '../../core/types';
import { createArabicKeypad } from '../../shared/arabic-keypad-ui';
import {
  ALL_CALLOUT_ANIMATIONS,
  api,
  fontFamilyForArabicStyle,
  type ScreenRect,
} from '../../shared/ipc';

export interface LiveWriterCallbacks {
  onPopLive: (card: CalloutCard) => void;
  onClearStage: () => void;
  onOpenChanged: (open: boolean) => void;
}

export class LiveWriterController {
  readonly el: HTMLDivElement;
  private readonly textarea: HTMLTextAreaElement;
  private readonly badgeInput: HTMLInputElement;
  private readonly keypadWrap: HTMLDivElement;
  private readonly themeRow: HTMLDivElement;
  private readonly animRow: HTMLDivElement;
  private readonly posRow: HTMLDivElement;

  private open = false;
  private keypadVisible = true;
  private selectedTheme: CardTheme;
  private selectedAnim: CalloutAnimation;
  private selectedPos: CardPosition;
  private pos: { x: number; y: number } | null = null;

  constructor(
    container: HTMLElement,
    private settings: AppSettings,
    private entitlements: ProEntitlements,
    private readonly callbacks: LiveWriterCallbacks,
  ) {
    this.selectedTheme = settings.defaultCardTheme;
    this.selectedAnim = entitlements.canUseAdvancedTextAnimations
      ? settings.defaultCalloutAnimation
      : 'pop';
    this.selectedPos = settings.defaultCardPosition;

    this.el = document.createElement('div');
    this.el.className = 'hud-live-writer';
    this.el.style.display = 'none';

    const header = document.createElement('div');
    header.className = 'hud-writer-header';
    header.innerHTML = `<span>✎ Live Presenter Writer <span class="sc-muted" style="font-weight:500;">(invisible to recording)</span></span>`;

    const headerRight = document.createElement('div');
    headerRight.style.display = 'flex';
    headerRight.style.gap = '6px';

    const togglePadBtn = document.createElement('button');
    togglePadBtn.type = 'button';
    togglePadBtn.className = 'hud-chip active';
    togglePadBtn.textContent = 'عربي / Harakat';
    togglePadBtn.addEventListener('click', () => {
      this.keypadVisible = !this.keypadVisible;
      this.keypadWrap.style.display = this.keypadVisible ? 'block' : 'none';
      togglePadBtn.classList.toggle('active', this.keypadVisible);
      this.callbacks.onOpenChanged(this.open);
    });

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'hud-chip';
    closeBtn.textContent = '✕';
    closeBtn.addEventListener('click', () => void this.setOpen(false));

    headerRight.append(togglePadBtn, closeBtn);
    header.appendChild(headerRight);

    this.textarea = document.createElement('textarea');
    this.textarea.className = 'sc-textarea';
    this.textarea.rows = 2;
    this.textarea.setAttribute('dir', 'auto');
    this.textarea.placeholder = 'Type live callout text… wrap **words** for Focus Part';
    this.textarea.addEventListener('input', () => this.syncInputFont());
    this.textarea.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        this.submitLive();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        void this.setOpen(false);
      }
    });

    this.badgeInput = document.createElement('input');
    this.badgeInput.type = 'text';
    this.badgeInput.className = 'sc-input';
    this.badgeInput.style.padding = '5px 9px';
    this.badgeInput.style.fontSize = '12px';
    this.badgeInput.placeholder = 'Optional badge (e.g., Tajweed Rule, Step 1)';

    this.posRow = document.createElement('div');
    this.posRow.className = 'hud-chip-row';
    this.themeRow = document.createElement('div');
    this.themeRow.className = 'hud-chip-row';
    this.animRow = document.createElement('div');
    this.animRow.className = 'hud-chip-row';

    this.keypadWrap = document.createElement('div');
    this.keypadWrap.appendChild(
      createArabicKeypad({
        target: this.textarea,
        onChange: () => this.syncInputFont(),
      }),
    );

    const footer = document.createElement('div');
    footer.style.display = 'flex';
    footer.style.justifyContent = 'space-between';
    footer.style.gap = '8px';

    const clearBtn = document.createElement('button');
    clearBtn.type = 'button';
    clearBtn.className = 'sc-btn sc-btn-sm';
    clearBtn.textContent = 'Clear Card';
    clearBtn.addEventListener('click', () => this.callbacks.onClearStage());

    const popBtn = document.createElement('button');
    popBtn.type = 'button';
    popBtn.className = 'sc-btn sc-btn-sm sc-btn-primary';
    popBtn.textContent = '✨ Pop Live (Enter)';
    popBtn.addEventListener('click', () => this.submitLive());

    footer.append(clearBtn, popBtn);

    this.el.append(
      header,
      this.textarea,
      this.badgeInput,
      this.posRow,
      this.themeRow,
      this.animRow,
      this.keypadWrap,
      footer,
    );
    container.appendChild(this.el);

    this.bindDrag(header);
    this.renderChips();
  }

  isOpen(): boolean {
    return this.open;
  }

  updateContext(settings: AppSettings, entitlements: ProEntitlements): void {
    this.settings = settings;
    this.entitlements = entitlements;
    if (!entitlements.canUseAdvancedTextAnimations && this.selectedAnim !== 'pop') {
      this.selectedAnim = 'pop';
    }
    if (!entitlements.canUseTajweedGoldTheme && this.selectedTheme === 'tajweed_gold') {
      this.selectedTheme = 'dark_glass';
    }
    this.syncInputFont();
    this.renderChips();
  }

  async openWithCard(card?: CalloutCard): Promise<void> {
    if (card) {
      this.textarea.value = card.text;
      this.badgeInput.value = card.badge ?? '';
      this.selectedPos = card.position || this.settings.defaultCardPosition;
      this.selectedTheme =
        card.theme === 'tajweed_gold' && !this.entitlements.canUseTajweedGoldTheme
          ? 'dark_glass'
          : card.theme;
      this.selectedAnim = this.entitlements.canUseAdvancedTextAnimations
        ? card.animation
        : 'pop';
    }
    await this.setOpen(true);
  }

  async setOpen(next: boolean): Promise<void> {
    if (this.open === next) return;
    this.open = next;
    this.el.style.display = next ? 'flex' : 'none';

    if (next) {
      this.renderChips();
      this.syncInputFont();
      this.applyPosition();
      // Unlock Win32 HUD activation BEFORE focusing input so live typing works immediately!
      await api.setLiveWriterFocus(true).catch(() => {});
      requestAnimationFrame(() => {
        this.textarea.focus();
        const len = this.textarea.value.length;
        this.textarea.setSelectionRange(len, len);
      });
    } else {
      this.textarea.blur();
      this.badgeInput.blur();
      await api.setLiveWriterFocus(false).catch(() => {});
    }

    this.callbacks.onOpenChanged(next);
  }

  getHitRect(): ScreenRect | null {
    if (!this.open || this.el.style.display === 'none') return null;
    const r = this.el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  private submitLive(): void {
    const text = this.textarea.value.trim();
    if (!text) return;
    const card: CalloutCard = {
      id: `live-${Date.now()}`,
      text,
      position: this.selectedPos,
      theme: this.selectedTheme,
      holdSeconds: this.settings.calloutHoldSeconds,
      badge: this.badgeInput.value.trim() || null,
      animation: this.selectedAnim,
      loopAnimation: this.settings.calloutLoopAnimation,
    };
    this.callbacks.onPopLive(card);
  }

  private syncInputFont(): void {
    const isAr = containsArabic(this.textarea.value);
    this.textarea.style.fontFamily = isAr
      ? fontFamilyForArabicStyle(this.settings.arabicFontStyle)
      : 'var(--font-ui)';
    this.textarea.style.fontSize = isAr ? '20px' : '14px';
  }

  private renderChips(): void {
    this.posRow.innerHTML = '';
    for (const p of ['top', 'center', 'bottom'] as CardPosition[]) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `hud-chip ${this.selectedPos === p ? 'active' : ''}`;
      btn.textContent = p === 'top' ? '⬆ Top' : p === 'center' ? '⏺ Center' : '⬇ Bottom';
      btn.addEventListener('click', () => {
        this.selectedPos = p;
        this.renderChips();
      });
      this.posRow.appendChild(btn);
    }

    this.themeRow.innerHTML = '';
    const themes: [CardTheme, string, boolean][] = [
      ['dark_glass', 'Dark Glass', false],
      ['light_card', 'Light Card', false],
      ['accent_pill', 'Accent Pill', false],
      ['tajweed_gold', 'Tajweed Gold', true],
    ];
    for (const [id, label, pro] of themes) {
      const locked = pro && !this.entitlements.canUseTajweedGoldTheme;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `hud-chip ${this.selectedTheme === id ? 'active' : ''} ${locked ? 'pro-locked' : ''}`;
      btn.textContent = `${label}${locked ? ' ★' : ''}`;
      btn.addEventListener('click', () => {
        if (locked) return;
        this.selectedTheme = id;
        this.renderChips();
      });
      this.themeRow.appendChild(btn);
    }

    this.animRow.innerHTML = '';
    for (const anim of ALL_CALLOUT_ANIMATIONS) {
      const locked = anim.proOnly && !this.entitlements.canUseAdvancedTextAnimations;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `hud-chip ${this.selectedAnim === anim.id ? 'active' : ''} ${locked ? 'pro-locked' : ''}`;
      btn.textContent = `${anim.label}${locked ? ' ★' : ''}`;
      btn.addEventListener('click', () => {
        if (locked) return;
        this.selectedAnim = anim.id;
        this.renderChips();
      });
      this.animRow.appendChild(btn);
    }
  }

  private applyPosition(): void {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const w = this.el.offsetWidth || 540;
    const h = this.el.offsetHeight || 360;
    if (!this.pos) {
      this.pos = {
        x: Math.max(16, Math.round((sw - w) / 2)),
        y: Math.max(16, Math.round(sh - h - 36)),
      };
    }
    const x = Math.max(12, Math.min(sw - w - 12, Math.round(this.pos.x)));
    const y = Math.max(12, Math.min(sh - h - 12, Math.round(this.pos.y)));
    this.pos = { x, y };
    this.el.style.left = `${x}px`;
    this.el.style.top = `${y}px`;
  }

  private bindDrag(handle: HTMLElement): void {
    let dragging = false;
    let startX = 0;
    let startY = 0;
    let originX = 0;
    let originY = 0;

    handle.addEventListener('pointerdown', (e) => {
      if ((e.target as HTMLElement).closest('button')) return;
      dragging = true;
      startX = e.clientX;
      startY = e.clientY;
      const r = this.el.getBoundingClientRect();
      originX = r.left;
      originY = r.top;
      handle.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    handle.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      this.pos = {
        x: originX + (e.clientX - startX),
        y: originY + (e.clientY - startY),
      };
      this.applyPosition();
      this.callbacks.onOpenChanged(this.open);
    });
    const end = () => {
      dragging = false;
    };
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
  }
}
