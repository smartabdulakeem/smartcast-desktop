import { adjustSplitFractionByDrag } from '../../core/camera-geometry';
import type { CalloutAnimation, CalloutCard, CameraLayoutMode } from '../../core/types';
import type { CalloutRectSync, CameraRectSync } from '../../shared/ipc';

export interface RectBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

const WORD_BAR_MARGIN = 8;
const WORD_BAR_GAP = 8;
const HANDLE_MARGIN = 4;
const RESIZE_HANDLE_SIZE = 32;
const SPLIT_HANDLE_WIDTH = 96;
const SPLIT_HANDLE_HEIGHT = 22;

function clampNum(value: number, minVal: number, maxVal: number): number {
  if (!Number.isFinite(value)) return minVal;
  if (maxVal < minVal) return minVal;
  return Math.min(maxVal, Math.max(minVal, value));
}

/**
 * Computes the screen-clamped CSS rect for the invisible Floating Word Control Strip
 * anchored directly above the active callout card (flipping below if near the top edge).
 */
export function computeSyncedWordBarRect(
  calloutRect: RectBox,
  screenW: number,
  screenH: number,
  barWidth = 280,
  barHeight = 36,
): RectBox {
  const safeW = Number.isFinite(screenW) && screenW > 0 ? screenW : 1280;
  const safeH = Number.isFinite(screenH) && screenH > 0 ? screenH : 720;
  const w = Math.max(40, Math.round(barWidth));
  const h = Math.max(24, Math.round(barHeight));

  const centeredX = Math.round(calloutRect.x + (calloutRect.width - w) / 2);
  const maxX = Math.max(WORD_BAR_MARGIN, safeW - w - WORD_BAR_MARGIN);
  const x = Math.round(clampNum(centeredX, WORD_BAR_MARGIN, maxX));

  const aboveY = Math.round(calloutRect.y - h - WORD_BAR_GAP);
  const maxY = Math.max(WORD_BAR_MARGIN, safeH - h - WORD_BAR_MARGIN);
  let y: number;
  if (aboveY >= WORD_BAR_MARGIN) {
    y = Math.round(clampNum(aboveY, WORD_BAR_MARGIN, maxY));
  } else {
    const belowY = Math.round(calloutRect.y + calloutRect.height + WORD_BAR_GAP);
    y = Math.round(clampNum(belowY, WORD_BAR_MARGIN, maxY));
  }

  return { x, y, width: w, height: h };
}

/**
 * Computes the invisible camera resize (`⤢`) or half-screen split drag handle rect
 * anchored to the live camera bounds in `viewer-stage`.
 */
export function computeSyncedCameraHandleRect(
  cameraRect: RectBox,
  layoutMode: CameraLayoutMode,
  screenW: number,
  screenH: number,
): { resizeHandle: RectBox | null; splitHandle: RectBox | null } {
  const safeW = Number.isFinite(screenW) && screenW > 0 ? screenW : 1280;
  const safeH = Number.isFinite(screenH) && screenH > 0 ? screenH : 720;

  if (layoutMode === 'half_top' || layoutMode === 'half_bottom') {
    const w = SPLIT_HANDLE_WIDTH;
    const h = SPLIT_HANDLE_HEIGHT;
    const maxX = Math.max(HANDLE_MARGIN, safeW - w - HANDLE_MARGIN);
    const maxY = Math.max(HANDLE_MARGIN, safeH - h - HANDLE_MARGIN);
    const rawX = Math.round(cameraRect.x + (cameraRect.width - w) / 2);
    const edgeY =
      layoutMode === 'half_top'
        ? cameraRect.y + cameraRect.height
        : cameraRect.y;
    const rawY = Math.round(edgeY - h / 2);
    return {
      resizeHandle: null,
      splitHandle: {
        x: Math.round(clampNum(rawX, HANDLE_MARGIN, maxX)),
        y: Math.round(clampNum(rawY, HANDLE_MARGIN, maxY)),
        width: w,
        height: h,
      },
    };
  }

  const size = RESIZE_HANDLE_SIZE;
  const maxX = Math.max(HANDLE_MARGIN, safeW - size - HANDLE_MARGIN);
  const maxY = Math.max(HANDLE_MARGIN, safeH - size - HANDLE_MARGIN);
  const rawX = Math.round(cameraRect.x + cameraRect.width - (size - 4));
  const rawY = Math.round(cameraRect.y + cameraRect.height - (size - 4));

  return {
    resizeHandle: {
      x: Math.round(clampNum(rawX, HANDLE_MARGIN, maxX)),
      y: Math.round(clampNum(rawY, HANDLE_MARGIN, maxY)),
      width: size,
      height: size,
    },
    splitHandle: null,
  };
}

/**
 * Computes the invisible-to-capture camera waiting badge rect centered over the camera slot
 * so waiting feedback never leaks into the recorded video.
 */
export function computeCameraWaitingBadgeRect(
  cameraRect: RectBox,
  screenW: number,
  screenH: number,
  badgeWidth = 228,
  badgeHeight = 42,
): RectBox {
  const safeW = Number.isFinite(screenW) && screenW > 0 ? screenW : 1280;
  const safeH = Number.isFinite(screenH) && screenH > 0 ? screenH : 720;
  const w = Math.max(80, Math.round(badgeWidth));
  const h = Math.max(28, Math.round(badgeHeight));
  const cx = Math.round(cameraRect.x + (cameraRect.width - w) / 2);
  const cy = Math.round(cameraRect.y + (cameraRect.height - h) / 2);
  return {
    x: Math.round(clampNum(cx, WORD_BAR_MARGIN, Math.max(WORD_BAR_MARGIN, safeW - w - WORD_BAR_MARGIN))),
    y: Math.round(clampNum(cy, WORD_BAR_MARGIN, Math.max(WORD_BAR_MARGIN, safeH - h - WORD_BAR_MARGIN))),
    width: w,
    height: h,
  };
}

/** Strips raw `**` emphasis markers for clean deck preview labels while keeping raw card text intact. */
export function stripFocusMarkersForPreview(text: string): string {
  return text.replace(/\*\*/g, '');
}

// ---------------------------------------------------------------------------
// DOM Controller for Invisible Presenter-HUD Synced Controls
// ---------------------------------------------------------------------------

export interface SyncedControlsCallbacks {
  onCalloutMoveDelta: (dx: number, dy: number) => void;
  onCalloutCycleAnimation: () => void;
  onCalloutReplay: () => void;
  onCalloutTogglePin: () => void;
  onCalloutEdit: (card: CalloutCard) => void;
  onCalloutDismiss: () => void;
  onCameraScale: (scale: number) => void;
  onCameraToggleHalfScreen: () => void;
  onCameraSplitFraction: (fraction: number) => void;
  onCameraDismiss?: () => void;
  onHitRectsChanged: () => void;
}

const ANIMATION_SHORT_LABELS: Record<CalloutAnimation, string> = {
  pop: 'Pop',
  typewriter: 'Type',
  word_spotlight: 'Spot',
  pulse_loop: 'Pulse',
  float_bounce: 'Float',
  kinetic_drop: 'Drop',
  focus_part: 'Focus',
};

export class SyncedControlsController {
  private readonly wordBarEl: HTMLDivElement;
  private readonly animBtn: HTMLButtonElement;
  private readonly pinBtn: HTMLButtonElement;
  private readonly resizeEl: HTMLButtonElement;
  private readonly splitEl: HTMLButtonElement;
  private readonly camWaitingEl: HTMLDivElement;
  private readonly camWaitingTextEl: HTMLSpanElement;

  private calloutState: CalloutRectSync = {
    visible: false,
    rect: null,
    card: null,
    pinned: false,
    animation: 'pop',
  };
  private cameraState: CameraRectSync = {
    visible: false,
    rect: null,
    layoutMode: 'bubble',
    scale: 1,
    splitFraction: 0.45,
  };

  constructor(
    container: HTMLElement,
    private readonly callbacks: SyncedControlsCallbacks,
  ) {
    // 1. Floating Word Control Strip
    this.wordBarEl = document.createElement('div');
    this.wordBarEl.className = 'hud-word-bar';
    this.wordBarEl.style.display = 'none';

    const dragBtn = document.createElement('button');
    dragBtn.type = 'button';
    dragBtn.className = 'hud-mini-btn hud-drag-grip';
    dragBtn.title = 'Drag callout card';
    dragBtn.textContent = '⋮⋮';

    this.animBtn = document.createElement('button');
    this.animBtn.type = 'button';
    this.animBtn.className = 'hud-mini-btn hud-anim-chip';
    this.animBtn.title = 'Cycle callout animation';
    this.animBtn.textContent = '✨ Pop';

    const replayBtn = document.createElement('button');
    replayBtn.type = 'button';
    replayBtn.className = 'hud-mini-btn';
    replayBtn.title = 'Replay animation';
    replayBtn.textContent = '↻';

    this.pinBtn = document.createElement('button');
    this.pinBtn.type = 'button';
    this.pinBtn.className = 'hud-mini-btn';
    this.pinBtn.title = 'Pin callout on screen';
    this.pinBtn.textContent = '📌';

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'hud-mini-btn';
    editBtn.title = 'Edit in Live Writer';
    editBtn.textContent = '✎';

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'hud-mini-btn is-close';
    closeBtn.title = 'Dismiss callout';
    closeBtn.textContent = '✕';

    this.wordBarEl.append(dragBtn, this.animBtn, replayBtn, this.pinBtn, editBtn, closeBtn);
    container.appendChild(this.wordBarEl);

    // Wire Word Control Strip actions
    let draggingCallout = false;
    let lastX = 0;
    let lastY = 0;
    dragBtn.addEventListener('pointerdown', (e) => {
      draggingCallout = true;
      lastX = e.clientX;
      lastY = e.clientY;
      dragBtn.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    dragBtn.addEventListener('pointermove', (e) => {
      if (!draggingCallout) return;
      const dx = e.clientX - lastX;
      const dy = e.clientY - lastY;
      lastX = e.clientX;
      lastY = e.clientY;
      if (dx !== 0 || dy !== 0) {
        this.callbacks.onCalloutMoveDelta(dx, dy);
      }
    });
    const endCalloutDrag = () => {
      draggingCallout = false;
    };
    dragBtn.addEventListener('pointerup', endCalloutDrag);
    dragBtn.addEventListener('pointercancel', endCalloutDrag);

    this.animBtn.addEventListener('click', () => this.callbacks.onCalloutCycleAnimation());
    replayBtn.addEventListener('click', () => this.callbacks.onCalloutReplay());
    this.pinBtn.addEventListener('click', () => this.callbacks.onCalloutTogglePin());
    editBtn.addEventListener('click', () => {
      if (this.calloutState.card) {
        this.callbacks.onCalloutEdit(this.calloutState.card);
      }
    });
    closeBtn.addEventListener('click', () => this.callbacks.onCalloutDismiss());

    // 2. Camera Corner Resize Handle (`⤢`)
    this.resizeEl = document.createElement('button');
    this.resizeEl.type = 'button';
    this.resizeEl.className = 'hud-cam-resize-handle';
    this.resizeEl.title = 'Drag to resize camera (0.5×–2.2×) · Click to toggle Half-Screen';
    this.resizeEl.textContent = '⤢';
    this.resizeEl.style.display = 'none';
    container.appendChild(this.resizeEl);

    let resizingCam = false;
    let resizeMoved = false;
    let startX = 0;
    let startY = 0;
    let startScale = 1;

    this.resizeEl.addEventListener('pointerdown', (e) => {
      resizingCam = true;
      resizeMoved = false;
      startX = e.clientX;
      startY = e.clientY;
      startScale = this.cameraState.scale || 1;
      this.resizeEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    this.resizeEl.addEventListener('pointermove', (e) => {
      if (!resizingCam) return;
      const dx = e.clientX - startX;
      const dy = e.clientY - startY;
      if (Math.hypot(dx, dy) >= 5) {
        resizeMoved = true;
      }
      if (resizeMoved) {
        const delta = (dx + dy) / 220;
        const nextScale = clampNum(startScale + delta, 0.5, 2.2);
        this.cameraState.scale = nextScale;
        this.callbacks.onCameraScale(nextScale);
      }
    });
    this.resizeEl.addEventListener('pointerup', () => {
      if (!resizingCam) return;
      resizingCam = false;
      if (!resizeMoved) {
        this.callbacks.onCameraToggleHalfScreen();
      }
    });
    this.resizeEl.addEventListener('pointercancel', () => {
      resizingCam = false;
    });

    // 3. Half-Screen Split Drag Handle
    this.splitEl = document.createElement('button');
    this.splitEl.type = 'button';
    this.splitEl.className = 'hud-cam-split-handle';
    this.splitEl.title = 'Drag up/down to adjust split (30–65%) · Click to return to Bubble';
    this.splitEl.innerHTML = '<span class="hud-split-grip"></span>';
    this.splitEl.style.display = 'none';
    container.appendChild(this.splitEl);

    let draggingSplit = false;
    let splitMoved = false;
    let splitStartY = 0;
    let splitStartFrac = 0.45;

    this.splitEl.addEventListener('pointerdown', (e) => {
      draggingSplit = true;
      splitMoved = false;
      splitStartY = e.clientY;
      splitStartFrac = this.cameraState.splitFraction || 0.45;
      this.splitEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    this.splitEl.addEventListener('pointermove', (e) => {
      if (!draggingSplit) return;
      const dy = e.clientY - splitStartY;
      if (Math.abs(dy) >= 4) {
        splitMoved = true;
      }
      if (splitMoved) {
        const nextFrac = adjustSplitFractionByDrag(
          this.cameraState.layoutMode,
          splitStartFrac,
          dy,
          window.innerHeight || 1080,
        );
        this.cameraState.splitFraction = nextFrac;
        this.callbacks.onCameraSplitFraction(nextFrac);
      }
    });
    this.splitEl.addEventListener('pointerup', () => {
      if (!draggingSplit) return;
      draggingSplit = false;
      if (!splitMoved) {
        this.callbacks.onCameraToggleHalfScreen();
      }
    });
    this.splitEl.addEventListener('pointercancel', () => {
      draggingSplit = false;
    });

    // 4. Invisible-to-capture Camera Waiting Badge (zero blank camera circle in recorded video!)
    this.camWaitingEl = document.createElement('div');
    this.camWaitingEl.className = 'hud-cam-waiting-badge';
    this.camWaitingEl.style.display = 'none';

    this.camWaitingTextEl = document.createElement('span');
    this.camWaitingTextEl.textContent = 'Waiting for camera…';

    const camCloseBtn = document.createElement('button');
    camCloseBtn.type = 'button';
    camCloseBtn.className = 'hud-mini-btn is-close';
    camCloseBtn.style.height = '22px';
    camCloseBtn.style.minWidth = '22px';
    camCloseBtn.title = 'Turn off camera';
    camCloseBtn.textContent = '✕';
    camCloseBtn.addEventListener('click', () => {
      this.callbacks.onCameraDismiss?.();
    });

    this.camWaitingEl.append(this.camWaitingTextEl, camCloseBtn);
    container.appendChild(this.camWaitingEl);
  }

  updateCallout(sync: CalloutRectSync): void {
    this.calloutState = sync;
    if (!sync.visible || !sync.rect) {
      this.wordBarEl.style.display = 'none';
      this.callbacks.onHitRectsChanged();
      return;
    }

    this.wordBarEl.style.display = 'inline-flex';
    const animName = ANIMATION_SHORT_LABELS[sync.animation] ?? 'Pop';
    this.animBtn.textContent = `✨ ${animName}`;
    this.pinBtn.classList.toggle('active', sync.pinned);

    const measuredW = this.wordBarEl.offsetWidth || 280;
    const measuredH = this.wordBarEl.offsetHeight || 36;
    const pos = computeSyncedWordBarRect(
      sync.rect,
      window.innerWidth || 1920,
      window.innerHeight || 1080,
      measuredW,
      measuredH,
    );
    this.wordBarEl.style.left = `${pos.x}px`;
    this.wordBarEl.style.top = `${pos.y}px`;
    this.callbacks.onHitRectsChanged();
  }

  updateCamera(sync: CameraRectSync): void {
    this.cameraState = sync;
    const isWaiting = Boolean(sync.waitingLabel && sync.hasLiveFrame === false && sync.rect);
    if (isWaiting && sync.rect) {
      this.camWaitingTextEl.textContent = `⏳ ${sync.waitingLabel}`;
      this.camWaitingEl.style.display = 'inline-flex';
      const pos = computeCameraWaitingBadgeRect(
        sync.rect,
        window.innerWidth || 1920,
        window.innerHeight || 1080,
        this.camWaitingEl.offsetWidth || 236,
        this.camWaitingEl.offsetHeight || 40,
      );
      this.camWaitingEl.style.left = `${pos.x}px`;
      this.camWaitingEl.style.top = `${pos.y}px`;
    } else {
      this.camWaitingEl.style.display = 'none';
    }

    if (!sync.visible || !sync.rect || sync.hasLiveFrame === false) {
      this.resizeEl.style.display = 'none';
      this.splitEl.style.display = 'none';
      this.callbacks.onHitRectsChanged();
      return;
    }

    const { resizeHandle, splitHandle } = computeSyncedCameraHandleRect(
      sync.rect,
      sync.layoutMode,
      window.innerWidth || 1920,
      window.innerHeight || 1080,
    );

    if (resizeHandle) {
      this.resizeEl.style.display = 'inline-flex';
      this.resizeEl.style.left = `${resizeHandle.x}px`;
      this.resizeEl.style.top = `${resizeHandle.y}px`;
      this.resizeEl.style.width = `${resizeHandle.width}px`;
      this.resizeEl.style.height = `${resizeHandle.height}px`;
    } else {
      this.resizeEl.style.display = 'none';
    }

    if (splitHandle) {
      this.splitEl.style.display = 'inline-flex';
      this.splitEl.style.left = `${splitHandle.x}px`;
      this.splitEl.style.top = `${splitHandle.y}px`;
      this.splitEl.style.width = `${splitHandle.width}px`;
      this.splitEl.style.height = `${splitHandle.height}px`;
    } else {
      this.splitEl.style.display = 'none';
    }

    this.callbacks.onHitRectsChanged();
  }

  getHitRects(): RectBox[] {
    const rects: RectBox[] = [];
    for (const el of [this.wordBarEl, this.resizeEl, this.splitEl, this.camWaitingEl]) {
      if (el.style.display !== 'none') {
        const r = el.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          rects.push({ x: r.left, y: r.top, width: r.width, height: r.height });
        }
      }
    }
    return rects;
  }
}
