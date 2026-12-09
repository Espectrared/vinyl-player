use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub duration_ms: u64,
    pub uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerState {
    pub source: String, // "spotify_api" | "spotify_idle" | "spotify_error" | "mpris" | "none"
    pub is_playing: bool,
    pub progress_ms: u64,
    pub volume_percent: Option<u8>,
    pub device_name: Option<String>,
    pub track: Option<TrackInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlbumItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: String,
    pub uri: String,
    pub kind: String, // "album" | "playlist"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub volume_percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    pub configured: bool,
    pub authenticated: bool,
    pub redirect_uri: String,
    pub mpris_available: bool,
    pub client_id_hint: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PlayRequest {
    pub context_uri: Option<String>,
    pub uris: Option<Vec<String>>,
    pub device_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SeekRequest {
    pub position_ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct VolumeRequest {
    pub volume_percent: u8,
}

#[derive(Debug, Deserialize)]
pub struct ConfigRequest {
    pub client_id: String,
}
