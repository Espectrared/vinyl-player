#[cfg(target_os = "windows")]
mod imp {
    use crate::core::models::{PlayerState, TrackInfo};
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::sync::{Mutex, OnceLock};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    static COVER_CACHE: OnceLock<Mutex<(String, Option<String>)>> = OnceLock::new();

    fn init_com_for_thread() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    fn pick_session() -> Option<(GlobalSystemMediaTransportControlsSession, String)> {
        init_com_for_thread();
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()?
            .get()
            .ok()?;

        // Prefer Spotify Desktop session if present
        if let Ok(sessions) = manager.GetSessions() {
            let count = sessions.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(s) = sessions.GetAt(i) {
                    let app_id = s
                        .SourceAppUserModelId()
                        .map(|h| h.to_string_lossy())
                        .unwrap_or_default();
                    if app_id.to_ascii_lowercase().contains("spotify") {
                        return Some((s, "Spotify Desktop (Windows)".to_string()));
                    }
                }
            }
        }

        // Otherwise fall back to the active Windows media session
        let current = manager.GetCurrentSession().ok()?;
        let app_id = current
            .SourceAppUserModelId()
            .map(|h| h.to_string_lossy())
            .unwrap_or_else(|_| "Windows Media".to_string());
        let label = if app_id.to_ascii_lowercase().contains("spotify") {
            "Spotify Desktop (Windows)".to_string()
        } else {
            format!("Windows Media ({})", app_id.split('!').next().unwrap_or(&app_id))
        };
        Some((current, label))
    }

    fn read_thumbnail_data_uri(
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<String> {
        let thumb_ref = props.Thumbnail().ok()?;
        let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
        if loaded == 0 {
            return None;
        }
        let mut buf = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut buf).ok()?;

        let mime = if buf.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            "image/png"
        } else if buf.starts_with(b"RIFF") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        Some(format!("data:{mime};base64,{}", STANDARD.encode(&buf)))
    }

    fn cached_cover(
        key: &str,
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<String> {
        let lock = COVER_CACHE.get_or_init(|| Mutex::new((String::new(), None)));
        if let Ok(guard) = lock.lock() {
            if guard.0 == key {
                return guard.1.clone();
            }
        }
        let cover = read_thumbnail_data_uri(props);
        if let Ok(mut guard) = lock.lock() {
            guard.0 = key.to_string();
            guard.1 = cover.clone();
        }
        cover
    }

    pub async fn is_available() -> bool {
        tokio::task::spawn_blocking(|| pick_session().is_some())
            .await
            .unwrap_or(false)
    }

    pub async fn get_state() -> Option<PlayerState> {
        tokio::task::spawn_blocking(|| {
            let (session, device_name) = pick_session()?;
            let pb = session.GetPlaybackInfo().ok()?;
            let status = pb.PlaybackStatus().ok()?;
            let is_playing =
                status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

            let tl = session.GetTimelineProperties().ok();
            let (progress_ms, duration_ms) = match tl {
                Some(t) => {
                    let pos = t.Position().map(|ts| ts.Duration / 10_000).unwrap_or(0).max(0) as u64;
                    let end = t.EndTime().map(|ts| ts.Duration / 10_000).unwrap_or(180_000).max(1_000) as u64;
                    let extrapolated = if is_playing {
                        if let Ok(updated) = t.LastUpdatedTime() {
                            // Windows FILETIME epoch (1601-01-01) to Unix epoch (1970-01-01) in 100ns ticks
                            const FILETIME_TO_UNIX_TICKS: i64 = 116_444_736_000_000_000;
                            let now_ticks = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| (d.as_nanos() / 100) as i64 + FILETIME_TO_UNIX_TICKS)
                                .unwrap_or(updated.UniversalTime);
                            let elapsed_ms = ((now_ticks - updated.UniversalTime) / 10_000).max(0) as u64;
                            pos.saturating_add(elapsed_ms).min(end)
                        } else {
                            pos.min(end)
                        }
                    } else {
                        pos.min(end)
                    };
                    (extrapolated, end)
                }
                None => (0, 180_000),
            };

            let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = props.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
            let artist = props.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
            let album = props
                .AlbumTitle()
                .map(|h| h.to_string_lossy())
                .unwrap_or_default();

            let track_key = format!("{title}||{artist}||{album}");
            let cover_url = if title.is_empty() {
                None
            } else {
                cached_cover(&track_key, &props)
            };

            Some(PlayerState {
                source: "smtc".to_string(),
                is_playing,
                progress_ms,
                volume_percent: None,
                device_name: Some(device_name),
                track: if title.is_empty() {
                    None
                } else {
                    Some(TrackInfo {
                        id: track_key,
                        title,
                        artist,
                        album,
                        cover_url,
                        duration_ms,
                        uri: None,
                    })
                },
                error: None,
            })
        })
        .await
        .ok()
        .flatten()
    }

    pub async fn play() -> Result<(), String> {
        tokio::task::spawn_blocking(|| {
            let (session, _) =
                pick_session().ok_or_else(|| "No hay sesión multimedia activa en Windows".to_string())?;
            session
                .TryPlayAsync()
                .and_then(|op| op.get())
                .map(|_| ())
                .map_err(|e| format!("Windows SMTC play error: {e}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn pause() -> Result<(), String> {
        tokio::task::spawn_blocking(|| {
            let (session, _) =
                pick_session().ok_or_else(|| "No hay sesión multimedia activa en Windows".to_string())?;
            session
                .TryPauseAsync()
                .and_then(|op| op.get())
                .map(|_| ())
                .map_err(|e| format!("Windows SMTC pause error: {e}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn next_track() -> Result<(), String> {
        tokio::task::spawn_blocking(|| {
            let (session, _) =
                pick_session().ok_or_else(|| "No hay sesión multimedia activa en Windows".to_string())?;
            session
                .TrySkipNextAsync()
                .and_then(|op| op.get())
                .map(|_| ())
                .map_err(|e| format!("Windows SMTC next error: {e}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn prev_track() -> Result<(), String> {
        tokio::task::spawn_blocking(|| {
            let (session, _) =
                pick_session().ok_or_else(|| "No hay sesión multimedia activa en Windows".to_string())?;
            session
                .TrySkipPreviousAsync()
                .and_then(|op| op.get())
                .map(|_| ())
                .map_err(|e| format!("Windows SMTC previous error: {e}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn seek(position_ms: u64) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            let (session, _) =
                pick_session().ok_or_else(|| "No hay sesión multimedia activa en Windows".to_string())?;
            let ticks = (position_ms as i64).saturating_mul(10_000);
            session
                .TryChangePlaybackPositionAsync(ticks)
                .and_then(|op| op.get())
                .map(|_| ())
                .map_err(|e| format!("Windows SMTC seek error: {e}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn set_volume(_volume_percent: u8) -> Result<(), String> {
        // SMTC does not expose per-session volume control; Spotify Web API handles remote volume
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use crate::core::models::PlayerState;

    pub async fn is_available() -> bool {
        false
    }
    pub async fn get_state() -> Option<PlayerState> {
        None
    }
    pub async fn play() -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
    pub async fn pause() -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
    pub async fn next_track() -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
    pub async fn prev_track() -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
    pub async fn seek(_position_ms: u64) -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
    pub async fn set_volume(_volume_percent: u8) -> Result<(), String> {
        Err("SMTC solo disponible en Windows".to_string())
    }
}

pub use imp::{get_state, is_available, next_track, pause, play, prev_track, seek, set_volume};
