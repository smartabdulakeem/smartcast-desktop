import {
  resolveEffectiveAnimation,
  resolveEffectiveTheme,
} from '../../core/callout-animator';
import type {
  AppSettings,
  CalloutAnimation,
  CalloutCard,
  ProEntitlements,
} from '../../core/types';
import { CalloutCardAnimator } from '../../shared/callout-renderer';
import {
  ALL_CALLOUT_ANIMATIONS,
  api,
  emitSync,
  SYNC_EVENTS,
  type CalloutRectSync,
  type ScreenRect,
} from '../../shared/ipc';

/**
 * Broadcast-only Callout Stage inside `viewer-stage`.
 * ZERO presenter buttons or control chrome — renders ONLY the clean animated card!
 */
export class CalloutStageController {
  private readonly hostEl: HTMLDivElement;
  private animator: CalloutCardAnimator | null = null;
  private activeCard: CalloutCard | null = null;
  private activeAnimation: CalloutAnimation = 'pop';
  private pinned = false;
  private customPos: { x: number; y: number } | null = null;
  private dismissTimer: number | null = null;

  private dragging = false;
  private dragStartX = 0;
  private dragStartY = 0;
  private originX = 0;
  private originY = 0;

  constructor(
    container: HTMLElement,
    private settings: AppSettings,
    private entitlements: ProEntitlements,
    private readonly onRectChanged: () => void,
  ) {
    this.hostEl = document.createElement('div');
    this.hostEl.className = 'stage-callout-host';
    this.hostEl.style.display = 'none';
    container.appendChild(this.hostEl);

    this.bindDrag();
    window.addEventListener('resize', () => {
      if (this.activeCard) {
        this.clampPosition();
        this.publishRect();
      }
    });
  }

  updateContext(settings: AppSettings, entitlements: ProEntitlements): void {
    this.settings = settings;
    this.entitlements = entitlements;
    if (this.activeCard && this.animator) {
      const theme = resolveEffectiveTheme(
        this.activeCard,
        this.settings,
        this.entitlements.canUseTajweedGoldTheme,
      );
      const anim = this.entitlements.canUseAdvancedTextAnimations
        ? this.activeAnimation
        : 'pop';
      this.activeAnimation = anim;
      this.animator.update({
        text: this.activeCard.text,
        badge: this.activeCard.badge,
        theme,
        animation: anim,
        loop:
          this.entitlements.canUseAdvancedTextAnimations &&
          (this.activeCard.loopAnimation || this.settings.calloutLoopAnimation),
        arabicFontStyle: this.settings.arabicFontStyle,
      });
      this.publishRect();
    }
  }

  show(card: CalloutCard): void {
    const trimmed = card.text.trim();
    if (!trimmed) {
      this.dismiss();
      return;
    }

    this.clearDismissTimer();
    this.activeCard = { ...card };
    this.pinned = this.settings.calloutManualDismiss;

    const effAnim = resolveEffectiveAnimation(
      card,
      this.settings,
      this.entitlements.canUseAdvancedTextAnimations,
    );
    const effTheme = resolveEffectiveTheme(
      card,
      this.settings,
      this.entitlements.canUseTajweedGoldTheme,
    );
    this.activeAnimation = effAnim;

    const loop =
      this.entitlements.canUseAdvancedTextAnimations &&
      (card.loopAnimation || this.settings.calloutLoopAnimation);

    if (this.animator) {
      this.animator.destroy();
      this.hostEl.innerHTML = '';
    }

    this.animator = new CalloutCardAnimator({
      text: card.text,
      badge: card.badge,
      theme: effTheme,
      animation: effAnim,
      loop,
      arabicFontStyle: this.settings.arabicFontStyle,
    });

    this.hostEl.appendChild(this.animator.cardEl);
    this.hostEl.style.display = 'block';
    this.customPos = null;
    this.applyDefaultPosition(card.position || this.settings.defaultCardPosition);

    if (this.settings.popSfxStyle !== 'off') {
      void api.playSfx(this.settings.popSfxStyle);
    }

    this.scheduleAutoDismiss();
    requestAnimationFrame(() => this.publishRect());
  }

  dismiss(): void {
    this.clearDismissTimer();
    if (this.animator) {
      this.animator.destroy();
      this.animator = null;
    }
    this.activeCard = null;
    this.hostEl.innerHTML = '';
    this.hostEl.style.display = 'none';
    this.publishRect();
  }

  replay(): void {
    if (!this.animator || !this.activeCard) return;
    this.animator.replay();
    if (this.settings.popSfxStyle !== 'off') {
      void api.playSfx(this.settings.popSfxStyle);
    }
    this.scheduleAutoDismiss();
  }

  togglePin(): void {
    if (!this.activeCard) return;
    this.pinned = !this.pinned;
    if (this.pinned) {
      this.clearDismissTimer();
    } else {
      this.scheduleAutoDismiss();
    }
    this.publishRect();
  }

  cycleAnimation(): void {
    if (!this.activeCard || !this.animator) return;
    const allowed = this.entitlements.canUseAdvancedTextAnimations
      ? ALL_CALLOUT_ANIMATIONS.map((a) => a.id)
      : (['pop'] as CalloutAnimation[]);
    const idx = allowed.indexOf(this.activeAnimation);
    const next = allowed[(idx + 1) % allowed.length];
    this.activeAnimation = next;
    this.activeCard = { ...this.activeCard, animation: next };
    const effTheme = resolveEffectiveTheme(
      this.activeCard,
      this.settings,
      this.entitlements.canUseTajweedGoldTheme,
    );
    this.animator.update({
      text: this.activeCard.text,
      badge: this.activeCard.badge,
      theme: effTheme,
      animation: next,
      loop:
        this.entitlements.canUseAdvancedTextAnimations &&
        (this.activeCard.loopAnimation || this.settings.calloutLoopAnimation),
      arabicFontStyle: this.settings.arabicFontStyle,
    });
    this.publishRect();
  }

  moveByDelta(dx: number, dy: number): void {
    if (!this.activeCard) return;
    const rect = this.hostEl.getBoundingClientRect();
    const curX = this.customPos ? this.customPos.x : rect.left;
    const curY = this.customPos ? this.customPos.y : rect.top;
    this.customPos = { x: curX + dx, y: curY + dy };
    this.clampPosition();
    this.publishRect();
  }

  getInteractiveRect(): ScreenRect | null {
    if (!this.activeCard || this.hostEl.style.display === 'none') return null;
    const r = this.hostEl.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  publishCurrentState(): void {
    this.publishRect();
  }

  private applyDefaultPosition(pos: 'top' | 'center' | 'bottom'): void {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const rect = this.hostEl.getBoundingClientRect();
    const w = rect.width || 360;
    const h = rect.height || 92;
    const x = Math.max(16, Math.round((sw - w) / 2));
    let y = Math.round(sh * 0.72 - h / 2);
    if (pos === 'top') y = Math.round(sh * 0.14);
    else if (pos === 'center') y = Math.round((sh - h) / 2);
    else y = Math.round(sh - h - Math.max(64, sh * 0.1));

    this.customPos = { x, y };
    this.clampPosition();
  }

  private clampPosition(): void {
    if (!this.customPos) return;
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const rect = this.hostEl.getBoundingClientRect();
    const w = rect.width || 240;
    const h = rect.height || 80;
    const x = Math.max(12, Math.min(sw - w - 12, Math.round(this.customPos.x)));
    const y = Math.max(12, Math.min(sh - h - 12, Math.round(this.customPos.y)));
    this.customPos = { x, y };
    this.hostEl.style.left = `${x}px`;
    this.hostEl.style.top = `${y}px`;
  }

  private scheduleAutoDismiss(): void {
    this.clearDismissTimer();
    if (this.pinned || !this.activeCard) return;
    const holdSec =
      typeof this.activeCard.holdSeconds === 'number' && this.activeCard.holdSeconds > 0
        ? this.activeCard.holdSeconds
        : this.settings.calloutHoldSeconds;
    const holdMs = Math.max(1200, Math.round(holdSec * 1000));
    this.dismissTimer = window.setTimeout(() => {
      this.dismiss();
    }, holdMs);
  }

  private clearDismissTimer(): void {
    if (this.dismissTimer !== null) {
      window.clearTimeout(this.dismissTimer);
      this.dismissTimer = null;
    }
  }

  private bindDrag(): void {
    this.hostEl.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || !this.activeCard) return;
      this.dragging = true;
      this.dragStartX = e.clientX;
      this.dragStartY = e.clientY;
      const r = this.hostEl.getBoundingClientRect();
      this.originX = r.left;
      this.originY = r.top;
      this.hostEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });

    this.hostEl.addEventListener('pointermove', (e) => {
      if (!this.dragging) return;
      this.customPos = {
        x: this.originX + (e.clientX - this.dragStartX),
        y: this.originY + (e.clientY - this.dragStartY),
      };
      this.clampPosition();
      this.publishRect();
    });

    const endDrag = () => {
      this.dragging = false;
    };
    this.hostEl.addEventListener('pointerup', endDrag);
    this.hostEl.addEventListener('pointercancel', endDrag);
  }

  private publishRect(): void {
    const rect = this.getInteractiveRect();
    const payload: CalloutRectSync = {
      visible: Boolean(this.activeCard && rect),
      rect,
      card: this.activeCard,
      pinned: this.pinned,
      animation: this.activeAnimation,
    };
    void emitSync(SYNC_EVENTS.CALLOUT_RECT, payload);
    this.onRectChanged();
  }
}
