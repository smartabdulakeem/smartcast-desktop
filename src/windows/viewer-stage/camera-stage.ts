import {
  clampSplitFraction,
  computeCameraRect,
  nextToggleCameraLayout,
} from '../../core/camera-geometry';
import type {
  AppSettings,
  CameraLayoutMode,
  ProEntitlements,
} from '../../core/types';
import {
  api,
  argbToRgba,
  emitSync,
  SYNC_EVENTS,
  type CameraRectSync,
  type PhoneCamStatusPayload,
  type ScreenRect,
} from '../../shared/ipc';
import { LazyAiSegmenter } from './ai-segmenter';

const PRESET_BASE_DIAMETER: Record<AppSettings['cameraSizePreset'], number> = {
  small: 156,
  medium: 208,
  large: 272,
};

/**
 * Broadcast-only Camera Stage inside `viewer-stage`.
 * ZERO resize arrow (`⤢`) and ZERO split drag bar — those live strictly inside invisible `presenter-hud`!
 *
 * Thermal & RAM Discipline:
 * - In `BackgroundMode === 'original'`, renders raw GPU `<video>` clipped via CSS `border-radius` / `clip-path`.
 *   ZERO `<canvas>` reads and ZERO AI segmenter allocated.
 * - Lazily instantiates `LazyAiSegmenter` ONLY when `cameraBackgroundMode !== 'original'` AND Pro allows it,
 *   and immediately `dispose()`s it when returning to `'original'` or hiding camera.
 */
export class CameraStageController {
  private readonly shellEl: HTMLDivElement;
  private readonly frameEl: HTMLDivElement;
  private readonly videoEl: HTMLVideoElement;
  private readonly nativeCanvasEl: HTMLCanvasElement;
  private readonly nativeCtx: CanvasRenderingContext2D | null;
  private readonly aiCanvasEl: HTMLCanvasElement;
  private readonly labelEl: HTMLDivElement;
  private readonly statusHintEl: HTMLDivElement;

  private visible = false;
  private scale = 1.0;
  private layoutMode: CameraLayoutMode;
  private lastReactionLayout: CameraLayoutMode = 'half_top';
  private splitFraction: number;
  private bubblePos: { x: number; y: number } | null = null;
  private currentRms = 0;

  private mediaStream: MediaStream | null = null;
  private peerConnection: RTCPeerConnection | null = null;
  private pendingRemoteIce: RTCIceCandidateInit[] = [];
  private nativeFrameSocket: WebSocket | null = null;
  private nativeFrameUrl: string | null = null;
  private nativeDecoding = false;
  private nativeStreamActive = false;
  private segmenter: LazyAiSegmenter | null = null;

  private dragging = false;
  private dragStartX = 0;
  private dragStartY = 0;
  private originX = 0;
  private originY = 0;

  constructor(
    container: HTMLElement,
    private settings: AppSettings,
    private entitlements: ProEntitlements,
    private readonly onRectChanged: () => void,
  ) {
    this.layoutMode = entitlements.canUseReactionCamera
      ? settings.cameraLayoutMode
      : 'bubble';
    if (this.layoutMode !== 'bubble') {
      this.lastReactionLayout = this.layoutMode;
    }
    this.splitFraction = clampSplitFraction(settings.cameraSplitFraction);

    this.shellEl = document.createElement('div');
    this.shellEl.className = 'stage-camera-shell';
    this.shellEl.style.display = 'none';

    this.frameEl = document.createElement('div');
    this.frameEl.className = 'stage-camera-frame';

    this.videoEl = document.createElement('video');
    this.videoEl.className = 'stage-camera-video';
    this.videoEl.autoplay = true;
    this.videoEl.playsInline = true;
    this.videoEl.muted = true;

    this.nativeCanvasEl = document.createElement('canvas');
    this.nativeCanvasEl.className = 'stage-camera-native-canvas';
    this.nativeCanvasEl.style.display = 'none';
    this.nativeCtx = this.nativeCanvasEl.getContext('2d');

    this.aiCanvasEl = document.createElement('canvas');
    this.aiCanvasEl.className = 'stage-camera-ai-canvas';
    this.aiCanvasEl.style.display = 'none';

    this.statusHintEl = document.createElement('div');
    this.statusHintEl.className = 'stage-camera-placeholder';
    this.statusHintEl.textContent = 'Connecting camera…';

    this.frameEl.append(
      this.videoEl,
      this.nativeCanvasEl,
      this.aiCanvasEl,
      this.statusHintEl,
    );

    this.labelEl = document.createElement('div');
    this.labelEl.className = 'stage-camera-label';
    this.labelEl.style.display = 'none';

    this.shellEl.append(this.frameEl, this.labelEl);
    container.appendChild(this.shellEl);

    this.bindDrag();
    window.addEventListener('resize', () => {
      if (this.visible) {
        this.applyGeometryAndStyle();
        this.publishRect();
      }
    });
  }

  updateContext(settings: AppSettings, entitlements: ProEntitlements): void {
    const sourceChanged =
      settings.cameraSourceMode !== this.settings.cameraSourceMode ||
      settings.selectedCameraDeviceId !== this.settings.selectedCameraDeviceId ||
      settings.cameraResolution !== this.settings.cameraResolution ||
      settings.cameraFpsCap !== this.settings.cameraFpsCap;

    this.settings = settings;
    this.entitlements = entitlements;

    const requestedLayout = entitlements.canUseReactionCamera
      ? settings.cameraLayoutMode
      : 'bubble';
    this.layoutMode = requestedLayout;
    if (requestedLayout !== 'bubble') {
      this.lastReactionLayout = requestedLayout;
    }
    this.splitFraction = clampSplitFraction(settings.cameraSplitFraction);

    if (this.visible) {
      if (sourceChanged) {
        void this.startActiveSource();
      }
      this.syncAiSegmenter();
      this.applyGeometryAndStyle();
      this.publishRect();
    }
  }

  async setVisible(visible: boolean): Promise<void> {
    if (this.visible === visible) return;
    this.visible = visible;
    if (visible) {
      this.shellEl.style.display = 'block';
      this.applyGeometryAndStyle();
      await this.startActiveSource();
      this.syncAiSegmenter();
      this.publishRect();
    } else {
      this.teardownSources();
      this.disposeSegmenter();
      this.shellEl.style.display = 'none';
      this.publishRect();
    }
  }

  toggleVisible(): void {
    void this.setVisible(!this.visible);
  }

  setScale(scale: number): void {
    this.scale = Math.max(0.5, Math.min(2.2, scale));
    if (this.visible) {
      this.applyGeometryAndStyle();
      this.publishRect();
    }
  }

  setLayoutMode(mode: CameraLayoutMode): void {
    const effective =
      mode !== 'bubble' && !this.entitlements.canUseReactionCamera ? 'bubble' : mode;
    this.layoutMode = effective;
    if (effective !== 'bubble') {
      this.lastReactionLayout = effective;
    }
    if (this.visible) {
      this.applyGeometryAndStyle();
      this.publishRect();
    }
  }

  toggleHalfScreen(): void {
    if (!this.entitlements.canUseReactionCamera) {
      return;
    }
    const next = nextToggleCameraLayout(this.layoutMode, this.lastReactionLayout);
    this.setLayoutMode(next);
  }

  setSplitFraction(fraction: number): void {
    this.splitFraction = clampSplitFraction(fraction);
    if (this.visible) {
      this.applyGeometryAndStyle();
      this.publishRect();
    }
  }

  refreshSource(): void {
    if (this.visible) {
      void this.startActiveSource();
    }
  }

  updateMicRms(rms: number): void {
    this.currentRms = Math.max(0, Math.min(1, rms));
    if (this.visible && this.settings.cameraRingStyle === 'voice_reactive') {
      this.applyRingStyle();
    }
  }

  /**
   * Handles incoming WebRTC signals from the phone browser over `smartcast://webrtc-signal`.
   */
  async handleWebrtcSignal(payload: Record<string, unknown>): Promise<void> {
    if (
      this.settings.cameraSourceMode !== 'wifi_qr' &&
      this.settings.cameraSourceMode !== 'usb_bridge'
    ) {
      return;
    }

    const type = typeof payload.type === 'string' ? payload.type : '';
    if (type === 'offer' && typeof payload.sdp === 'string') {
      await this.answerPhoneOffer(payload.sdp);
    } else if (type === 'ice' && payload.candidate && typeof payload.candidate === 'object') {
      const cand = payload.candidate as RTCIceCandidateInit;
      if (this.peerConnection && this.peerConnection.remoteDescription) {
        try {
          await this.peerConnection.addIceCandidate(cand);
        } catch {
          // Ignore stale ICE candidates
        }
      } else {
        this.pendingRemoteIce.push(cand);
      }
    } else if (type === 'ready') {
      if (this.visible) {
        void api.sendWebrtcSignal({ type: 'request_offer' }).catch(() => {});
      }
    }
  }

  /**
   * Handles native SmartCast Android phone-camera status updates (`smartcast://phone-cam-status`).
   * Automatically switches `viewer-stage` to the zero-latency localhost binary frame relay when
   * SmartCast Android connects to `/ws-native`.
   */
  handlePhoneCamStatus(status: PhoneCamStatusPayload): void {
    if (
      this.settings.cameraSourceMode !== 'wifi_qr' &&
      this.settings.cameraSourceMode !== 'usb_bridge'
    ) {
      return;
    }
    if (status.connected && status.nativeStream && status.viewerWsUrl) {
      if (this.visible) {
        this.connectNativeFrameSocket(status.viewerWsUrl);
      }
    } else if (!status.connected && this.nativeStreamActive) {
      this.closeNativeFrameSocket();
      if (this.visible) {
        this.statusHintEl.textContent =
          this.settings.cameraSourceMode === 'wifi_qr'
            ? 'Waiting for Wi-Fi / Hotspot Phone…'
            : 'Waiting for USB Android…';
        this.statusHintEl.style.display = 'flex';
      }
    }
  }

  getInteractiveRect(): ScreenRect | null {
    if (!this.visible || this.shellEl.style.display === 'none') return null;
    // Half-screen layouts are controlled via the invisible split handle in presenter-hud
    if (this.layoutMode === 'half_top' || this.layoutMode === 'half_bottom') {
      return null;
    }
    const r = this.shellEl.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  publishCurrentState(): void {
    this.publishRect();
  }

  private async startActiveSource(): Promise<void> {
    this.teardownSources();
    this.statusHintEl.style.display = 'flex';

    if (this.settings.cameraSourceMode === 'system') {
      this.statusHintEl.textContent = 'Starting webcam…';
      await this.startSystemWebcam();
    } else {
      const label =
        this.settings.cameraSourceMode === 'wifi_qr'
          ? 'Waiting for Wi-Fi / Hotspot Phone…'
          : 'Waiting for USB Android…';
      this.statusHintEl.textContent = label;
      this.initPhonePeerReceiver();
      // Check if SmartCast Android is already connected natively (or viewer relay is ready)
      try {
        const status = await api.getPhoneBridgeStatus();
        if (status?.viewerWsUrl) {
          this.connectNativeFrameSocket(status.viewerWsUrl);
        }
      } catch {
        // Ignore if bridge not yet started
      }
      // If browser WebRTC phone is already paired on the bridge, request an immediate offer
      void api.sendWebrtcSignal({ type: 'request_offer' }).catch(() => {});
    }
  }

  private async startSystemWebcam(): Promise<void> {
    if (!navigator.mediaDevices?.getUserMedia) {
      this.statusHintEl.textContent = 'Webcam unavailable';
      return;
    }
    const is720 = this.settings.cameraResolution === 'p720';
    const videoConstraints: MediaTrackConstraints = {
      width: { ideal: is720 ? 1280 : 640 },
      height: { ideal: is720 ? 720 : 480 },
      frameRate: { ideal: this.settings.cameraFpsCap || 30, max: 30 },
    };
    if (this.settings.selectedCameraDeviceId) {
      videoConstraints.deviceId = { ideal: this.settings.selectedCameraDeviceId };
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        video: videoConstraints,
        audio: false,
      });
      if (!this.visible) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }
      this.mediaStream = stream;
      this.videoEl.srcObject = stream;
      await this.videoEl.play().catch(() => {});
      this.statusHintEl.style.display = 'none';
      this.syncAiSegmenter();
    } catch {
      this.statusHintEl.textContent = 'No webcam found';
    }
  }

  private initPhonePeerReceiver(): RTCPeerConnection {
    this.closePeerConnection();
    // Strictly local LAN / USB loopback WebRTC: empty iceServers keeps media 100% local
    const pc = new RTCPeerConnection({ iceServers: [] });
    this.peerConnection = pc;

    pc.ontrack = (event) => {
      const stream = event.streams[0] ?? new MediaStream([event.track]);
      this.mediaStream = stream;
      this.videoEl.srcObject = stream;
      void this.videoEl.play().catch(() => {});
      this.statusHintEl.style.display = 'none';
      this.syncAiSegmenter();
    };

    pc.onicecandidate = (event) => {
      if (event.candidate) {
        const cand = event.candidate.toJSON
          ? event.candidate.toJSON()
          : event.candidate;
        void api
          .sendWebrtcSignal({ type: 'ice', candidate: cand })
          .catch(() => {});
      }
    };

    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'disconnected' || pc.connectionState === 'failed') {
        this.statusHintEl.textContent = 'Phone reconnecting…';
        this.statusHintEl.style.display = 'flex';
      }
    };

    return pc;
  }

  private async answerPhoneOffer(sdp: string): Promise<void> {
    try {
      const pc = this.initPhonePeerReceiver();
      await pc.setRemoteDescription(
        new RTCSessionDescription({ type: 'offer', sdp }),
      );
      while (this.pendingRemoteIce.length > 0) {
        const cand = this.pendingRemoteIce.shift()!;
        await pc.addIceCandidate(cand).catch(() => {});
      }
      const answer = await pc.createAnswer();
      await pc.setLocalDescription(answer);
      if (pc.localDescription?.sdp) {
        await api.sendWebrtcSignal({
          type: 'answer',
          sdp: pc.localDescription.sdp,
        });
      }
    } catch {
      this.statusHintEl.textContent = 'Retrying phone stream…';
      this.statusHintEl.style.display = 'flex';
    }
  }

  private closePeerConnection(): void {
    if (this.peerConnection) {
      try {
        this.peerConnection.ontrack = null;
        this.peerConnection.onicecandidate = null;
        this.peerConnection.onconnectionstatechange = null;
        this.peerConnection.close();
      } catch {
        // Ignore close race
      }
      this.peerConnection = null;
    }
    this.pendingRemoteIce = [];
  }

  private connectNativeFrameSocket(wsUrl: string): void {
    if (
      this.nativeFrameSocket &&
      this.nativeFrameUrl === wsUrl &&
      (this.nativeFrameSocket.readyState === WebSocket.OPEN ||
        this.nativeFrameSocket.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.closeNativeFrameSocket();
    this.nativeFrameUrl = wsUrl;

    try {
      const ws = new WebSocket(wsUrl);
      ws.binaryType = 'arraybuffer';
      this.nativeFrameSocket = ws;

      ws.onmessage = (event) => {
        if (!(event.data instanceof ArrayBuffer) || this.nativeDecoding || !this.visible) {
          // Drop frame cleanly if a decode is still in flight so latency stays < 40 ms
          return;
        }
        this.nativeDecoding = true;
        const blob = new Blob([event.data], { type: 'image/jpeg' });
        createImageBitmap(blob)
          .then((bitmap) => {
            if (!this.visible || this.nativeFrameSocket !== ws) {
              bitmap.close();
              return;
            }
            if (!this.nativeStreamActive) {
              this.nativeStreamActive = true;
              this.videoEl.style.display = 'none';
              this.nativeCanvasEl.style.display = 'block';
              this.statusHintEl.style.display = 'none';
              this.syncAiSegmenter();
            }
            if (
              this.nativeCanvasEl.width !== bitmap.width ||
              this.nativeCanvasEl.height !== bitmap.height
            ) {
              this.nativeCanvasEl.width = bitmap.width;
              this.nativeCanvasEl.height = bitmap.height;
            }
            this.nativeCtx?.drawImage(bitmap, 0, 0);
            bitmap.close();
          })
          .catch(() => {
            // Ignore malformed JPEG frame
          })
          .finally(() => {
            this.nativeDecoding = false;
          });
      };

      ws.onclose = () => {
        if (this.nativeFrameSocket === ws) {
          this.nativeFrameSocket = null;
          this.nativeFrameUrl = null;
        }
      };
    } catch {
      this.nativeFrameSocket = null;
      this.nativeFrameUrl = null;
    }
  }

  private closeNativeFrameSocket(): void {
    if (this.nativeFrameSocket) {
      try {
        this.nativeFrameSocket.onmessage = null;
        this.nativeFrameSocket.onclose = null;
        this.nativeFrameSocket.close();
      } catch {
        // Ignore close race
      }
      this.nativeFrameSocket = null;
    }
    this.nativeFrameUrl = null;
    this.nativeDecoding = false;
    this.nativeStreamActive = false;
    this.nativeCanvasEl.style.display = 'none';
    this.nativeCanvasEl.width = 0;
    this.nativeCanvasEl.height = 0;
    this.videoEl.style.display = 'block';
  }

  private teardownSources(): void {
    this.closePeerConnection();
    this.closeNativeFrameSocket();
    if (this.mediaStream) {
      this.mediaStream.getTracks().forEach((t) => t.stop());
      this.mediaStream = null;
    }
    this.videoEl.srcObject = null;
  }

  private syncAiSegmenter(): void {
    const mode = this.settings.cameraBackgroundMode;
    const allowAi =
      this.visible &&
      mode !== 'original' &&
      this.entitlements.canUseAiBackgroundRemoval;

    const activeSource = this.nativeStreamActive ? this.nativeCanvasEl : this.videoEl;

    if (!allowAi) {
      // Thermal & RAM discipline: immediately release segmenter & render raw GPU video/native canvas
      this.disposeSegmenter();
      this.aiCanvasEl.style.display = 'none';
      this.videoEl.style.opacity = '1';
      this.nativeCanvasEl.style.opacity = '1';
      return;
    }

    // Visually replace raw source with segmented canvas while keeping source decoding live
    this.aiCanvasEl.style.display = 'block';
    this.videoEl.style.opacity = '0.001';
    this.nativeCanvasEl.style.opacity = '0.001';

    if (!this.segmenter) {
      this.segmenter = new LazyAiSegmenter(activeSource, this.aiCanvasEl, {
        mode,
        solidBgColorArgb: this.settings.cameraSolidBgColorArgb,
        fpsCap: this.settings.cameraFpsCap,
        mirrored: this.settings.cameraMirror,
      });
    } else {
      this.segmenter.setSource(activeSource);
      this.segmenter.updateOptions({
        mode,
        solidBgColorArgb: this.settings.cameraSolidBgColorArgb,
        fpsCap: this.settings.cameraFpsCap,
        mirrored: this.settings.cameraMirror,
      });
    }
  }

  private disposeSegmenter(): void {
    if (this.segmenter) {
      this.segmenter.dispose();
      this.segmenter = null;
    }
  }

  private applyGeometryAndStyle(): void {
    const sw = window.innerWidth || 1920;
    const sh = window.innerHeight || 1080;

    let x = 0;
    let y = 0;
    let w = 200;
    let h = 200;

    if (this.layoutMode === 'bubble') {
      const base = PRESET_BASE_DIAMETER[this.settings.cameraSizePreset] ?? 208;
      const scaled = Math.round(base * this.scale);
      if (this.settings.cameraShape === 'portrait_capsule') {
        w = Math.round(scaled * 0.78);
        h = Math.round(scaled * 1.12);
      } else {
        w = scaled;
        h = scaled;
      }
      if (!this.bubblePos) {
        this.bubblePos = { x: sw - w - 36, y: sh - h - 48 };
      }
      x = Math.max(8, Math.min(sw - w - 8, Math.round(this.bubblePos.x)));
      y = Math.max(8, Math.min(sh - h - 8, Math.round(this.bubblePos.y)));
      this.bubblePos = { x, y };
    } else {
      const computed = computeCameraRect(
        this.layoutMode,
        this.splitFraction,
        sw,
        sh,
        1,
      );
      if (computed) {
        if (this.layoutMode === 'corner_large') {
          w = Math.min(sw - 16, Math.round(computed.width * this.scale));
          h = Math.min(sh - 16, Math.round(computed.height * this.scale));
          x = Math.max(8, Math.min(sw - w - 8, computed.x));
          y = Math.max(8, Math.min(sh - h - 8, sh - h - 16));
        } else {
          x = computed.x;
          y = computed.y;
          w = computed.width;
          h = computed.height;
        }
      }
    }

    this.shellEl.style.left = `${x}px`;
    this.shellEl.style.top = `${y}px`;
    this.shellEl.style.width = `${w}px`;
    this.shellEl.style.height = `${h}px`;

    // Shape & CSS clipping
    const isHalf =
      this.layoutMode === 'half_top' || this.layoutMode === 'half_bottom';
    const isBorderless =
      this.settings.cameraShape === 'borderless_cutout' ||
      (this.settings.cameraBackgroundMode === 'cutout' &&
        this.entitlements.canUseAiBackgroundRemoval);

    if (isHalf) {
      this.frameEl.style.borderRadius = '0px';
    } else if (this.settings.cameraShape === 'circle') {
      this.frameEl.style.borderRadius = '50%';
    } else if (this.settings.cameraShape === 'portrait_capsule') {
      this.frameEl.style.borderRadius = '999px';
    } else if (this.settings.cameraShape === 'box') {
      this.frameEl.style.borderRadius = '20px';
    } else {
      this.frameEl.style.borderRadius = '18px';
    }

    this.frameEl.style.background = isBorderless ? 'transparent' : '#020617';
    const mirrorTransform = this.settings.cameraMirror ? 'scaleX(-1)' : 'none';
    this.videoEl.style.transform = mirrorTransform;
    this.nativeCanvasEl.style.transform = mirrorTransform;

    this.applyRingStyle();

    // Optional Presenter Name Badge (clean broadcast element, zero controls)
    const labelText = this.settings.presenterLabel.trim();
    if (this.settings.presenterLabelEnabled && labelText.length > 0) {
      this.labelEl.textContent = labelText;
      this.labelEl.style.display = 'inline-block';
    } else {
      this.labelEl.style.display = 'none';
    }
  }

  private applyRingStyle(): void {
    const isHalf =
      this.layoutMode === 'half_top' || this.layoutMode === 'half_bottom';
    const isBorderless =
      this.settings.cameraShape === 'borderless_cutout' ||
      (this.settings.cameraBackgroundMode === 'cutout' &&
        this.entitlements.canUseAiBackgroundRemoval);

    if (isHalf || isBorderless || this.settings.cameraRingStyle === 'none') {
      this.frameEl.style.border = 'none';
      this.frameEl.style.boxShadow = isHalf
        ? '0 10px 30px rgba(0, 0, 0, 0.45)'
        : 'none';
      return;
    }

    const w = Math.max(1.5, Math.min(10, this.settings.cameraRingWidthDp));
    const color = argbToRgba(this.settings.cameraRingColorArgb, 1);

    if (this.settings.cameraRingStyle === 'solid') {
      this.frameEl.style.border = `${w}px solid ${color}`;
      this.frameEl.style.boxShadow = '0 14px 36px rgba(0, 0, 0, 0.45)';
    } else if (this.settings.cameraRingStyle === 'gradient_glow') {
      this.frameEl.style.border = `${w}px solid ${color}`;
      this.frameEl.style.boxShadow = `0 0 22px ${argbToRgba(
        this.settings.cameraRingColorArgb,
        0.62,
      )}, 0 14px 34px rgba(0, 0, 0, 0.45)`;
    } else {
      // voice_reactive driven by live WASAPI `smartcast://mic-rms`
      const boost = Math.min(1, this.currentRms * 3.8);
      const glowSpread = Math.round(6 + boost * 24);
      const glowAlpha = (0.28 + boost * 0.68).toFixed(3);
      this.frameEl.style.border = `${(w + boost * 2.5).toFixed(1)}px solid ${color}`;
      this.frameEl.style.boxShadow = `0 0 ${glowSpread}px ${argbToRgba(
        this.settings.cameraRingColorArgb,
        Number(glowAlpha),
      )}, 0 14px 34px rgba(0, 0, 0, 0.45)`;
    }
  }

  private bindDrag(): void {
    this.shellEl.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || !this.visible) return;
      if (this.layoutMode !== 'bubble') return;
      this.dragging = true;
      this.dragStartX = e.clientX;
      this.dragStartY = e.clientY;
      const r = this.shellEl.getBoundingClientRect();
      this.originX = r.left;
      this.originY = r.top;
      this.shellEl.setPointerCapture(e.pointerId);
      e.preventDefault();
    });

    this.shellEl.addEventListener('pointermove', (e) => {
      if (!this.dragging) return;
      this.bubblePos = {
        x: this.originX + (e.clientX - this.dragStartX),
        y: this.originY + (e.clientY - this.dragStartY),
      };
      this.applyGeometryAndStyle();
      this.publishRect();
    });

    const endDrag = () => {
      this.dragging = false;
    };
    this.shellEl.addEventListener('pointerup', endDrag);
    this.shellEl.addEventListener('pointercancel', endDrag);
  }

  private publishRect(): void {
    const r = this.visible ? this.shellEl.getBoundingClientRect() : null;
    const rect: ScreenRect | null =
      r && r.width > 0 && r.height > 0
        ? { x: r.left, y: r.top, width: r.width, height: r.height }
        : null;

    const payload: CameraRectSync = {
      visible: this.visible && rect !== null,
      rect,
      layoutMode: this.layoutMode,
      scale: this.scale,
      splitFraction: this.splitFraction,
    };
    void emitSync(SYNC_EVENTS.CAMERA_RECT, payload);
    this.onRectChanged();
  }
}
