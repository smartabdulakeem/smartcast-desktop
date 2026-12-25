# SmartCast Desktop (`v1.0.0`)

Ultra-lightweight native teaching screen recorder, Smart Auto-Gesture annotation overlay, Quranic Arabic & multilingual animated callout engine, and multi-mode Phone Camera studio for **Windows 10 (Build 19041+) & Windows 11 (64-bit)**.

## Highlights

- **100% Invisible Presenter Controls (Zero Black Box):** Every presenter-only control (Slim Edge Pill, Side Quick Panel, Live Writer + Arabic/Harakat Keypad, Floating Word Control Strip, Camera Resize Arrow `⤢`, Split Drag Handle, and Countdown HUD) runs inside `presenter-hud` with Win32 `WDA_EXCLUDEFROMCAPTURE`—visible to you, completely invisible in your recorded video.
- **Ultra-Lightweight Hardware Pipeline:** Native Rust + `Windows.Graphics.Capture` + Media Foundation hardware H.264/AAC (NVENC / Intel QuickSync / AMD AMF with automatic software fallback) + WASAPI system loopback, microphone, and procedural 48 kHz SFX. No Electron, no bundled Chromium, no bundled FFmpeg.
- **13 Annotation Tools & Smart Auto-Gesture:** Circle+Arrow, Straight/Curved/Double Arrows, Underline, Highlighter, Box, Spotlight, Step Badges, Check/Cross stamps, silky spring trails, configurable fade hold (`1–10s`), and Pin mode.
- **Quranic Arabic + Harakat & 7 Animated Callouts:** Bundled `Amiri Quran`, `Amiri`, and `Scheherazade New` fonts, built-in Arabic + 12 Harakat + 4 Tajweed presets keypad, 4 card themes (`Dark Glass`, `Light Card`, `Accent Pill`, `Tajweed Gold`), 7 60fps ligature-safe animations, and 100% Android-compatible `v1` JSON callout decks.
- **Multi-Mode Phone Camera (Free):**
  1. **System & Virtual Webcams:** Built-in laptop cameras, USB webcams, DSLR capture cards, Android 14+ USB Webcam, Windows Phone Link, Camo, Iriun, DroidCam.
  2. **Instant Wi-Fi QR Browser Link (Zero-App — Android & iPhone):** Scan the QR code on local Wi-Fi for private WebRTC video with Front/Back flip, 720p/1080p toggle, Torch, and Dim Screen mode. *(Tap "Advanced → Proceed" once for the local self-signed HTTPS certificate.)*
  3. **Wired USB Android Bridge (Zero-Lag, Zero-Wi-Fi):** Plug in an Android phone with USB Debugging enabled; SmartCast runs `adb reverse` and opens `http://127.0.0.1:<port>/cam` with zero certificate prompt and zero Wi-Fi lag.
- **Unified SmartCast Pro Licensing (`₦20,000`):** Includes a 3-Day Free Trial. One Smart System key (`SC-PRO-...`) unlocks both **SmartCast Android** and **SmartCast Desktop**.

## Default Global Hotkeys

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + Shift + R` | Start / Stop Recording |
| `Ctrl + Shift + P` | Pause / Resume Recording |
| `Ctrl + Shift + D` | Toggle Draw Mode (Click-Through ↔ Annotate) |
| `Ctrl + Shift + T` | Open Invisible Live Writer (English & Arabic + Harakat) |
| `Ctrl + Shift + C` | Toggle Camera Bubble On/Off |
| `Ctrl + Shift + H` | Toggle Camera Bubble ↔ Half-Screen Reaction Split |
| `Ctrl + Shift + X` | Clear All Pinned Annotations & Active Callout |
| `Ctrl + Shift + Right / Left` | Pop Next / Previous Card in Active Deck |

## Building from Source (Windows 10/11 64-bit)

```powershell
npm install
npx vitest run
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --bundles nsis
```

Installer output: `src-tauri/target/release/bundle/nsis/SmartCast_1.0.0_x64-setup.exe`
