import '../../shared/styles.css';
import './viewer.css';
import type { AppSettings, CalloutCard, ProEntitlements } from '../../core/types';
import {
  api,
  listenEvent,
  RUST_EVENTS,
  SYNC_EVENTS,
  type AnnotationCmdSync,
  type CalloutCmdSync,
  type CameraCmdSync,
  type DrawPointerPayload,
  type DrawStateSync,
  type MicRmsPayload,
  type PhoneCamStatusPayload,
  type RecordingStatusPayload,
  type ScreenRect,
  type SplitCamFeedInfo,
} from '../../shared/ipc';
import { AnnotationCanvasController } from './annotation-canvas';
import { CalloutStageController } from './callout-stage';
import { CameraStageController } from './camera-stage';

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

async function bootstrapViewerStage(): Promise<void> {
  const root = document.getElementById('viewer-root');
  if (!root) return;

  const [settings, entitlements] = await Promise.all([
    api.getSettings(),
    api.getEntitlements(),
  ]);

  let currentSettings: AppSettings = settings;
  let currentEntitlements: ProEntitlements = entitlements;
  let lastPublishedRects: ScreenRect[] = [];

  const annotationCanvas = new AnnotationCanvasController(root, currentSettings);

  let calloutStage!: CalloutStageController;
  let cameraStage!: CameraStageController;

  const publishInteractiveRects = () => {
    const rects: ScreenRect[] = [];
    const calloutRect = calloutStage?.getInteractiveRect();
    if (calloutRect) rects.push(calloutRect);
    const camRect = cameraStage?.getInteractiveRect();
    if (camRect) rects.push(camRect);

    if (!rectsEqual(rects, lastPublishedRects)) {
      lastPublishedRects = rects;
      void api.updateStageInteractiveRects(rects);
    }
  };

  calloutStage = new CalloutStageController(
    root,
    currentSettings,
    currentEntitlements,
    publishInteractiveRects,
  );

  cameraStage = new CameraStageController(
    root,
    currentSettings,
    currentEntitlements,
    publishInteractiveRects,
  );

  // Sync settings & entitlements from Dashboard / HUD
  await listenEvent<AppSettings>(SYNC_EVENTS.SETTINGS_UPDATED, (next) => {
    currentSettings = next;
    annotationCanvas.applySettings(next);
    calloutStage.updateContext(currentSettings, currentEntitlements);
    cameraStage.updateContext(currentSettings, currentEntitlements);
  });

  await listenEvent<ProEntitlements>(SYNC_EVENTS.ENTITLEMENTS_UPDATED, (next) => {
    currentEntitlements = next;
    calloutStage.updateContext(currentSettings, currentEntitlements);
    cameraStage.updateContext(currentSettings, currentEntitlements);
  });

  // Draw state & annotation commands from presenter-hud
  await listenEvent<DrawStateSync>(SYNC_EVENTS.DRAW_STATE, (state) => {
    annotationCanvas.setDrawMode(state.enabled);
    annotationCanvas.setTool(state.tool);
    annotationCanvas.setColor(state.colorArgb);
    annotationCanvas.setStrokeWidth(state.strokeWidthDp);
    annotationCanvas.setPinned(state.pinned);
  });

  await listenEvent<AnnotationCmdSync>(SYNC_EVENTS.ANNOTATION_CMD, (cmd) => {
    switch (cmd.type) {
      case 'undo':
        annotationCanvas.undo();
        break;
      case 'clear':
        annotationCanvas.clear();
        break;
      case 'set_tool':
        annotationCanvas.setTool(cmd.tool);
        break;
      case 'set_color':
        annotationCanvas.setColor(cmd.colorArgb);
        break;
      case 'set_width':
        annotationCanvas.setStrokeWidth(cmd.strokeWidthDp);
        break;
      case 'set_pin':
        annotationCanvas.setPinned(cmd.pinned);
        break;
    }
  });

  // Callout show & synced manipulation commands
  await listenEvent<CalloutCard>(SYNC_EVENTS.CALLOUT_SHOW, (card) => {
    calloutStage.show(card);
  });

  await listenEvent<CalloutCmdSync>(SYNC_EVENTS.CALLOUT_CMD, (cmd) => {
    switch (cmd.type) {
      case 'dismiss':
        calloutStage.dismiss();
        break;
      case 'replay':
        calloutStage.replay();
        break;
      case 'toggle_pin':
        calloutStage.togglePin();
        break;
      case 'cycle_animation':
        calloutStage.cycleAnimation();
        break;
      case 'move_delta':
        calloutStage.moveByDelta(cmd.dx, cmd.dy);
        break;
      case 'edit_in_writer':
        break;
    }
  });

  // Camera commands from presenter-hud / dashboard
  await listenEvent<CameraCmdSync>(SYNC_EVENTS.CAMERA_CMD, (cmd) => {
    switch (cmd.type) {
      case 'set_visible':
        void cameraStage.setVisible(cmd.visible);
        break;
      case 'toggle_visible':
        cameraStage.toggleVisible();
        break;
      case 'set_scale':
        cameraStage.setScale(cmd.scale);
        break;
      case 'set_layout':
        cameraStage.setLayoutMode(cmd.layoutMode);
        break;
      case 'toggle_half_screen':
        cameraStage.toggleHalfScreen();
        break;
      case 'set_split_fraction':
        cameraStage.setSplitFraction(cmd.splitFraction);
        break;
      case 'refresh_source':
        cameraStage.refreshSource();
        break;
    }
  });

  // Respond when presenter-hud asks for current stage rects on boot
  await listenEvent<unknown>(SYNC_EVENTS.REQUEST_STAGE_STATE, () => {
    calloutStage.publishCurrentState();
    cameraStage.publishCurrentState();
  });

  // Live WASAPI mic RMS for voice-reactive camera ring
  await listenEvent<MicRmsPayload>(RUST_EVENTS.MIC_RMS, (payload) => {
    cameraStage.updateMicRms(payload.rms);
  });

  // Incoming WebRTC signals from Wi-Fi QR or USB Android phone bridge
  await listenEvent<Record<string, unknown>>(RUST_EVENTS.WEBRTC_SIGNAL, (signal) => {
    void cameraStage.handleWebrtcSignal(signal);
  });

  // Incoming OS-level WH_MOUSE_LL drawing pointer events (zero leaked text selection)
  await listenEvent<DrawPointerPayload>(RUST_EVENTS.DRAW_POINTER, (ev) => {
    annotationCanvas.handleExternalPointer(ev.phase, ev.x, ev.y);
  });

  // Incoming SmartCast Android native stream status updates
  await listenEvent<PhoneCamStatusPayload>(RUST_EVENTS.PHONE_CAM_STATUS, (status) => {
    cameraStage.handlePhoneCamStatus(status);
  });

  // Track recording state so unconnected camera never renders a blank circle in video
  await listenEvent<RecordingStatusPayload>(RUST_EVENTS.RECORDING_STATUS, (status) => {
    cameraStage.handleRecordingStatus(status);
  });

  // Incoming loopback split-camera feed endpoint for React / Podcast split-screen mode
  await listenEvent<SplitCamFeedInfo | null>(RUST_EVENTS.SPLIT_CAM_FEED, (feed) => {
    cameraStage.setSplitFeedTarget(feed?.ingestWsUrl ?? null);
  });

  // Seed initial recording state and any active split-cam feed on boot
  const [initialRec, initialFeed] = await Promise.all([
    api.getRecordingStatus().catch(() => null),
    api.getSplitCamFeed().catch(() => null),
  ]);
  if (initialRec) {
    cameraStage.handleRecordingStatus(initialRec);
  }
  if (initialFeed?.ingestWsUrl) {
    cameraStage.setSplitFeedTarget(initialFeed.ingestWsUrl);
  }
}

void bootstrapViewerStage();
