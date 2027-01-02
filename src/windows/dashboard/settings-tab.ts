import type {
  AppSettings,
  ArabicFontStyle,
  BackgroundMode,
  CalloutAnimation,
  CameraLayoutMode,
  CameraResolution,
  CameraRingStyle,
  CameraShape,
  CameraSizePreset,
  CardPosition,
  CardTheme,
  DrawTriggerMode,
  EdgeSide,
  HoldToDrawKey,
  OrientationMode,
  ProEntitlements,
  SfxStyle,
  TrailFeel,
} from '../../core/types';
import { CalloutCardAnimator } from '../../shared/callout-renderer';
import {
  ALL_CALLOUT_ANIMATIONS,
  ANNOTATION_TOOLS,
  api,
  argbToHex,
  escapeHtml,
  hexToArgb,
} from '../../shared/ipc';

export interface SettingsTabState {
  settings: AppSettings;
  entitlements: ProEntitlements;
}

export interface SettingsTabCallbacks {
  onUpdateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  onResetSettings: () => Promise<void>;
  onEntitlementsChanged: (entitlements: ProEntitlements, settings: AppSettings) => void;
  onToast: (msg: string) => void;
}

let activePreviewAnimator: CalloutCardAnimator | null = null;

export function destroySettingsPreviewAnimator(): void {
  if (activePreviewAnimator) {
    activePreviewAnimator.destroy();
    activePreviewAnimator = null;
  }
}

export function renderSettingsTab(
  container: HTMLElement,
  state: SettingsTabState,
  cb: SettingsTabCallbacks,
): void {
  destroySettingsPreviewAnimator();
  const { settings, entitlements } = state;

  container.innerHTML = `
    <div style="display:flex;flex-direction:column;gap:16px;">
      <!-- Pro License & Trial Banner -->
      <div class="sc-card" style="border-color:rgba(245,158,11,0.38);background:linear-gradient(135deg, rgba(30,27,18,0.88), rgba(15,23,42,0.95));">
        <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:12px;">
          <div>
            <div style="display:flex;align-items:center;gap:8px;margin-bottom:4px;">
              <h3 style="margin:0;font-size:16px;">SmartCast Pro License</h3>
              <span class="sc-badge ${entitlements.accessTier === 'paid_pro' ? 'sc-badge-ok' : entitlements.accessTier === 'free_trial' ? 'sc-badge-pro' : ''}">
                ${
                  entitlements.accessTier === 'paid_pro'
                    ? entitlements.isCloudLicense
                      ? '★ Pro Active (Smart System)'
                      : '★ Pro Active (Offline Key)'
                    : entitlements.accessTier === 'free_trial'
                      ? `⏳ 3-Day Pro Trial · ${escapeHtml(entitlements.trialRemainingLabel)}`
                      : 'Free Tier (Core Tools Unlocked)'
                }
              </span>
            </div>
            <div class="sc-muted">
              Pro unlocks: Reaction Camera Layouts, AI Background Removal, 6 Advanced Callout Animations + Loop, Tajweed Gold Theme, and App PIN Lock.
            </div>
          </div>

          <button type="button" id="set-upgrade-btn" class="sc-btn sc-btn-gold">
            ★ Upgrade to SmartCast Pro — ${escapeHtml(entitlements.proPriceDisplay)}
          </button>
        </div>

        <div style="display:flex;flex-wrap:wrap;gap:8px;margin-top:12px;">
          <input
            type="text"
            id="set-license-input"
            class="sc-input"
            style="flex:1;min-width:240px;font-family:var(--font-mono);"
            placeholder="SC-PRO-3650D-XXXXXX or SMARTCAST-PRO-XXXXXXXX-XXXXXXXX"
            value="${escapeHtml(settings.cachedCloudLicenseKey || settings.proLicenseKey || '')}"
          />
          <button type="button" id="set-activate-key-btn" class="sc-btn sc-btn-primary">Activate Key</button>
          ${
            entitlements.accessTier === 'paid_pro'
              ? `<button type="button" id="set-deactivate-key-btn" class="sc-btn sc-btn-danger">Deactivate</button>`
              : ''
          }
        </div>
        <div id="set-license-msg" class="sc-muted" style="margin-top:6px;"></div>
      </div>

      <!-- Visual 13-Arrow SVG Guide Grid -->
      <div class="sc-card">
        <div class="sc-card-title">
          <span>13-Tool Presenter Annotation Guide</span>
          <span class="sc-badge sc-badge-ok">All 13 Tools Free</span>
        </div>
        <div style="display:grid;grid-template-columns:repeat(auto-fill, minmax(150px, 1fr));gap:8px;">
          ${ANNOTATION_TOOLS.map(
            (t) => `
            <div style="display:flex;align-items:flex-start;gap:9px;padding:8px 10px;border-radius:10px;background:rgba(7,11,22,0.68);border:1px solid var(--border-subtle);">
              <div style="width:24px;height:24px;flex-shrink:0;color:#818cf8;">${t.svg}</div>
              <div>
                <div style="font-size:12px;font-weight:700;">${escapeHtml(t.name)}</div>
                <div style="font-size:10px;color:var(--text-muted);line-height:1.3;">${escapeHtml(t.hint)}</div>
              </div>
            </div>`,
          ).join('')}
        </div>
      </div>

      <!-- Live Animated Callout Preview Box -->
      <div class="sc-card">
        <div class="sc-card-title">
          <span>Live Animated Callout & Arabic Typography Preview</span>
          <button type="button" id="preview-replay-btn" class="sc-btn sc-btn-xs sc-btn-primary">↻ Replay Animation</button>
        </div>

        <div id="settings-callout-preview-stage" style="min-height:132px;display:flex;align-items:center;justify-content:center;padding:18px;border-radius:14px;background:radial-gradient(circle at center, rgba(99,102,241,0.18), rgba(2,6,23,0.92));border:1px solid var(--border-subtle);margin-bottom:12px;overflow:hidden;"></div>

        <div class="sc-grid-3">
          <div class="sc-field" style="margin-bottom:0;">
            <label class="sc-label">Preview Text (try **focus**)</label>
            <input type="text" id="preview-text-input" class="sc-input" dir="auto" value="بِسْمِ **اللّٰهِ** الرَّحْمٰنِ الرَّحِيمِ" />
          </div>
          <div class="sc-field" style="margin-bottom:0;">
            <label class="sc-label">Try Animation</label>
            <select id="preview-anim-sel" class="sc-select">
              ${ALL_CALLOUT_ANIMATIONS.map(
                (a) =>
                  `<option value="${a.id}" ${settings.defaultCalloutAnimation === a.id ? 'selected' : ''}>${a.label}${
                    a.proOnly ? ' ★' : ''
                  }</option>`,
              ).join('')}
            </select>
          </div>
          <div class="sc-field" style="margin-bottom:0;">
            <label class="sc-label">Try Theme</label>
            <select id="preview-theme-sel" class="sc-select">
              <option value="dark_glass" ${settings.defaultCardTheme === 'dark_glass' ? 'selected' : ''}>Dark Glass</option>
              <option value="light_card" ${settings.defaultCardTheme === 'light_card' ? 'selected' : ''}>Light Card</option>
              <option value="accent_pill" ${settings.defaultCardTheme === 'accent_pill' ? 'selected' : ''}>Accent Pill</option>
              <option value="tajweed_gold" ${settings.defaultCardTheme === 'tajweed_gold' ? 'selected' : ''}>Tajweed Gold ★</option>
            </select>
          </div>
        </div>
      </div>

      <!-- 4 Settings Groups -->
      <div class="sc-grid-2">
        <!-- Group 1: Arrows & Gestures -->
        <div class="sc-card">
          <div class="sc-card-title"><span>1. Arrows & Gestures</span></div>
          <div class="sc-field">
            <label class="sc-label">Drawing Mouse Behavior (Zero Text-Selection Lockout)</label>
            <select id="set-draw-trigger" class="sc-select">
              <option value="hold_key_while_draw_on" ${settings.drawTriggerMode === 'hold_key_while_draw_on' ? 'selected' : ''}>Draw ON + Hold Key (Default — text stays clickable until key held)</option>
              <option value="toggle_lock_or_hold_key" ${settings.drawTriggerMode === 'toggle_lock_or_hold_key' ? 'selected' : ''}>Draw ON Locks Screen + Hold Key Works Anytime</option>
            </select>
          </div>
          <div class="sc-field">
            <label class="sc-label">Hold-to-Draw Key (Customizable)</label>
            <select id="set-hold-draw-key" class="sc-select">
              <option value="shift" ${settings.holdToDrawKey === 'shift' ? 'selected' : ''}>Shift (Default — hold Shift + drag to draw)</option>
              <option value="alt" ${settings.holdToDrawKey === 'alt' ? 'selected' : ''}>Alt (hold Alt + drag to draw)</option>
              <option value="alt_shift" ${settings.holdToDrawKey === 'alt_shift' ? 'selected' : ''}>Alt + Shift (hold both + drag to draw)</option>
              <option value="off" ${settings.holdToDrawKey === 'off' ? 'selected' : ''}>Off (use Draw toggle / Ctrl+Shift+D only)</option>
            </select>
            <div class="sc-muted" style="margin-top:2px;line-height:1.4;">
              Swallows clicks at the Windows OS level while active so Chrome, Word, and PDFs never highlight text. Release the key to return immediately to normal mouse control. Typing capitals (Shift+A) still works normally.
            </div>
          </div>
          <div class="sc-field">
            <label class="sc-label"><span>Fade Hold Duration</span><span id="set-fade-hold-val">${settings.fadeHoldSeconds.toFixed(1)}s</span></label>
            <input type="range" id="set-fade-hold" min="0.5" max="12" step="0.5" value="${settings.fadeHoldSeconds}" />
          </div>
          <div class="sc-field">
            <label class="sc-label">Spring Trail Feel</label>
            <select id="set-trail-feel" class="sc-select">
              <option value="off" ${settings.trailFeel === 'off' ? 'selected' : ''}>Off (Instant)</option>
              <option value="subtle" ${settings.trailFeel === 'subtle' ? 'selected' : ''}>Subtle (45ms)</option>
              <option value="silky" ${settings.trailFeel === 'silky' ? 'selected' : ''}>Silky (110ms)</option>
            </select>
          </div>
          <div class="sc-grid-2" style="margin-bottom:8px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Default Stroke Color</label>
              <input type="color" id="set-stroke-color" value="${argbToHex(settings.defaultStrokeColorArgb)}" style="width:100%;height:34px;border-radius:8px;border:1px solid var(--border-subtle);background:transparent;" />
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label"><span>Stroke Width</span><span id="set-stroke-width-val">${settings.defaultStrokeWidthDp}px</span></label>
              <input type="range" id="set-stroke-width" min="2" max="16" step="1" value="${settings.defaultStrokeWidthDp}" />
            </div>
          </div>
          <label class="sc-toggle-row"><span>Smart Auto-Gesture Recognition</span><input type="checkbox" id="set-smart-auto" ${settings.smartAutoGestureEnabled ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Auto-Attach Arrow to Smart Circle</span><input type="checkbox" id="set-auto-arrow" ${settings.autoAttachArrowToSmartCircle ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Pin Strokes by Default</span><input type="checkbox" id="set-pin-default" ${settings.pinModeEnabled ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Gesture Snap Sound Effect</span><input type="checkbox" id="set-snap-sfx" ${settings.gestureSnapSfxEnabled ? 'checked' : ''} /></label>
        </div>

        <!-- Group 2: Pop-Up Writer & Decks -->
        <div class="sc-card">
          <div class="sc-card-title"><span>2. Pop-Up Writer & Decks</span></div>
          <div class="sc-field">
            <label class="sc-label">Bundled Arabic Font Style (SIL OFL)</label>
            <select id="set-arabic-font" class="sc-select">
              <option value="amiri_quran" ${settings.arabicFontStyle === 'amiri_quran' ? 'selected' : ''}>Amiri Quran (Mushaf)</option>
              <option value="amiri_bold" ${settings.arabicFontStyle === 'amiri_bold' ? 'selected' : ''}>Amiri Bold</option>
              <option value="scheherazade_new" ${settings.arabicFontStyle === 'scheherazade_new' ? 'selected' : ''}>Scheherazade New</option>
              <option value="system_default" ${settings.arabicFontStyle === 'system_default' ? 'selected' : ''}>System Default</option>
            </select>
          </div>
          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Default Card Theme</label>
              <select id="set-card-theme" class="sc-select">
                <option value="dark_glass" ${settings.defaultCardTheme === 'dark_glass' ? 'selected' : ''}>Dark Glass</option>
                <option value="light_card" ${settings.defaultCardTheme === 'light_card' ? 'selected' : ''}>Light Card</option>
                <option value="accent_pill" ${settings.defaultCardTheme === 'accent_pill' ? 'selected' : ''}>Accent Pill</option>
                <option value="tajweed_gold" ${settings.defaultCardTheme === 'tajweed_gold' ? 'selected' : ''} ${
                  !entitlements.canUseTajweedGoldTheme ? 'disabled' : ''
                }>Tajweed Gold${!entitlements.canUseTajweedGoldTheme ? ' (Pro ★)' : ''}</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Default Position</label>
              <select id="set-card-pos" class="sc-select">
                <option value="top" ${settings.defaultCardPosition === 'top' ? 'selected' : ''}>Top</option>
                <option value="center" ${settings.defaultCardPosition === 'center' ? 'selected' : ''}>Center</option>
                <option value="bottom" ${settings.defaultCardPosition === 'bottom' ? 'selected' : ''}>Bottom</option>
              </select>
            </div>
          </div>
          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Default Animation</label>
              <select id="set-callout-anim" class="sc-select">
                ${ALL_CALLOUT_ANIMATIONS.map(
                  (a) =>
                    `<option value="${a.id}" ${settings.defaultCalloutAnimation === a.id ? 'selected' : ''} ${
                      a.proOnly && !entitlements.canUseAdvancedTextAnimations ? 'disabled' : ''
                    }>${a.label}${a.proOnly && !entitlements.canUseAdvancedTextAnimations ? ' (Pro ★)' : ''}</option>`,
                ).join('')}
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Pop Sound Style</label>
              <select id="set-sfx-style" class="sc-select">
                <option value="crisp_pop" ${settings.popSfxStyle === 'crisp_pop' ? 'selected' : ''}>Crisp Pop</option>
                <option value="soft_pop" ${settings.popSfxStyle === 'soft_pop' ? 'selected' : ''}>Soft Pop</option>
                <option value="whoosh" ${settings.popSfxStyle === 'whoosh' ? 'selected' : ''}>Whoosh</option>
                <option value="off" ${settings.popSfxStyle === 'off' ? 'selected' : ''}>Off</option>
              </select>
            </div>
          </div>
          <div class="sc-field">
            <label class="sc-label"><span>Callout Hold Time</span><span id="set-callout-hold-val">${settings.calloutHoldSeconds.toFixed(1)}s</span></label>
            <input type="range" id="set-callout-hold" min="1.5" max="20" step="0.5" value="${settings.calloutHoldSeconds}" />
          </div>
          <label class="sc-toggle-row"><span>Loop Callout Animation ${!entitlements.canUseAdvancedTextAnimations ? '(Pro ★)' : ''}</span><input type="checkbox" id="set-callout-loop" ${settings.calloutLoopAnimation ? 'checked' : ''} ${!entitlements.canUseAdvancedTextAnimations ? 'disabled' : ''} /></label>
          <label class="sc-toggle-row"><span>Keep Callouts Until Manually Dismissed</span><input type="checkbox" id="set-callout-manual" ${settings.calloutManualDismiss ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Auto-Pause Recording While Typing</span><input type="checkbox" id="set-autopause-type" ${settings.autoPauseWhileTyping ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Auto-Pause Recording When Quick Panel Opens</span><input type="checkbox" id="set-autopause-menu" ${settings.autoPauseOnMenu ? 'checked' : ''} /></label>
        </div>

        <!-- Group 3: Camera & Background -->
        <div class="sc-card">
          <div class="sc-card-title"><span>3. Camera & Background</span></div>
          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Bubble Shape</label>
              <select id="set-cam-shape" class="sc-select">
                <option value="circle" ${settings.cameraShape === 'circle' ? 'selected' : ''}>Circle</option>
                <option value="box" ${settings.cameraShape === 'box' ? 'selected' : ''}>Rounded Box</option>
                <option value="portrait_capsule" ${settings.cameraShape === 'portrait_capsule' ? 'selected' : ''}>Portrait Capsule</option>
                <option value="borderless_cutout" ${settings.cameraShape === 'borderless_cutout' ? 'selected' : ''}>Borderless Cutout</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Bubble Size Preset</label>
              <select id="set-cam-size" class="sc-select">
                <option value="small" ${settings.cameraSizePreset === 'small' ? 'selected' : ''}>Small</option>
                <option value="medium" ${settings.cameraSizePreset === 'medium' ? 'selected' : ''}>Medium</option>
                <option value="large" ${settings.cameraSizePreset === 'large' ? 'selected' : ''}>Large</option>
              </select>
            </div>
          </div>

          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Camera Layout</label>
              <select id="set-cam-layout" class="sc-select">
                <option value="bubble" ${settings.cameraLayoutMode === 'bubble' ? 'selected' : ''}>Bubble (Free)</option>
                <option value="half_top" ${settings.cameraLayoutMode === 'half_top' ? 'selected' : ''} ${!entitlements.canUseReactionCamera ? 'disabled' : ''}>Half Top${!entitlements.canUseReactionCamera ? ' (Pro ★)' : ''}</option>
                <option value="half_bottom" ${settings.cameraLayoutMode === 'half_bottom' ? 'selected' : ''} ${!entitlements.canUseReactionCamera ? 'disabled' : ''}>Half Bottom${!entitlements.canUseReactionCamera ? ' (Pro ★)' : ''}</option>
                <option value="corner_large" ${settings.cameraLayoutMode === 'corner_large' ? 'selected' : ''} ${!entitlements.canUseReactionCamera ? 'disabled' : ''}>Corner Large${!entitlements.canUseReactionCamera ? ' (Pro ★)' : ''}</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">AI Background Mode</label>
              <select id="set-cam-bg" class="sc-select">
                <option value="original" ${settings.cameraBackgroundMode === 'original' ? 'selected' : ''}>Original (Zero AI CPU)</option>
                <option value="cutout" ${settings.cameraBackgroundMode === 'cutout' ? 'selected' : ''} ${!entitlements.canUseAiBackgroundRemoval ? 'disabled' : ''}>AI Cutout${!entitlements.canUseAiBackgroundRemoval ? ' (Pro ★)' : ''}</option>
                <option value="solid_color" ${settings.cameraBackgroundMode === 'solid_color' ? 'selected' : ''} ${!entitlements.canUseAiBackgroundRemoval ? 'disabled' : ''}>Solid Color${!entitlements.canUseAiBackgroundRemoval ? ' (Pro ★)' : ''}</option>
                <option value="blur" ${settings.cameraBackgroundMode === 'blur' ? 'selected' : ''} ${!entitlements.canUseAiBackgroundRemoval ? 'disabled' : ''}>Background Blur${!entitlements.canUseAiBackgroundRemoval ? ' (Pro ★)' : ''}</option>
              </select>
            </div>
          </div>

          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Ring Style</label>
              <select id="set-cam-ring" class="sc-select">
                <option value="none" ${settings.cameraRingStyle === 'none' ? 'selected' : ''}>None</option>
                <option value="solid" ${settings.cameraRingStyle === 'solid' ? 'selected' : ''}>Solid</option>
                <option value="gradient_glow" ${settings.cameraRingStyle === 'gradient_glow' ? 'selected' : ''}>Gradient Glow</option>
                <option value="voice_reactive" ${settings.cameraRingStyle === 'voice_reactive' ? 'selected' : ''}>Voice Reactive</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Ring Color & Solid BG</label>
              <div style="display:flex;gap:6px;">
                <input type="color" id="set-ring-color" value="${argbToHex(settings.cameraRingColorArgb)}" title="Ring Color" style="flex:1;height:34px;border-radius:8px;border:1px solid var(--border-subtle);background:transparent;" />
                <input type="color" id="set-solid-bg-color" value="${argbToHex(settings.cameraSolidBgColorArgb)}" title="Solid BG Color" style="flex:1;height:34px;border-radius:8px;border:1px solid var(--border-subtle);background:transparent;" />
              </div>
            </div>
          </div>

          <div class="sc-grid-2" style="margin-bottom:8px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Camera Resolution</label>
              <select id="set-cam-res" class="sc-select">
                <option value="p480" ${settings.cameraResolution === 'p480' ? 'selected' : ''}>480p (Ultra Cool)</option>
                <option value="p720" ${settings.cameraResolution === 'p720' ? 'selected' : ''}>720p HD</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Presenter Name Badge</label>
              <input type="text" id="set-presenter-label" class="sc-input" value="${escapeHtml(settings.presenterLabel)}" placeholder="e.g., Ustadh Ahmad" />
            </div>
          </div>

          <label class="sc-toggle-row"><span>Mirror Camera Horizontally</span><input type="checkbox" id="set-cam-mirror" ${settings.cameraMirror ? 'checked' : ''} /></label>
          <label class="sc-toggle-row"><span>Show Presenter Name Badge</span><input type="checkbox" id="set-label-enabled" ${settings.presenterLabelEnabled ? 'checked' : ''} /></label>
        </div>

        <!-- Group 4: Recording, Overlay & App PIN Lock -->
        <div class="sc-card">
          <div class="sc-card-title"><span>4. Recording, Overlay & Security</span></div>
          <div class="sc-grid-2" style="margin-bottom:10px;">
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Edge Pill Side</label>
              <select id="set-pill-side" class="sc-select">
                <option value="right" ${settings.edgePillSide === 'right' ? 'selected' : ''}>Right Edge</option>
                <option value="left" ${settings.edgePillSide === 'left' ? 'selected' : ''}>Left Edge</option>
              </select>
            </div>
            <div class="sc-field" style="margin-bottom:0;">
              <label class="sc-label">Countdown Seconds</label>
              <select id="set-countdown" class="sc-select">
                <option value="0" ${settings.countdownSeconds === 0 ? 'selected' : ''}>Instant (0s)</option>
                <option value="3" ${settings.countdownSeconds === 3 ? 'selected' : ''}>3 Seconds</option>
                <option value="5" ${settings.countdownSeconds === 5 ? 'selected' : ''}>5 Seconds</option>
              </select>
            </div>
          </div>

          <div class="sc-field">
            <label class="sc-label"><span>Edge Pill Opacity</span><span id="set-pill-opacity-val">${Math.round(settings.edgePillOpacity * 100)}%</span></label>
            <input type="range" id="set-pill-opacity" min="0.4" max="1" step="0.05" value="${settings.edgePillOpacity}" />
          </div>

          <div class="sc-field">
            <label class="sc-label">Orientation Preference</label>
            <select id="set-orientation" class="sc-select">
              <option value="lock_current" ${settings.orientationMode === 'lock_current' ? 'selected' : ''}>Match Monitor</option>
              <option value="force_landscape" ${settings.orientationMode === 'force_landscape' ? 'selected' : ''}>Landscape</option>
              <option value="force_portrait" ${settings.orientationMode === 'force_portrait' ? 'selected' : ''}>Portrait</option>
            </select>
          </div>

          <label class="sc-toggle-row"><span>Include Pop & Snap SFX in Recorded MP4</span><input type="checkbox" id="set-include-sfx" ${settings.includeAppSfxInRecording ? 'checked' : ''} /></label>

          <!-- App PIN Lock -->
          <div style="margin-top:12px;padding-top:12px;border-top:1px solid var(--border-subtle);">
            <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px;">
              <strong style="font-size:13px;">App PIN Lock ${!entitlements.canUseAppLock ? '<span class="sc-badge sc-badge-pro">Pro ★</span>' : ''}</strong>
              <span class="sc-badge ${settings.appLockEnabled ? 'sc-badge-ok' : ''}">${settings.appLockEnabled ? 'Enabled' : 'Disabled'}</span>
            </div>
            <div style="display:flex;gap:6px;">
              <input type="password" id="set-pin-input" class="sc-input" maxlength="8" inputmode="numeric" placeholder="4–8 digit PIN" ${!entitlements.canUseAppLock ? 'disabled' : ''} />
              <button type="button" id="set-pin-save" class="sc-btn sc-btn-sm sc-btn-primary" ${!entitlements.canUseAppLock ? 'disabled' : ''}>Set PIN</button>
              ${settings.appLockEnabled ? `<button type="button" id="set-pin-clear" class="sc-btn sc-btn-sm sc-btn-danger">Remove</button>` : ''}
            </div>
          </div>

          <div style="margin-top:14px;padding-top:12px;border-top:1px solid var(--border-subtle);display:flex;justify-content:space-between;align-items:center;">
            <span class="sc-muted">Preserves Pro license & legal acceptance</span>
            <button type="button" id="set-reset-btn" class="sc-btn sc-btn-sm sc-btn-danger">Reset Configurable Settings</button>
          </div>
        </div>
      </div>
    </div>
  `;

  // Mount Live Callout Preview Animator
  const previewStage = container.querySelector<HTMLDivElement>('#settings-callout-preview-stage');
  const previewText = container.querySelector<HTMLInputElement>('#preview-text-input');
  const previewAnim = container.querySelector<HTMLSelectElement>('#preview-anim-sel');
  const previewTheme = container.querySelector<HTMLSelectElement>('#preview-theme-sel');

  const rebuildPreview = () => {
    if (!previewStage || !previewText || !previewAnim || !previewTheme) return;
    destroySettingsPreviewAnimator();
    previewStage.innerHTML = '';
    activePreviewAnimator = new CalloutCardAnimator({
      text: previewText.value || 'SmartCast Live Preview',
      badge: 'Live Preview',
      theme: previewTheme.value as CardTheme,
      animation: previewAnim.value as CalloutAnimation,
      loop: true,
      arabicFontStyle: settings.arabicFontStyle,
    });
    previewStage.appendChild(activePreviewAnimator.cardEl);
  };
  rebuildPreview();

  previewText?.addEventListener('input', rebuildPreview);
  previewAnim?.addEventListener('change', rebuildPreview);
  previewTheme?.addEventListener('change', rebuildPreview);
  container.querySelector('#preview-replay-btn')?.addEventListener('click', () => {
    activePreviewAnimator?.replay();
  });

  // License actions
  container.querySelector('#set-upgrade-btn')?.addEventListener('click', async () => {
    try {
      await api.openExternalUrl(entitlements.paystackPurchaseUrl);
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#set-activate-key-btn')?.addEventListener('click', async () => {
    const input = container.querySelector<HTMLInputElement>('#set-license-input');
    const msgEl = container.querySelector<HTMLDivElement>('#set-license-msg');
    if (!input || !msgEl) return;
    msgEl.textContent = 'Verifying license key…';
    try {
      const outcome = await api.activateLicenseKey(input.value);
      const updatedSettings = await api.getSettings();
      msgEl.style.color = '#6ee7b7';
      msgEl.textContent = outcome.message;
      cb.onEntitlementsChanged(outcome.entitlements, updatedSettings);
      cb.onToast(outcome.message);
    } catch (err) {
      msgEl.style.color = '#fca5a5';
      msgEl.textContent = String(err);
    }
  });

  container.querySelector('#set-deactivate-key-btn')?.addEventListener('click', async () => {
    const ent = await api.deactivateLicenseKey();
    const updatedSettings = await api.getSettings();
    cb.onEntitlementsChanged(ent, updatedSettings);
    cb.onToast('License key deactivated');
  });

  // Wire Settings Group 1
  container.querySelector<HTMLSelectElement>('#set-draw-trigger')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      drawTriggerMode: (e.target as HTMLSelectElement).value as DrawTriggerMode,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-hold-draw-key')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      holdToDrawKey: (e.target as HTMLSelectElement).value as HoldToDrawKey,
    });
  });
  const bindRangeReadout = (
    inputSel: string,
    labelSel: string,
    fmt: (v: number) => string,
  ) => {
    const inp = container.querySelector<HTMLInputElement>(inputSel);
    const lbl = container.querySelector<HTMLElement>(labelSel);
    inp?.addEventListener('input', () => {
      if (lbl) lbl.textContent = fmt(Number(inp.value));
    });
  };
  bindRangeReadout('#set-fade-hold', '#set-fade-hold-val', (v) => `${v.toFixed(1)}s`);
  bindRangeReadout('#set-stroke-width', '#set-stroke-width-val', (v) => `${Math.round(v)}px`);
  bindRangeReadout('#set-callout-hold', '#set-callout-hold-val', (v) => `${v.toFixed(1)}s`);
  bindRangeReadout('#set-pill-opacity', '#set-pill-opacity-val', (v) => `${Math.round(v * 100)}%`);

  container.querySelector<HTMLInputElement>('#set-fade-hold')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ fadeHoldSeconds: Number((e.target as HTMLInputElement).value) });
  });
  container.querySelector<HTMLSelectElement>('#set-trail-feel')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ trailFeel: (e.target as HTMLSelectElement).value as TrailFeel });
  });
  container.querySelector<HTMLInputElement>('#set-stroke-color')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      defaultStrokeColorArgb: hexToArgb((e.target as HTMLInputElement).value),
    });
  });
  container.querySelector<HTMLInputElement>('#set-stroke-width')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      defaultStrokeWidthDp: Number((e.target as HTMLInputElement).value),
    });
  });
  container.querySelector<HTMLInputElement>('#set-smart-auto')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      smartAutoGestureEnabled: (e.target as HTMLInputElement).checked,
    });
  });
  container.querySelector<HTMLInputElement>('#set-auto-arrow')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      autoAttachArrowToSmartCircle: (e.target as HTMLInputElement).checked,
    });
  });
  container.querySelector<HTMLInputElement>('#set-pin-default')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ pinModeEnabled: (e.target as HTMLInputElement).checked });
  });
  container.querySelector<HTMLInputElement>('#set-snap-sfx')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ gestureSnapSfxEnabled: (e.target as HTMLInputElement).checked });
  });

  // Wire Settings Group 2
  container.querySelector<HTMLSelectElement>('#set-arabic-font')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      arabicFontStyle: (e.target as HTMLSelectElement).value as ArabicFontStyle,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-card-theme')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      defaultCardTheme: (e.target as HTMLSelectElement).value as CardTheme,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-card-pos')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      defaultCardPosition: (e.target as HTMLSelectElement).value as CardPosition,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-callout-anim')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      defaultCalloutAnimation: (e.target as HTMLSelectElement).value as CalloutAnimation,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-sfx-style')?.addEventListener('change', (e) => {
    const style = (e.target as HTMLSelectElement).value as SfxStyle;
    void cb.onUpdateSettings({ popSfxStyle: style });
    if (style !== 'off') void api.playSfx(style);
  });
  container.querySelector<HTMLInputElement>('#set-callout-hold')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      calloutHoldSeconds: Number((e.target as HTMLInputElement).value),
    });
  });
  container.querySelector<HTMLInputElement>('#set-callout-loop')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      calloutLoopAnimation: (e.target as HTMLInputElement).checked,
    });
  });
  container.querySelector<HTMLInputElement>('#set-callout-manual')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      calloutManualDismiss: (e.target as HTMLInputElement).checked,
    });
  });
  container.querySelector<HTMLInputElement>('#set-autopause-type')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      autoPauseWhileTyping: (e.target as HTMLInputElement).checked,
    });
  });
  container.querySelector<HTMLInputElement>('#set-autopause-menu')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      autoPauseOnMenu: (e.target as HTMLInputElement).checked,
    });
  });

  // Wire Settings Group 3
  container.querySelector<HTMLSelectElement>('#set-cam-shape')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraShape: (e.target as HTMLSelectElement).value as CameraShape,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-cam-size')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraSizePreset: (e.target as HTMLSelectElement).value as CameraSizePreset,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-cam-layout')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraLayoutMode: (e.target as HTMLSelectElement).value as CameraLayoutMode,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-cam-bg')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraBackgroundMode: (e.target as HTMLSelectElement).value as BackgroundMode,
    });
  });
  container.querySelector<HTMLSelectElement>('#set-cam-ring')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraRingStyle: (e.target as HTMLSelectElement).value as CameraRingStyle,
    });
  });
  container.querySelector<HTMLInputElement>('#set-ring-color')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraRingColorArgb: hexToArgb((e.target as HTMLInputElement).value),
    });
  });
  container.querySelector<HTMLInputElement>('#set-solid-bg-color')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraSolidBgColorArgb: hexToArgb((e.target as HTMLInputElement).value),
    });
  });
  container.querySelector<HTMLSelectElement>('#set-cam-res')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      cameraResolution: (e.target as HTMLSelectElement).value as CameraResolution,
    });
  });
  container.querySelector<HTMLInputElement>('#set-presenter-label')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ presenterLabel: (e.target as HTMLInputElement).value });
  });
  container.querySelector<HTMLInputElement>('#set-cam-mirror')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ cameraMirror: (e.target as HTMLInputElement).checked });
  });
  container.querySelector<HTMLInputElement>('#set-label-enabled')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      presenterLabelEnabled: (e.target as HTMLInputElement).checked,
    });
  });

  // Wire Settings Group 4 & PIN
  container.querySelector<HTMLSelectElement>('#set-pill-side')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ edgePillSide: (e.target as HTMLSelectElement).value as EdgeSide });
  });
  container.querySelector<HTMLSelectElement>('#set-countdown')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ countdownSeconds: Number((e.target as HTMLSelectElement).value) });
  });
  container.querySelector<HTMLInputElement>('#set-pill-opacity')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({ edgePillOpacity: Number((e.target as HTMLInputElement).value) });
  });
  container.querySelector<HTMLSelectElement>('#set-orientation')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      orientationMode: (e.target as HTMLSelectElement).value as OrientationMode,
    });
  });
  container.querySelector<HTMLInputElement>('#set-include-sfx')?.addEventListener('change', (e) => {
    void cb.onUpdateSettings({
      includeAppSfxInRecording: (e.target as HTMLInputElement).checked,
    });
  });

  container.querySelector('#set-pin-save')?.addEventListener('click', async () => {
    const pinInput = container.querySelector<HTMLInputElement>('#set-pin-input');
    if (!pinInput) return;
    try {
      const updated = await api.setAppPin(pinInput.value.trim());
      pinInput.value = '';
      cb.onEntitlementsChanged(entitlements, updated);
      cb.onToast('App PIN Lock enabled');
    } catch (err) {
      cb.onToast(String(err));
    }
  });

  container.querySelector('#set-pin-clear')?.addEventListener('click', async () => {
    const updated = await api.clearAppPin();
    cb.onEntitlementsChanged(entitlements, updated);
    cb.onToast('App PIN Lock removed');
  });

  container.querySelector('#set-reset-btn')?.addEventListener('click', () => {
    void cb.onResetSettings();
  });
}
