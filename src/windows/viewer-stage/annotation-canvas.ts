import { buildExplicitShape, classifySmartGesture } from '../../core/gesture-classifier';
import { SpringTrailFilter } from '../../core/spring-trail';
import type {
  AnnotationTool,
  AppSettings,
  RenderableAnnotation,
  StrokePoint,
} from '../../core/types';
import { api, argbToRgba } from '../../shared/ipc';

const FADE_OUT_MS = 450;

export class AnnotationCanvasController {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;

  private settings: AppSettings;
  private drawMode = false;
  private holdToDrawActive = false;
  private activeTool: AnnotationTool = 'smart_auto';
  private strokeColorArgb: number;
  private strokeWidthDp: number;
  private pinMode: boolean;

  private annotations: RenderableAnnotation[] = [];
  private nextId = 1;
  private stepCounter = 1;

  private drawing = false;
  private activePointerId: number | null = null;
  private rawPoints: StrokePoint[] = [];
  private trailPoints: StrokePoint[] = [];
  private springFilter: SpringTrailFilter;

  private rafId: number | null = null;
  private dpr = window.devicePixelRatio || 1;
  private widthCss = window.innerWidth || 1920;
  private heightCss = window.innerHeight || 1080;

  constructor(container: HTMLElement, settings: AppSettings) {
    this.settings = settings;
    this.strokeColorArgb = settings.defaultStrokeColorArgb;
    this.strokeWidthDp = settings.defaultStrokeWidthDp;
    this.pinMode = settings.pinModeEnabled;
    this.activeTool = settings.smartAutoGestureEnabled ? 'smart_auto' : 'straight_arrow';
    this.springFilter = new SpringTrailFilter(settings.trailFeel);

    this.canvas = document.createElement('canvas');
    this.canvas.className = 'stage-annotation-canvas';
    container.appendChild(this.canvas);

    const ctx = this.canvas.getContext('2d');
    if (!ctx) {
      throw new Error('Failed to initialize 2D annotation canvas');
    }
    this.ctx = ctx;

    this.resize();
    window.addEventListener('resize', () => this.resize());
    this.bindPointerEvents();
  }

  private resize(): void {
    this.dpr = window.devicePixelRatio || 1;
    this.widthCss = window.innerWidth || 1920;
    this.heightCss = window.innerHeight || 1080;
    this.canvas.width = Math.max(1, Math.round(this.widthCss * this.dpr));
    this.canvas.height = Math.max(1, Math.round(this.heightCss * this.dpr));
    this.canvas.style.width = `${this.widthCss}px`;
    this.canvas.style.height = `${this.heightCss}px`;
    this.requestRender();
  }

  applySettings(next: AppSettings): void {
    const trailChanged = next.trailFeel !== this.settings.trailFeel;
    this.settings = next;
    this.strokeColorArgb = next.defaultStrokeColorArgb;
    this.strokeWidthDp = next.defaultStrokeWidthDp;
    this.pinMode = next.pinModeEnabled;
    if (trailChanged) {
      this.springFilter = new SpringTrailFilter(next.trailFeel);
    }
    this.requestRender();
  }

  setDrawMode(enabled: boolean): void {
    this.drawMode = enabled;
    this.syncPointerEvents();
  }

  setTool(tool: AnnotationTool): void {
    this.activeTool = tool;
  }

  setColor(argb: number): void {
    this.strokeColorArgb = argb >>> 0;
  }

  setStrokeWidth(widthDp: number): void {
    this.strokeWidthDp = Math.max(1.5, Math.min(20, widthDp));
  }

  setPinned(pinned: boolean): void {
    this.pinMode = pinned;
  }

  undo(): void {
    if (this.annotations.length > 0) {
      this.annotations.pop();
      this.requestRender();
    }
  }

  clear(): void {
    this.annotations = [];
    this.stepCounter = 1;
    this.rawPoints = [];
    this.trailPoints = [];
    this.drawing = false;
    this.requestRender();
  }

  private isDrawingEnabled(): boolean {
    return this.drawMode || this.holdToDrawActive;
  }

  private syncPointerEvents(): void {
    // OS-level WH_MOUSE_LL (`smartcast://draw-pointer`) owns stroke capture when armed so
    // `viewer-stage` never leaks clicks through transparent WebView2 pixels. Keep pointerEvents
    // none on the canvas so draggable camera bubbles and callout cards stay responsive.
    this.canvas.style.pointerEvents = 'none';
    this.canvas.style.cursor = 'default';
  }

  /**
   * Handles OS-level pointer events streamed from Rust's `WH_MOUSE_LL` draw hook
   * (`smartcast://draw-pointer`), guaranteeing 0% leaked clicks or text selection in apps below.
   */
  handleExternalPointer(phase: 'down' | 'move' | 'up', x: number, y: number): void {
    const now = performance.now();
    if (phase === 'down') {
      this.drawing = true;
      this.activePointerId = -1;
      const pt: StrokePoint = { x, y, timeMs: now };
      this.rawPoints = [pt];
      this.springFilter = new SpringTrailFilter(this.settings.trailFeel);
      this.springFilter.reset(pt.x, pt.y, now);
      this.trailPoints = [pt];
      this.requestRender();
      return;
    }

    if (phase === 'move') {
      if (!this.drawing || this.activePointerId !== -1) return;
      const rawPt: StrokePoint = { x, y, timeMs: now };
      this.rawPoints.push(rawPt);
      const smoothed = this.springFilter.advance(rawPt.x, rawPt.y, now);
      this.trailPoints.push(smoothed);
      this.requestRender();
      return;
    }

    if (phase === 'up') {
      if (!this.drawing || this.activePointerId !== -1) return;
      this.commitActiveStroke();
    }
  }

  private commitActiveStroke(): void {
    this.drawing = false;
    this.activePointerId = null;

    const points = this.rawPoints.length > 0 ? this.rawPoints : this.trailPoints;
    if (points.length > 0) {
      const effectiveTool =
        this.activeTool === 'smart_auto' && !this.settings.smartAutoGestureEnabled
          ? 'straight_arrow'
          : this.activeTool;

      const shape =
        effectiveTool === 'smart_auto'
          ? classifySmartGesture(
              points,
              this.widthCss,
              this.heightCss,
              1,
              this.settings.autoAttachArrowToSmartCircle,
            )
          : buildExplicitShape(
              effectiveTool,
              points,
              this.widthCss,
              this.heightCss,
              1,
              this.stepCounter,
              this.settings.autoAttachArrowToSmartCircle,
            );

      if (shape.kind === 'step_badge') {
        this.stepCounter += 1;
      }

      this.annotations.push({
        id: this.nextId++,
        shape,
        colorArgb: this.strokeColorArgb,
        strokeWidthPx: this.strokeWidthDp,
        alpha: 1,
        pinned: this.pinMode,
        createdAtMs: performance.now(),
      });

      if (this.settings.gestureSnapSfxEnabled && this.settings.popSfxStyle !== 'off') {
        void api.playSfx(this.settings.popSfxStyle);
      }
    }

    this.rawPoints = [];
    this.trailPoints = [];
    this.requestRender();
  }

  private bindPointerEvents(): void {
    this.canvas.addEventListener('pointerdown', (e) => {
      if (!this.isDrawingEnabled() || e.button !== 0) return;
      this.drawing = true;
      this.activePointerId = e.pointerId;
      this.canvas.setPointerCapture(e.pointerId);
      const now = performance.now();
      const pt: StrokePoint = { x: e.clientX, y: e.clientY, timeMs: now };
      this.rawPoints = [pt];
      this.springFilter = new SpringTrailFilter(this.settings.trailFeel);
      this.springFilter.reset(pt.x, pt.y, now);
      this.trailPoints = [pt];
      this.requestRender();
      e.preventDefault();
    });

    this.canvas.addEventListener('pointermove', (e) => {
      if (!this.drawing || e.pointerId !== this.activePointerId) return;
      const now = performance.now();
      const rawPt: StrokePoint = { x: e.clientX, y: e.clientY, timeMs: now };
      this.rawPoints.push(rawPt);
      const smoothed = this.springFilter.advance(rawPt.x, rawPt.y, now);
      this.trailPoints.push(smoothed);
      this.requestRender();
    });

    const finishStroke = (e: PointerEvent) => {
      if (!this.drawing || e.pointerId !== this.activePointerId) return;
      this.commitActiveStroke();
    };

    this.canvas.addEventListener('pointerup', finishStroke);
    this.canvas.addEventListener('pointercancel', finishStroke);
  }

  private requestRender(): void {
    if (this.rafId !== null) return;
    this.rafId = requestAnimationFrame((now) => {
      this.rafId = null;
      const needsMore = this.render(now);
      if (needsMore) {
        this.requestRender();
      }
    });
  }

  private render(nowMs: number): boolean {
    const ctx = this.ctx;
    ctx.save();
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.clearRect(0, 0, this.widthCss, this.heightCss);

    const holdMs = Math.max(0.4, this.settings.fadeHoldSeconds) * 1000;
    let hasAnimatedOrFading = false;

    const alive: RenderableAnnotation[] = [];
    for (const ann of this.annotations) {
      if (ann.pinned) {
        ann.alpha = 1;
        alive.push(ann);
        if (ann.shape.kind === 'pulse_ring') {
          hasAnimatedOrFading = true;
        }
        continue;
      }

      const age = nowMs - ann.createdAtMs;
      if (age < holdMs) {
        ann.alpha = 1;
        alive.push(ann);
        hasAnimatedOrFading = true;
      } else if (age < holdMs + FADE_OUT_MS) {
        ann.alpha = 1 - (age - holdMs) / FADE_OUT_MS;
        alive.push(ann);
        hasAnimatedOrFading = true;
      }
    }
    this.annotations = alive;

    for (const ann of this.annotations) {
      this.drawShape(ctx, ann, nowMs);
    }

    if (this.drawing && this.trailPoints.length > 0) {
      this.drawLivePreview(ctx);
      hasAnimatedOrFading = true;
    }

    ctx.restore();
    return hasAnimatedOrFading;
  }

  private drawLivePreview(ctx: CanvasRenderingContext2D): void {
    const pts = this.trailPoints;
    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    const isHilite = this.activeTool === 'highlighter';
    ctx.strokeStyle = argbToRgba(this.strokeColorArgb, isHilite ? 0.4 : 0.85);
    ctx.lineWidth = isHilite ? this.strokeWidthDp * 3.4 : this.strokeWidthDp;
    ctx.shadowColor = 'rgba(0, 0, 0, 0.35)';
    ctx.shadowBlur = isHilite ? 0 : 6;

    ctx.beginPath();
    ctx.moveTo(pts[0].x, pts[0].y);
    for (let i = 1; i < pts.length; i++) {
      ctx.lineTo(pts[i].x, pts[i].y);
    }
    ctx.stroke();
    ctx.restore();
  }

  private drawArrowhead(
    ctx: CanvasRenderingContext2D,
    fromX: number,
    fromY: number,
    tipX: number,
    tipY: number,
    strokeWidth: number,
  ): void {
    const angle = Math.atan2(tipY - fromY, tipX - fromX);
    const headLen = Math.max(14, strokeWidth * 3.2);
    const spread = Math.PI / 6.5;

    ctx.beginPath();
    ctx.moveTo(tipX, tipY);
    ctx.lineTo(
      tipX - headLen * Math.cos(angle - spread),
      tipY - headLen * Math.sin(angle - spread),
    );
    ctx.moveTo(tipX, tipY);
    ctx.lineTo(
      tipX - headLen * Math.cos(angle + spread),
      tipY - headLen * Math.sin(angle + spread),
    );
    ctx.stroke();
  }

  private drawShape(
    ctx: CanvasRenderingContext2D,
    ann: RenderableAnnotation,
    nowMs: number,
  ): void {
    const { shape, colorArgb, strokeWidthPx, alpha } = ann;
    ctx.save();
    ctx.globalAlpha = Math.max(0, Math.min(1, alpha));
    ctx.strokeStyle = argbToRgba(colorArgb, 1);
    ctx.fillStyle = argbToRgba(colorArgb, 1);
    ctx.lineWidth = strokeWidthPx;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.shadowColor = 'rgba(0, 0, 0, 0.45)';
    ctx.shadowBlur = 8;

    switch (shape.kind) {
      case 'pulse_ring': {
        const age = (nowMs - ann.createdAtMs) % 900;
        const pulse = 1 + (age / 900) * 0.45;
        ctx.beginPath();
        ctx.arc(shape.cx, shape.cy, shape.radius * pulse, 0, Math.PI * 2);
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(shape.cx, shape.cy, Math.max(4, strokeWidthPx * 1.1), 0, Math.PI * 2);
        ctx.fill();
        break;
      }

      case 'circle_oval': {
        const cx = (shape.bounds.left + shape.bounds.right) / 2;
        const cy = (shape.bounds.top + shape.bounds.bottom) / 2;
        const rx = Math.max(4, (shape.bounds.right - shape.bounds.left) / 2);
        const ry = Math.max(4, (shape.bounds.bottom - shape.bounds.top) / 2);
        ctx.beginPath();
        ctx.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2);
        ctx.stroke();
        break;
      }

      case 'circle_with_arrow': {
        const cx = (shape.bounds.left + shape.bounds.right) / 2;
        const cy = (shape.bounds.top + shape.bounds.bottom) / 2;
        const rx = Math.max(4, (shape.bounds.right - shape.bounds.left) / 2);
        const ry = Math.max(4, (shape.bounds.bottom - shape.bounds.top) / 2);
        ctx.beginPath();
        ctx.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2);
        ctx.stroke();

        ctx.beginPath();
        ctx.moveTo(shape.arrowStartX, shape.arrowStartY);
        ctx.lineTo(shape.arrowTipX, shape.arrowTipY);
        ctx.stroke();
        this.drawArrowhead(
          ctx,
          shape.arrowStartX,
          shape.arrowStartY,
          shape.arrowTipX,
          shape.arrowTipY,
          strokeWidthPx,
        );
        break;
      }

      case 'highlight_box': {
        const w = Math.max(8, shape.bounds.right - shape.bounds.left);
        const h = Math.max(8, shape.bounds.bottom - shape.bounds.top);
        const r = Math.min(14, w * 0.15, h * 0.15);
        ctx.fillStyle = argbToRgba(colorArgb, 0.12);
        ctx.beginPath();
        ctx.roundRect(shape.bounds.left, shape.bounds.top, w, h, r);
        ctx.fill();
        ctx.stroke();
        break;
      }

      case 'underline': {
        ctx.beginPath();
        ctx.moveTo(shape.startX, shape.y);
        ctx.lineTo(shape.endX, shape.y);
        ctx.stroke();
        break;
      }

      case 'straight_arrow': {
        ctx.beginPath();
        ctx.moveTo(shape.startX, shape.startY);
        ctx.lineTo(shape.endX, shape.endY);
        ctx.stroke();
        this.drawArrowhead(
          ctx,
          shape.startX,
          shape.startY,
          shape.endX,
          shape.endY,
          strokeWidthPx,
        );
        break;
      }

      case 'curved_arrow': {
        ctx.beginPath();
        ctx.moveTo(shape.startX, shape.startY);
        ctx.quadraticCurveTo(shape.controlX, shape.controlY, shape.endX, shape.endY);
        ctx.stroke();
        this.drawArrowhead(
          ctx,
          shape.controlX,
          shape.controlY,
          shape.endX,
          shape.endY,
          strokeWidthPx,
        );
        break;
      }

      case 'double_arrow': {
        ctx.beginPath();
        ctx.moveTo(shape.startX, shape.startY);
        ctx.lineTo(shape.endX, shape.endY);
        ctx.stroke();
        this.drawArrowhead(
          ctx,
          shape.startX,
          shape.startY,
          shape.endX,
          shape.endY,
          strokeWidthPx,
        );
        this.drawArrowhead(
          ctx,
          shape.endX,
          shape.endY,
          shape.startX,
          shape.startY,
          strokeWidthPx,
        );
        break;
      }

      case 'highlighter_stroke': {
        if (shape.points.length < 2) break;
        ctx.shadowBlur = 0;
        ctx.strokeStyle = argbToRgba(colorArgb, 0.36);
        ctx.lineWidth = strokeWidthPx * 3.8;
        ctx.beginPath();
        ctx.moveTo(shape.points[0].x, shape.points[0].y);
        for (let i = 1; i < shape.points.length; i++) {
          ctx.lineTo(shape.points[i].x, shape.points[i].y);
        }
        ctx.stroke();
        break;
      }

      case 'spotlight': {
        ctx.shadowBlur = 0;
        ctx.fillStyle = 'rgba(2, 6, 23, 0.56)';
        ctx.beginPath();
        ctx.rect(0, 0, this.widthCss, this.heightCss);
        ctx.arc(shape.cx, shape.cy, shape.radius, 0, Math.PI * 2, true);
        ctx.fill('evenodd');

        ctx.strokeStyle = argbToRgba(colorArgb, 0.92);
        ctx.lineWidth = Math.max(2.5, strokeWidthPx * 0.8);
        ctx.beginPath();
        ctx.arc(shape.cx, shape.cy, shape.radius, 0, Math.PI * 2);
        ctx.stroke();
        break;
      }

      case 'step_badge': {
        const radius = Math.max(16, strokeWidthPx * 3.2);
        ctx.beginPath();
        ctx.arc(shape.x, shape.y, radius, 0, Math.PI * 2);
        ctx.fill();
        ctx.lineWidth = 2.5;
        ctx.strokeStyle = '#ffffff';
        ctx.stroke();
        ctx.shadowBlur = 0;
        ctx.fillStyle = '#ffffff';
        ctx.font = `800 ${Math.round(radius * 1.05)}px Segoe UI, sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(String(shape.stepNumber), shape.x, shape.y + 1);
        break;
      }

      case 'check_stamp': {
        const r = shape.size * 0.48;
        ctx.strokeStyle = '#10b981';
        ctx.lineWidth = Math.max(4, strokeWidthPx * 1.25);
        ctx.beginPath();
        ctx.moveTo(shape.x - r * 0.65, shape.y + r * 0.05);
        ctx.lineTo(shape.x - r * 0.15, shape.y + r * 0.55);
        ctx.lineTo(shape.x + r * 0.72, shape.y - r * 0.52);
        ctx.stroke();
        break;
      }

      case 'cross_stamp': {
        const r = shape.size * 0.42;
        ctx.strokeStyle = '#ef4444';
        ctx.lineWidth = Math.max(4, strokeWidthPx * 1.25);
        ctx.beginPath();
        ctx.moveTo(shape.x - r, shape.y - r);
        ctx.lineTo(shape.x + r, shape.y + r);
        ctx.moveTo(shape.x + r, shape.y - r);
        ctx.lineTo(shape.x - r, shape.y + r);
        ctx.stroke();
        break;
      }

      case 'freehand_stroke': {
        if (shape.points.length < 2) break;
        ctx.beginPath();
        ctx.moveTo(shape.points[0].x, shape.points[0].y);
        for (let i = 1; i < shape.points.length; i++) {
          ctx.lineTo(shape.points[i].x, shape.points[i].y);
        }
        ctx.stroke();
        break;
      }
    }

    ctx.restore();
  }
}
