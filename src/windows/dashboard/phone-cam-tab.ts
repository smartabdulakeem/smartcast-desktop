import type { AppSettings, CameraSourceMode } from '../../core/types';
import {
  api,
  emitSync,
  escapeHtml,
  SYNC_EVENTS,
  type AdbDeviceState,
  type PhoneCamStatusPayload,
  type PhoneSessionInfo,
  type UsbAndroidDevicesResult,
} from '../../shared/ipc';

export interface PhoneCamTabState {
  settings: AppSettings;
  activeSubTab: CameraSourceMode;
  session: PhoneSessionInfo | null;
  phoneStatus: PhoneCamStatusPayload;
  usbDevices: UsbAndroidDevicesResult | null;
  webcams: MediaDeviceInfo[];
}

export interface PhoneCamTabCallbacks {
  onSubTabChange: (mode: CameraSourceMode) => void;
  onUpdateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  onSessionChanged: (session: PhoneSessionInfo | null) => void;
  onRefreshUsb: () => Promise<void>;
  onRefreshWebcams: () => Promise<void>;
  onToast: (msg: string) => void;
}

let activePreviewStream: MediaStream | null = null;

export function stopDashboardWebcamPreview(): void {
  if (activePreviewStream) {
    activePreviewStream.getTracks().forEach((t) => t.stop());
    activePreviewStream = null;
  }
}

function formatAdbState(state: AdbDeviceState): { label: string; cls: string; hint: string } {
  if (state === 'device') {
    return { label: 'Ready', cls: 'sc-badge-ok', hint: 'Ready for 1-click USB camera bridge.' };
  }
  if (state === 'unauthorized') {
    return {
      label: 'Unauthorized',
      cls: 'sc-badge-pro',
      hint: 'Unlock phone and tap "Allow USB debugging".',
    };
  }
  if (state === 'offline') {
    return {
      label: 'Offline',
      cls: 'sc-badge-danger',
      hint: 'Unplug and reconnect USB cable.',
    };
  }
  return { label: state.other, cls: '', hint: 'Check USB debugging on your Android device.' };
}

export function renderPhoneCamTab(
  container: HTMLElement,
  state: PhoneCamTabState,
  cb: PhoneCamTabCallbacks,
): void {
  stopDashboardWebcamPreview();
  const { settings, activeSubTab, session, phoneStatus, usbDevices, webcams } = state;

  const isWifiActive = session?.mode === 'wifi_qr';
  const isUsbActive = session?.mode === 'usb_bridge';

  container.innerHTML = `
    <div style="display:flex;flex-direction:column;gap:16px;">
      <div class="sc-card">
        <div class="sc-card-title">
          <span>Camera Source & Phone Camera Bridges</span>
          <span class="sc-badge sc-badge-ok">All 3 Sources 100% Free</span>
        </div>
        <div class="sc-muted" style="margin-bottom:12px;">
          Use any PC/Virtual webcam (OBS, DroidCam, Iriun), pair any Android/iOS phone wirelessly via QR code, or connect an Android phone over USB with zero Wi-Fi lag.
        </div>

        <div style="display:flex;gap:8px;">
          <button type="button" data-cam-sub="system" class="sc-btn ${activeSubTab === 'system' ? 'sc-btn-primary' : ''}" style="flex:1;">
            📷 System / Virtual Webcams ${settings.cameraSourceMode === 'system' ? '✓' : ''}
          </button>
          <button type="button" data-cam-sub="wifi_qr" class="sc-btn ${activeSubTab === 'wifi_qr' ? 'sc-btn-primary' : ''}" style="flex:1;">
            📶 Wi-Fi / Hotspot QR ${settings.cameraSourceMode === 'wifi_qr' ? '✓' : ''}
          </button>
          <button type="button" data-cam-sub="usb_bridge" class="sc-btn ${activeSubTab === 'usb_bridge' ? 'sc-btn-primary' : ''}" style="flex:1;">
            🔌 Wired USB Android Bridge ${settings.cameraSourceMode === 'usb_bridge' ? '✓' : ''}
          </button>
        </div>
      </div>

      ${
        activeSubTab === 'system'
          ? `
            <div class="sc-grid-2">
              <div class="sc-card">
                <div class="sc-card-title">
                  <span>System & Virtual Webcams</span>
                  <button type="button" id="cam-refresh-webcams" class="sc-btn sc-btn-xs">↻ Refresh</button>
                </div>
                <div class="sc-field">
                  <label class="sc-label">Select Camera Device</label>
                  <select id="cam-device-sel" class="sc-select">
                    <option value="">System Default Webcam</option>
                    ${webcams
                      .map(
                        (d, idx) =>
                          `<option value="${escapeHtml(d.deviceId)}" ${
                            settings.selectedCameraDeviceId === d.deviceId ? 'selected' : ''
                          }>${escapeHtml(d.label || `Camera ${idx + 1}`)}</option>`,
                      )
                      .join('')}
                  </select>
                </div>
                <div style="display:flex;gap:8px;margin-top:10px;">
                  <button type="button" id="cam-use-system" class="sc-btn sc-btn-primary">Use This Webcam Live</button>
                  <button type="button" id="cam-test-preview" class="sc-btn">▶ Test Preview</button>
                </div>
              </div>

              <div class="sc-card" style="display:flex;flex-direction:column;align-items:center;justify-content:center;min-height:240px;">
                <video id="cam-preview-video" autoplay playsinline muted style="width:100%;max-height:220px;border-radius:12px;background:#020617;object-fit:cover;display:none;"></video>
                <div id="cam-preview-placeholder" class="sc-muted" style="text-align:center;">
                  Click <strong>Test Preview</strong> to verify your webcam before arming the overlay.<br/>
                  (Preview releases automatically when you switch tabs.)
                </div>
              </div>
            </div>
          `
          : activeSubTab === 'wifi_qr'
            ? `
              <div class="sc-grid-2">
                <div class="sc-card" style="display:flex;flex-direction:column;gap:12px;">
                  <div class="sc-card-title" style="margin-bottom:0;">
                    <span>Wi-Fi / Phone Hotspot QR Link</span>
                    <span class="sc-badge ${phoneStatus.connected && phoneStatus.mode === 'wifi_qr' ? 'sc-badge-ok' : ''}">
                      ${phoneStatus.connected && phoneStatus.mode === 'wifi_qr' ? `● Connected (${escapeHtml(phoneStatus.deviceLabel ?? (phoneStatus.nativeStream ? 'SmartCast Android' : 'Phone'))})` : isWifiActive ? '⏳ Waiting for scan…' : 'Stopped'}
                    </span>
                  </div>

                  <div style="display:flex;flex-direction:column;gap:8px;">
                    <div style="padding:9px 11px;border-radius:10px;background:rgba(16,185,129,0.12);border:1px solid rgba(16,185,129,0.34);font-size:12px;color:#d1fae5;line-height:1.45;">
                      <strong>★ Recommended (Android — Zero Browser Warnings):</strong><br/>
                      Open <strong>SmartCast Android → Use as PC Camera → Scan QR</strong>. Connects natively over Wi-Fi or your Phone's Hotspot with <strong>no certificate warning</strong> and <strong>no Android overlay-bubble block</strong>.
                    </div>
                    <div style="padding:8px 10px;border-radius:8px;background:rgba(245,158,11,0.1);border:1px solid rgba(245,158,11,0.28);font-size:12px;color:#fde68a;line-height:1.45;">
                      <strong>iPhone / Browser Fallback:</strong> Scan with your phone camera app, tap <strong>Advanced → Proceed</strong> once on the local HTTPS prompt. On Android Chrome, close any floating bubbles/overlays if Chrome blocks camera permission.
                    </div>
                  </div>

                  <div style="display:flex;flex-wrap:wrap;gap:8px;">
                    ${
                      !isWifiActive
                        ? `<button type="button" id="wifi-start-btn" class="sc-btn sc-btn-primary">▶ Start Wi-Fi QR Bridge</button>`
                        : `
                          <button type="button" id="wifi-rotate-btn" class="sc-btn">🔄 Rotate Token</button>
                          <button type="button" id="wifi-stop-btn" class="sc-btn sc-btn-danger">■ Stop Bridge</button>
                        `
                    }
                  </div>

                  ${
                    isWifiActive && session
                      ? `
                        <div class="sc-field" style="margin-bottom:0;">
                          <label class="sc-label">Direct Local Link</label>
                          <div style="display:flex;gap:6px;">
                            <input type="text" readonly class="sc-input" value="${escapeHtml(session.url)}" style="font-family:var(--font-mono);font-size:11px;" />
                            <button type="button" id="wifi-copy-url" class="sc-btn sc-btn-sm">Copy</button>
                          </div>
                        </div>
                        <div style="padding:8px 10px;border-radius:8px;background:rgba(245,158,11,0.12);border:1px solid rgba(245,158,11,0.3);font-size:12px;color:#fde68a;">
                          First time on this local HTTPS link? Tap <strong>Advanced → Proceed</strong> once on your phone browser.
                        </div>
                      `
                      : ''
                  }
                </div>

                <div class="sc-card" style="display:flex;flex-direction:column;align-items:center;justify-content:center;min-height:260px;">
                  ${
                    isWifiActive && session
                      ? `
                        <div style="background:#ffffff;padding:14px;border-radius:16px;box-shadow:0 12px 30px rgba(0,0,0,0.45);width:210px;height:210px;display:flex;align-items:center;justify-content:center;">
                          ${session.qrSvg}
                        </div>
                        <div class="sc-muted" style="margin-top:10px;">Scan with your phone camera · LAN ${escapeHtml(session.lanIp ?? 'Local')}</div>
                      `
                      : `<div class="sc-muted" style="text-align:center;">Click <strong>Start Wi-Fi QR Bridge</strong> to generate a private 128-bit local QR code.</div>`
                  }
                </div>
              </div>
            `
            : `
              <div class="sc-card" style="display:flex;flex-direction:column;gap:12px;">
                <div class="sc-card-title" style="margin-bottom:0;">
                  <span>Wired USB Android Bridge (ADB Reverse · Zero Cert Warning)</span>
                  <div style="display:flex;gap:8px;align-items:center;">
                    <span class="sc-badge ${phoneStatus.connected && phoneStatus.mode === 'usb_bridge' ? 'sc-badge-ok' : ''}">
                      ${phoneStatus.connected && phoneStatus.mode === 'usb_bridge' ? `● Connected (${escapeHtml(phoneStatus.deviceLabel ?? 'Android')})` : isUsbActive ? '⏳ Waiting for phone browser…' : 'Idle'}
                    </span>
                    <button type="button" id="usb-refresh-btn" class="sc-btn sc-btn-xs">↻ Refresh ADB</button>
                  </div>
                </div>

                <div class="sc-muted">
                  Streams over local USB loopback (<code>127.0.0.1</code>) with ultra-low latency and zero TLS certificate warnings!
                </div>

                ${
                  !usbDevices
                    ? `<div class="sc-muted">Scanning for connected Android devices…</div>`
                    : !usbDevices.adbAvailable
                      ? `<div style="padding:10px 12px;border-radius:10px;background:rgba(245,158,11,0.12);border:1px solid rgba(245,158,11,0.32);font-size:12px;color:#fde68a;">
                           <strong>ADB not found.</strong> Install Android Platform Tools or place <code>adb.exe</code> in <code>%APPDATA%\\SmartCast\\tools\\</code>, then click Refresh.
                         </div>`
                      : usbDevices.devices.length === 0
                        ? `<div class="sc-muted" style="padding:10px 0;">No Android devices detected over USB. Connect a USB data cable and enable <strong>USB Debugging</strong> in Developer Options.</div>`
                        : `
                          <div style="display:flex;flex-direction:column;gap:8px;">
                            ${usbDevices.devices
                              .map((dev) => {
                                const info = formatAdbState(dev.state);
                                const isReady = dev.state === 'device';
                                return `
                                  <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;padding:10px 12px;border-radius:10px;background:rgba(7,11,22,0.7);border:1px solid var(--border-subtle);">
                                    <div>
                                      <div style="font-size:13px;font-weight:700;">
                                        ${escapeHtml(dev.model ?? 'Android Phone')}
                                        <span class="sc-muted" style="font-family:var(--font-mono);">(${escapeHtml(dev.serial)})</span>
                                      </div>
                                      <div class="sc-muted">${escapeHtml(info.hint)}</div>
                                    </div>
                                    <div style="display:flex;align-items:center;gap:8px;">
                                      <span class="sc-badge ${info.cls}">${escapeHtml(info.label)}</span>
                                      <button type="button" class="sc-btn sc-btn-sm sc-btn-primary" data-usb-start="${escapeHtml(dev.serial)}" ${isReady ? '' : 'disabled'}>
                                        🔌 Start USB Bridge
                                      </button>
                                    </div>
                                  </div>`;
                              })
                              .join('')}
                          </div>
                        `
                }

                ${
                  isUsbActive && session
                    ? `
                      <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:10px 12px;border-radius:10px;background:rgba(16,185,129,0.12);border:1px solid rgba(16,185,129,0.35);">
                        <div style="font-size:12px;">
                          USB Bridge active on <code style="font-family:var(--font-mono);">${escapeHtml(session.url)}</code>
                        </div>
                        <button type="button" id="usb-stop-btn" class="sc-btn sc-btn-sm sc-btn-danger">■ Stop USB Bridge</button>
                      </div>
                    `
                    : ''
                }
              </div>
            `
      }
    </div>
  `;

  // Wire sub-tab buttons
  container.querySelectorAll<HTMLButtonElement>('[data-cam-sub]').forEach((btn) => {
    btn.addEventListener('click', () => {
      cb.onSubTabChange(btn.dataset.camSub as CameraSourceMode);
    });
  });

  // System webcam controls
  container.querySelector('#cam-refresh-webcams')?.addEventListener('click', () => {
    void cb.onRefreshWebcams();
  });

  container.querySelector('#cam-use-system')?.addEventListener('click', async () => {
    const sel = container.querySelector<HTMLSelectElement>('#cam-device-sel');
    await cb.onUpdateSettings({
      cameraSourceMode: 'system',
      selectedCameraDeviceId: sel?.value ?? '',
    });
    await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'refresh_source' });
    cb.onToast('Switched camera source to System Webcam');
  });

  container.querySelector('#cam-test-preview')?.addEventListener('click', async () => {
    stopDashboardWebcamPreview();
    const sel = container.querySelector<HTMLSelectElement>('#cam-device-sel');
    const videoEl = container.querySelector<HTMLVideoElement>('#cam-preview-video');
    const placeholder = container.querySelector<HTMLDivElement>('#cam-preview-placeholder');
    if (!videoEl || !placeholder) return;
    try {
      const deviceId = sel?.value;
      const stream = await navigator.mediaDevices.getUserMedia({
        video: deviceId ? { deviceId: { exact: deviceId } } : true,
        audio: false,
      });
      activePreviewStream = stream;
      videoEl.srcObject = stream;
      videoEl.style.display = 'block';
      placeholder.style.display = 'none';
      await videoEl.play();
    } catch (err) {
      cb.onToast(`Webcam preview failed: ${String(err)}`);
    }
  });

  // Wi-Fi QR controls
  container.querySelector('#wifi-start-btn')?.addEventListener('click', async () => {
    try {
      const info = await api.startPhoneWifiBridge();
      await cb.onUpdateSettings({ cameraSourceMode: 'wifi_qr' });
      cb.onSessionChanged(info);
      await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'refresh_source' });
      cb.onToast('Wi-Fi QR Phone Bridge started');
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#wifi-rotate-btn')?.addEventListener('click', async () => {
    try {
      const info = await api.rotatePhoneBridgeToken();
      cb.onSessionChanged(info);
      cb.onToast('Rotated pairing token');
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#wifi-stop-btn')?.addEventListener('click', async () => {
    await api.stopPhoneWifiBridge();
    cb.onSessionChanged(null);
    cb.onToast('Wi-Fi QR Bridge stopped');
  });

  container.querySelector('#wifi-copy-url')?.addEventListener('click', async () => {
    if (session?.url) {
      await navigator.clipboard.writeText(session.url).catch(() => {});
      cb.onToast('Copied local phone link');
    }
  });

  // USB Bridge controls
  container.querySelector('#usb-refresh-btn')?.addEventListener('click', () => {
    void cb.onRefreshUsb();
  });

  container.querySelectorAll<HTMLButtonElement>('[data-usb-start]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const serial = btn.dataset.usbStart || null;
      try {
        const info = await api.startPhoneUsbBridge(serial);
        await cb.onUpdateSettings({ cameraSourceMode: 'usb_bridge' });
        cb.onSessionChanged(info);
        await emitSync(SYNC_EVENTS.CAMERA_CMD, { type: 'refresh_source' });
        cb.onToast('USB Android Bridge active — check your phone screen!');
      } catch (err) {
        cb.onToast(String(err));
      }
    });
  });

  container.querySelector('#usb-stop-btn')?.addEventListener('click', async () => {
    await api.stopPhoneUsbBridge();
    cb.onSessionChanged(null);
    cb.onToast('USB Android Bridge stopped');
  });
}
