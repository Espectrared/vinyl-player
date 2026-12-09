# Vinyl Player

Tactile, spatial vinyl turntable player with a 3D CoverFlow album selector, interactive scrubbing tonearm, vintage rotary volume knob, 26 real-time themes, and an ultra-low-RAM Rust backend for Spotify.

## Architecture (Ready for Multi-Target Expansion)
- `index.html` — Zero-build interactive UI (works standalone or served by the daemon).
- `backend/src/core/` — Reusable Rust core (`spotify.rs`, `mpris.rs`, `config.rs`, `models.rs`) ready to be shared across Web, Tauri desktop widgets, Wayland overlays, system tray apps, or CLI tools.
- `backend/src/main.rs` — Single-threaded (`tokio::current_thread`) HTTP daemon (`127.0.0.1:8888`).

## Running the Backend
```bash
cd backend
cargo build --release
./target/release/vinyl-player-backend
```
Then open `http://127.0.0.1:8888`.

## Connecting Spotify
1. **Spotify Web API (OAuth 2.0 PKCE — Full CoverFlow + Remote Control)**:
   - Create an app at https://developer.spotify.com/dashboard.
   - Add Redirect URI: `http://127.0.0.1:8888/callback`.
   - Click **Spotify** in the bottom dock, paste your **Client ID**, and click **Guardar y Conectar** (or export `SPOTIFY_CLIENT_ID=...` before starting the daemon).
2. **Spotify Desktop Local Fallback (Linux MPRIS)**:
   - If Spotify Desktop is running locally on Linux (`playerctl`), Play/Pause, Next, Previous, Tonearm Seek, and Rotary Volume sync automatically even without a Spotify Developer Client ID.
