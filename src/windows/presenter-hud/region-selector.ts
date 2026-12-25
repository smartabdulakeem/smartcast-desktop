import type { CropRect, MonitorInfo, ScreenRect } from '../../shared/ipc';

type AspectMode = 'free' | '16:9' | '9:16' | '1:1';

export interface RegionSelectorCallbacks {
  onConfirmed: (crop: CropRect) => void;
  onCancelled: () => void;
  onStateChanged: () => void;
}

/**
 * Interactive Custom Region Crop Selector rendered inside `presenter-hud`
 * with Free / 16:9 / 9:16 / 1:1 aspect ratio snapping.
 */
export class RegionSelectorController {
  private readonly overlayEl: HTMLDivElement;
  private readonly boxEl: HTMLDivElement;
  private readonly resizeEl: HTMLDivElement;
  private readonly toolbarEl: HTMLDivElement;
  private readonly dimLabel: HTMLSpanElement;

  private active = false;
  private aspect: AspectMode = 'free';
  private rect: ScreenRect = { x: 240, y: 140, width: 960, height: 540 };
  private monitor: MonitorInfo | null = null;

  constructor(
    container: HTMLElement,
    private readonly callbacks: RegionSelectorCallbacks,
  ) {
    this.overlayEl = document.createElement('div');
    this.overlayEl.className = 'hud-region-overlay';
    this.overlayEl.style.display = 'none';

    this.boxEl = document.createElement('div');
    this.boxEl.className = 'hud-region-box';

    this.resizeEl = document.createElement('div');
    this.resizeEl.className = 'hud-region-resize';
    this.boxEl.appendChild(this.resizeEl);

    this.toolbarEl = document.createElement('div');
    this.toolbarEl.className = 'hud-region-toolbar';

    this.dimLabel = document.createElement('span');
    this.dimLabel.className = 'sc-badge sc-badge-accent';

    this.overlayEl.append(this.boxEl, this.toolbarEl);
    container.appendChild(this.overlayEl);

    this.buildToolbar();
    this.bindInteractions();
  }

  isActive(): boolean {
    return this.active;
  }

  open(monitor: MonitorInfo | null): void {
    this.monitor = monitor;
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const w = Math.round(sw * 0.62);
    const h = Math.round(sh * 0.62);
    this.rect = {
      x: Math.round((sw - w) / 2),
      y: Math.round((sh - h) / 2),
      width: w,
      height: h,
    };
    this.active = true;
    this.overlayEl.style.display = 'block';
    this.renderBox();
    this.callbacks.onStateChanged();
  }

  close(): void {
    if (!this.active) return;
    this.active = false;
    this.overlayEl.style.display = 'none';
    this.callbacks.onStateChanged();
  }

  getHitRect(): ScreenRect | null {
    if (!this.active) return null;
    return {
      x: 0,
      y: 0,
      width: window.innerWidth || 1920,
      height: window.innerHeight || 1080,
    };
  }

  private buildToolbar(): void {
    this.toolbarEl.innerHTML = '';
    const modes: AspectMode[] = ['free', '16:9', '9:16', '1:1'];
    for (const m of modes) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `hud-chip ${this.aspect === m ? 'active' : ''}`;
      btn.textContent = m === 'free' ? 'Free' : m;
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        this.aspect = m;
        this.enforceAspect();
        this.buildToolbar();
        this.renderBox();
      });
      this.toolbarEl.appendChild(btn);
    }

    this.toolbarEl.appendChild(this.dimLabel);

    const okBtn = document.createElement('button');
    okBtn.type = 'button';
    okBtn.className = 'sc-btn sc-btn-xs sc-btn-ok';
    okBtn.textContent = '✓ Confirm';
    okBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      const phys = this.toPhysicalCrop();
      this.close();
      this.callbacks.onConfirmed(phys);
    });

    const cancelBtn = document.createElement('button');
    cancelBtn.type = 'button';
    cancelBtn.className = 'sc-btn sc-btn-xs';
    cancelBtn.textContent = 'Cancel';
    cancelBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      this.close();
      this.callbacks.onCancelled();
    });

    this.toolbarEl.append(okBtn, cancelBtn);
  }

  private aspectRatioValue(): number | null {
    switch (this.aspect) {
      case '16:9':
        return 16 / 9;
      case '9:16':
        return 9 / 16;
      case '1:1':
        return 1;
      case 'free':
        return null;
    }
  }

  private enforceAspect(): void {
    const ratio = this.aspectRatioValue();
    if (!ratio) return;
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    let w = this.rect.width;
    let h = Math.round(w / ratio);
    if (h > sh - 32) {
      h = sh - 32;
      w = Math.round(h * ratio);
    }
    this.rect.width = Math.max(80, Math.min(sw - 16, w));
    this.rect.height = Math.max(80, Math.min(sh - 16, h));
    this.clampRect();
  }

  private clampRect(): void {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    this.rect.width = Math.max(64, Math.min(sw, Math.round(this.rect.width)));
    this.rect.height = Math.max(64, Math.min(sh, Math.round(this.rect.height)));
    this.rect.x = Math.max(0, Math.min(sw - this.rect.width, Math.round(this.rect.x)));
    this.rect.y = Math.max(0, Math.min(sh - this.rect.height, Math.round(this.rect.y)));
  }

  private renderBox(): void {
    this.clampRect();
    this.boxEl.style.left = `${this.rect.x}px`;
    this.boxEl.style.top = `${this.rect.y}px`;
    this.boxEl.style.width = `${this.rect.width}px`;
    this.boxEl.style.height = `${this.rect.height}px`;
    const phys = this.toPhysicalCrop();
    this.dimLabel.textContent = `${phys.width} × ${phys.height} px`;
  }

  private toPhysicalCrop(): CropRect {
    const scale = this.monitor?.scaleFactor || window.devicePixelRatio || 1;
    const originX = this.monitor?.x ?? 0;
    const originY = this.monitor?.y ?? 0;
    const even = (n: number) => Math.max(64, Math.round(n) & ~1);
    return {
      x: originX + Math.round(this.rect.x * scale),
      y: originY + Math.round(this.rect.y * scale),
      width: even(this.rect.width * scale),
      height: even(this.rect.height * scale),
    };
  }

  private bindInteractions(): void {
    let mode: 'none' | 'move' | 'resize' | 'draw' = 'none';
    let startX = 0;
    let startY = 0;
    let orig: ScreenRect = { ...this.rect };

    this.resizeEl.addEventListener('pointerdown', (e) => {
      mode = 'resize';
      startX = e.clientX;
      startY = e.clientY;
      orig = { ...this.rect };
      this.resizeEl.setPointerCapture(e.pointerId);
      e.stopPropagation();
      e.preventDefault();
    });

    this.boxEl.addEventListener('pointerdown', (e) => {
      if (e.target === this.resizeEl) return;
      mode = 'move';
      startX = e.clientX;
      startY = e.clientY;
      orig = { ...this.rect };
      this.boxEl.setPointerCapture(e.pointerId);
      e.stopPropagation();
      e.preventDefault();
    });

    this.overlayEl.addEventListener('pointerdown', (e) => {
      if (
        e.target === this.boxEl ||
        e.target === this.resizeEl ||
        this.toolbarEl.contains(e.target as Node)
      ) {
        return;
      }
      mode = 'draw';
      startX = e.clientX;
      startY = e.clientY;
      this.rect = { x: startX, y: startY, width: 64, height: 64 };
      this.overlayEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });

    const onMove = (e: PointerEvent) => {
      if (mode === 'none') return;
      const ratio = this.aspectRatioValue();
      if (mode === 'move') {
        this.rect.x = orig.x + (e.clientX - startX);
        this.rect.y = orig.y + (e.clientY - startY);
      } else if (mode === 'resize') {
        let nextW = Math.max(64, orig.width + (e.clientX - startX));
        let nextH = ratio ? Math.round(nextW / ratio) : Math.max(64, orig.height + (e.clientY - startY));
        this.rect.width = nextW;
        this.rect.height = nextH;
      } else if (mode === 'draw') {
        const dx = e.clientX - startX;
        const dy = e.clientY - startY;
        const w = Math.max(64, Math.abs(dx));
        const h = ratio ? Math.round(w / ratio) : Math.max(64, Math.abs(dy));
        this.rect.x = dx >= 0 ? startX : startX - w;
        this.rect.y = dy >= 0 ? startY : startY - h;
        this.rect.width = w;
        this.rect.height = h;
      }
      this.renderBox();
    };

    const onUp = () => {
      mode = 'none';
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('keydown', (e) => {
      if (this.active && e.key === 'Escape') {
        this.close();
        this.callbacks.onCancelled();
      }
    });
  }
}
