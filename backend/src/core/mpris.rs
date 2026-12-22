#[cfg(target_os = "linux")]
use tokio::process::Command;

use super::models::{PlayerState, TrackInfo};

const COMBINED_FORMAT: &str =
    "{{status}}||{{mpris:trackid}}||{{title}}||{{artist}}||{{album}}||{{mpris:artUrl}}||{{mpris:length}}||{{position}}||{{volume}}";

/// Zero-config Linux fallback using `playerctl` (MPRIS D-Bus).
/// Prioritizes `-p spotify`, then falls back to the active MPRIS player.
#[cfg(target_os = "linux")]
async fn run_playerctl_for(player: Option<&str>, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("playerctl");
    if let Some(p) = player {
        cmd.arg("-p").arg(p);
    }
    let out = cmd.args(args).output().await.ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
async fn run_playerctl(args: &[&str]) -> Option<(String, bool)> {
    if let Some(out) = run_playerctl_for(Some("spotify"), args).await {
        return Some((out, true));
    }
    run_playerctl_for(None, args).await.map(|out| (out, false))
}

#[cfg(not(target_os = "linux"))]
async fn run_playerctl(_args: &[&str]) -> Option<(String, bool)> {
    None
}

pub(crate) fn parse_mpris_metadata(raw: &str, device_name: String) -> Option<PlayerState> {
    let parts: Vec<&str> = raw.trim().split("||").collect();
    if parts.len() < 9 {
        return None;
    }

    let is_playing = parts[0].eq_ignore_ascii_case("Playing");
    let id = parts[1].to_string();
    let title = parts[2].to_string();
    let artist = parts[3].to_string();
    let album = parts[4].to_string();
    let cover_url = if parts[5].is_empty() {
        None
    } else {
        Some(parts[5].to_string())
    };
    // mpris:length and position are in microseconds
    let duration_us = parts[6].parse::<u64>().unwrap_or(180_000_000);
    let duration_ms = duration_us / 1000;

    let pos_us = parts[7].parse::<f64>().unwrap_or(0.0);
    let progress_ms = (pos_us / 1000.0).max(0.0) as u64;

    let volume_percent = if parts[8].is_empty() {
        None
    } else {
        parts[8]
            .parse::<f64>()
            .ok()
            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
    };

    Some(PlayerState {
        source: "mpris".to_string(),
        is_playing,
        progress_ms,
        volume_percent,
        device_name: Some(device_name),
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

pub async fn is_available() -> bool {
    run_playerctl(&["status"]).await.is_some()
}

pub async fn get_state() -> Option<PlayerState> {
    let (meta, is_spotify) = run_playerctl(&["metadata", "--format", COMBINED_FORMAT]).await?;
    let device_name = if is_spotify {
        "Spotify Desktop (Local)".to_string()
    } else {
        "MPRIS Active Player".to_string()
    };
    parse_mpris_metadata(&meta, device_name)
}

pub async fn play() -> Result<(), String> {
    run_playerctl(&["play"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Reproductor local no detectado".to_string())
}

pub async fn pause() -> Result<(), String> {
    run_playerctl(&["pause"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Reproductor local no detectado".to_string())
}

pub async fn next_track() -> Result<(), String> {
    run_playerctl(&["next"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Reproductor local no detectado".to_string())
}

pub async fn prev_track() -> Result<(), String> {
    run_playerctl(&["previous"])
        .await
        .map(|_| ())
        .ok_or_else(|| "Reproductor local no detectado".to_string())
}

pub async fn seek(position_ms: u64) -> Result<(), String> {
    let sec = format!("{:.2}", (position_ms as f64) / 1000.0);
    run_playerctl(&["position", &sec])
        .await
        .map(|_| ())
        .ok_or_else(|| "No se pudo mover la posición en el reproductor local".to_string())
}

pub async fn set_volume(volume_percent: u8) -> Result<(), String> {
    let vol = format!("{:.2}", (volume_percent.min(100) as f64) / 100.0);
    run_playerctl(&["volume", &vol])
        .await
        .map(|_| ())
        .ok_or_else(|| "No se pudo cambiar el volumen en el reproductor local".to_string())
}
