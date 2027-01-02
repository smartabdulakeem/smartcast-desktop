import '../../shared/styles.css';
import './hud.css';
import type {
  AnnotationTool,
  AppSettings,
  CalloutCard,
  CalloutDeck,
  CaptureTargetMode,
  ProEntitlements,
} from '../../core/types';
import {
  api,
  emitSync,
  formatDurationMs,
  listenEvent,
  RUST_EVENTS,
  SYNC_EVENTS,
  type AffinityStatus,
  type CalloutRectSync,
  type CameraRectSync,
  type CaptureConfigSync,
  type CropRect,
  type HoldDrawStatePayload,
  type HotkeyEventPayload,
  type MonitorInfo,
  type RecordingStatusPayload,
  type ScreenRect,
  type SplitCamFeedInfo,
  type TrayActionPayload,
  type WindowTargetInfo,
} from '../../shared/ipc';
import { EdgePillController } from './edge-pill';
import { LiveWriterController } from './live-writer';
import { QuickPanelController } from './quick-panel';
import { ReactPreviewController } from './react-preview';
import { RegionSelectorController } from './region-selector';
import { SyncedControlsController } from './synced-controls';

function rectsEqual(a: ScreenRect[], b: ScreenRect[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (
      Math.abs(a[i].x - b[i].x) > 1 ||
      Math.abs(a[i].y - b[i].y) > 1 ||
      Math.abs(a[i].width - b[i].width) > 1 ||
      Math.abs(a[i].height - b[i].height) > 1
    ) {
      return false;
    }
  }
  return true;
}

async function bootstrapPresenterHud(): Promise<void> {
  const root = document.getElementById('hud-root');
  if (!root) return;

  const [settings, entitlements, decks, monitors, windows, recStatus, affinity] =
    await Promise.all([
      api.getSettings(),
      api.getEntitlements(),
      api.listDecks(),
      api.listMonitors(),
      api.listWindows(),
      api.getRecordingStatus(),
      api.getAffinityStatus(),
    ]);

  let currentSettings: AppSettings = settings;
  let currentEntitlements: ProEntitlements = entitlements;
  let currentDecks: CalloutDeck[] = decks;
  let currentMonitors: MonitorInfo[] = monitors;
  let currentWindows: WindowTargetInfo[] = windows;
  let currentRec: RecordingStatusPayload = recStatus;
  let affinityStatus: AffinityStatus = affinity;

  let drawMode = false;
  let activeTool: AnnotationTool = settings.smartAutoGestureEnabled
    ? 'smart_auto'
    : 'straight_arrow';
  let activeColorArgb = settings.defaultStrokeColorArgb;
  let strokeWidthDp = settings.defaultStrokeWidthDp;
  let pinMode = settings.pinModeEnabled;
  let cameraVisible = false;
  let countdownActive = false;

  let activeDeckId = decks[0]?.deckId ?? '';
  let activeCardIndex = -1;

  let captureConfig: CaptureConfigSync = {
    monitorId: monitors.find((m) => m.isPrimary)?.id ?? monitors[0]?.id ?? null,
    targetMode: settings.captureTargetMode,
    windowHwnd: null,
    customRegion: null,
  };

  let pausedByWriter = false;
  let pausedByMenu = false;
  let lastPublishedHitRects: ScreenRect[] = [];

  // Timer Badge & Countdown & Fallback Notice DOM
  const timerBadge = document.createElement('div');
  timerBadge.className = 'hud-timer-badge';
  timerBadge.style.display = 'none';
  root.appendChild(timerBadge);

  const countdownOverlay = document.createElement('div');
  countdownOverlay.className = 'hud-countdown-overlay';
  countdownOverlay.style.display = 'none';
  const countdownNum = document.createElement('div');
  countdownNum.className = 'hud-countdown-num';
  countdownOverlay.appendChild(countdownNum);
  root.appendChild(countdownOverlay);

  const fallbackToast = document.createElement('div');
  fallbackToast.className = 'hud-fallback-toast';
  fallbackToast.style.display = 'none';
  root.appendChild(fallbackToast);

  const drawActiveBadge = document.createElement('div');
  drawActiveBadge.className = 'hud-draw-active-badge';
  drawActiveBadge.style.display = 'none';
  drawActiveBadge.textContent = '✎ Drawing Locked (0% Text Selection)';
  root.appendChild(drawActiveBadge);

  let hudToastTimer: number | null = null;
  const showHudNotice = (msg: string) => {
    fallbackToast.textContent = msg;
    fallbackToast.style.display = 'block';
    if (hudToastTimer !== null) window.clearTimeout(hudToastTimer);
    hudToastTimer = window.setTimeout(() => {
      applyFallbackAffinityVisibility();
    }, 3600);
  };

  let edgePill!: EdgePillController;
  let quickPanel!: QuickPanelController;
  let liveWriter!: LiveWriterController;
  let syncedControls!: SyncedControlsController;
  let regionSelector!: RegionSelectorController;
  let reactPreview!: ReactPreviewController;

  const publishHitRects = () => {
    const rects: ScreenRect[] = [];
    const regionRect = regionSelector?.getHitRect();
    if (regionRect) {
      rects.push(regionRect);
    } else {
      if (edgePill) rects.push(edgePill.getHitRect());
      const qpRect = quickPanel?.getHitRect();
      if (qpRect) rects.push(qpRect);
      const lwRect = liveWriter?.getHitRect();
      if (lwRect) rects.push(lwRect);
      const rpRect = reactPreview?.getHitRect();
      if (rpRect) rects.push(rpRect);
      if (syncedControls) {
        rects.push(...syncedControls.getHitRects());
      }
      if (timerBadge.style.display !== 'none') {
        const r = timerBadge.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          rects.push({ x: r.left, y: r.top, width: r.width, height: r.height });
        }
      }
    }

    if (!rectsEqual(rects, lastPublishedHitRects)) {
      lastPublishedHitRects = rects;
      void api.updateHudHitRects(rects);
    }
  };

  const syncDrawToStage = async () => {
    await api.setDrawMode(drawMode);
    await emitSync(SYNC_EVENTS.DRAW_STATE, {
      enabled: drawMode,
      tool: activeTool,
      colorArgb: activeColorArgb,
      strokeWidthDp,
      pinned: pinMode,
    });
    updatePillUi();
  };

  const applyFallbackAffinityVisibility = () => {
    const isFallback = affinityStatus.status === 'fallback_auto_hide';
    const shouldHide =
      isFallback &&
      currentRec.state === 'recording' &&
      !liveWriter?.isOpen() &&
      !quickPanel?.isOpen();
    root.classList.toggle('fallback-hidden', shouldHide);
    if (isFallback && currentRec.state === 'recording') {
      fallbackToast.textContent =
        'Auto-hide mode active (Windows < 2004) · Press Ctrl+Shift+P to pause & reveal HUD';
      fallbackToast.style.display = 'block';
    } else if (currentRec.targetNotice) {
      fallbackToast.textContent = `🔒 ${currentRec.targetNotice}`;
      fallbackToast.style.display = 'block';
    } else {
      fallbackToast.style.display = 'none';
    }
  };

  const updateTimerUi = () => {
    if (currentRec.state === 'idle') {
      timerBadge.style.display = 'none';
    } else {
      timerBadge.style.display = 'inline-flex';
      timerBadge.classList.toggle('is-paused', currentRec.state === 'paused');
      const modeTag = currentRec.hardwareEncoder ? 'HW' : 'SW';
      const label = currentRec.state === 'paused' ? 'PAUSED' : 'REC';
      timerBadge.innerHTML = `
        <span class="hud-rec-dot"></span>
        <span>${label} ${formatDurationMs(currentRec.elapsedMs)}</span>
        <span class="sc-badge" style="font-size:10px;padding:1px 6px;">${modeTag}</span>
      `;
    }
    applyFallbackAffinityVisibility();
    publishHitRects();
  };

  const updatePillUi = () => {
    edgePill?.updateStates({
      drawMode,
      writerOpen: liveWriter?.isOpen() ?? false,
      cameraVisible,
      recordingState: currentRec.state,
      quickPanelOpen: quickPanel?.isOpen() ?? false,
    });
  };

  const persistSettingsPatch = async (patch: Partial<AppSettings>) => {
    const merged: AppSettings = { ...currentSettings, ...patch };
    try {
      const saved = await api.saveSettings(merged);
      currentSettings = saved;
      await emitSync(SYNC_EVENTS.SETTINGS_UPDATED, saved);
      edgePill.applyAppearance(saved.edgePillSide, saved.edgePillOpacity);
      quickPanel.updateData({ settings: saved });
      liveWriter.updateContext(saved, currentEntitlements);
      reactPreview?.updateContext(saved, currentEntitlements);
      if (patch.cameraLayoutMode) {
        await emitSync(SYNC_EVENTS.CAMERA_CMD, {
          type: 'set_layout',
          layoutMode: patch.cameraLayoutMode,
        });
      }
      if (patch.cameraSplitFraction !== undefined) {
        await emitSync(SYNC_EVENTS.CAMERA_CMD, {
          type: 'set_split_fraction',
          splitFraction: patch.cameraSplitFraction,
        });
      }
      publishHitRects();
    } catch {
      // Ignore transient save errors
    }
  };

  const runCountdownThenRecord = async () => {
    if (countdownActive || currentRec.state !== 'idle') return;
    const secs = Math.max(0, Math.min(10, currentSettings.countdownSeconds || 0));
    if (secs > 0) {
      countdownActive = true;
      countdownOverlay.style.display = 'flex';
      for (let n = secs; n >= 1; n--) {
        countdownNum.textContent = String(n);
        if (currentSettings.popSfxStyle !== 'off') {
          void api.playSfx('soft_pop');
        }
        await new Promise((r) => setTimeout(r, 950));
      }
      countdownOverlay.style.display = 'none';
      countdownActive = false;
    }

    try {
      const isSplitReact =
        currentSettings.studioMode === 'react_podcast' &&
        currentSettings.reactLayout !== 'overlay_pip' &&
        currentEntitlements.canUseReactionCamera;
      if (isSplitReact) {
        await api.startSplitCamFeed();
        if (!cameraVisible) {
          cameraVisible = true;
          await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'set_visible', visible: true });
        }
      }

      const status = await api.startRecording({
        monitorId: captureConfig.monitorId,
        targetMode: captureConfig.targetMode,
        windowHwnd: captureConfig.windowHwnd,
        customRegion: captureConfig.customRegion,
        studioMode: currentSettings.studioMode,
        reactLayout: currentSettings.reactLayout,
        reactSplitFraction: currentSettings.reactSplitFraction,
        reactSwapPanes: currentSettings.reactSwapPanes,
        reactContentFit: currentSettings.reactContentFit,
      });
      currentRec = status;
      updateTimerUi();
      updatePillUi();
    } catch (err) {
      showHudNotice(`⚠ ${String(err)}`);
    }
  };

  const toggleRecording = async () => {
    if (currentRec.state === 'idle') {
      await runCountdownThenRecord();
    } else {
      try {
        await api.stopRecording();
        currentRec = { state: 'idle', elapsedMs: 0, outputPath: null, hardwareEncoder: false };
        updateTimerUi();
        updatePillUi();
      } catch {
        // Ignore stop race
      }
    }
  };

  const togglePause = async () => {
    if (currentRec.state === 'recording') {
      currentRec = await api.pauseRecording();
    } else if (currentRec.state === 'paused') {
      currentRec = await api.resumeRecording();
    }
    updateTimerUi();
    updatePillUi();
  };

  const stepDeckCard = (delta: 1 | -1) => {
    const deck = currentDecks.find((d) => d.deckId === activeDeckId) ?? currentDecks[0];
    if (!deck || deck.cards.length === 0) return;
    activeDeckId = deck.deckId;
    if (activeCardIndex < 0) {
      activeCardIndex = delta > 0 ? 0 : deck.cards.length - 1;
    } else {
      activeCardIndex = (activeCardIndex + delta + deck.cards.length) % deck.cards.length;
    }
    const card = deck.cards[activeCardIndex];
    if (card) {
      void emitSync(SYNC_EVENTS.CALLOUT_SHOW, card);
    }
  };

  // Instantiate HUD widgets
  edgePill = new EdgePillController(
    root,
    currentSettings.edgePillSide,
    currentSettings.edgePillOpacity,
    {
      onToggleDraw: () => {
        drawMode = !drawMode;
        void syncDrawToStage();
      },
      onToggleWriter: () => {
        void liveWriter.setOpen(!liveWriter.isOpen());
      },
      onToggleCamera: () => {
        cameraVisible = !cameraVisible;
        void emitSync(SYNC_EVENTS.CAMERA_CMD, {
          type: 'set_visible',
          visible: cameraVisible,
        });
        updatePillUi();
      },
      onToggleRecord: () => {
        void toggleRecording();
      },
      onTogglePause: () => {
        void togglePause();
      },
      onToggleQuickPanel: () => {
        const nextOpen = !quickPanel.isOpen();
        if (nextOpen && currentSettings.autoPauseOnMenu && currentRec.state === 'recording') {
          pausedByMenu = true;
          void api.pauseRecording().then((st) => {
            currentRec = st;
            updateTimerUi();
            updatePillUi();
          });
        } else if (!nextOpen && pausedByMenu && currentRec.state === 'paused') {
          pausedByMenu = false;
          void api.resumeRecording().then((st) => {
            currentRec = st;
            updateTimerUi();
            updatePillUi();
          });
        }
        quickPanel.setOpen(nextOpen, edgePill.getAnchorInfo());
        updatePillUi();
        applyFallbackAffinityVisibility();
      },
      onMoved: () => {
        if (quickPanel.isOpen()) {
          const anchor = edgePill.getAnchorInfo();
          quickPanel.positionNear(anchor.side, anchor.rect);
        }
        publishHitRects();
      },
    },
  );

  quickPanel = new QuickPanelController(root, currentSettings, currentEntitlements, {
    onSelectTool: (tool) => {
      activeTool = tool;
      if (!drawMode) drawMode = true;
      void syncDrawToStage();
    },
    onSelectColor: (argb) => {
      activeColorArgb = argb;
      void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'set_color', colorArgb: argb });
    },
    onSelectStrokeWidth: (dp) => {
      strokeWidthDp = dp;
      void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'set_width', strokeWidthDp: dp });
    },
    onTogglePin: () => {
      pinMode = !pinMode;
      void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'set_pin', pinned: pinMode });
      quickPanel.updateData({ pinMode });
    },
    onUndo: () => {
      void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'undo' });
    },
    onClearAnnotations: () => {
      void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'clear' });
    },
    onSelectCaptureMode: (mode: CaptureTargetMode) => {
      captureConfig.targetMode = mode;
      void persistSettingsPatch({ captureTargetMode: mode });
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, captureConfig);
    },
    onSelectMonitor: (monitorId) => {
      captureConfig.monitorId = monitorId;
      quickPanel.updateData({ selectedMonitorId: monitorId });
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, captureConfig);
    },
    onSelectWindow: (hwnd) => {
      captureConfig.windowHwnd = hwnd;
      quickPanel.updateData({ selectedWindowHwnd: hwnd });
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, captureConfig);
    },
    onOpenRegionPicker: () => {
      quickPanel.setOpen(false);
      const mon =
        currentMonitors.find((m) => m.id === captureConfig.monitorId) ??
        currentMonitors.find((m) => m.isPrimary) ??
        null;
      regionSelector.open(mon);
    },
    onRefreshTargets: () => {
      void Promise.all([api.listMonitors(), api.listWindows()]).then(([m, w]) => {
        currentMonitors = m;
        currentWindows = w;
        quickPanel.updateData({ monitors: m, windows: w });
      });
    },
    onPopDeckCard: (deckId, idx, card) => {
      activeDeckId = deckId;
      activeCardIndex = idx;
      void emitSync(SYNC_EVENTS.CALLOUT_SHOW, card);
    },
    onStepDeckCard: (delta) => stepDeckCard(delta),
    onUpdateSettingsPatch: (patch) => {
      void persistSettingsPatch(patch);
    },
    onOpenDashboard: () => {
      void api.openDashboard();
    },
    onDisarmOverlay: () => {
      void api.disarmOverlay();
    },
    onVisibilityChanged: () => publishHitRects(),
  });

  quickPanel.updateData({
    decks: currentDecks,
    monitors: currentMonitors,
    windows: currentWindows,
    selectedMonitorId: captureConfig.monitorId,
    selectedWindowHwnd: captureConfig.windowHwnd,
    activeTool,
    activeColorArgb,
    strokeWidthDp,
    pinMode,
  });

  liveWriter = new LiveWriterController(root, currentSettings, currentEntitlements, {
    onPopLive: (card) => {
      void emitSync(SYNC_EVENTS.CALLOUT_SHOW, card);
    },
    onClearStage: () => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'dismiss' });
    },
    onOpenChanged: (isOpen) => {
      if (isOpen && currentSettings.autoPauseWhileTyping && currentRec.state === 'recording') {
        pausedByWriter = true;
        void api.pauseRecording().then((st) => {
          currentRec = st;
          updateTimerUi();
          updatePillUi();
        });
      } else if (!isOpen && pausedByWriter && currentRec.state === 'paused') {
        pausedByWriter = false;
        void api.resumeRecording().then((st) => {
          currentRec = st;
          updateTimerUi();
          updatePillUi();
        });
      }
      updatePillUi();
      applyFallbackAffinityVisibility();
      publishHitRects();
    },
  });

  syncedControls = new SyncedControlsController(root, {
    onCalloutMoveDelta: (dx, dy) => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'move_delta', dx, dy });
    },
    onCalloutCycleAnimation: () => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'cycle_animation' });
    },
    onCalloutReplay: () => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'replay' });
    },
    onCalloutTogglePin: () => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'toggle_pin' });
    },
    onCalloutEdit: (card: CalloutCard) => {
      void liveWriter.openWithCard(card);
    },
    onCalloutDismiss: () => {
      void emitSync(SYNC_EVENTS.CALLOUT_CMD, { type: 'dismiss' });
    },
    onCameraScale: (scale) => {
      void emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'set_scale', scale });
    },
    onCameraToggleHalfScreen: () => {
      if (!currentEntitlements.canUseReactionCamera) return;
      void emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'toggle_half_screen' });
    },
    onCameraSplitFraction: (fraction) => {
      void emitSync(SYNC_EVENTS.CAMERA_CMD, {
        type: 'set_split_fraction',
        splitFraction: fraction,
      });
    },
    onCameraDismiss: () => {
      cameraVisible = false;
      void emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'set_visible', visible: false });
      updatePillUi();
    },
    onHitRectsChanged: () => publishHitRects(),
  });

  reactPreview = new ReactPreviewController(root, currentSettings, currentEntitlements, {
    onSwapPanes: () => {
      void persistSettingsPatch({ reactSwapPanes: !currentSettings.reactSwapPanes });
    },
    onSetSplitFraction: (fraction) => {
      void persistSettingsPatch({ reactSplitFraction: fraction });
    },
    onChanged: () => publishHitRects(),
  });

  regionSelector = new RegionSelectorController(root, {
    onConfirmed: (crop: CropRect) => {
      captureConfig.targetMode = 'region';
      captureConfig.customRegion = crop;
      void emitSync(SYNC_EVENTS.REGION_SELECTED, crop);
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, captureConfig);
      publishHitRects();
    },
    onCancelled: () => publishHitRects(),
    onStateChanged: () => publishHitRects(),
  });

  // Listen to Rust events & cross-window sync
  await listenEvent<CalloutRectSync>(SYNC_EVENTS.CALLOUT_RECT, (sync) => {
    syncedControls.updateCallout(sync);
  });

  await listenEvent<CameraRectSync>(SYNC_EVENTS.CAMERA_RECT, (sync) => {
    cameraVisible = sync.visible || Boolean(sync.waitingLabel);
    syncedControls.updateCamera(sync);
    updatePillUi();
  });

  await listenEvent<AppSettings>(SYNC_EVENTS.SETTINGS_UPDATED, (next) => {
    currentSettings = next;
    edgePill.applyAppearance(next.edgePillSide, next.edgePillOpacity);
    quickPanel.updateData({ settings: next });
    liveWriter.updateContext(next, currentEntitlements);
    reactPreview.updateContext(next, currentEntitlements);
    publishHitRects();
  });

  await listenEvent<ProEntitlements>(SYNC_EVENTS.ENTITLEMENTS_UPDATED, (next) => {
    currentEntitlements = next;
    quickPanel.updateData({ entitlements: next });
    liveWriter.updateContext(currentSettings, next);
    reactPreview.updateContext(currentSettings, next);
  });

  await listenEvent<HoldDrawStatePayload>(RUST_EVENTS.HOLD_DRAW_STATE, (payload) => {
    if (payload.active) {
      const keyLabel =
        currentSettings.holdToDrawKey === 'shift'
          ? 'Shift'
          : currentSettings.holdToDrawKey === 'alt'
            ? 'Alt'
            : currentSettings.holdToDrawKey === 'alt_shift'
              ? 'Alt+Shift'
              : '';
      drawActiveBadge.textContent =
        currentSettings.drawTriggerMode === 'hold_key_while_draw_on' && keyLabel
          ? `✎ ${keyLabel} Held — Drawing Locked`
          : '✎ Drawing Locked (0% Text Selection)';
      drawActiveBadge.style.display = 'inline-flex';
    } else {
      drawActiveBadge.style.display = 'none';
    }
  });

  await listenEvent<SplitCamFeedInfo | null>(RUST_EVENTS.SPLIT_CAM_FEED, (feed) => {
    reactPreview.setPreviewUrl(feed?.previewWsUrl ?? null);
  });

  const initialFeed = await api.getSplitCamFeed().catch(() => null);
  if (initialFeed?.previewWsUrl) {
    reactPreview.setPreviewUrl(initialFeed.previewWsUrl);
  }

  await listenEvent<CalloutDeck[]>(SYNC_EVENTS.DECKS_UPDATED, (nextDecks) => {
    currentDecks = nextDecks;
    quickPanel.updateData({ decks: nextDecks });
  });

  await listenEvent<CaptureConfigSync>(SYNC_EVENTS.CAPTURE_CONFIG, (cfg) => {
    captureConfig = { ...cfg };
    quickPanel.updateData({
      selectedMonitorId: cfg.monitorId,
      selectedWindowHwnd: cfg.windowHwnd,
    });
  });

  await listenEvent<unknown>(SYNC_EVENTS.REGION_PICK_OPEN, () => {
    quickPanel.setOpen(false);
    const mon =
      currentMonitors.find((m) => m.id === captureConfig.monitorId) ??
      currentMonitors.find((m) => m.isPrimary) ??
      null;
    regionSelector.open(mon);
  });

  await listenEvent<RecordingStatusPayload>(RUST_EVENTS.RECORDING_STATUS, (payload) => {
    currentRec = payload;
    updateTimerUi();
    updatePillUi();
  });

  await listenEvent<HotkeyEventPayload>(RUST_EVENTS.HOTKEY, (ev) => {
    switch (ev.action) {
      case 'toggle_record':
        void toggleRecording();
        break;
      case 'toggle_pause':
        void togglePause();
        break;
      case 'toggle_draw':
        drawMode = !drawMode;
        void syncDrawToStage();
        break;
      case 'open_live_writer':
        void liveWriter.setOpen(!liveWriter.isOpen());
        break;
      case 'toggle_camera':
        cameraVisible = !cameraVisible;
        void emitSync(SYNC_EVENTS.CAMERA_CMD, {
          type: 'set_visible',
          visible: cameraVisible,
        });
        updatePillUi();
        break;
      case 'toggle_camera_half_screen':
        if (currentEntitlements.canUseReactionCamera) {
          void emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'toggle_half_screen' });
        }
        break;
      case 'clear_annotations':
        void emitSync(SYNC_EVENTS.ANNOTATION_CMD, { type: 'clear' });
        break;
      case 'next_deck_card':
        stepDeckCard(1);
        break;
      case 'prev_deck_card':
        stepDeckCard(-1);
        break;
    }
  });

  await listenEvent<TrayActionPayload>(RUST_EVENTS.TRAY_ACTION, (ev) => {
    if (ev.action === 'toggle_record') {
      void toggleRecording();
    }
  });

  // Initial sync & hit-rect publication
  updateTimerUi();
  updatePillUi();
  requestAnimationFrame(() => publishHitRects());
  void emitSync(SYNC_EVENTS.REQUEST_STAGE_STATE, {});
}

void bootstrapPresenterHud();
