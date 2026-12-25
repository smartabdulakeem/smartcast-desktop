import type {
  AnnotationTool,
  BoundsF,
  RecognizedShape,
  StrokePoint,
} from './types';

/**
 * Pure-TypeScript geometric Smart Auto-Gesture recognizer and explicit tool shape builder.
 * 1:1 port of Android `SmartGestureClassifier.kt` — sub-millisecond with zero ML/DOM deps.
 */

const DEFAULT_SCREEN_WIDTH = 1080;
const DEFAULT_SCREEN_HEIGHT = 2400;
const TAP_MOVEMENT_DP = 18;
const DEFAULT_RADIUS_DP = 24;
const DEFAULT_STAMP_SIZE_DP = 28;
const SCREEN_PADDING_DP = 16;
const ARROW_BASE_LENGTH_DP = 72;
const ARROW_MAX_LENGTH_DP = 120;

interface DeviationResult {
  point: StrokePoint;
  distance: number;
}

interface Segment4 {
  sx: number;
  sy: number;
  ex: number;
  ey: number;
}

function clamp(value: number, minVal: number, maxVal: number): number {
  return Math.min(maxVal, Math.max(minVal, value));
}

function sanitizePositive(value: number, fallback: number): number {
  return Number.isFinite(value) && value > 0 ? value : fallback;
}

function sanitizePoints(
  points: readonly StrokePoint[],
  screenW: number,
  screenH: number,
): StrokePoint[] {
  const finite = points.filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y));
  if (finite.length === 0) {
    return [{ x: screenW / 2, y: screenH / 2, timeMs: 0 }];
  }
  return finite;
}

function computeBounds(points: readonly StrokePoint[]): BoundsF {
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const p of points) {
    if (p.x < minX) minX = p.x;
    if (p.y < minY) minY = p.y;
    if (p.x > maxX) maxX = p.x;
    if (p.y > maxY) maxY = p.y;
  }
  return { left: minX, top: minY, right: maxX, bottom: maxY };
}

function boundsWidth(b: BoundsF): number {
  return b.right - b.left;
}

function boundsHeight(b: BoundsF): number {
  return b.bottom - b.top;
}

function boundsCenterX(b: BoundsF): number {
  return (b.left + b.right) / 2;
}

function boundsCenterY(b: BoundsF): number {
  return (b.top + b.bottom) / 2;
}

function ensureMinBounds(bounds: BoundsF, minHalfExtent: number): BoundsF {
  const cx = boundsCenterX(bounds);
  const cy = boundsCenterY(bounds);
  const halfW = Math.max(boundsWidth(bounds) / 2, minHalfExtent);
  const halfH = Math.max(boundsHeight(bounds) / 2, minHalfExtent);
  return {
    left: cx - halfW,
    top: cy - halfH,
    right: cx + halfW,
    bottom: cy + halfH,
  };
}

function computePathLength(points: readonly StrokePoint[]): number {
  let total = 0;
  for (let i = 1; i < points.length; i++) {
    total += Math.hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y);
  }
  return total;
}

function perpendicularDistance(p: StrokePoint, a: StrokePoint, b: StrokePoint): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len = Math.hypot(dx, dy);
  if (len < 1e-4) {
    return Math.hypot(p.x - a.x, p.y - a.y);
  }
  return Math.abs(dx * (a.y - p.y) - (a.x - p.x) * dy) / len;
}

function maxPerpendicularDeviation(
  points: readonly StrokePoint[],
  start: StrokePoint,
  end: StrokePoint,
): DeviationResult {
  let bestPoint = points[Math.floor(points.length / 2)];
  let maxDist = 0;
  for (const p of points) {
    const d = perpendicularDistance(p, start, end);
    if (d > maxDist) {
      maxDist = d;
      bestPoint = p;
    }
  }
  return { point: bestPoint, distance: maxDist };
}

function douglasPeucker(points: readonly StrokePoint[], epsilon: number): StrokePoint[] {
  if (points.length <= 2) {
    return [...points];
  }
  const start = points[0];
  const end = points[points.length - 1];
  let maxDist = -1;
  let index = 0;
  for (let i = 1; i < points.length - 1; i++) {
    const d = perpendicularDistance(points[i], start, end);
    if (d > maxDist) {
      maxDist = d;
      index = i;
    }
  }
  if (maxDist > epsilon && index >= 1 && index < points.length - 1) {
    const left = douglasPeucker(points.slice(0, index + 1), epsilon);
    const right = douglasPeucker(points.slice(index), epsilon);
    return [...left.slice(0, -1), ...right];
  }
  return [start, end];
}

function countSharpCorners(polygon: readonly StrokePoint[]): number {
  const n = polygon.length;
  if (n < 3) return 0;
  let sharp = 0;
  let hasCollinearStart = false;
  for (let i = 0; i < n; i++) {
    const prev = polygon[(i - 1 + n) % n];
    const curr = polygon[i];
    const next = polygon[(i + 1) % n];
    const v1x = curr.x - prev.x;
    const v1y = curr.y - prev.y;
    const v2x = next.x - curr.x;
    const v2y = next.y - curr.y;
    const l1 = Math.hypot(v1x, v1y);
    const l2 = Math.hypot(v2x, v2y);
    if (l1 < 1e-3 || l2 < 1e-3) continue;
    const cosAngle = clamp((v1x * v2x + v1y * v2y) / (l1 * l2), -1, 1);
    const turnDeg = (Math.acos(cosAngle) * 180) / Math.PI;
    if (turnDeg >= 55) {
      sharp++;
    } else if (turnDeg < 25) {
      hasCollinearStart = true;
    }
  }
  const effectiveVertices = hasCollinearStart ? n - 1 : n;
  return effectiveVertices >= 4 && effectiveVertices <= 5 && sharp >= 4 && sharp <= 5
    ? sharp
    : -1;
}

function isFourCornerBox(
  points: readonly StrokePoint[],
  diag: number,
  dpr: number,
): boolean {
  const epsilon = Math.max(0.035 * diag, 1.5 * dpr);
  const simplified = douglasPeucker(points, epsilon);
  if (simplified.length >= 2) {
    const first = simplified[0];
    const last = simplified[simplified.length - 1];
    if (Math.hypot(last.x - first.x, last.y - first.y) <= epsilon * 1.5) {
      simplified.pop();
    }
  }
  if (simplified.length < 4) return false;

  const sharpCorners = countSharpCorners(simplified);
  return sharpCorners >= 4 && sharpCorners <= 5;
}

function buildCircleWithArrow(
  bounds: BoundsF,
  screenW: number,
  screenH: number,
  dpr: number,
): Extract<RecognizedShape, { kind: 'circle_with_arrow' }> {
  const cx = boundsCenterX(bounds);
  const cy = boundsCenterY(bounds);
  const rx = Math.max(boundsWidth(bounds) / 2, 1);
  const ry = Math.max(boundsHeight(bounds) / 2, 1);

  const leftMargin = Math.max(0, bounds.left);
  const rightMargin = Math.max(0, screenW - bounds.right);
  const topMargin = Math.max(0, bounds.top);
  const bottomMargin = Math.max(0, screenH - bounds.bottom);

  // Normalize margins by screen axis so tall/wide screens don't bias edge selection.
  const leftScore = leftMargin / screenW;
  const rightScore = rightMargin / screenW;
  const topScore = topMargin / screenH;
  const bottomScore = bottomMargin / screenH;

  let dirX = 0;
  let dirY = 0;
  const maxScore = Math.max(leftScore, rightScore, topScore, bottomScore);
  if (maxScore === leftScore) {
    dirX = -1;
  } else if (maxScore === rightScore) {
    dirX = 1;
  } else if (maxScore === topScore) {
    dirY = -1;
    if (Math.abs(leftScore - rightScore) > 0.35) {
      dirX = leftScore > rightScore ? -0.5 : 0.5;
    }
  } else {
    dirY = 1;
    if (Math.abs(leftScore - rightScore) > 0.35) {
      dirX = leftScore > rightScore ? -0.5 : 0.5;
    }
  }

  const norm = Math.max(1, Math.hypot(dirX, dirY));
  const ux = dirX / norm;
  const uy = dirY / norm;

  // Ray-ellipse intersection from center along (ux, uy)
  const tEdge = 1 / Math.hypot(ux / rx, uy / ry);
  const tipX = cx + ux * tEdge;
  const tipY = cy + uy * tEdge;

  const arrowLen = Math.max(
    ARROW_BASE_LENGTH_DP * dpr,
    Math.min(ARROW_MAX_LENGTH_DP * dpr, Math.max(rx, ry) * 1.1),
  );
  const padX = Math.min(SCREEN_PADDING_DP * dpr, screenW * 0.25);
  const padY = Math.min(SCREEN_PADDING_DP * dpr, screenH * 0.25);

  const startX = clamp(tipX + ux * arrowLen, padX, screenW - padX);
  const startY = clamp(tipY + uy * arrowLen, padY, screenH - padY);

  return {
    kind: 'circle_with_arrow',
    bounds,
    arrowStartX: startX,
    arrowStartY: startY,
    arrowTipX: tipX,
    arrowTipY: tipY,
  };
}

function ensureNonZeroSegment(
  start: StrokePoint,
  end: StrokePoint,
  fallbackLen: number,
): Segment4 {
  if (Math.hypot(end.x - start.x, end.y - start.y) >= 1) {
    return { sx: start.x, sy: start.y, ex: end.x, ey: end.y };
  }
  return { sx: start.x, sy: start.y, ex: start.x + fallbackLen, ey: start.y };
}

function computeMeanY(points: readonly StrokePoint[]): number {
  let sum = 0;
  for (const p of points) {
    sum += p.y;
  }
  return sum / points.length;
}

export function classifySmartGesture(
  points: StrokePoint[],
  screenW: number,
  screenH: number,
  dpr: number,
  autoAttachArrow = true,
): RecognizedShape {
  const safeW = sanitizePositive(screenW, DEFAULT_SCREEN_WIDTH);
  const safeH = sanitizePositive(screenH, DEFAULT_SCREEN_HEIGHT);
  const safeDpr = sanitizePositive(dpr, 1);
  const clean = sanitizePoints(points, safeW, safeH);

  if (clean.length < 2) {
    const p = clean[0];
    return {
      kind: 'pulse_ring',
      cx: p.x,
      cy: p.y,
      radius: DEFAULT_RADIUS_DP * safeDpr,
    };
  }

  const bounds = computeBounds(clean);
  const w = boundsWidth(bounds);
  const h = boundsHeight(bounds);
  const diag = Math.hypot(w, h);
  const pathLength = computePathLength(clean);
  const tapThresholdPx = TAP_MOVEMENT_DP * safeDpr;

  if (pathLength < tapThresholdPx || diag < 2) {
    return {
      kind: 'pulse_ring',
      cx: boundsCenterX(bounds),
      cy: boundsCenterY(bounds),
      radius: DEFAULT_RADIUS_DP * safeDpr,
    };
  }

  const start = clean[0];
  const end = clean[clean.length - 1];
  const closureDist = Math.hypot(end.x - start.x, end.y - start.y);
  const minDim = Math.min(w, h);
  const maxDim = Math.max(w, h);
  const aspectRatio = maxDim > 0 ? minDim / maxDim : 0;

  const isClosed =
    closureDist <= Math.max(0.46 * diag, 42 * safeDpr) &&
    aspectRatio >= 0.25 &&
    pathLength >= 1.75 * diag;

  if (isClosed) {
    if (isFourCornerBox(clean, diag, safeDpr)) {
      return { kind: 'highlight_box', bounds };
    }
    return autoAttachArrow
      ? buildCircleWithArrow(bounds, safeW, safeH, safeDpr)
      : { kind: 'circle_oval', bounds };
  }

  const chord = Math.hypot(end.x - start.x, end.y - start.y);
  if (chord < tapThresholdPx) {
    return {
      kind: 'pulse_ring',
      cx: boundsCenterX(bounds),
      cy: boundsCenterY(bounds),
      radius: DEFAULT_RADIUS_DP * safeDpr,
    };
  }

  if (pathLength > 2.6 * chord) {
    return { kind: 'freehand_stroke', points: clean };
  }

  const deviation = maxPerpendicularDeviation(clean, start, end);
  const curvatureRatio = deviation.distance / chord;

  const dx = Math.abs(end.x - start.x);
  const dy = Math.abs(end.y - start.y);
  const isHorizontal =
    dy <= 0.25 * dx &&
    h <= Math.max(20 * safeDpr, 0.22 * w) &&
    curvatureRatio < 0.16;

  if (isHorizontal) {
    return {
      kind: 'underline',
      startX: bounds.left,
      endX: bounds.right,
      y: computeMeanY(clean),
    };
  }

  if (curvatureRatio >= 0.16) {
    const controlX = 2 * deviation.point.x - 0.5 * (start.x + end.x);
    const controlY = 2 * deviation.point.y - 0.5 * (start.y + end.y);
    return {
      kind: 'curved_arrow',
      startX: start.x,
      startY: start.y,
      controlX,
      controlY,
      endX: end.x,
      endY: end.y,
    };
  }

  return {
    kind: 'straight_arrow',
    startX: start.x,
    startY: start.y,
    endX: end.x,
    endY: end.y,
  };
}

export function buildExplicitShape(
  tool: AnnotationTool,
  points: StrokePoint[],
  screenW: number,
  screenH: number,
  dpr: number,
  stepNumber = 1,
  autoAttachArrow = true,
): RecognizedShape {
  const safeW = sanitizePositive(screenW, DEFAULT_SCREEN_WIDTH);
  const safeH = sanitizePositive(screenH, DEFAULT_SCREEN_HEIGHT);
  const safeDpr = sanitizePositive(dpr, 1);
  const clean = sanitizePoints(points, safeW, safeH);
  const rawBounds = computeBounds(clean);
  const bounds = ensureMinBounds(rawBounds, DEFAULT_RADIUS_DP * safeDpr);
  const start = clean[0];
  const end = clean[clean.length - 1];

  switch (tool) {
    case 'smart_auto':
      return classifySmartGesture(clean, safeW, safeH, safeDpr, autoAttachArrow);
    case 'straight_arrow': {
      const seg = ensureNonZeroSegment(start, end, DEFAULT_RADIUS_DP * 2 * safeDpr);
      return {
        kind: 'straight_arrow',
        startX: seg.sx,
        startY: seg.sy,
        endX: seg.ex,
        endY: seg.ey,
      };
    }
    case 'double_arrow': {
      const seg = ensureNonZeroSegment(start, end, DEFAULT_RADIUS_DP * 2 * safeDpr);
      return {
        kind: 'double_arrow',
        startX: seg.sx,
        startY: seg.sy,
        endX: seg.ex,
        endY: seg.ey,
      };
    }
    case 'curved_arrow': {
      const seg = ensureNonZeroSegment(start, end, DEFAULT_RADIUS_DP * 2 * safeDpr);
      const segStart: StrokePoint = { x: seg.sx, y: seg.sy, timeMs: start.timeMs };
      const segEnd: StrokePoint = { x: seg.ex, y: seg.ey, timeMs: end.timeMs };
      const chord = Math.hypot(seg.ex - seg.sx, seg.ey - seg.sy);
      const deviation = maxPerpendicularDeviation(clean, segStart, segEnd);
      if (deviation.distance >= 4 * safeDpr) {
        return {
          kind: 'curved_arrow',
          startX: seg.sx,
          startY: seg.sy,
          controlX: 2 * deviation.point.x - 0.5 * (seg.sx + seg.ex),
          controlY: 2 * deviation.point.y - 0.5 * (seg.sy + seg.ey),
          endX: seg.ex,
          endY: seg.ey,
        };
      }
      const nx = -(seg.ey - seg.sy) / chord;
      const ny = (seg.ex - seg.sx) / chord;
      const bow = 0.25 * chord;
      return {
        kind: 'curved_arrow',
        startX: seg.sx,
        startY: seg.sy,
        controlX: (seg.sx + seg.ex) / 2 + nx * bow,
        controlY: (seg.sy + seg.ey) / 2 + ny * bow,
        endX: seg.ex,
        endY: seg.ey,
      };
    }
    case 'circle_arrow':
      return buildCircleWithArrow(bounds, safeW, safeH, safeDpr);
    case 'circle_oval':
      return { kind: 'circle_oval', bounds };
    case 'underline': {
      const halfMin = DEFAULT_RADIUS_DP * safeDpr;
      const rawW = boundsWidth(rawBounds);
      const cx = boundsCenterX(rawBounds);
      const sx = rawW >= 4 ? rawBounds.left : cx - halfMin;
      const ex = rawW >= 4 ? rawBounds.right : cx + halfMin;
      return {
        kind: 'underline',
        startX: sx,
        endX: ex,
        y: computeMeanY(clean),
      };
    }
    case 'highlighter':
      return { kind: 'highlighter_stroke', points: clean };
    case 'box':
      return { kind: 'highlight_box', bounds };
    case 'spotlight':
      return {
        kind: 'spotlight',
        cx: boundsCenterX(bounds),
        cy: boundsCenterY(bounds),
        radius: Math.max(
          DEFAULT_RADIUS_DP * safeDpr,
          Math.max(boundsWidth(bounds), boundsHeight(bounds)) / 2,
        ),
      };
    case 'step_badge': {
      const safeStep = Number.isFinite(stepNumber)
        ? Math.max(1, Math.trunc(stepNumber))
        : 1;
      return {
        kind: 'step_badge',
        x: end.x,
        y: end.y,
        stepNumber: safeStep,
      };
    }
    case 'check_stamp':
      return {
        kind: 'check_stamp',
        x: boundsCenterX(bounds),
        y: boundsCenterY(bounds),
        size: Math.max(
          DEFAULT_STAMP_SIZE_DP * safeDpr,
          Math.max(boundsWidth(bounds), boundsHeight(bounds)),
        ),
      };
    case 'cross_stamp':
      return {
        kind: 'cross_stamp',
        x: boundsCenterX(bounds),
        y: boundsCenterY(bounds),
        size: Math.max(
          DEFAULT_STAMP_SIZE_DP * safeDpr,
          Math.max(boundsWidth(bounds), boundsHeight(bounds)),
        ),
      };
  }
}
