#[cfg(target_os = "linux")]
use tokio::process::Command;

use super::models::{PlayerState, TrackInfo};

/// Zero-config Linux fallback using `playerctl -p spotify` (MPRIS D-Bus).
/// Works with Spotify Desktop even before OAuth setup or without Spotify Premium.
#[cfg(target_os = "linux")]
async fn run_playerctl(args: &[&str]) -> Option<String> {
    let out = Command::new("playerctl")
        .arg("-p")
        .arg("spotify")
        .args(args)
        .output()
        .await
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

#[cfg(not(target_os = "linux"))]
async fn run_playerctl(_args: &[&str]) -> Option<String> {
    None
}

pub async fn is_available() -> bool {
    run_playerctl(&["status"]).await.is_some()
}

pub async fn get_state() -> Option<PlayerState> {
    let status = run_playerctl(&["status"]).await?;
    let is_playing = status.eq_ignore_ascii_case("Playing");

    let meta = run_playerctl(&[
        "metadata",
        "--format",
        "{{mpris:trackid}}||{{title}}||{{artist}}||{{album}}||{{mpris:artUrl}}||{{mpris:length}}",
    ])
    .await?;

    let parts: Vec<&str> = meta.split("||").collect();
    if parts.len() < 6 {
        return None;
    }

    let id = parts[0].to_string();
    let title = parts[1].to_string();
    let artist = parts[2].to_string();
    let album = parts[3].to_string();
    let cover_url = if parts[4].is_empty() {
        None
    } else {
        Some(parts[4].to_string())
    };
    // mpris:length is in microseconds
    let duration_us = parts[5].parse::<u64>().unwrap_or(180_000_000);
    let duration_ms = duration_us / 1000;

    let pos_sec = run_playerctl(&["position"])
        .await
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let progress_ms = (pos_sec * 1000.0).max(0.0) as u64;

    let volume_percent = run_playerctl(&["volume"])
        .await
        .and_then(|s| s.parse::<f64>().ok())
        .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8);

    Some(PlayerState {
        source: "mpris".to_string(),
        is_playing,
        progress_ms,
        volume_percent,
        device_name: Some("Spotify Desktop (Local)".to_string()),
        track: if title.is_empty() {
            None
        } else {
            Some(TrackInfo {
                id,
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
}

pub async fn play() -> Result<(), String> {
    run_playerctl(&["play"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Spotify Desktop local no detectado".to_string())
}

pub async fn pause() -> Result<(), String> {
    run_playerctl(&["pause"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Spotify Desktop local no detectado".to_string())
}

pub async fn next_track() -> Result<(), String> {
    run_playerctl(&["next"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Spotify Desktop local no detectado".to_string())
}

pub async fn prev_track() -> Result<(), String> {
    run_playerctl(&["previous"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Spotify Desktop local no detectado".to_string())
}

pub async fn seek(position_ms: u64) -> Result<(), String> {
    let sec = format!("{:.2}", (position_ms as f64) / 1000.0);
    run_playerctl(&["position", &sec])
        .await
        .map(|_| ())
        .ok_or_else(|| "No se pudo mover la posición en Spotify Desktop".to_string())
}

pub async fn set_volume(volume_percent: u8) -> Result<(), String> {
    let vol = format!("{:.2}", (volume_percent.min(100) as f64) / 100.0);
    run_playerctl(&["volume", &vol])
        .await
        .map(|_| ())
        .ok_or_else(|| "No se pudo cambiar el volumen en Spotify Desktop".to_string())
}
