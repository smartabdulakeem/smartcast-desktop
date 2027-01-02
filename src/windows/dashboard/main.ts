import '../../shared/styles.css';
import type {
  AppSettings,
  CalloutCard,
  CalloutDeck,
  CameraLayoutMode,
  CameraSourceMode,
  ProEntitlements,
  ReactLayout,
  StudioMode,
} from '../../core/types';
import {
  api,
  emitSync,
  escapeHtml,
  listenEvent,
  RUST_EVENTS,
  SYNC_EVENTS,
  type AffinityStatus,
  type AudioDeviceInfo,
  type CaptureConfigSync,
  type CropRect,
  type HotkeyBinding,
  type MonitorInfo,
  type OverlayStatePayload,
  type PhoneCamStatusPayload,
  type PhoneSessionInfo,
  type RecordingStatusPayload,
  type TrayActionPayload,
  type UsbAndroidDevicesResult,
  type WindowTargetInfo,
} from '../../shared/ipc';
import { renderDecksTab } from './decks-tab';
import { renderHomeTab } from './home-tab';
import { renderPhoneCamTab, stopDashboardWebcamPreview } from './phone-cam-tab';
import { renderLegalGate, renderPinLockGate } from './security-gate';
import { destroySettingsPreviewAnimator, renderSettingsTab } from './settings-tab';

type DashboardTab = 'home' | 'decks' | 'phone_cam' | 'settings';

async function bootstrapDashboard(): Promise<void> {
  const root = document.getElementById('app');
  if (!root) return;

  // 1. Load security & legal status first
  const [legalInfo, initialSettings, initialEntitlements] = await Promise.all([
    api.getLegalInfo(),
    api.getSettings(),
    api.getEntitlements(),
  ]);

  if (legalInfo.requiresAcceptance) {
    await renderLegalGate(root, legalInfo);
  }

  await renderPinLockGate(root, initialSettings, initialEntitlements);

  // 2. Load full dashboard runtime state
  const [
    settings0,
    entitlements0,
    decks0,
    monitors0,
    windows0,
    audio0,
    hotkeys0,
    armed0,
    affinity0,
    rec0,
    phoneSession0,
  ] = await Promise.all([
    api.getSettings(),
    api.getEntitlements(),
    api.listDecks(),
    api.listMonitors(),
    api.listWindows(),
    api.listAudioDevices(),
    api.getDefaultHotkeys(),
    api.isOverlayArmed(),
    api.getAffinityStatus(),
    api.getRecordingStatus(),
    api.getPhoneBridgeStatus(),
  ]);

  let activeTab: DashboardTab = 'home';
  let settings: AppSettings = settings0;
  let entitlements: ProEntitlements = entitlements0;
  let decks: CalloutDeck[] = decks0;
  let selectedDeckId = decks0[0]?.deckId ?? '';
  let selectedCardId = decks0[0]?.cards[0]?.id ?? '';
  let monitors: MonitorInfo[] = monitors0;
  let windows: WindowTargetInfo[] = windows0;
  let audioDevices: AudioDeviceInfo[] = audio0;
  const hotkeys: HotkeyBinding[] = hotkeys0;
  let overlayArmed = armed0;
  let affinityStatus: AffinityStatus = affinity0;
  let recordingStatus: RecordingStatusPayload = rec0;
  let phoneSession: PhoneSessionInfo | null = phoneSession0;
  let phoneStatus: PhoneCamStatusPayload = {
    connected: Boolean(phoneSession0?.phoneConnected),
    mode: phoneSession0?.mode ?? null,
    deviceLabel: phoneSession0?.nativeStream ? 'SmartCast Android' : null,
    nativeStream: Boolean(phoneSession0?.nativeStream),
    viewerWsUrl: phoneSession0?.viewerWsUrl ?? null,
  };
  let camSubTab: CameraSourceMode = settings0.cameraSourceMode || 'system';
  let lastTutorialCameraLayout: CameraLayoutMode =
    settings0.cameraLayoutMode === 'corner_large' ? 'bubble' : settings0.cameraLayoutMode;
  let usbDevices: UsbAndroidDevicesResult | null = null;
  let webcams: MediaDeviceInfo[] = [];

  let captureConfig: CaptureConfigSync = {
    monitorId: monitors0.find((m) => m.isPrimary)?.id ?? monitors0[0]?.id ?? null,
    targetMode: settings0.captureTargetMode,
    windowHwnd: null,
    customRegion: null,
  };

  let toastTimer: number | null = null;
  const showToast = (msg: string) => {
    document.querySelectorAll('.sc-toast').forEach((el) => el.remove());
    const el = document.createElement('div');
    el.className = 'sc-toast';
    el.textContent = msg;
    document.body.appendChild(el);
    if (toastTimer !== null) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => el.remove(), 3200);
  };

  const refreshWebcams = async () => {
    if (!navigator.mediaDevices?.enumerateDevices) return;
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      webcams = devices.filter((d) => d.kind === 'videoinput');
    } catch {
      webcams = [];
    }
  };

  const refreshUsb = async () => {
    usbDevices = await api.listUsbAndroidDevices();
  };

  const updateSettings = async (patch: Partial<AppSettings>) => {
    const saved = await api.saveSettings({ ...settings, ...patch });
    settings = saved;
    await emitSync(SYNC_EVENTS.SETTINGS_UPDATED, saved);
    renderApp();
  };

  const ensureSplitFeedForCurrentMode = async () => {
    const isSplit =
      settings.studioMode === 'react_podcast' &&
      settings.reactLayout !== 'overlay_pip' &&
      entitlements.canUseReactionCamera;
    if (isSplit && overlayArmed) {
      await api.startSplitCamFeed().catch(() => {});
      await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'set_visible', visible: true });
    } else if (!isSplit) {
      await api.stopSplitCamFeed().catch(() => {});
    }
  };

  const selectStudioMode = async (mode: StudioMode) => {
    if (mode === settings.studioMode) return;
    const patch: Partial<AppSettings> = { studioMode: mode };
    if (mode === 'react_podcast') {
      if (settings.cameraLayoutMode !== 'corner_large') {
        lastTutorialCameraLayout = settings.cameraLayoutMode;
      }
      if (settings.reactLayout === 'overlay_pip') {
        patch.cameraLayoutMode = 'corner_large';
      }
      if (settings.audioMode === 'mic_only' || settings.audioMode === 'mic_sfx') {
        patch.audioMode = 'mic_internal_sfx';
        showToast('Enabled Mic + Desktop Audio for React / Podcast Mode');
      }
    } else {
      patch.cameraLayoutMode = lastTutorialCameraLayout;
    }
    await updateSettings(patch);
    await ensureSplitFeedForCurrentMode();
  };

  const selectReactLayout = async (layout: ReactLayout) => {
    const patch: Partial<AppSettings> = { reactLayout: layout };
    if (layout === 'overlay_pip') {
      if (settings.cameraLayoutMode !== 'corner_large') {
        lastTutorialCameraLayout = settings.cameraLayoutMode;
      }
      patch.cameraLayoutMode = 'corner_large';
    } else if (settings.cameraLayoutMode === 'corner_large') {
      patch.cameraLayoutMode = lastTutorialCameraLayout;
    }
    await updateSettings(patch);
    await ensureSplitFeedForCurrentMode();
  };

  const startRecordingFlow = async () => {
    const isSplitReact =
      settings.studioMode === 'react_podcast' &&
      settings.reactLayout !== 'overlay_pip' &&
      entitlements.canUseReactionCamera;

    if (isSplitReact) {
      // Auto-arm overlay + start loopback split-cam feed + auto-enable camera so split camera pane is live
      if (!overlayArmed) {
        const res = await api.armOverlay(captureConfig.monitorId);
        overlayArmed = res.armed;
        affinityStatus = res.affinityStatus;
        await new Promise((r) => setTimeout(r, 360));
      }
      await api.startSplitCamFeed();
      await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'set_visible', visible: true });
      await new Promise((r) => setTimeout(r, 220));
    }

    recordingStatus = await api.startRecording({
      monitorId: captureConfig.monitorId,
      targetMode: captureConfig.targetMode,
      windowHwnd: captureConfig.windowHwnd,
      customRegion: captureConfig.customRegion,
      studioMode: settings.studioMode,
      reactLayout: settings.reactLayout,
      reactSplitFraction: settings.reactSplitFraction,
      reactSwapPanes: settings.reactSwapPanes,
      reactContentFit: settings.reactContentFit,
    });
    renderApp();
  };

  const renderApp = () => {
    stopDashboardWebcamPreview();
    destroySettingsPreviewAnimator();

    const tierBadge =
      entitlements.accessTier === 'paid_pro'
        ? `<span class="sc-badge sc-badge-ok">★ SmartCast Pro</span>`
        : entitlements.accessTier === 'free_trial'
          ? `<span class="sc-badge sc-badge-pro">⏳ Pro Trial · ${escapeHtml(entitlements.trialRemainingLabel)}</span>`
          : `<button type="button" id="hdr-upgrade-btn" class="sc-btn sc-btn-xs sc-btn-gold">★ Upgrade Pro (${escapeHtml(entitlements.proPriceDisplay)})</button>`;

    root.innerHTML = `
      <div class="dash-shell">
        <header class="dash-header">
          <div class="dash-brand">
            <span class="sc-logo-mark">SC</span>
            <div>
              <div style="font-weight:800;font-size:15px;letter-spacing:-0.01em;">SmartCast Desktop</div>
              <div style="font-size:11px;color:var(--text-muted);">Invisible Presenter Studio · v1.1.0</div>
            </div>
          </div>

          <div style="display:flex;align-items:center;gap:10px;">
            <span class="sc-badge ${overlayArmed ? 'sc-badge-ok' : ''}">
              ${overlayArmed ? '● HUD Armed' : '○ HUD Idle'}
            </span>
            ${tierBadge}
          </div>
        </header>

        <nav class="dash-tabs">
          <button type="button" class="dash-tab ${activeTab === 'home' ? 'active' : ''}" data-tab="home">🏠 Home</button>
          <button type="button" class="dash-tab ${activeTab === 'decks' ? 'active' : ''}" data-tab="decks">🗂 Callout Decks</button>
          <button type="button" class="dash-tab ${activeTab === 'phone_cam' ? 'active' : ''}" data-tab="phone_cam">📱 Phone Camera</button>
          <button type="button" class="dash-tab ${activeTab === 'settings' ? 'active' : ''}" data-tab="settings">⚙ Settings & Pro</button>
        </nav>

        <main class="dash-body" id="dash-tab-mount"></main>
      </div>
    `;

    root.querySelector('#hdr-upgrade-btn')?.addEventListener('click', () => {
      activeTab = 'settings';
      renderApp();
    });

    root.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const next = btn.dataset.tab as DashboardTab;
        activeTab = next;
        if (next === 'phone_cam') {
          await Promise.all([refreshWebcams(), refreshUsb()]);
        }
        renderApp();
      });
    });

    const mount = root.querySelector<HTMLElement>('#dash-tab-mount');
    if (!mount) return;

    if (activeTab === 'home') {
      renderHomeTab(
        mount,
        {
          settings,
          entitlements,
          overlayArmed,
          affinityStatus,
          monitors,
          windows,
          audioDevices,
          hotkeys,
          recordingStatus,
          captureConfig,
        },
        {
          onUpdateSettings: updateSettings,
          onSelectStudioMode: selectStudioMode,
          onSelectReactLayout: selectReactLayout,
          onUpdateCaptureConfig: (next) => {
            captureConfig = next;
            renderApp();
          },
          onRefreshDevices: async () => {
            const [m, w, a] = await Promise.all([
              api.listMonitors(),
              api.listWindows(),
              api.listAudioDevices(),
            ]);
            monitors = m;
            windows = w;
            audioDevices = a;
            showToast('Refreshed displays, windows & microphones');
            renderApp();
          },
          onArmToggle: async () => {
            try {
              if (overlayArmed) {
                await api.disarmOverlay();
                overlayArmed = false;
                showToast('Presenter overlay disarmed');
              } else {
                const res = await api.armOverlay(captureConfig.monitorId);
                overlayArmed = res.armed;
                affinityStatus = res.affinityStatus;
                await emitSync(SYNC_EVENTS.CAPTURE_CONFIG, captureConfig);
                await new Promise((r) => setTimeout(r, 260));
                await ensureSplitFeedForCurrentMode();
                showToast(`Overlay armed on ${res.monitor.name}`);
              }
              renderApp();
            } catch (err) {
              showToast(String(err));
            }
          },
          onPickRegion: async () => {
            try {
              if (!overlayArmed) {
                const res = await api.armOverlay(captureConfig.monitorId);
                overlayArmed = res.armed;
                affinityStatus = res.affinityStatus;
                // Give presenter-hud WebView a short moment to initialize listeners
                await new Promise((r) => setTimeout(r, 320));
              }
              await emitSync(SYNC_EVENTS.REGION_PICK_OPEN, {});
              renderApp();
            } catch (err) {
              showToast(String(err));
            }
          },
          onStartRecording: async () => {
            try {
              await startRecordingFlow();
            } catch (err) {
              showToast(String(err));
            }
          },
          onPauseToggle: async () => {
            try {
              recordingStatus =
                recordingStatus.state === 'recording'
                  ? await api.pauseRecording()
                  : await api.resumeRecording();
              renderApp();
            } catch (err) {
              showToast(String(err));
            }
          },
          onStopRecording: async () => {
            try {
              const outPath = await api.stopRecording();
              recordingStatus = {
                state: 'idle',
                elapsedMs: 0,
                outputPath: outPath,
                hardwareEncoder: false,
              };
              showToast(`Saved MP4: ${outPath}`);
              renderApp();
            } catch (err) {
              showToast(String(err));
            }
          },
          onOpenSettingsPro: () => {
            activeTab = 'settings';
            renderApp();
          },
          onToast: showToast,
        },
      );
    } else if (activeTab === 'decks') {
      renderDecksTab(
        mount,
        { decks, selectedDeckId, selectedCardId, settings, entitlements },
        {
          onSelectDeck: (deckId) => {
            selectedDeckId = deckId;
            const d = decks.find((x) => x.deckId === deckId);
            selectedCardId = d?.cards[0]?.id ?? '';
            renderApp();
          },
          onSelectCard: (cardId) => {
            selectedCardId = cardId;
            renderApp();
          },
          onDecksChanged: (nextDecks, deckId, cardId) => {
            decks = nextDecks;
            if (deckId !== undefined) selectedDeckId = deckId;
            if (cardId !== undefined) selectedCardId = cardId;
            void emitSync(SYNC_EVENTS.DECKS_UPDATED, nextDecks);
            renderApp();
          },
          onPopCardLive: async (card: CalloutCard) => {
            if (!overlayArmed) {
              const res = await api.armOverlay(captureConfig.monitorId);
              overlayArmed = res.armed;
              affinityStatus = res.affinityStatus;
              await new Promise((r) => setTimeout(r, 320));
            }
            await emitSync(SYNC_EVENTS.CALLOUT_SHOW, card);
            showToast('Popped callout card live on stage!');
            renderApp();
          },
          onToast: showToast,
        },
      );
    } else if (activeTab === 'phone_cam') {
      renderPhoneCamTab(
        mount,
        {
          settings,
          activeSubTab: camSubTab,
          session: phoneSession,
          phoneStatus,
          usbDevices,
          webcams,
        },
        {
          onSubTabChange: async (mode) => {
            camSubTab = mode;
            if (mode === 'system') await refreshWebcams();
            if (mode === 'usb_bridge') await refreshUsb();
            renderApp();
          },
          onUpdateSettings: updateSettings,
          onSessionChanged: (nextSession) => {
            phoneSession = nextSession;
            if (!nextSession) {
              phoneStatus = {
                connected: false,
                mode: null,
                deviceLabel: null,
                nativeStream: false,
                viewerWsUrl: null,
              };
            }
            renderApp();
          },
          onRefreshUsb: async () => {
            await refreshUsb();
            renderApp();
          },
          onRefreshWebcams: async () => {
            await refreshWebcams();
            renderApp();
          },
          onToast: showToast,
        },
      );
    } else {
      renderSettingsTab(
        mount,
        { settings, entitlements },
        {
          onUpdateSettings: updateSettings,
          onResetSettings: async () => {
            const reset = await api.resetSettings();
            settings = reset;
            await emitSync(SYNC_EVENTS.SETTINGS_UPDATED, reset);
            showToast('Reset configurable settings to defaults');
            renderApp();
          },
          onEntitlementsChanged: (nextEnt, nextSettings) => {
            entitlements = nextEnt;
            settings = nextSettings;
            void emitSync(SYNC_EVENTS.ENTITLEMENTS_UPDATED, nextEnt);
            void emitSync(SYNC_EVENTS.SETTINGS_UPDATED, nextSettings);
            renderApp();
          },
          onToast: showToast,
        },
      );
    }
  };

  // Subscribe to live Rust & cross-window events
  await listenEvent<OverlayStatePayload>(RUST_EVENTS.OVERLAY_STATE, (payload) => {
    overlayArmed = payload.armed;
    affinityStatus = payload.affinityStatus;
    renderApp();
  });

  await listenEvent<RecordingStatusPayload>(RUST_EVENTS.RECORDING_STATUS, (payload) => {
    recordingStatus = payload;
    if (activeTab === 'home') renderApp();
  });

  await listenEvent<PhoneCamStatusPayload>(RUST_EVENTS.PHONE_CAM_STATUS, (payload) => {
    phoneStatus = payload;
    if (phoneSession) {
      phoneSession = { ...phoneSession, phoneConnected: payload.connected };
    }
    if (activeTab === 'phone_cam') renderApp();
  });

  await listenEvent<CropRect>(SYNC_EVENTS.REGION_SELECTED, (crop) => {
    captureConfig = { ...captureConfig, targetMode: 'region', customRegion: crop };
    showToast(`Region selected: ${crop.width} × ${crop.height} px`);
    if (activeTab === 'home') renderApp();
  });

  await listenEvent<AppSettings>(SYNC_EVENTS.SETTINGS_UPDATED, (next) => {
    settings = next;
    if (activeTab === 'home' || activeTab === 'settings') renderApp();
  });

  await listenEvent<TrayActionPayload>(RUST_EVENTS.TRAY_ACTION, async (ev) => {
    if (ev.action === 'phone_camera_qr') {
      activeTab = 'phone_cam';
      camSubTab = 'wifi_qr';
      await refreshWebcams();
      renderApp();
    } else if (ev.action === 'toggle_record' && !overlayArmed) {
      if (recordingStatus.state === 'idle') {
        try {
          await startRecordingFlow();
        } catch (err) {
          showToast(String(err));
        }
      } else {
        await api.stopRecording().catch(() => {});
      }
    }
  });

  renderApp();
}

void bootstrapDashboard();
