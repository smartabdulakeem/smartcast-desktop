# SmartCast Desktop — Privacy Policy (Offline-First & NDPA 2023)

**Effective Date:** January 1, 2027 · **Version:** 1.1.0
**Data Controller:** SmartStudio ([https://smartstudioo.vercel.app](https://smartstudioo.vercel.app))
**Privacy / DPO Contact:** `privacy@smartstudio.app` · **Canonical Web Privacy URL:** `https://smartstudioo.vercel.app/legal/privacy.html`

---

## 1. Zero Telemetry & 100% Local Media Processing
SmartCast Desktop is engineered offline-first:
- **Zero Analytics, Zero Ads, Zero Tracking:** SmartCast Desktop ships with zero third-party ad SDKs, zero behavioral trackers, and zero automatic crash telemetry.
- **Media Stays on Your PC:** Screen, App-Locked Window, Region, Webcam, Phone Camera, Microphone, and Desktop Audio streams are encoded directly to local `.mp4` files inside your chosen folder (default `%USERPROFILE%\Videos\SmartCast`). Nothing is ever uploaded to SmartStudio servers.
- **Private Local Phone Camera Bridges:** Both Wi-Fi / Hotspot QR (local TLS WebRTC / native socket) and Wired USB Android Bridge (`127.0.0.1` ADB reverse) run strictly on your private LAN or USB loopback with random 128-bit per-session pairing tokens—zero external cloud relays.
- **Local AI Cutout:** Optional Pro AI background segmentation runs locally on your PC using bundled weights (`selfie_segmenter.tflite`).

## 2. Data Stored Locally on Your Computer
- `%APPDATA%\SmartCast\settings.json` — Preferences, studio layout, masked/cached license status, and optional salted SHA-256 App Lock PIN hash (never plaintext).
- `%APPDATA%\SmartCast\decks\*.json` — Your local callout decks.
- `%APPDATA%\SmartCast\certs\` — Locally generated self-signed LAN TLS certificate for the Wi-Fi QR phone camera server.
- `HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs` — Local trial start timestamp used strictly to enforce the 3-Day Free Trial offline.

## 3. Third-Party Processors (Only When Manually Triggered)
- **Smart System (Google Cloud Firestore):** Contacted over HTTPS **only** when you manually click **Activate Key** with a Smart System cloud key (`SC-*` / `SS-*`) for a read-only single-document license lookup (`allow get: if true`).
- **Paystack / Flutterwave / Gumroad:** External checkout pages opened only if you click **Upgrade to SmartCast Pro** in your browser.

## 4. Nigeria NDPA 2023 & GAID Compliance
- **Lawful Basis (Section 25):** Minimal license lookup and local trial state are processed solely for contract performance and legitimate anti-piracy protection.
- **Data Subject Rights (Part IV):** You have the right to request access, rectification, erasure, restriction, portability, or objection regarding any personal licensing/order records held by SmartStudio, or to lodge a complaint with the **Nigeria Data Protection Commission (NDPC)**.
- **DPO Contact (Section 31):** Contact `privacy@smartstudio.app` for all privacy or NDPA inquiries.
- **Cross-Border Transfers (Sections 41–43):** Cloud license lookups (Google Cloud Firestore) and checkout processors (Paystack, Flutterwave, Gumroad) operate over TLS encryption with vendor data-protection safeguards.
- **72-Hour Breach Protocol:** Any qualifying personal-data breach affecting SmartStudio licensing records is reported to the NDPC within **72 hours** and communicated promptly to affected users.

## 5. GDPR / UK GDPR & California (CCPA/CPRA)
SmartStudio does **not** sell or share personal information. EU/UK and California users may email `privacy@smartstudio.app` for access or deletion requests (fulfilled within 30 days). Local PC data can be erased instantaneously by deleting `%APPDATA%\SmartCast` and uninstalling SmartCast.
