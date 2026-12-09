# Vinyl Player

A tactile, spatial vinyl turntable player featuring a 3D CoverFlow album selector, interactive scrubbing tonearm, vintage rotary volume knob, 26 real-time themes, an ultra-low-RAM Rust Spotify backend (~4 MB RSS), and a cross-platform transparent desktop widget for **Linux** and **Windows** (Tauri v2).

<p align="center">
  <img src="./assets/demo.gif" alt="Vinyl Player interactive demo" width="760" />
</p>

<p align="center">
  <sub><a href="./assets/demo.mp4">Watch full HD demo video (MP4)</a> &nbsp;·&nbsp; <a href="https://github.com/Espectrared/vinyl-player/releases/latest"><strong>Download latest release (Windows .exe &amp; Linux)</strong></a></sub>
</p>

## Download (Prebuilt Binaries)
No Rust installation required — grab the ready-to-run binaries from [**Releases**](https://github.com/Espectrared/vinyl-player/releases/latest):
- **Windows 10/11**: Download `vinyl-player-widget-windows-x86_64.exe` and double-click to launch the transparent desktop widget.
- **Linux (`x86_64`)**: Download `vinyl-player-widget-linux-x86_64`, run `chmod +x vinyl-player-widget-linux-x86_64`, and launch it (requires `webkit2gtk-4.1`).

## Highlights
- **Interactive Turntable**: Spinning vinyl with a draggable tonearm that seeks playback directly, auto-plays on drop, and stops cleanly when returned to rest.
- **Dual Display Modes**: Switch between classic **Album Sleeve + Vinyl** and **Real Spinning Vinyl** with the album artwork centered on the vinyl label.
- **3D CoverFlow Selector**: Perspective album carousel with spring physics, drag, mouse wheel, and keyboard navigation (`←` / `→`, `Enter`, `Esc`), synced with your Spotify albums & playlists.
- **26 Live-Preview Themes**: 4 core materials + 22 curated 5-color palettes previewed in real time from a lateral glassmorphic drawer.
- **Vintage Rotary Volume Knob**: Drag vertically, scroll with the mouse wheel, or double-click to mute — synced live with Spotify volume.
- **Ultra-Low-RAM Rust Backend**: Single-threaded async daemon (~**4 MB RAM**, 1 OS thread, 2.4 MB binary) with OAuth 2.0 PKCE for Spotify Web API + automatic Linux MPRIS (`playerctl`) fallback.
- **Cross-Platform Desktop Widget**: Frameless, transparent desktop widget that pins directly to your desktop background (**Wayland `layer-shell` Bottom Layer** on Linux + **Win32 `HWND_BOTTOM`** on Windows), with live position & layer switching from the System Tray.

## Repository Structure
- `index.html` — Zero-build interactive UI (Web mode + transparent Desktop Widget mode via `?widget=1`).
- `backend/` — Reusable Rust core (`src/core/`) and standalone low-RAM HTTP daemon (`127.0.0.1:8888`).
- `desktop/` — Cross-platform **Tauri v2** transparent desktop widget (reuses `backend/` embedded in-process).
- Branch [`quickshell-native`](../../tree/quickshell-native) — Clean baseline preserved for a future native Linux/Wayland Quickshell QML widget.

## Running the Desktop Widget (Linux & Windows)

### Linux
```bash
cd desktop
cargo build --release
./target/release/vinyl-player-widget
```

### Windows (PowerShell)
```powershell
cd desktop
cargo build --release
.\target\release\vinyl-player-widget.exe
```

## Running the Standalone Web Daemon Only
```bash
cd backend
cargo build --release
./target/release/vinyl-player-backend
```
Then open `http://127.0.0.1:8888`.

## Connecting Spotify
1. **Zero-Setup Local Mode (Windows SMTC & Linux MPRIS)**:
   - Just open **Spotify Desktop** on **Windows 10/11** (or Linux with `playerctl`) and play any song — the widget automatically syncs live title, artist, album art, Play/Pause, Next/Previous, and Tonearm Seek with **no Client ID or Spotify Developer account required**.
2. **Spotify Web API (OAuth 2.0 PKCE — Optional for CoverFlow Library & Remote Volume)**:
   - Create an app at https://developer.spotify.com/dashboard and add Redirect URI `http://127.0.0.1:8888/callback`.
   - Click **Spotify** in the bottom dock, paste your **Client ID**, and click **Guardar y Conectar**.
