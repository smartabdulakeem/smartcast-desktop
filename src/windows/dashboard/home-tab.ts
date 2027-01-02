import type {
  AppSettings,
  AudioMode,
  BitratePreset,
  CaptureTargetMode,
  HoldToDrawKey,
  ProEntitlements,
  ReactContentFit,
  ReactLayout,
  StudioMode,
  VideoResolution,
} from '../../core/types';
import {
  api,
  emitSync,
  escapeHtml,
  formatDurationMs,
  SYNC_EVENTS,
  type AffinityStatus,
  type AudioDeviceInfo,
  type CaptureConfigSync,
  type HotkeyBinding,
  type MonitorInfo,
  type RecordingStatusPayload,
  type WindowTargetInfo,
} from '../../shared/ipc';

export interface HomeTabState {
  settings: AppSettings;
  entitlements: ProEntitlements;
  overlayArmed: boolean;
  affinityStatus: AffinityStatus;
  monitors: MonitorInfo[];
  windows: WindowTargetInfo[];
  audioDevices: AudioDeviceInfo[];
  hotkeys: HotkeyBinding[];
  recordingStatus: RecordingStatusPayload;
  captureConfig: CaptureConfigSync;
}

export interface HomeTabCallbacks {
  onUpdateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  onSelectStudioMode: (mode: StudioMode) => Promise<void>;
  onSelectReactLayout: (layout: ReactLayout) => Promise<void>;
  onUpdateCaptureConfig: (next: CaptureConfigSync) => void;
  onRefreshDevices: () => Promise<void>;
  onArmToggle: () => Promise<void>;
  onPickRegion: () => Promise<void>;
  onStartRecording: () => Promise<void>;
  onPauseToggle: () => Promise<void>;
  onStopRecording: () => Promise<void>;
  onOpenSettingsPro: () => void;
  onToast: (msg: string) => void;
}

function formatHoldKeyLabel(key: HoldToDrawKey): string {
  switch (key) {
    case 'shift':
      return 'Shift';
    case 'alt':
      return 'Alt';
    case 'alt_shift':
      return 'Alt+Shift';
    case 'off':
      return 'Off';
  }
}

const HOTKEY_LABELS: Record<string, string> = {
  toggle_record: 'Start / Stop Recording',
  toggle_pause: 'Pause / Resume Recording',
  toggle_draw: 'Toggle Annotation Draw Mode',
  open_live_writer: 'Open / Close Live Writer',
  toggle_camera: 'Show / Hide Presenter Camera',
  toggle_camera_half_screen: 'Toggle Camera Half-Screen (Pro)',
  clear_annotations: 'Clear All Screen Drawings',
  next_deck_card: 'Pop Next Deck Card',
  prev_deck_card: 'Pop Previous Deck Card',
};

export function renderHomeTab(
  container: HTMLElement,
  state: HomeTabState,
  cb: HomeTabCallbacks,
): void {
  const { settings, entitlements, overlayArmed, affinityStatus, recordingStatus, captureConfig } = state;
  const isRec = recordingStatus.state === 'recording';
  const isPaused = recordingStatus.state === 'paused';
  const isRecordingActive = isRec || isPaused;
  const isReactMode = settings.studioMode === 'react_podcast' && entitlements.canUseReactionCamera;
  const isReactSplit = isReactMode && settings.reactLayout !== 'overlay_pip';
  const reactProLocked = !entitlements.canUseReactionCamera;
  const holdKeyText = formatHoldKeyLabel(settings.holdToDrawKey);
  const splitPct = Math.round((settings.reactSplitFraction || 0.5) * 100);

  const affinityBadge =
    affinityStatus.status === 'excluded_from_capture'
      ? `<span class="sc-badge sc-badge-ok">✓ Invisible HUD Active (WDA_EXCLUDEFROMCAPTURE)</span>`
      : `<span class="sc-badge sc-badge-pro">⚠ Fallback Auto-Hide Mode</span>`;

  container.innerHTML = `
    <div style="display:flex;flex-direction:column;gap:16px;">
      <!-- Hero Arm/Record Strip -->
      <div class="sc-card" style="background:linear-gradient(135deg, rgba(30,41,59,0.92), rgba(15,23,42,0.96));border-color:rgba(129,140,248,0.3);">
        <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:14px;">
          <div>
            <div style="display:flex;align-items:center;gap:8px;margin-bottom:6px;">
              <h2 style="margin:0;font-size:18px;">Presenter Studio</h2>
              <span class="sc-badge ${overlayArmed ? 'sc-badge-ok' : ''}">
                ${overlayArmed ? '● Overlay Armed' : '○ Overlay Disarmed'}
              </span>
              ${overlayArmed ? affinityBadge : ''}
            </div>
            <div class="sc-muted">
              Arm the invisible 2-window overlay to draw, pop Arabic/English callouts, and show your camera live while recording clean video.
            </div>
          </div>

          <div style="display:flex;flex-wrap:wrap;gap:10px;align-items:center;">
            <button type="button" id="home-arm-btn" class="sc-btn ${overlayArmed ? 'sc-btn-danger' : 'sc-btn-primary'}" style="padding:11px 20px;font-size:14px;">
              ${overlayArmed ? '⏹ Disarm Presenter Overlay' : '🚀 Arm Presenter Overlay'}
            </button>

            ${
              !isRecordingActive
                ? `<button type="button" id="home-rec-start" class="sc-btn sc-btn-ok" style="padding:11px 18px;font-size:14px;">● Start Recording</button>`
                : `
                  <button type="button" id="home-rec-pause" class="sc-btn sc-btn-gold" style="padding:11px 14px;">
                    ${isPaused ? '▶ Resume' : '⏸ Pause'}
                  </button>
                  <button type="button" id="home-rec-stop" class="sc-btn sc-btn-danger" style="padding:11px 16px;">
                    ■ Stop (${formatDurationMs(recordingStatus.elapsedMs)})
                  </button>
                `
            }
          </div>
        </div>

        <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px;margin-top:12px;padding-top:12px;border-top:1px solid var(--border-subtle);">
          <div style="font-size:12px;color:var(--text-secondary);">
            ${
              isRecordingActive
                ? `<strong style="color:${isPaused ? '#fcd34d' : '#fca5a5'};">${
                    isPaused ? 'PAUSED' : 'RECORDING'
                  }</strong> · ${formatDurationMs(recordingStatus.elapsedMs)} · ${
                    recordingStatus.hardwareEncoder ? 'Hardware H.264 GPU' : 'Software H.264'
                  }`
                : recordingStatus.outputPath
                  ? `Last saved: <code style="font-family:var(--font-mono);font-size:11px;color:#a5b4fc;">${escapeHtml(recordingStatus.outputPath)}</code>`
                  : 'Ready to record clean MP4 (H.264 + AAC) straight to your Videos\\SmartCast folder.'
            }
          </div>
          <button type="button" id="home-open-folder" class="sc-btn sc-btn-sm">
            📂 Open Recordings Folder
          </button>
        </div>
      </div>

      <!-- Studio Mode Switcher: Tutorial vs React / Podcast -->
      <div class="sc-card">
        <div class="sc-card-title">
          <span>Studio Mode</span>
          <span class="sc-muted">${
            isRecordingActive
              ? 'Studio mode & aspect ratio locked while recording (Swap & Ratio stay live!)'
              : 'Choose between teaching tutorials or split-screen social/podcast reactions'
          }</span>
        </div>

        <div class="sc-grid-2" style="margin-bottom:${isReactMode ? '12px' : '0'};">
          <button
            type="button"
            data-studio-mode="tutorial"
            class="sc-btn ${!isReactMode ? 'sc-btn-primary' : ''}"
            ${isRecordingActive ? 'disabled' : ''}
            style="padding:12px 14px;flex-direction:column;align-items:flex-start;text-align:left;white-space:normal;gap:4px;"
          >
            <div style="display:flex;align-items:center;justify-content:space-between;width:100%;">
              <span style="font-size:14px;font-weight:800;">🎓 Tutorial Mode</span>
              <span class="sc-badge sc-badge-ok" style="font-size:10px;">Free</span>
            </div>
            <span style="font-size:11px;opacity:0.86;font-weight:500;">
              App-Locked or Full Desktop teaching with 13-tool annotations, Arabic/English callouts & floating camera bubble.
            </span>
          </button>

          <button
            type="button"
            data-studio-mode="react_podcast"
            class="sc-btn ${isReactMode ? 'sc-btn-primary' : ''}"
            ${isRecordingActive ? 'disabled' : ''}
            style="padding:12px 14px;flex-direction:column;align-items:flex-start;text-align:left;white-space:normal;gap:4px;${
              reactProLocked ? 'border-style:dashed;border-color:rgba(245,158,11,0.55);' : ''
            }"
          >
            <div style="display:flex;align-items:center;justify-content:space-between;width:100%;">
              <span style="font-size:14px;font-weight:800;">🎙️ React / Podcast Mode</span>
              <span class="sc-badge sc-badge-pro" style="font-size:10px;">${reactProLocked ? '★ Pro' : '★ Pro Active'}</span>
            </div>
            <span style="font-size:11px;opacity:0.86;font-weight:500;">
              Non-overlapping Side-by-Side (16:9 YouTube/Podcast) or Stacked (9:16 Reels/TikTok/Shorts) split-screen studio.
            </span>
          </button>
        </div>

        ${
          isReactMode
            ? `
              <div style="padding:12px;border-radius:12px;background:rgba(7,11,22,0.72);border:1px solid rgba(129,140,248,0.28);display:flex;flex-direction:column;gap:10px;">
                <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
                  <div style="display:flex;gap:6px;flex-wrap:wrap;">
                    ${(
                      [
                        ['side_by_side', '▥ Side-by-Side (16:9)'],
                        ['stacked_vertical', '▤ Stacked Top/Bottom (9:16)'],
                        ['overlay_pip', '▣ Overlay PiP'],
                      ] as [ReactLayout, string][]
                    )
                      .map(
                        ([id, label]) => `
                        <button type="button" class="sc-btn sc-btn-sm ${settings.reactLayout === id ? 'sc-btn-primary' : ''}" data-react-layout="${id}" ${isRecordingActive ? 'disabled' : ''}>
                          ${label}
                        </button>`,
                      )
                      .join('')}
                  </div>
                  ${
                    isReactSplit
                      ? `<button type="button" id="home-react-swap" class="sc-btn sc-btn-sm ${settings.reactSwapPanes ? 'sc-btn-gold' : ''}">
                           ⇄ ${
                             settings.reactLayout === 'stacked_vertical'
                               ? settings.reactSwapPanes
                                 ? 'You Top / Video Bottom'
                                 : 'Video Top / You Bottom'
                               : settings.reactSwapPanes
                                 ? 'You Left / Video Right'
                                 : 'Video Left / You Right'
                           }
                         </button>`
                      : ''
                  }
                </div>

                ${
                  isReactSplit
                    ? `
                      <div style="display:flex;flex-wrap:wrap;align-items:center;gap:14px;">
                        <div style="flex:1;min-width:210px;">
                          <label class="sc-label" style="margin-bottom:4px;">
                            <span>Split Ratio (Live)</span>
                            <span id="home-react-ratio-val">Video ${splitPct}% · Camera ${100 - splitPct}%</span>
                          </label>
                          <input type="range" id="home-react-ratio" min="0.30" max="0.70" step="0.05" value="${settings.reactSplitFraction}" style="width:100%;" />
                        </div>

                        <div style="display:flex;align-items:center;gap:6px;">
                          <span class="sc-muted">Video Framing:</span>
                          <button type="button" data-react-fit="fit" class="sc-btn sc-btn-xs ${settings.reactContentFit === 'fit' ? 'sc-btn-primary' : ''}">Fit Full Video</button>
                          <button type="button" data-react-fit="fill" class="sc-btn sc-btn-xs ${settings.reactContentFit === 'fill' ? 'sc-btn-primary' : ''}">Fill Pane</button>
                        </div>
                      </div>
                      <div class="sc-muted">
                        Your floating camera stays hidden on your desktop so nothing covers the video you're watching — check your live framing in the invisible HUD mini-preview!
                      </div>
                    `
                    : `<div class="sc-muted">Overlay PiP floats your large corner camera directly over the video target using standard screen dimensions.</div>`
                }
              </div>
            `
            : ''
        }
      </div>

      <div class="sc-grid-2">
        <!-- Capture Target Card -->
        <div class="sc-card">
          <div class="sc-card-title">
            <span>Capture Target</span>
            <button type="button" id="home-refresh-targets" class="sc-btn sc-btn-xs">↻ Refresh</button>
          </div>

          <div style="display:flex;gap:6px;margin-bottom:12px;">
            ${(
              [
                ['monitor', '🖥 Full Desktop'],
                ['window', '🔒 App-Locked'],
                ['region', '✂ Custom Region'],
              ] as [CaptureTargetMode, string][]
            )
              .map(
                ([m, label]) => `
                <button type="button" class="sc-btn sc-btn-sm ${captureConfig.targetMode === m ? 'sc-btn-primary' : ''}" data-home-cap="${m}" style="flex:1;">
                  ${label}
                </button>`,
              )
              .join('')}
          </div>

          <div class="sc-field">
            <label class="sc-label">Target Display Monitor</label>
            <select id="home-monitor-sel" class="sc-select">
              ${state.monitors
                .map(
                  (m) =>
                    `<option value="${escapeHtml(m.id)}" ${
                      captureConfig.monitorId === m.id ? 'selected' : ''
                    }>${escapeHtml(m.name)} — ${m.width}×${m.height} (${Math.round(m.scaleFactor * 100)}%)</option>`,
                )
                .join('')}
            </select>
          </div>

          ${
            captureConfig.targetMode === 'window'
              ? `
                <div class="sc-field">
                  <label class="sc-label">App-Locked Target Window (stays locked inside this app)</label>
                  <select id="home-window-sel" class="sc-select">
                    <option value="">Select an open application window…</option>
                    ${state.windows
                      .map(
                        (w) =>
                          `<option value="${w.hwnd}" ${
                            captureConfig.windowHwnd === w.hwnd ? 'selected' : ''
                          }>${escapeHtml(w.title.slice(0, 56))} (${escapeHtml(w.processName)})</option>`,
                      )
                      .join('')}
                  </select>
                </div>
                <div style="padding:7px 10px;border-radius:8px;background:rgba(16,185,129,0.1);border:1px solid rgba(16,185,129,0.3);font-size:11px;color:#a7f3d0;">
                  🔒 <strong>True App-Locked Capture:</strong> Switching to WhatsApp, Explorer, or other apps while recording will <strong>never</strong> appear in your video.
                </div>
              `
              : captureConfig.targetMode === 'region'
                ? `
                  <div class="sc-field">
                    <label class="sc-label">Selected Custom Crop Region</label>
                    <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:9px 12px;border-radius:8px;background:rgba(7,11,22,0.7);border:1px solid var(--border-subtle);">
                      <span style="font-size:12px;">
                        ${
                          captureConfig.customRegion
                            ? `${captureConfig.customRegion.width} × ${captureConfig.customRegion.height} px @ (${captureConfig.customRegion.x}, ${captureConfig.customRegion.y})`
                            : 'No custom region picked yet (defaults to full monitor).'
                        }
                      </span>
                      <button type="button" id="home-pick-region" class="sc-btn sc-btn-xs sc-btn-primary">✂ Pick on Screen</button>
                    </div>
                  </div>
                `
                : `<div class="sc-muted">Captures the full selected desktop monitor — switching across multiple apps is recorded seamlessly.</div>`
          }
        </div>

        <!-- Quality & Audio Routing Card -->
        <div class="sc-card">
          <div class="sc-card-title">
            <span>Video Quality & Audio Routing</span>
            <span class="sc-badge sc-badge-ok">100% Free</span>
          </div>

          <div class="sc-grid-3" style="margin-bottom:12px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Resolution</label>
              <select id="home-res" class="sc-select">
                <option value="p720" ${settings.videoResolution === 'p720' ? 'selected' : ''}>720p HD</option>
                <option value="p1080" ${settings.videoResolution === 'p1080' ? 'selected' : ''}>1080p FHD</option>
                <option value="native" ${settings.videoResolution === 'native' ? 'selected' : ''}>Native</option>
              </select>
            </div>

            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Frame Rate</label>
              <select id="home-fps" class="sc-select">
                <option value="30" ${settings.videoFps === 30 ? 'selected' : ''}>30 FPS</option>
                <option value="60" ${settings.videoFps === 60 ? 'selected' : ''}>60 FPS</option>
              </select>
            </div>

            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Bitrate</label>
              <select id="home-bitrate" class="sc-select">
                <option value="light" ${settings.bitratePreset === 'light' ? 'selected' : ''}>Light</option>
                <option value="balanced" ${settings.bitratePreset === 'balanced' ? 'selected' : ''}>Balanced</option>
                <option value="crisp" ${settings.bitratePreset === 'crisp' ? 'selected' : ''}>Crisp</option>
              </select>
            </div>
          </div>

          <div class="sc-field">
            <label class="sc-label">Audio Mix Mode (WASAPI)</label>
            <select id="home-audio-mode" class="sc-select">
              <option value="mic_internal_sfx" ${settings.audioMode === 'mic_internal_sfx' ? 'selected' : ''}>Mic + Desktop Audio + Pop SFX</option>
              <option value="mic_sfx" ${settings.audioMode === 'mic_sfx' ? 'selected' : ''}>Mic + Pop SFX Only</option>
              <option value="mic_only" ${settings.audioMode === 'mic_only' ? 'selected' : ''}>Microphone Only</option>
              <option value="internal_only" ${settings.audioMode === 'internal_only' ? 'selected' : ''}>Desktop Audio Only</option>
              <option value="mute" ${settings.audioMode === 'mute' ? 'selected' : ''}>Mute (Silent Video)</option>
            </select>
          </div>

          <div class="sc-field">
            <label class="sc-label">Microphone Input</label>
            <select id="home-mic-sel" class="sc-select">
              <option value="" ${!settings.selectedMicDeviceId ? 'selected' : ''}>Windows Default Microphone</option>
              ${state.audioDevices
                .map(
                  (d) =>
                    `<option value="${escapeHtml(d.id)}" ${
                      settings.selectedMicDeviceId === d.id ? 'selected' : ''
                    }>${escapeHtml(d.name)}${d.isDefault ? ' (Default)' : ''}</option>`,
                )
                .join('')}
            </select>
          </div>
        </div>
      </div>

      <!-- Global Hotkeys Cheatsheet -->
      <div class="sc-card">
        <div class="sc-card-title">
          <span>Global Presenter Hotkeys</span>
          <span class="sc-muted">${
            settings.holdToDrawKey === 'off'
              ? 'Active whenever Overlay is Armed · Hold-to-Draw key is Off (customize in Settings)'
              : settings.drawTriggerMode === 'hold_key_while_draw_on'
                ? `Draw ON + Hold <code>${escapeHtml(holdKeyText)}</code> to draw with 0% text selection (customize in Settings)`
                : `Draw ON locks screen · Hold <code>${escapeHtml(holdKeyText)}</code> to quick-draw anytime (customize in Settings)`
          }</span>
        </div>
        <div style="display:grid;grid-template-columns:repeat(auto-fill, minmax(230px, 1fr));gap:8px;">
          ${state.hotkeys
            .map(
              (hk) => `
              <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 10px;border-radius:8px;background:rgba(7,11,22,0.65);border:1px solid var(--border-subtle);font-size:12px;">
                <span style="color:var(--text-secondary);">${escapeHtml(HOTKEY_LABELS[hk.action] ?? hk.action)}</span>
                <kbd style="font-family:var(--font-mono);font-size:11px;padding:2px 7px;border-radius:6px;background:rgba(99,102,241,0.22);border:1px solid rgba(129,140,248,0.35);color:#e0e7ff;">${escapeHtml(hk.label)}</kbd>
              </div>`,
            )
            .join('')}
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 10px;border-radius:8px;background:rgba(7,11,22,0.65);border:1px solid var(--border-subtle);font-size:12px;">
            <span style="color:var(--text-secondary);">Reopen / Focus Dashboard</span>
            <kbd style="font-family:var(--font-mono);font-size:11px;padding:2px 7px;border-radius:6px;background:rgba(99,102,241,0.22);border:1px solid rgba(129,140,248,0.35);color:#e0e7ff;">Ctrl+Shift+M</kbd>
          </div>
        </div>
      </div>
    </div>
  `;

  // Wire Studio Mode & React Layout controls
  container.querySelectorAll<HTMLButtonElement>('[data-studio-mode]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const mode = btn.dataset.studioMode as StudioMode;
      if (mode === 'react_podcast' && !entitlements.canUseReactionCamera) {
        cb.onToast('React / Podcast Mode requires SmartCast Pro (or 3-Day Free Trial).');
        cb.onOpenSettingsPro();
        return;
      }
      void cb.onSelectStudioMode(mode);
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-react-layout]').forEach((btn) => {
    btn.addEventListener('click', () => {
      void cb.onSelectReactLayout(btn.dataset.reactLayout as ReactLayout);
    });
  });

  container.querySelector('#home-react-swap')?.addEventListener('click', () => {
    void cb.onUpdateSettings({ reactSwapPanes: !settings.reactSwapPanes });
  });

  const reactRatioInput = container.querySelector<HTMLInputElement>('#home-react-ratio');
  const reactRatioVal = container.querySelector<HTMLElement>('#home-react-ratio-val');
  reactRatioInput?.addEventListener('input', () => {
    if (reactRatioVal) {
      const p = Math.round(Number(reactRatioInput.value) * 100);
      reactRatioVal.textContent = `Video ${p}% · Camera ${100 - p}%`;
    }
  });
  reactRatioInput?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      reactSplitFraction: Number((e.target as HTMLInputElement).value),
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-react-fit]').forEach((btn) => {
    btn.addEventListener('click', () => {
      void cb.onUpdateSettings({
        reactContentFit: btn.dataset.reactFit as ReactContentFit,
      });
    });
  });

  // Wire events
  container.querySelector('#home-arm-btn')?.addEventListener('click', () => void cb.onArmToggle());
  container
    .querySelector('#home-rec-start')
    ?.addEventListener('click', () => void cb.onStartRecording());
  container
    .querySelector('#home-rec-pause')
    ?.addEventListener('click', () => void cb.onPauseToggle());
  container
    .querySelector('#home-rec-stop')
    ?.addEventListener('click', () => void cb.onStopRecording());

  container.querySelector('#home-open-folder')?.addEventListener('click', async () => {
    try {
      const dir = await api.openRecordingsFolder();
      cb.onToast(`Opened ${dir}`);
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#home-refresh-targets')?.addEventListener('click', () => {
    void cb.onRefreshDevices();
  });

  container.querySelectorAll<HTMLButtonElement>('[data-home-cap]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const mode = btn.dataset.homeCap as CaptureTargetMode;
      const nextCfg: CaptureConfigSync = { ...captureConfig, targetMode: mode };
      cb.onUpdateCaptureConfig(nextCfg);
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, nextCfg);
      void cb.onUpdateSettings({ captureTargetMode: mode });
    });
  });

  container
    .querySelector<HTMLSelectElement>('#home-monitor-sel')
    ?.addEventListener('change', (e) => {
      const monitorId = (e.target as HTMLSelectElement).value || null;
      const nextCfg: CaptureConfigSync = { ...captureConfig, monitorId };
      cb.onUpdateCaptureConfig(nextCfg);
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, nextCfg);
    });

  container
    .querySelector<HTMLSelectElement>('#home-window-sel')
    ?.addEventListener('change', (e) => {
      const val = (e.target as HTMLSelectElement).value;
      const nextCfg: CaptureConfigSync = {
        ...captureConfig,
        windowHwnd: val ? Number(val) : null,
      };
      cb.onUpdateCaptureConfig(nextCfg);
      void emitSync(SYNC_EVENTS.CAPTURE_CONFIG, nextCfg);
    });

  container.querySelector('#home-pick-region')?.addEventListener('click', () => {
    void cb.onPickRegion();
  });

  container
    .querySelector<HTMLSelectElement>('#home-res')
    ?.addEventListener('change', (e) => {
      void cb.onUpdateSettings({
        videoResolution: (e.target as HTMLSelectElement).value as VideoResolution,
      });
    });

  container
    .querySelector<HTMLSelectElement>('#home-fps')
    ?.addEventListener('change', (e) => {
      void cb.onUpdateSettings({
        videoFps: Number((e.target as HTMLSelectElement).value),
      });
    });

  container
    .querySelector<HTMLSelectElement>('#home-bitrate')
    ?.addEventListener('change', (e) => {
      void cb.onUpdateSettings({
        bitratePreset: (e.target as HTMLSelectElement).value as BitratePreset,
      });
    });

  container
    .querySelector<HTMLSelectElement>('#home-audio-mode')
    ?.addEventListener('change', (e) => {
      void cb.onUpdateSettings({
        audioMode: (e.target as HTMLSelectElement).value as AudioMode,
      });
    });

  container
    .querySelector<HTMLSelectElement>('#home-mic-sel')
    ?.addEventListener('change', (e) => {
      void cb.onUpdateSettings({
        selectedMicDeviceId: (e.target as HTMLSelectElement).value,
      });
    });
}
