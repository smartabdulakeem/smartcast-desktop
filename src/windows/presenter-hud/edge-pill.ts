import type { EdgeSide } from '../../core/types';
import type { RecordingState, ScreenRect } from '../../shared/ipc';

export interface EdgePillCallbacks {
  onToggleDraw: () => void;
  onToggleWriter: () => void;
  onToggleCamera: () => void;
  onToggleRecord: () => void;
  onTogglePause: () => void;
  onToggleQuickPanel: () => void;
  onMoved: () => void;
}

export class EdgePillController {
  readonly el: HTMLDivElement;
  private readonly drawBtn: HTMLButtonElement;
  private readonly writerBtn: HTMLButtonElement;
  private readonly camBtn: HTMLButtonElement;
  private readonly recBtn: HTMLButtonElement;
  private readonly pauseBtn: HTMLButtonElement;
  private readonly expandBtn: HTMLButtonElement;

  private side: EdgeSide = 'right';
  private topPx = Math.round((window.innerHeight || 1080) * 0.28);

  constructor(
    container: HTMLElement,
    initialSide: EdgeSide,
    initialOpacity: number,
    private readonly callbacks: EdgePillCallbacks,
  ) {
    this.side = initialSide;
    this.el = document.createElement('div');
    this.el.className = 'hud-edge-pill';
    this.el.style.opacity = String(Math.max(0.35, Math.min(1, initialOpacity || 0.92)));

    const dragHandle = document.createElement('div');
    dragHandle.className = 'hud-pill-drag';
    dragHandle.title = 'Drag pill vertically';

    this.drawBtn = this.makeBtn('✎', 'Toggle Draw Mode (Ctrl+Shift+D)', callbacks.onToggleDraw);
    this.writerBtn = this.makeBtn('T', 'Open Live Writer (Ctrl+Shift+T)', callbacks.onToggleWriter);
    this.camBtn = this.makeBtn('📷', 'Toggle Camera (Ctrl+Shift+C)', callbacks.onToggleCamera);
    this.recBtn = this.makeBtn('●', 'Start / Stop Recording (Ctrl+Shift+R)', callbacks.onToggleRecord);
    this.pauseBtn = this.makeBtn('⏸', 'Pause / Resume Recording (Ctrl+Shift+P)', callbacks.onTogglePause);
    this.pauseBtn.style.display = 'none';
    this.expandBtn = this.makeBtn('▾', 'Expand Quick Panel & Decks', callbacks.onToggleQuickPanel);

    this.el.append(
      dragHandle,
      this.drawBtn,
      this.writerBtn,
      this.camBtn,
      this.recBtn,
      this.pauseBtn,
      this.expandBtn,
    );
    container.appendChild(this.el);

    this.applyPosition();
    this.bindDrag(dragHandle);
    window.addEventListener('resize', () => this.applyPosition());
  }

  private makeBtn(label: string, title: string, onClick: () => void): HTMLButtonElement {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'hud-pill-btn';
    btn.textContent = label;
    btn.title = title;
    btn.setAttribute('aria-label', title);
    btn.addEventListener('click', onClick);
    return btn;
  }

  private bindDrag(handle: HTMLElement): void {
    let dragging = false;
    let startY = 0;
    let originTop = 0;

    handle.addEventListener('pointerdown', (e) => {
      dragging = true;
      startY = e.clientY;
      originTop = this.topPx;
      handle.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    handle.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      this.topPx = originTop + (e.clientY - startY);
      this.applyPosition();
      this.callbacks.onMoved();
    });
    const end = () => {
      dragging = false;
    };
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
  }

  applyAppearance(side: EdgeSide, opacity: number): void {
    this.side = side;
    this.el.style.opacity = String(Math.max(0.35, Math.min(1, opacity || 0.92)));
    this.applyPosition();
  }

  private applyPosition(): void {
    const sh = window.innerHeight || 1080;
    const h = this.el.offsetHeight || 260;
    this.topPx = Math.max(16, Math.min(sh - h - 16, Math.round(this.topPx)));
    this.el.style.top = `${this.topPx}px`;
    if (this.side === 'left') {
      this.el.style.left = '12px';
      this.el.style.right = 'auto';
    } else {
      this.el.style.right = '12px';
      this.el.style.left = 'auto';
    }
  }

  updateStates(state: {
    drawMode: boolean;
    writerOpen: boolean;
    cameraVisible: boolean;
    recordingState: RecordingState;
    quickPanelOpen: boolean;
  }): void {
    this.drawBtn.classList.toggle('active', state.drawMode);
    this.drawBtn.setAttribute('aria-pressed', String(state.drawMode));
    this.writerBtn.classList.toggle('active', state.writerOpen);
    this.writerBtn.setAttribute('aria-pressed', String(state.writerOpen));
    this.camBtn.classList.toggle('is-cam-on', state.cameraVisible);
    this.camBtn.setAttribute('aria-pressed', String(state.cameraVisible));

    const isRec = state.recordingState === 'recording';
    const isPaused = state.recordingState === 'paused';
    this.recBtn.classList.toggle('is-rec-active', isRec);
    this.recBtn.textContent = isRec || isPaused ? '■' : '●';
    this.pauseBtn.style.display = isRec || isPaused ? 'inline-flex' : 'none';
    this.pauseBtn.classList.toggle('is-paused', isPaused);
    this.pauseBtn.textContent = isPaused ? '▶' : '⏸';

    this.expandBtn.classList.toggle('active', state.quickPanelOpen);
    this.expandBtn.textContent = state.quickPanelOpen ? '▴' : '▾';
  }

  getAnchorInfo(): { side: EdgeSide; rect: ScreenRect } {
    return { side: this.side, rect: this.getHitRect() };
  }

  getHitRect(): ScreenRect {
    const r = this.el.getBoundingClientRect();
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }
}
