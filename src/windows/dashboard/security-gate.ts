import type { AppSettings, ProEntitlements } from '../../core/types';
import { api, escapeHtml, type LegalInfo } from '../../shared/ipc';

/**
 * Renders the First-Launch Terms & Privacy Policy gate (CURRENT_POLICY_VERSION = 1).
 * Resolves only after the user explicitly checks agreement and `acceptLegalTerms()` succeeds.
 */
export function renderLegalGate(
  root: HTMLElement,
  legalInfo: LegalInfo,
): Promise<LegalInfo> {
  return new Promise((resolve) => {
    const { documents } = legalInfo;
    root.innerHTML = `
      <div class="dash-shell" style="align-items:center;justify-content:center;padding:24px;overflow-y:auto;">
        <div class="sc-card" style="width:min(760px, 100%);max-height:90vh;display:flex;flex-direction:column;gap:14px;">
          <div style="display:flex;align-items:center;gap:12px;">
            <span class="sc-logo-mark">SC</span>
            <div>
              <h1 style="margin:0;font-size:18px;">Welcome to SmartCast Desktop</h1>
              <div class="sc-muted">Please review and accept our Terms of Use & Privacy Policy (v${documents.policyVersion}) to continue.</div>
            </div>
          </div>

          <div style="overflow-y:auto;display:grid;grid-template-columns:1fr 1fr;gap:12px;padding-right:4px;">
            <div style="background:rgba(7,11,22,0.7);border:1px solid var(--border-subtle);border-radius:12px;padding:12px;">
              <h3 style="margin:0 0 8px;font-size:13px;color:#c7d2fe;">${escapeHtml(documents.termsTitle)}</h3>
              <pre style="margin:0;white-space:pre-wrap;font-family:inherit;font-size:12px;line-height:1.55;color:#cbd5e1;">${escapeHtml(documents.termsBody)}</pre>
            </div>
            <div style="background:rgba(7,11,22,0.7);border:1px solid var(--border-subtle);border-radius:12px;padding:12px;">
              <h3 style="margin:0 0 8px;font-size:13px;color:#6ee7b7;">${escapeHtml(documents.privacyTitle)}</h3>
              <pre style="margin:0;white-space:pre-wrap;font-family:inherit;font-size:12px;line-height:1.55;color:#cbd5e1;">${escapeHtml(documents.privacyBody)}</pre>
            </div>
          </div>

          <label style="display:flex;align-items:center;gap:10px;font-size:13px;cursor:pointer;">
            <input type="checkbox" id="legal-agree-chk" />
            <span>I have read and agree to the SmartCast Desktop Terms of Use and Privacy Policy.</span>
          </label>

          <div id="legal-err" style="color:#fca5a5;font-size:12px;display:none;"></div>

          <div style="display:flex;justify-content:flex-end;">
            <button type="button" id="legal-accept-btn" class="sc-btn sc-btn-primary" disabled>
              Accept & Continue to SmartCast
            </button>
          </div>
        </div>
      </div>
    `;

    const chk = root.querySelector<HTMLInputElement>('#legal-agree-chk')!;
    const btn = root.querySelector<HTMLButtonElement>('#legal-accept-btn')!;
    const errEl = root.querySelector<HTMLDivElement>('#legal-err')!;

    chk.addEventListener('change', () => {
      btn.disabled = !chk.checked;
    });

    btn.addEventListener('click', async () => {
      btn.disabled = true;
      errEl.style.display = 'none';
      try {
        const updated = await api.acceptLegalTerms();
        resolve(updated);
      } catch (err) {
        errEl.textContent = String(err);
        errEl.style.display = 'block';
        btn.disabled = false;
      }
    });
  });
}

/**
 * Renders the optional Pro App PIN Lock screen whenever `settings.appLockEnabled`
 * and `entitlements.canUseAppLock` are active.
 */
export function renderPinLockGate(
  root: HTMLElement,
  settings: AppSettings,
  entitlements: ProEntitlements,
): Promise<void> {
  if (!settings.appLockEnabled || !entitlements.canUseAppLock) {
    return Promise.resolve();
  }

  return new Promise((resolve) => {
    root.innerHTML = `
      <div class="dash-shell" style="align-items:center;justify-content:center;padding:24px;">
        <div class="sc-card" style="width:min(360px, 100%);text-align:center;display:flex;flex-direction:column;gap:14px;">
          <div style="display:flex;flex-direction:column;align-items:center;gap:8px;">
            <span class="sc-logo-mark" style="width:44px;height:44px;font-size:18px;">SC</span>
            <h2 style="margin:0;font-size:17px;">SmartCast Locked</h2>
            <div class="sc-muted">Enter your 4–8 digit App PIN to unlock the Dashboard.</div>
          </div>

          <input
            type="password"
            id="pin-input"
            class="sc-input"
            inputmode="numeric"
            maxlength="8"
            placeholder="••••"
            style="text-align:center;font-size:22px;letter-spacing:0.35em;font-weight:700;"
          />

          <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:8px;" id="pin-pad">
            ${['1', '2', '3', '4', '5', '6', '7', '8', '9', 'Clear', '0', '⌫']
              .map(
                (k) =>
                  `<button type="button" class="sc-btn" data-pin-key="${k}" style="height:40px;font-size:15px;">${k}</button>`,
              )
              .join('')}
          </div>

          <div id="pin-err" style="color:#fca5a5;font-size:12px;min-height:16px;"></div>

          <button type="button" id="pin-unlock-btn" class="sc-btn sc-btn-primary" style="width:100%;">
            Unlock SmartCast
          </button>
        </div>
      </div>
    `;

    const input = root.querySelector<HTMLInputElement>('#pin-input')!;
    const errEl = root.querySelector<HTMLDivElement>('#pin-err')!;
    const unlockBtn = root.querySelector<HTMLButtonElement>('#pin-unlock-btn')!;

    const attemptUnlock = async () => {
      const pin = input.value.trim();
      if (pin.length < 4) {
        errEl.textContent = 'Enter at least 4 digits.';
        return;
      }
      unlockBtn.disabled = true;
      errEl.textContent = '';
      try {
        const ok = await api.verifyAppPin(pin);
        if (ok) {
          resolve();
        } else {
          errEl.textContent = 'Incorrect PIN. Try again.';
          input.value = '';
          input.focus();
        }
      } catch (err) {
        errEl.textContent = String(err);
      } finally {
        unlockBtn.disabled = false;
      }
    };

    root.querySelectorAll<HTMLButtonElement>('[data-pin-key]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const k = btn.dataset.pinKey!;
        if (k === 'Clear') input.value = '';
        else if (k === '⌫') input.value = input.value.slice(0, -1);
        else if (input.value.length < 8) input.value += k;
        errEl.textContent = '';
      });
    });

    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        void attemptUnlock();
      }
    });
    unlockBtn.addEventListener('click', () => void attemptUnlock());
    requestAnimationFrame(() => input.focus());
  });
}
