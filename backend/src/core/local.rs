use super::models::PlayerState;

#[cfg(target_os = "linux")]
use super::mpris as platform;

#[cfg(target_os = "windows")]
use super::smtc as platform;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use crate::core::models::PlayerState;

    pub async fn is_available() -> bool {
        false
    }
    pub async fn get_state() -> Option<PlayerState> {
        None
    }
    pub async fn play() -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
    pub async fn pause() -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
    pub async fn next_track() -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
    pub async fn prev_track() -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
    pub async fn seek(_position_ms: u64) -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
    pub async fn set_volume(_volume_percent: u8) -> Result<(), String> {
        Err("Control local no soportado en esta plataforma".to_string())
    }
}

pub async fn is_available() -> bool {
    platform::is_available().await
}

pub async fn get_state() -> Option<PlayerState> {
    platform::get_state().await
}

pub async fn play() -> Result<(), String> {
    platform::play().await
}

pub async fn pause() -> Result<(), String> {
    platform::pause().await
}

pub async fn next_track() -> Result<(), String> {
    platform::next_track().await
}

pub async fn prev_track() -> Result<(), String> {
    platform::prev_track().await
}

pub async fn seek(position_ms: u64) -> Result<(), String> {
    platform::seek(position_ms).await
}

pub async fn set_volume(volume_percent: u8) -> Result<(), String> {
    platform::set_volume(volume_percent).await
}
