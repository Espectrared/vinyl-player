# Vinyl Player

Tactile, spatial vinyl turntable player with a 3D CoverFlow album selector, interactive scrubbing tonearm, vintage rotary volume knob, 26 real-time themes, an ultra-low-RAM Rust Spotify backend (~4 MB RSS), and a cross-platform transparent desktop widget (Linux + Windows via Tauri v2).

## Repository Structure
- `index.html` — Zero-build interactive UI (Web mode + transparent Desktop Widget mode via `?widget=1`).
- `backend/` — Reusable Rust core (`src/core/`) and standalone low-RAM HTTP daemon (`127.0.0.1:8888`).
- `desktop/` — Cross-platform **Tauri v2** transparent desktop widget (reuses `backend/` embedded in-process, works on **Linux** and **Windows**).
- Branch `quickshell-native` — Clean baseline preserved for a future native Linux/Wayland Quickshell QML widget.

## Running the Desktop Widget (Linux & Windows)
```bash
cd desktop
cargo build --release
./target/release/vinyl-player-widget
```
On Windows (PowerShell, with Rust + WebView2 included in Windows 10/11):
```powershell
cd desktop
cargo build --release
.\target\release\vinyl-player-widget.exe
```

## Running Standalone Web Daemon Only
```bash
cd backend
cargo build --release
./target/release/vinyl-player-backend
```
Then open `http://127.0.0.1:8888`.

## Connecting Spotify
1. **Spotify Web API (OAuth 2.0 PKCE)**:
   - Create an app at https://developer.spotify.com/dashboard and add Redirect URI `http://127.0.0.1:8888/callback`.
   - Click **Spotify** in the bottom dock, paste your **Client ID**, and click **Guardar y Conectar**.
2. **Spotify Desktop Local Fallback (Linux MPRIS)**:
   - When Spotify Desktop is running on Linux (`playerctl`), Play/Pause, Next, Previous, Tonearm Seek, and Rotary Volume sync automatically.
