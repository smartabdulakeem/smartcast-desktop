# SmartCast Desktop (`v1.1.0`)

Ultra-lightweight native teaching screen recorder, OS-level Smart Auto-Gesture annotation studio, Quranic Arabic & multilingual animated callout engine, multi-mode Phone Camera studio, and **Tutorial + React / Podcast Split-Screen Studio** for **Windows 10 (Build 19041+) & Windows 11 (64-bit)**.

> **Live Storefront & Downloads:** [https://smartstudioo.vercel.app/app.html?slug=smartcast](https://smartstudioo.vercel.app/app.html?slug=smartcast)
> **Companion Mobile App:** [SmartCast Android (`presenter-recorder-android`)](https://github.com/smartabdulakeem/presenter-recorder-android)

## What's New in `v1.1.0`

- **Zero Text-Selection OS-Level Draw Intercept (`WH_MOUSE_LL`) + Customizable Hold Key:** Swallows left-clicks at the Windows OS level whenever drawing is active so Chrome, Word, PDFs, and IDEs never highlight text underneath your circles or arrows. Customize both **Drawing Mouse Behavior** (`Draw ON + Hold Key` default so text stays clickable until key held, or `Draw ON Locks Screen + Hold Key Anytime`) and **Hold-to-Draw Key** (`Shift` default, `Alt`, `Alt+Shift`, or `Off`) in **Settings → 1. Arrows & Gestures** or the HUD Quick Panel.
- **True App-Locked Window Recording (`CreateForWindow` + Dual-WGC):** Choose **🔒 App-Locked** to lock capture exclusively to a single application window while alpha-compositing your SmartCast annotations, callouts, and camera directly onto it—Alt+Tabbing to WhatsApp, notes, or Explorer is **never** recorded, and minimizing cleanly holds the last valid frame. Use **🖥 Full Desktop** when you want multi-app switching recorded seamlessly.
- **Two Studio Modes — `🎓 Tutorial Mode` & `🎙️ React / Podcast Mode`:**
  - **Tutorial Mode (Free):** Full Desktop, App-Locked Window, or Custom Region with floating camera bubble, 13-tool annotations, and callout decks.
  - **React / Podcast Mode (Pro · 3-Day Free Trial):** Native non-overlapping **Side-by-Side (`16:9` YouTube/Podcast)** and **Stacked Top/Bottom (`9:16` Shorts/Reels/TikTok)** split-screen MP4 compositing directly in Rust + Media Foundation, plus **Overlay PiP**, live mid-recording **⇄ Swap Panes** and **Split Ratio**, automatic Mic + Desktop Audio routing, unobstructed desktop playback, and a draggable invisible-to-capture **React Studio Live Mini-Preview**.
- **Phone Camera Polish & Zero Blank Circles in Recordings:** Unconnected camera waiting indicators now live exclusively inside invisible `presenter-hud` (`WDA_EXCLUDEFROMCAPTURE`) so a `"Waiting for Phone…"` circle never bakes into your MP4, paired with clear **SmartCast Android → Use as PC Camera** (zero browser warnings) and Chrome overlay-bubble recovery guidance.
- **SmartLaunch Security Hardening:** Strict WebView2 Content Security Policy (`script-src 'self'`), strict Smart System app-scope & clock-rollback verification, CycloneDX SBOM (`sbom.json`), `THIRD_PARTY_NOTICES.txt`, and NDPA 2023 / EULA / Refund / FAQ compliance docs.

## Core Highlights

- **100% Invisible Presenter Controls (Zero Black Box):** Slim Edge Pill, Side Quick Panel, Live Writer + Arabic/Harakat Keypad, Floating Word Control Strip, Camera Handles, Waiting Badges, and React Studio Mini-Preview run inside `presenter-hud` with Win32 `WDA_EXCLUDEFROMCAPTURE`.
- **Ultra-Lightweight Hardware Pipeline (~3.2 MB Installer):** Native Rust + `Windows.Graphics.Capture` + Media Foundation hardware H.264/AAC (NVENC / Intel QuickSync / AMD AMF with SW fallback) + WASAPI loopback/mic + procedural 48 kHz SFX. Zero Electron, zero bundled FFmpeg.
- **13 Annotation Tools & Smart Auto-Gesture:** Smart Auto, Straight/Curved/Double Arrows, Circle+Arrow, Oval, Underline, Highlighter, Box, Spotlight, Step Badges, Check/Cross stamps, silky spring trails, configurable fade hold (`1–10s`), and Pin mode.
- **Quranic Arabic + Harakat & 7 Animated Callouts:** Bundled `Amiri Quran`, `Amiri`, and `Scheherazade New` (SIL OFL 1.1) fonts, built-in Arabic + 12 Harakat + 4 Tajweed presets keypad, 4 themes (`Dark Glass`, `Light Card`, `Accent Pill`, `Tajweed Gold`), 7 60fps ligature-safe animations, and 1:1 Android `v1` JSON deck sync.
- **All 3 Phone Camera Modes (100% Free):** System/Virtual Webcams, Wi-Fi / Phone Hotspot QR (native SmartCast Android zero-warning stream OR mobile browser WebRTC), and Wired USB Android Bridge (`adb reverse`).
- **Unified SmartCast Pro Licensing (`₦20,000` Lifetime + 3-Day Free Trial):** One Smart System / Paystack key (`SC-PRO-...`) unlocks both **SmartCast Android** and **SmartCast Desktop**.

## Default Global Hotkeys

| Shortcut | Action |
| :--- | :--- |
| `Hold Shift` *(Customizable)* | Draw over text/apps with 0% text selection (when Draw Mode is ON; customizable to `Shift` / `Alt` / `Alt+Shift` / `Off`) |
| `Ctrl + Shift + R` | Start / Stop Recording |
| `Ctrl + Shift + P` | Pause / Resume Recording |
| `Ctrl + Shift + D` | Toggle Draw Mode |
| `Ctrl + Shift + T` | Open Invisible Live Writer (English & Arabic + Harakat) |
| `Ctrl + Shift + C` | Toggle Camera On/Off |
| `Ctrl + Shift + H` | Toggle Camera Bubble ↔ Half-Screen Reaction Split (Pro) |
| `Ctrl + Shift + X` | Clear All Pinned Annotations & Active Callout |
| `Ctrl + Shift + Right / Left` | Pop Next / Previous Card in Active Deck |
| `Ctrl + Shift + M` | Reopen / Focus Dashboard from System Tray |

## Building & Verifying from Source (Windows 10/11 64-bit, GNU MinGW64)

```powershell
npm install
npx vitest run
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --bundles nsis
```

Installer output: `src-tauri/target/release/bundle/nsis/SmartCast_1.1.0_x64-setup.exe`

## Legal & Open Source Notices
- [Terms of Service, EULA & Refund Policy](docs/legal/TERMS_AND_EULA.md)
- [Privacy Policy (Offline-First & NDPA 2023)](docs/legal/PRIVACY_POLICY.md)
- [Product FAQ & Troubleshooting](docs/legal/FAQ.md)
- [Third-Party Open Source & Asset Notices](THIRD_PARTY_NOTICES.txt) · [CycloneDX SBOM](sbom.json)
