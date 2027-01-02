import type {
  AnnotationTool,
  AppSettings,
  BackgroundMode,
  CalloutCard,
  CalloutDeck,
  CameraLayoutMode,
  CameraRingStyle,
  CameraShape,
  CaptureTargetMode,
  DrawTriggerMode,
  EdgeSide,
  HoldToDrawKey,
  ProEntitlements,
} from '../../core/types';
import {
  ANNOTATION_TOOLS,
  escapeHtml,
  STROKE_COLOR_PRESETS,
  type MonitorInfo,
  type ScreenRect,
  type WindowTargetInfo,
} from '../../shared/ipc';
import { stripFocusMarkersForPreview } from './synced-controls';

export interface QuickPanelCallbacks {
  onSelectTool: (tool: AnnotationTool) => void;
  onSelectColor: (argb: number) => void;
  onSelectStrokeWidth: (dp: number) => void;
  onTogglePin: () => void;
  onUndo: () => void;
  onClearAnnotations: () => void;
  onSelectCaptureMode: (mode: CaptureTargetMode) => void;
  onSelectMonitor: (monitorId: string) => void;
  onSelectWindow: (hwnd: number | null) => void;
  onOpenRegionPicker: () => void;
  onRefreshTargets: () => void;
  onPopDeckCard: (deckId: string, cardIndex: number, card: CalloutCard) => void;
  onStepDeckCard: (delta: 1 | -1) => void;
  onUpdateSettingsPatch: (patch: Partial<AppSettings>) => void;
  onOpenDashboard: () => void;
  onDisarmOverlay: () => void;
  onVisibilityChanged: () => void;
}

export class QuickPanelController {
  readonly el: HTMLDivElement;
  private open = false;
  private activeTool: AnnotationTool = 'smart_auto';
  private activeColorArgb = 0xffff3b30;
  private strokeWidthDp = 5;
  private pinMode = false;
  private selectedDeckId = '';
  private decks: CalloutDeck[] = [];
  private monitors: MonitorInfo[] = [];
  private windows: WindowTargetInfo[] = [];
  private selectedMonitorId: string | null = null;
  private selectedWindowHwnd: number | null = null;

  constructor(
    container: HTMLElement,
    private settings: AppSettings,
    private entitlements: ProEntitlements,
    private readonly callbacks: QuickPanelCallbacks,
  ) {
    this.activeColorArgb = settings.defaultStrokeColorArgb;
    this.strokeWidthDp = settings.defaultStrokeWidthDp;
    this.pinMode = settings.pinModeEnabled;

    this.el = document.createElement('div');
    this.el.className = 'hud-quick-panel';
    this.el.style.display = 'none';
    container.appendChild(this.el);
  }

  isOpen(): boolean {
    return this.open;
  }

  setOpen(next: boolean, anchor?: { side: EdgeSide; rect: ScreenRect }): void {
    this.open = next;
    this.el.style.display = next ? 'flex' : 'none';
    if (next) {
      this.render();
      if (anchor) this.positionNear(anchor.side, anchor.rect);
    }
    this.callbacks.onVisibilityChanged();
  }

  positionNear(side: EdgeSide, pillRect: ScreenRect): void {
    if (!this.open) return;
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;
    const panelW = 318;
    const panelH = Math.min(sh - 32, this.el.offsetHeight || 560);
    const top = Math.max(14, Math.min(sh - panelH - 14, Math.round(pillRect.y - 40)));
    this.el.style.top = `${top}px`;
    if (side === 'left') {
      const left = Math.min(sw - panelW - 12, Math.round(pillRect.x + pillRect.width + 10));
      this.el.style.left = `${left}px`;
      this.el.style.right = 'auto';
    } else {
      const left = Math.max(12, Math.round(pillRect.x - panelW - 10));
      this.el.style.left = `${left}px`;
      this.el.style.right = 'auto';
    }
  }

  updateData(data: {
    settings?: AppSettings;
    entitlements?: ProEntitlements;
    decks?: CalloutDeck[];
    monitors?: MonitorInfo[];
    windows?: WindowTargetInfo[];
    selectedMonitorId?: string | null;
    selectedWindowHwnd?: number | null;
    activeTool?: AnnotationTool;
    activeColorArgb?: number;
    strokeWidthDp?: number;
    pinMode?: boolean;
  }): void {
    if (data.settings) this.settings = data.settings;
    if (data.entitlements) this.entitlements = data.entitlements;
    if (data.decks) {
      this.decks = data.decks;
      if (!this.decks.some((d) => d.deckId === this.selectedDeckId)) {
        this.selectedDeckId = this.decks[0]?.deckId ?? '';
      }
    }
    if (data.monitors) this.monitors = data.monitors;
    if (data.windows) this.windows = data.windows;
    if (data.selectedMonitorId !== undefined) this.selectedMonitorId = data.selectedMonitorId;
    if (data.selectedWindowHwnd !== undefined) this.selectedWindowHwnd = data.selectedWindowHwnd;
    if (data.activeTool) this.activeTool = data.activeTool;
    if (data.activeColorArgb !== undefined) this.activeColorArgb = data.activeColorArgb;
    if (data.strokeWidthDp !== undefined) this.strokeWidthDp = data.strokeWidthDp;
    if (data.pinMode !== undefined) this.pinMode = data.pinMode;

    if (this.open) {
      this.render();
      this.callbacks.onVisibilityChanged();
    }
  }

  getHitRect(): ScreenRect | null {
    if (!this.open || this.el.style.display === 'none') return null;
    const r = this.el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  private render(): void {
    const activeDeck = this.decks.find((d) => d.deckId === this.selectedDeckId) ?? this.decks[0];

    this.el.innerHTML = `
      <div class="hud-panel-section">
        <div class="hud-section-head">
          <span>Annotation Tools (13)</span>
          <div style="display:flex;gap:4px;">
            <button type="button" class="hud-chip ${this.pinMode ? 'active' : ''}" data-act="pin" title="Pin strokes" aria-label="Pin strokes">📌</button>
            <button type="button" class="hud-chip" data-act="undo" title="Undo stroke" aria-label="Undo stroke">↶</button>
            <button type="button" class="hud-chip" data-act="clear" title="Clear all" aria-label="Clear all drawings">🗑</button>
          </div>
        </div>
        <div class="hud-tools-grid">
          ${ANNOTATION_TOOLS.map(
            (t) => `
            <button type="button" class="hud-tool-btn ${this.activeTool === t.id ? 'active' : ''}" data-tool="${t.id}" title="${escapeHtml(t.name)} — ${escapeHtml(t.hint)}">
              ${t.svg}
              <span>${escapeHtml(t.shortLabel)}</span>
            </button>`,
          ).join('')}
        </div>
        <div class="hud-swatches">
          ${STROKE_COLOR_PRESETS.map(
            (c) => `
            <button type="button" class="hud-swatch ${this.activeColorArgb === c.argb ? 'active' : ''}" data-color="${c.argb}" style="background:${c.hex}" title="${c.label}" aria-label="${c.label} stroke color"></button>`,
          ).join('')}
          <input type="range" min="2" max="14" step="1" value="${Math.round(this.strokeWidthDp)}" data-act="width" style="flex:1;margin-left:4px;" title="Stroke width" aria-label="Stroke width" />
          <span data-width-val style="font-size:10px;color:#cbd5e1;min-width:26px;text-align:right;font-variant-numeric:tabular-nums;">${Math.round(this.strokeWidthDp)}px</span>
        </div>
        <div style="display:flex;align-items:center;gap:6px;margin-top:8px;padding-top:7px;border-top:1px solid rgba(148,163,184,0.12);">
          <select class="sc-select" data-act="draw-trigger-sel" style="padding:3px 6px;font-size:11px;flex:1;" title="Drawing Mouse Behavior">
            <option value="hold_key_while_draw_on" ${this.settings.drawTriggerMode === 'hold_key_while_draw_on' ? 'selected' : ''}>Mode: Hold Key</option>
            <option value="toggle_lock_or_hold_key" ${this.settings.drawTriggerMode === 'toggle_lock_or_hold_key' ? 'selected' : ''}>Mode: Lock Screen</option>
          </select>
          <select class="sc-select" data-act="hold-key-sel" style="padding:3px 6px;font-size:11px;width:96px;" title="Hold-to-Draw Key">
            <option value="shift" ${this.settings.holdToDrawKey === 'shift' ? 'selected' : ''}>Key: Shift</option>
            <option value="alt" ${this.settings.holdToDrawKey === 'alt' ? 'selected' : ''}>Key: Alt</option>
            <option value="alt_shift" ${this.settings.holdToDrawKey === 'alt_shift' ? 'selected' : ''}>Alt+Shift</option>
            <option value="off" ${this.settings.holdToDrawKey === 'off' ? 'selected' : ''}>Key: Off</option>
          </select>
        </div>
      </div>

      <div class="hud-panel-section">
        <div class="hud-section-head">
          <span>Capture Target</span>
          <button type="button" class="hud-chip" data-act="refresh-targets">↻</button>
        </div>
        <div class="hud-chip-row" style="margin-bottom:6px;">
          ${(['monitor', 'window', 'region'] as CaptureTargetMode[])
            .map(
              (m) => `
            <button type="button" class="hud-chip ${this.settings.captureTargetMode === m ? 'active' : ''}" data-cap-mode="${m}">
              ${m === 'monitor' ? '🖥 Desktop' : m === 'window' ? '🔒 App-Locked' : '✂ Region'}
            </button>`,
            )
            .join('')}
        </div>
        ${
          this.settings.captureTargetMode === 'monitor'
            ? `<select class="sc-select" data-act="monitor-sel" style="padding:5px 8px;font-size:12px;">
                ${this.monitors
                  .map(
                    (m) =>
                      `<option value="${escapeHtml(m.id)}" ${
                        (this.selectedMonitorId ?? '') === m.id ? 'selected' : ''
                      }>${escapeHtml(m.name)} (${m.width}×${m.height})</option>`,
                  )
                  .join('')}
              </select>`
            : this.settings.captureTargetMode === 'window'
              ? `<select class="sc-select" data-act="window-sel" style="padding:5px 8px;font-size:12px;">
                  <option value="">Choose app window…</option>
                  ${this.windows
                    .map(
                      (w) =>
                        `<option value="${w.hwnd}" ${
                          this.selectedWindowHwnd === w.hwnd ? 'selected' : ''
                        }>${escapeHtml(w.title.slice(0, 42))}</option>`,
                    )
                    .join('')}
                </select>`
              : `<button type="button" class="sc-btn sc-btn-sm sc-btn-primary" data-act="pick-region" style="width:100%;">✂ Select Custom Crop Region</button>`
        }
      </div>

      <div class="hud-panel-section">
        <div class="hud-section-head">
          <span>Saved Callout Decks</span>
          <div style="display:flex;gap:4px;">
            <button type="button" class="hud-chip" data-act="deck-prev" title="Previous Card">◀</button>
            <button type="button" class="hud-chip" data-act="deck-next" title="Next Card">▶</button>
          </div>
        </div>
        ${
          this.decks.length === 0
            ? `<div class="sc-muted">No decks yet. Create decks in Dashboard → Decks.</div>`
            : `
              <select class="sc-select" data-act="deck-sel" style="padding:5px 8px;font-size:12px;">
                ${this.decks
                  .map(
                    (d) =>
                      `<option value="${escapeHtml(d.deckId)}" ${
                        d.deckId === activeDeck?.deckId ? 'selected' : ''
                      }>${escapeHtml(d.title)} (${d.cards.length})</option>`,
                  )
                  .join('')}
              </select>
              <div class="hud-deck-cards">
                ${(activeDeck?.cards ?? [])
                  .map(
                    (c, idx) =>
                      `<button type="button" class="hud-deck-card-btn" dir="auto" data-card-idx="${idx}">${idx + 1}. ${escapeHtml(stripFocusMarkersForPreview(c.text))}</button>`,
                  )
                  .join('')}
              </div>
            `
        }
      </div>

      <div class="hud-panel-section">
        <div class="hud-section-head"><span>Camera Quick Toggles</span></div>
        <div style="font-size:10px;color:#94a3b8;margin-bottom:4px;">Shape</div>
        <div class="hud-chip-row" style="margin-bottom:6px;">
          ${(
            [
              ['circle', 'Circle'],
              ['box', 'Box'],
              ['portrait_capsule', 'Capsule'],
              ['borderless_cutout', 'Cutout'],
            ] as [CameraShape, string][]
          )
            .map(
              ([id, label]) =>
                `<button type="button" class="hud-chip ${this.settings.cameraShape === id ? 'active' : ''}" data-cam-shape="${id}">${label}</button>`,
            )
            .join('')}
        </div>
        <div style="font-size:10px;color:#94a3b8;margin-bottom:4px;">Layout</div>
        <div class="hud-chip-row" style="margin-bottom:6px;">
          ${(
            [
              ['bubble', 'Bubble', false],
              ['half_top', 'Half Top', true],
              ['half_bottom', 'Half Bot', true],
              ['corner_large', 'Corner', true],
            ] as [CameraLayoutMode, string, boolean][]
          )
            .map(([id, label, pro]) => {
              const locked = pro && !this.entitlements.canUseReactionCamera;
              return `<button type="button" class="hud-chip ${this.settings.cameraLayoutMode === id ? 'active' : ''} ${locked ? 'pro-locked' : ''}" data-cam-layout="${id}">${label}${locked ? ' ★' : ''}</button>`;
            })
            .join('')}
        </div>
        <div style="font-size:10px;color:#94a3b8;margin-bottom:4px;">Ring & AI Background</div>
        <div class="hud-chip-row" style="margin-bottom:6px;">
          ${(
            [
              ['none', 'No Ring'],
              ['solid', 'Solid'],
              ['gradient_glow', 'Glow'],
              ['voice_reactive', 'Voice'],
            ] as [CameraRingStyle, string][]
          )
            .map(
              ([id, label]) =>
                `<button type="button" class="hud-chip ${this.settings.cameraRingStyle === id ? 'active' : ''}" data-cam-ring="${id}">${label}</button>`,
            )
            .join('')}
        </div>
        <div class="hud-chip-row">
          ${(
            [
              ['original', 'Original', false],
              ['cutout', 'Cutout', true],
              ['solid_color', 'Solid BG', true],
              ['blur', 'Blur', true],
            ] as [BackgroundMode, string, boolean][]
          )
            .map(([id, label, pro]) => {
              const locked = pro && !this.entitlements.canUseAiBackgroundRemoval;
              return `<button type="button" class="hud-chip ${this.settings.cameraBackgroundMode === id ? 'active' : ''} ${locked ? 'pro-locked' : ''}" data-cam-bg="${id}">${label}${locked ? ' ★' : ''}</button>`;
            })
            .join('')}
        </div>
      </div>

      <div style="display:flex;gap:6px;">
        <button type="button" class="sc-btn sc-btn-sm" data-act="dashboard" style="flex:1;">Dashboard</button>
        <button type="button" class="sc-btn sc-btn-sm sc-btn-danger" data-act="disarm" style="flex:1;">Disarm HUD</button>
      </div>
    `;

    this.bindEvents(activeDeck);
  }

  private bindEvents(activeDeck: CalloutDeck | undefined): void {
    this.el.querySelectorAll<HTMLButtonElement>('[data-tool]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const tool = btn.dataset.tool as AnnotationTool;
        this.activeTool = tool;
        this.callbacks.onSelectTool(tool);
        this.render();
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-color]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const argb = Number(btn.dataset.color) >>> 0;
        this.activeColorArgb = argb;
        this.callbacks.onSelectColor(argb);
        this.render();
      });
    });

    this.el
      .querySelector<HTMLInputElement>('[data-act="width"]')
      ?.addEventListener('input', (e) => {
        const v = Number((e.target as HTMLInputElement).value);
        this.strokeWidthDp = v;
        const valEl = this.el.querySelector<HTMLSpanElement>('[data-width-val]');
        if (valEl) valEl.textContent = `${Math.round(v)}px`;
        this.callbacks.onSelectStrokeWidth(v);
      });

    this.el
      .querySelector<HTMLSelectElement>('[data-act="draw-trigger-sel"]')
      ?.addEventListener('change', (e) => {
        this.callbacks.onUpdateSettingsPatch({
          drawTriggerMode: (e.target as HTMLSelectElement).value as DrawTriggerMode,
        });
      });

    this.el
      .querySelector<HTMLSelectElement>('[data-act="hold-key-sel"]')
      ?.addEventListener('change', (e) => {
        this.callbacks.onUpdateSettingsPatch({
          holdToDrawKey: (e.target as HTMLSelectElement).value as HoldToDrawKey,
        });
      });

    this.el.querySelector('[data-act="pin"]')?.addEventListener('click', () => {
      this.callbacks.onTogglePin();
    });
    this.el.querySelector('[data-act="undo"]')?.addEventListener('click', () => {
      this.callbacks.onUndo();
    });
    this.el.querySelector('[data-act="clear"]')?.addEventListener('click', () => {
      this.callbacks.onClearAnnotations();
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-cap-mode]').forEach((btn) => {
      btn.addEventListener('click', () => {
        this.callbacks.onSelectCaptureMode(btn.dataset.capMode as CaptureTargetMode);
      });
    });

    this.el
      .querySelector<HTMLSelectElement>('[data-act="monitor-sel"]')
      ?.addEventListener('change', (e) => {
        this.callbacks.onSelectMonitor((e.target as HTMLSelectElement).value);
      });

    this.el
      .querySelector<HTMLSelectElement>('[data-act="window-sel"]')
      ?.addEventListener('change', (e) => {
        const val = (e.target as HTMLSelectElement).value;
        this.callbacks.onSelectWindow(val ? Number(val) : null);
      });

    this.el.querySelector('[data-act="pick-region"]')?.addEventListener('click', () => {
      this.callbacks.onOpenRegionPicker();
    });
    this.el.querySelector('[data-act="refresh-targets"]')?.addEventListener('click', () => {
      this.callbacks.onRefreshTargets();
    });

    this.el
      .querySelector<HTMLSelectElement>('[data-act="deck-sel"]')
      ?.addEventListener('change', (e) => {
        this.selectedDeckId = (e.target as HTMLSelectElement).value;
        this.render();
      });

    this.el.querySelectorAll<HTMLButtonElement>('[data-card-idx]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const idx = Number(btn.dataset.cardIdx);
        const card = activeDeck?.cards[idx];
        if (activeDeck && card) {
          this.callbacks.onPopDeckCard(activeDeck.deckId, idx, card);
        }
      });
    });

    this.el.querySelector('[data-act="deck-prev"]')?.addEventListener('click', () => {
      this.callbacks.onStepDeckCard(-1);
    });
    this.el.querySelector('[data-act="deck-next"]')?.addEventListener('click', () => {
      this.callbacks.onStepDeckCard(1);
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-cam-shape]').forEach((btn) => {
      btn.addEventListener('click', () => {
        this.callbacks.onUpdateSettingsPatch({
          cameraShape: btn.dataset.camShape as CameraShape,
        });
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-cam-layout]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.camLayout as CameraLayoutMode;
        if (mode !== 'bubble' && !this.entitlements.canUseReactionCamera) return;
        this.callbacks.onUpdateSettingsPatch({ cameraLayoutMode: mode });
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-cam-ring]').forEach((btn) => {
      btn.addEventListener('click', () => {
        this.callbacks.onUpdateSettingsPatch({
          cameraRingStyle: btn.dataset.camRing as CameraRingStyle,
        });
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-cam-bg]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.camBg as BackgroundMode;
        if (mode !== 'original' && !this.entitlements.canUseAiBackgroundRemoval) return;
        this.callbacks.onUpdateSettingsPatch({ cameraBackgroundMode: mode });
      });
    });

    this.el.querySelector('[data-act="dashboard"]')?.addEventListener('click', () => {
      this.callbacks.onOpenDashboard();
    });
    this.el.querySelector('[data-act="disarm"]')?.addEventListener('click', () => {
      this.callbacks.onDisarmOverlay();
    });
  }
}
