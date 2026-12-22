# Changelog

All notable changes to this project will be documented in this file.

## [1.0.0] - 2026-12-21

### Added
- Unit tests in backend covering CORS origin filtering, combined MPRIS metadata parsing, and `UserPrefs` persistence.
- `always_on_top` persistence alongside widget position with monitor bounds clamping on restore.
- Four base themes exposed in the theme drawer (`terracotta`, `midnight`, `sage`, `aluminum`).
- `spotify_error` query parameter handling with automatic URL cleanup and popover display.
- `Escape` key and outside-click dismissal for the theme drawer and Spotify popover.
- MIT `LICENSE`, `CHANGELOG.md`, and cross-platform GitHub Actions CI workflow (Linux and Windows).

### Changed
- Separated `AppConfig` (`RwLock`) from `Mutex<SpotifyClient>` so `/api/prefs` never blocks on Spotify HTTP calls.
- Reduced Linux MPRIS polling in `get_state()` from 4 `playerctl` invocations to 1 combined call with fallback from `-p spotify` to the active player.
- Extrapolated Windows SMTC `progress_ms` using `LastUpdatedTime()` while playing (clamped to `duration_ms`).
- Cached `widget.log` and `widget-pos.json` paths with `OnceLock` and debounced Windows `WindowEvent::Moved` writes.
- Added HTTP connect/request timeouts and dynamic crate version `user_agent` in `SpotifyClient`.
- Stopped `requestAnimationFrame` playback loop and paused Spotify polling when idle or hidden, with automatic backend reconnect retries.
- Enabled CoverFlow playback via `/api/player/play` whenever `spotifyAuthenticated` is true.
- Lowered `midnight` theme `backdrop-filter` blur from `42px` to `18px`.
- Stopped tracking generated `desktop/dist/index.html` and added `desktop/dist/` to `.gitignore`.

### Security
- Restricted CORS to `http://127.0.0.1:*`, `http://localhost:*`, `tauri://localhost`, `http://tauri.localhost`, and `https://tauri.localhost` (removed wildcard `*`).
- Validated `open_external_url()` schemes/characters and replaced `cmd /C start` on Windows with `rundll32 url.dll,FileProtocolHandler`.
- Verified `GET /api/health` contains `vinyl-player-daemon` before reusing an existing port listener.
- Eliminated `innerHTML` for remote Spotify album data in CoverFlow and validated `http://`/`https://` cover URLs.
- Configured minimal functional Tauri CSP in `desktop/tauri.conf.json`.
