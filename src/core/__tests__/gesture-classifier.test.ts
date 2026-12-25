import { describe, expect, it } from 'vitest';
import {
  buildExplicitShape,
  classifySmartGesture,
} from '../gesture-classifier';
import { SpringTrailFilter } from '../spring-trail';
import type { AnnotationTool, StrokePoint } from '../types';

function makeLine(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  steps = 20,
): StrokePoint[] {
  const pts: StrokePoint[] = [];
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    pts.push({
      x: x0 + (x1 - x0) * t,
      y: y0 + (y1 - y0) * t,
      timeMs: i * 16,
    });
  }
  return pts;
}

function makeCircle(
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  steps = 48,
): StrokePoint[] {
  const pts: StrokePoint[] = [];
  for (let i = 0; i <= steps; i++) {
    const angle = (2 * Math.PI * i) / steps;
    pts.push({
      x: cx + rx * Math.cos(angle),
      y: cy + ry * Math.sin(angle),
      timeMs: i * 16,
    });
  }
  return pts;
}

function makeRectangle(
  left: number,
  top: number,
  right: number,
  bottom: number,
  perEdge = 10,
): StrokePoint[] {
  const corners: Array<[number, number]> = [
    [left, top],
    [right, top],
    [right, bottom],
    [left, bottom],
    [left, top],
  ];
  const pts: StrokePoint[] = [];
  let t = 0;
  for (let e = 0; e < 4; e++) {
    const [x0, y0] = corners[e];
    const [x1, y1] = corners[e + 1];
    const startIdx = e === 0 ? 0 : 1;
    for (let i = startIdx; i <= perEdge; i++) {
      const f = i / perEdge;
      pts.push({
        x: x0 + (x1 - x0) * f,
        y: y0 + (y1 - y0) * f,
        timeMs: t,
      });
      t += 16;
    }
  }
  return pts;
}

function makeCurvedArc(
  x0: number,
  y0: number,
  cx: number,
  cy: number,
  x1: number,
  y1: number,
  steps = 24,
): StrokePoint[] {
  const pts: StrokePoint[] = [];
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const inv = 1 - t;
    pts.push({
      x: inv * inv * x0 + 2 * inv * t * cx + t * t * x1,
      y: inv * inv * y0 + 2 * inv * t * cy + t * t * y1,
      timeMs: i * 16,
    });
  }
  return pts;
}

function makeZigZagScribble(): StrokePoint[] {
  const pts: StrokePoint[] = [];
  let t = 0;
  for (let i = 0; i <= 30; i++) {
    pts.push({
      x: 200 + i * 10,
      y: 400 + (i % 2 === 0 ? -90 : 90),
      timeMs: t,
    });
    t += 16;
  }
  return pts;
}

describe('SmartGestureClassifier', () => {
  const screenW = 1920;
  const screenH = 1080;
  const dpr = 1;

  it('classifies a tap or tiny movement as a pulse_ring', () => {
    const singleTap = classifySmartGesture(
      [{ x: 500, y: 300, timeMs: 0 }],
      screenW,
      screenH,
      dpr,
      true,
    );
    expect(singleTap).toEqual({
      kind: 'pulse_ring',
      cx: 500,
      cy: 300,
      radius: 24,
    });

    const microMove = classifySmartGesture(
      [
        { x: 500, y: 300, timeMs: 0 },
        { x: 505, y: 304, timeMs: 16 },
      ],
      screenW,
      screenH,
      dpr,
      true,
    );
    expect(microMove.kind).toBe('pulse_ring');
  });

  it('classifies a closed oval loop as circle_with_arrow when autoAttachArrow is true, and circle_oval when false', () => {
    const loop = makeCircle(1400, 540, 80, 60);

    const withArrow = classifySmartGesture(loop, screenW, screenH, dpr, true);
    expect(withArrow.kind).toBe('circle_with_arrow');
    if (withArrow.kind === 'circle_with_arrow') {
      expect(withArrow.bounds.left).toBeCloseTo(1320, 0);
      expect(withArrow.bounds.right).toBeCloseTo(1480, 0);
      // Circle is near right side -> left margin is larger, so arrow should approach from the left
      expect(withArrow.arrowStartX).toBeLessThan(withArrow.arrowTipX);
      expect(withArrow.arrowStartX).toBeGreaterThanOrEqual(16);
      expect(withArrow.arrowStartX).toBeLessThanOrEqual(screenW - 16);
    }

    const withoutArrow = classifySmartGesture(loop, screenW, screenH, dpr, false);
    expect(withoutArrow.kind).toBe('circle_oval');
    if (withoutArrow.kind === 'circle_oval') {
      expect(withoutArrow.bounds.left).toBeCloseTo(1320, 0);
      expect(withoutArrow.bounds.right).toBeCloseTo(1480, 0);
    }
  });

  it('classifies a 4-corner closed loop as highlight_box', () => {
    const rect = makeRectangle(400, 300, 720, 520);
    const shape = classifySmartGesture(rect, screenW, screenH, dpr, true);
    expect(shape.kind).toBe('highlight_box');
    if (shape.kind === 'highlight_box') {
      expect(shape.bounds.left).toBe(400);
      expect(shape.bounds.top).toBe(300);
      expect(shape.bounds.right).toBe(720);
      expect(shape.bounds.bottom).toBe(520);
    }
  });

  it('classifies a flat horizontal stroke as underline', () => {
    const stroke = makeLine(300, 600, 780, 604);
    const shape = classifySmartGesture(stroke, screenW, screenH, dpr, true);
    expect(shape.kind).toBe('underline');
    if (shape.kind === 'underline') {
      expect(shape.startX).toBe(300);
      expect(shape.endX).toBe(780);
      expect(shape.y).toBeCloseTo(602, 0);
    }
  });

  it('classifies a bowed arc as curved_arrow', () => {
    const arc = makeCurvedArc(200, 500, 450, 220, 700, 500);
    const shape = classifySmartGesture(arc, screenW, screenH, dpr, true);
    expect(shape.kind).toBe('curved_arrow');
    if (shape.kind === 'curved_arrow') {
      expect(shape.startX).toBe(200);
      expect(shape.endX).toBe(700);
      expect(shape.controlY).toBeLessThan(350);
    }
  });

  it('classifies a diagonal line as straight_arrow', () => {
    const diagonal = makeLine(200, 200, 620, 520);
    const shape = classifySmartGesture(diagonal, screenW, screenH, dpr, true);
    expect(shape).toEqual({
      kind: 'straight_arrow',
      startX: 200,
      startY: 200,
      endX: 620,
      endY: 520,
    });
  });

  it('classifies a long jagged scribble as freehand_stroke', () => {
    const scribble = makeZigZagScribble();
    const shape = classifySmartGesture(scribble, screenW, screenH, dpr, true);
    expect(shape.kind).toBe('freehand_stroke');
    if (shape.kind === 'freehand_stroke') {
      expect(shape.points.length).toBe(scribble.length);
    }
  });

  it('is resilient to empty, NaN/Infinity points, and zero/negative screen dimensions', () => {
    const emptyRes = classifySmartGesture([], 0, -100, Number.NaN, true);
    expect(emptyRes.kind).toBe('pulse_ring');
    if (emptyRes.kind === 'pulse_ring') {
      expect(Number.isFinite(emptyRes.cx)).toBe(true);
      expect(Number.isFinite(emptyRes.cy)).toBe(true);
      expect(emptyRes.radius).toBe(24);
    }

    const nanRes = classifySmartGesture(
      [
        { x: Number.NaN, y: 100, timeMs: 0 },
        { x: Number.POSITIVE_INFINITY, y: Number.NEGATIVE_INFINITY, timeMs: 16 },
      ],
      screenW,
      screenH,
      2,
      true,
    );
    expect(nanRes).toEqual({
      kind: 'pulse_ring',
      cx: screenW / 2,
      cy: screenH / 2,
      radius: 48,
    });
  });

  it('supports all 13 explicit AnnotationTool variants via buildExplicitShape', () => {
    const drag = makeLine(300, 300, 600, 480);
    const expectedKinds: Record<AnnotationTool, string> = {
      smart_auto: 'straight_arrow',
      straight_arrow: 'straight_arrow',
      curved_arrow: 'curved_arrow',
      circle_arrow: 'circle_with_arrow',
      circle_oval: 'circle_oval',
      underline: 'underline',
      highlighter: 'highlighter_stroke',
      box: 'highlight_box',
      double_arrow: 'double_arrow',
      spotlight: 'spotlight',
      step_badge: 'step_badge',
      check_stamp: 'check_stamp',
      cross_stamp: 'cross_stamp',
    };

    const tools = Object.keys(expectedKinds) as AnnotationTool[];
    expect(tools).toHaveLength(13);

    for (const tool of tools) {
      const shape = buildExplicitShape(tool, drag, screenW, screenH, dpr, 4, true);
      expect(shape.kind).toBe(expectedKinds[tool]);
      if (shape.kind === 'step_badge') {
        expect(shape.stepNumber).toBe(4);
      }
    }

    // Explicit curved_arrow on a straight line still produces a graceful perpendicular bow
    const bowed = buildExplicitShape('curved_arrow', drag, screenW, screenH, dpr);
    expect(bowed.kind).toBe('curved_arrow');
    if (bowed.kind === 'curved_arrow') {
      const midX = (bowed.startX + bowed.endX) / 2;
      const midY = (bowed.startY + bowed.endY) / 2;
      expect(Math.hypot(bowed.controlX - midX, bowed.controlY - midY)).toBeGreaterThan(20);
    }

    // Step badge clamps stepNumber to >= 1
    const stepZero = buildExplicitShape('step_badge', drag, screenW, screenH, dpr, 0);
    expect(stepZero.kind).toBe('step_badge');
    if (stepZero.kind === 'step_badge') {
      expect(stepZero.stepNumber).toBe(1);
    }
  });
});

describe('SpringTrailFilter', () => {
  it('snaps immediately when feel is off (0ms)', () => {
    const filter = new SpringTrailFilter('off');
    filter.reset(10, 20, 100);
    const next = filter.advance(300, 400, 116);
    expect(next).toEqual({ x: 300, y: 400, timeMs: 116 });
  });

  it('smoothly approaches target without overshoot for subtle (45ms) and silky (110ms)', () => {
    const subtle = new SpringTrailFilter('subtle');
    const silky = new SpringTrailFilter('silky');

    subtle.reset(0, 0, 0);
    silky.reset(0, 0, 0);

    let prevSubtleX = 0;
    let prevSilkyX = 0;
    for (let t = 16; t <= 480; t += 16) {
      const pSubtle = subtle.advance(100, 50, t);
      const pSilky = silky.advance(100, 50, t);

      expect(pSubtle.x).toBeGreaterThanOrEqual(prevSubtleX);
      expect(pSubtle.x).toBeLessThanOrEqual(100);
      expect(pSilky.x).toBeGreaterThanOrEqual(prevSilkyX);
      expect(pSilky.x).toBeLessThanOrEqual(100);
      // Subtle (45ms) converges faster than Silky (110ms)
      expect(pSubtle.x).toBeGreaterThan(pSilky.x);

      prevSubtleX = pSubtle.x;
      prevSilkyX = pSilky.x;
    }

    expect(prevSubtleX).toBeGreaterThan(99);
    expect(prevSilkyX).toBeGreaterThan(95);
  });

  it('auto-initializes on first advance and guards against non-positive dt and NaN', () => {
    const filter = new SpringTrailFilter('silky');
    const first = filter.advance(50, 75, 1000);
    expect(first).toEqual({ x: 50, y: 75, timeMs: 1000 });

    // Non-positive dt returns current state without moving
    const sameTime = filter.advance(200, 200, 1000);
    expect(sameTime).toEqual({ x: 50, y: 75, timeMs: 1000 });

    // Non-finite target keeps current finite coordinate
    const nanTarget = filter.advance(Number.NaN, Number.POSITIVE_INFINITY, 1050);
    expect(nanTarget).toEqual({ x: 50, y: 75, timeMs: 1050 });
  });
});
