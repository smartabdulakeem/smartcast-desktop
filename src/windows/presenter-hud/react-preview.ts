import type { AppSettings, ProEntitlements } from '../../core/types';
import type { ScreenRect } from '../../shared/ipc';

export interface ReactPreviewCallbacks {
  onSwapPanes: () => void;
  onSetSplitFraction: (fraction: number) => void;
  onChanged: () => void;
}

/**
 * Draggable, collapsible invisible-to-capture (`WDA_EXCLUDEFROMCAPTURE`) Live Mini-Preview
 * shown in `presenter-hud` during React / Podcast split-screen mode so the presenter can watch
 * the target video unobstructed while verifying their live camera framing & tweaking Swap/Ratio.
 */
export class ReactPreviewController {
  readonly el: HTMLDivElement;
  private readonly headerEl: HTMLDivElement;
  private readonly titleEl: HTMLSpanElement;
  private readonly statusDotEl: HTMLSpanElement;
  private readonly collapseBtn: HTMLButtonElement;
  private readonly bodyEl: HTMLDivElement;
  private readonly canvasEl: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D | null;
  private readonly emptyLabelEl: HTMLDivElement;
  private readonly metaEl: HTMLDivElement;
  private readonly swapBtn: HTMLButtonElement;
  private readonly ratioBtns: HTMLButtonElement[] = [];

  private previewWs: WebSocket | null = null;
  private previewUrl: string | null = null;
  private hasLiveFrame = false;
  private collapsed = false;
  private pos: { x: number; y: number };

  constructor(
    container: HTMLElement,
    private settings: AppSettings,
    private entitlements: ProEntitlements,
    private readonly callbacks: ReactPreviewCallbacks,
  ) {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    this.pos = { x: Math.max(16, sw - 266), y: Math.max(16, sh - 236) };

    this.el = document.createElement('div');
    this.el.className = 'hud-react-preview';
    this.el.style.display = 'none';

    this.headerEl = document.createElement('div');
    this.headerEl.className = 'hud-react-preview-head';

    const titleWrap = document.createElement('div');
    titleWrap.style.display = 'flex';
    titleWrap.style.alignItems = 'center';
    titleWrap.style.gap = '6px';

    this.statusDotEl = document.createElement('span');
    this.statusDotEl.className = 'hud-react-dot';

    this.titleEl = document.createElement('span');
    this.titleEl.textContent = 'React Studio';
    titleWrap.append(this.statusDotEl, this.titleEl);

    this.collapseBtn = document.createElement('button');
    this.collapseBtn.type = 'button';
    this.collapseBtn.className = 'hud-mini-btn';
    this.collapseBtn.style.height = '20px';
    this.collapseBtn.style.minWidth = '22px';
    this.collapseBtn.title = 'Collapse / expand preview';
    this.collapseBtn.textContent = '−';
    this.collapseBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      this.collapsed = !this.collapsed;
      this.collapseBtn.textContent = this.collapsed ? '+' : '−';
      this.bodyEl.style.display = this.collapsed ? 'none' : 'flex';
      this.callbacks.onChanged();
    });

    this.headerEl.append(titleWrap, this.collapseBtn);

    this.bodyEl = document.createElement('div');
    this.bodyEl.className = 'hud-react-preview-body';

    const stageBox = document.createElement('div');
    stageBox.className = 'hud-react-canvas-wrap';

    this.canvasEl = document.createElement('canvas');
    this.canvasEl.width = 200;
    this.canvasEl.height = 116;
    this.canvasEl.className = 'hud-react-canvas';
    this.ctx = this.canvasEl.getContext('2d');

    this.emptyLabelEl = document.createElement('div');
    this.emptyLabelEl.className = 'hud-react-empty';
    this.emptyLabelEl.textContent = 'Waiting for camera…';

    stageBox.append(this.canvasEl, this.emptyLabelEl);

    this.metaEl = document.createElement('div');
    this.metaEl.className = 'hud-react-meta';

    const controlsRow = document.createElement('div');
    controlsRow.className = 'hud-react-controls';

    this.swapBtn = document.createElement('button');
    this.swapBtn.type = 'button';
    this.swapBtn.className = 'hud-chip';
    this.swapBtn.textContent = '⇄ Swap';
    this.swapBtn.title = 'Swap video & camera panes live';
    this.swapBtn.addEventListener('click', () => this.callbacks.onSwapPanes());
    controlsRow.appendChild(this.swapBtn);

    for (const [frac, label] of [
      [0.4, '40/60'],
      [0.5, '50/50'],
      [0.6, '60/40'],
    ] as [number, string][]) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'hud-chip';
      btn.dataset.ratio = String(frac);
      btn.textContent = label;
      btn.addEventListener('click', () => this.callbacks.onSetSplitFraction(frac));
      this.ratioBtns.push(btn);
      controlsRow.appendChild(btn);
    }

    this.bodyEl.append(stageBox, this.metaEl, controlsRow);
    this.el.append(this.headerEl, this.bodyEl);
    container.appendChild(this.el);

    this.bindDrag();
    this.syncVisibility();
  }

  updateContext(settings: AppSettings, entitlements: ProEntitlements): void {
    this.settings = settings;
    this.entitlements = entitlements;
    this.syncVisibility();
  }

  setPreviewUrl(wsUrl: string | null): void {
    if (this.previewUrl === wsUrl) return;
    this.previewUrl = wsUrl;
    this.syncSocket();
    this.syncVisibility();
  }

  getHitRect(): ScreenRect | null {
    if (this.el.style.display === 'none') return null;
    const r = this.el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  private isSplitActive(): boolean {
    return (
      this.settings.studioMode === 'react_podcast' &&
      this.settings.reactLayout !== 'overlay_pip' &&
      this.entitlements.canUseReactionCamera
    );
  }

  private syncVisibility(): void {
    const active = this.isSplitActive();
    this.el.style.display = active ? 'flex' : 'none';
    if (!active) {
      this.closeSocket();
      this.callbacks.onChanged();
      return;
    }

    const isStacked = this.settings.reactLayout === 'stacked_vertical';
    const pct = Math.round((this.settings.reactSplitFraction || 0.5) * 100);
    this.titleEl.textContent = isStacked ? 'React 9:16' : 'Podcast 16:9';
    this.metaEl.textContent = isStacked
      ? this.settings.reactSwapPanes
        ? `You Top ${100 - pct}% · Video Bottom ${pct}%`
        : `Video Top ${pct}% · You Bottom ${100 - pct}%`
      : this.settings.reactSwapPanes
        ? `You Left ${100 - pct}% · Video Right ${pct}%`
        : `Video Left ${pct}% · You Right ${100 - pct}%`;

    this.swapBtn.classList.toggle('active', this.settings.reactSwapPanes);
    for (const btn of this.ratioBtns) {
      const f = Number(btn.dataset.ratio);
      btn.classList.toggle('active', Math.abs(f - this.settings.reactSplitFraction) < 0.03);
    }

    this.applyPosition();
    this.syncSocket();
    this.callbacks.onChanged();
  }

  private syncSocket(): void {
    if (!this.isSplitActive() || !this.previewUrl) {
      this.closeSocket();
      return;
    }
    if (
      this.previewWs &&
      (this.previewWs.readyState === WebSocket.OPEN ||
        this.previewWs.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.closeSocket();
    try {
      const ws = new WebSocket(this.previewUrl);
      ws.binaryType = 'arraybuffer';
      this.previewWs = ws;

      ws.onmessage = (ev) => {
        if (!(ev.data instanceof ArrayBuffer) || ev.data.byteLength < 8 || !this.ctx) {
          return;
        }
        const view = new DataView(ev.data);
        const w = view.getUint32(0, true);
        const h = view.getUint32(4, true);
        if (w <= 0 || h <= 0 || ev.data.byteLength !== 8 + w * h * 4) {
          return;
        }
        const rgba = new Uint8ClampedArray(ev.data, 8);
        const imgData = new ImageData(rgba, w, h);
        if (this.canvasEl.width !== w || this.canvasEl.height !== h) {
          this.canvasEl.width = w;
          this.canvasEl.height = h;
        }
        this.ctx.putImageData(imgData, 0, 0);
        if (!this.hasLiveFrame) {
          this.hasLiveFrame = true;
          this.emptyLabelEl.style.display = 'none';
          this.statusDotEl.classList.add('live');
        }
      };

      ws.onclose = () => {
        if (this.previewWs === ws) {
          this.previewWs = null;
          this.hasLiveFrame = false;
          this.emptyLabelEl.style.display = 'flex';
          this.statusDotEl.classList.remove('live');
        }
      };
    } catch {
      this.previewWs = null;
    }
  }

  private closeSocket(): void {
    if (this.previewWs) {
      try {
        this.previewWs.onmessage = null;
        this.previewWs.onclose = null;
        this.previewWs.close();
      } catch {
        // Ignore close race
      }
      this.previewWs = null;
    }
    this.hasLiveFrame = false;
    this.emptyLabelEl.style.display = 'flex';
    this.statusDotEl.classList.remove('live');
  }

  private applyPosition(): void {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const w = this.el.offsetWidth || 232;
    const h = this.el.offsetHeight || 200;
    this.pos.x = Math.max(10, Math.min(sw - w - 10, Math.round(this.pos.x)));
    this.pos.y = Math.max(10, Math.min(sh - h - 10, Math.round(this.pos.y)));
    this.el.style.left = `${this.pos.x}px`;
    this.el.style.top = `${this.pos.y}px`;
  }

  private bindDrag(): void {
    let dragging = false;
    let startX = 0;
    let startY = 0;
    let originX = 0;
    let originY = 0;

    this.headerEl.addEventListener('pointerdown', (e) => {
      dragging = true;
      startX = e.clientX;
      startY = e.clientY;
      originX = this.pos.x;
      originY = this.pos.y;
      this.headerEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    this.headerEl.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      this.pos = {
        x: originX + (e.clientX - startX),
        y: originY + (e.clientY - startY),
      };
      this.applyPosition();
      this.callbacks.onChanged();
    });
    const end = () => {
      dragging = false;
    };
    this.headerEl.addEventListener('pointerup', end);
    this.headerEl.addEventListener('pointercancel', end);
  }
}
