# SmartCast Desktop v1.1.0 — Frequently Asked Questions (FAQ)

### 1. Is there a free version before I buy?
Yes! SmartCast Desktop includes a **permanent Free Tier** (Full Desktop, App-Locked Window & Region recording, all 13 Smart Auto-Gesture annotation tools, customizable Hold-to-Draw, Arabic/Multilingual callout decks, and all 3 Phone Camera modes) **plus a full 3-Day (72-hour) Free Trial** of every Pro feature with zero upfront card required.

### 2. Does SmartCast work 100% offline? Is my screen or camera ever uploaded?
Yes — recording, annotations, callout decks, AI camera cutout, and Wi-Fi/USB Phone Camera streaming run **100% locally** on your PC and private LAN/USB cable. Internet is only needed once if you choose to activate a Smart System cloud Pro key (`SC-*`).

### 3. Is SmartCast Pro a subscription or a one-time Lifetime license?
One-time **Lifetime** license (`₦20,000`) — zero monthly subscriptions. Even better, **one single SmartCast Pro key unlocks both SmartCast Desktop (Windows) and SmartCast Android**.

### 4. Why did Chrome on my phone show a certificate warning or "Close any bubbles or overlays"?
- **Best Android Method (Zero Warnings):** Open **SmartCast Android → Use as PC Camera → Scan QR**. It connects natively over Wi-Fi or your Phone's Hotspot with zero browser certificate prompts and zero Android overlay-bubble blocks.
- **Browser / iPhone Fallback:** Because SmartCast's local Wi-Fi server runs privately on your LAN with a self-signed certificate, mobile browsers ask you to tap **Advanced → Proceed** once. On Android Chrome, Android's security policy blocks camera permission prompts whenever a floating bubble or accessibility overlay is visible on screen—hide any floating bubble and tap **Try Again**.

### 5. How do I draw circles/arrows over text without highlighting browser text?
In `v1.1.0`, SmartCast intercepts drawing at the Windows OS level (`WH_MOUSE_LL`), so apps underneath **never receive clicks while you draw**. By default (**Draw ON + Hold Key**):
- Keep Draw Mode ON and use your mouse normally to click, scroll, and work on text.
- **Hold `Shift` + drag** whenever you want to circle or point at text (0% text selection), then release `Shift` to return immediately to normal mouse control.
- You can customize both **Drawing Mouse Behavior** (`Hold Key` vs `Lock Screen`) and **Hold-to-Draw Key** (`Shift`, `Alt`, `Alt+Shift`, `Off`) in **Settings → 1. Arrows & Gestures** or the HUD Quick Panel.

### 6. How do I keep private apps (WhatsApp, Explorer, notes) out of my tutorial recording?
Select **🔒 App-Locked** under **Capture Target** and pick the exact window you want to teach from. SmartCast captures only that app's GPU surface via Windows Graphics Capture `CreateForWindow` and composites your drawings/callouts on top—switching away to other apps is never recorded. Choose **🖥 Full Desktop** whenever you want multi-app switching included.

### 7. How does React / Podcast Mode work?
Switch **Studio Mode** on the Home tab to **🎙️ React / Podcast Mode** *(Pro / 3-Day Free Trial)* and choose **Side-by-Side (`16:9`)** for YouTube/podcasts or **Stacked Top/Bottom (`9:16`)** for Shorts/Reels/TikTok. Your desktop video stays completely unobstructed while SmartCast records a clean split-screen MP4 with live **⇄ Swap Panes**, **Split Ratio**, **Mic + Desktop Audio**, and a draggable invisible-to-capture live mini-preview.

### 8. Which Windows versions and hardware are supported?
Windows 10 (Version 2004 / Build 19041 or newer) and Windows 11 (64-bit). Hardware H.264 GPU encoding uses NVIDIA NVENC, Intel QuickSync, or AMD AMF with automatic software H.264 fallback.

### 9. Why might Windows SmartScreen show an "Unknown Publisher" prompt on first install?
Until an EV Authenticode certificate or Microsoft Store MSIX listing is added, Windows SmartScreen prompts on new independent `.exe` installers. You can verify exact file integrity against the official SHA-256 hash published in `DISTRIBUTION_CHECKSUMS.sha256` on GitHub Releases and click **More info → Run anyway**.

### 10. How do refunds and support work?
SmartCast Pro is covered by our **14-Day Technical Performance Guarantee** (see [TERMS_AND_EULA.md](TERMS_AND_EULA.md)). For support, license transfers, or bug reports, email `support@smartstudio.app` (24–48 business hour response) or visit `https://smartstudioo.vercel.app/setup-guide.html`.
