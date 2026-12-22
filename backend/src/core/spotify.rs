use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::config::{AppConfig, StoredTokens};
use super::models::{AlbumItem, DeviceInfo, PlayerState, TrackInfo};

const SPOTIFY_AUTH_URL: &str = "https://accounts.spotify.com/authorize";
const SPOTIFY_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SPOTIFY_API_BASE: &str = "https://api.spotify.com/v1";

const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing user-library-read playlist-read-private user-read-recently-played";

#[derive(Debug, Clone)]
pub struct PendingPkce {
    pub state: String,
    pub verifier: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub struct SpotifyClient {
    http: Client,
    pub config: AppConfig,
    tokens: Option<StoredTokens>,
    pending_pkce: Option<PendingPkce>,
}

impl SpotifyClient {
    pub fn new(config: AppConfig) -> Self {
        let tokens = config.load_tokens();
        let http = Client::builder()
            .user_agent(concat!("vinyl-player-daemon/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .expect("failed to build reqwest client");
        Self {
            http,
            config,
            tokens,
            pending_pkce: None,
        }
    }

    pub fn is_configured(&self) -> bool {
        self.config
            .spotify_client_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn is_authenticated(&self) -> bool {
        self.tokens.is_some()
    }

    pub fn client_id_hint(&self) -> Option<String> {
        self.config.spotify_client_id.as_ref().map(|id| {
            if id.len() > 8 {
                format!("{}…{}", &id[..4], &id[id.len() - 4..])
            } else {
                id.clone()
            }
        })
    }

    pub fn start_pkce_auth(&mut self) -> Result<String, String> {
        let client_id = self
            .config
            .spotify_client_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Falta configurar SPOTIFY_CLIENT_ID".to_string())?;

        let verifier = random_urlsafe(48);
        let state = random_urlsafe(24);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        self.pending_pkce = Some(PendingPkce {
            state: state.clone(),
            verifier,
        });

        let redirect_uri = self.config.redirect_uri();
        let url = format!(
            "{SPOTIFY_AUTH_URL}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}&code_challenge_method=S256&code_challenge={}",
            urlencoding::encode(&client_id),
            urlencoding::encode(&redirect_uri),
            urlencoding::encode(SCOPES),
            urlencoding::encode(&state),
            urlencoding::encode(&challenge),
        );
        Ok(url)
    }

    pub async fn exchange_code(&mut self, code: &str, state: &str) -> Result<(), String> {
        let pending = self
            .pending_pkce
            .take()
            .ok_or_else(|| "No hay flujo OAuth activo".to_string())?;
        if pending.state != state {
            return Err("Parámetro state inválido".to_string());
        }
        let client_id = self
            .config
            .spotify_client_id
            .clone()
            .ok_or_else(|| "SPOTIFY_CLIENT_ID no configurado".to_string())?;

        let redirect_uri = self.config.redirect_uri();
        let res = self
            .http
            .post(SPOTIFY_TOKEN_URL)
            .form(&[
                ("client_id", client_id.as_str()),
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect_uri.as_str()),
                ("code_verifier", pending.verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("Error de red con Spotify: {e}"))?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Spotify token error ({status}): {body}"));
        }

        let tr: TokenResponse = res.json().await.map_err(|e| e.to_string())?;
        let stored = StoredTokens {
            access_token: tr.access_token,
            refresh_token: tr.refresh_token,
            expires_at: unix_now() + tr.expires_in,
        };
        self.config.save_tokens(&stored)?;
        self.tokens = Some(stored);
        Ok(())
    }

    pub fn logout(&mut self) {
        self.tokens = None;
        self.pending_pkce = None;
        self.config.clear_tokens();
    }

    async fn valid_access_token(&mut self) -> Result<String, String> {
        let Some(current) = self.tokens.clone() else {
            return Err("No autenticado en Spotify".to_string());
        };

        if unix_now() + 60 < current.expires_at {
            return Ok(current.access_token);
        }

        let refresh_token = current
            .refresh_token
            .clone()
            .ok_or_else(|| "Token expirado y sin refresh_token".to_string())?;
        let client_id = self
            .config
            .spotify_client_id
            .clone()
            .ok_or_else(|| "SPOTIFY_CLIENT_ID no configurado".to_string())?;

        let res = self
            .http
            .post(SPOTIFY_TOKEN_URL)
            .form(&[
                ("client_id", client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("Error renovando token: {e}"))?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Error refrescando token ({status}): {body}"));
        }

        let tr: TokenResponse = res.json().await.map_err(|e| e.to_string())?;
        let updated = StoredTokens {
            access_token: tr.access_token.clone(),
            refresh_token: tr.refresh_token.or(current.refresh_token),
            expires_at: unix_now() + tr.expires_in,
        };
        let _ = self.config.save_tokens(&updated);
        self.tokens = Some(updated);
        Ok(tr.access_token)
    }

    pub async fn get_playback_state(&mut self) -> Result<Option<PlayerState>, String> {
        let token = self.valid_access_token().await?;
        let res = self
            .http
            .get(format!("{SPOTIFY_API_BASE}/me/player"))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if res.status().as_u16() == 204 {
            return Ok(None);
        }
        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Spotify player state ({status}): {body}"));
        }

        let v: Value = res.json().await.map_err(|e| e.to_string())?;
        let is_playing = v["is_playing"].as_bool().unwrap_or(false);
        let progress_ms = v["progress_ms"].as_u64().unwrap_or(0);
        let volume_percent = v["device"]["volume_percent"].as_u64().map(|n| n.min(100) as u8);
        let device_name = v["device"]["name"].as_str().map(|s| s.to_string());

        let track = v.get("item").and_then(|item| {
            if item.is_null() {
                return None;
            }
            let title = item["name"].as_str()?.to_string();
            let id = item["id"].as_str().unwrap_or("unknown").to_string();
            let artists = item["artists"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let album = item["album"]["name"].as_str().unwrap_or("").to_string();
            let cover_url = item["album"]["images"]
                .as_array()
                .and_then(|imgs| imgs.first())
                .and_then(|img| img["url"].as_str())
                .map(|s| s.to_string());
            let duration_ms = item["duration_ms"].as_u64().unwrap_or(180_000);
            let uri = item["uri"].as_str().map(|s| s.to_string());

            Some(TrackInfo {
                id,
                title,
                artist: artists,
                album,
                cover_url,
                duration_ms,
                uri,
            })
        });

        Ok(Some(PlayerState {
            source: "spotify_api".to_string(),
            is_playing,
            progress_ms,
            volume_percent,
            device_name,
            track,
            error: None,
        }))
    }

    pub async fn play(
        &mut self,
        context_uri: Option<String>,
        uris: Option<Vec<String>>,
        device_id: Option<String>,
    ) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let mut url = format!("{SPOTIFY_API_BASE}/me/player/play");
        if let Some(dev) = device_id {
            url.push_str(&format!("?device_id={}", urlencoding::encode(&dev)));
        }

        let mut req = self.http.put(&url).bearer_auth(&token);
        if context_uri.is_some() || uris.is_some() {
            let mut body = serde_json::Map::new();
            if let Some(ctx) = context_uri {
                body.insert("context_uri".to_string(), json!(ctx));
            }
            if let Some(list) = uris {
                body.insert("uris".to_string(), json!(list));
            }
            req = req.json(&Value::Object(body));
        } else {
            req = req.header("Content-Length", "0");
        }

        send_empty_ok(req).await
    }

    pub async fn pause(&mut self) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let req = self
            .http
            .put(format!("{SPOTIFY_API_BASE}/me/player/pause"))
            .bearer_auth(&token)
            .header("Content-Length", "0");
        send_empty_ok(req).await
    }

    pub async fn next_track(&mut self) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let req = self
            .http
            .post(format!("{SPOTIFY_API_BASE}/me/player/next"))
            .bearer_auth(&token)
            .header("Content-Length", "0");
        send_empty_ok(req).await
    }

    pub async fn prev_track(&mut self) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let req = self
            .http
            .post(format!("{SPOTIFY_API_BASE}/me/player/previous"))
            .bearer_auth(&token)
            .header("Content-Length", "0");
        send_empty_ok(req).await
    }

    pub async fn seek(&mut self, position_ms: u64) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let req = self
            .http
            .put(format!(
                "{SPOTIFY_API_BASE}/me/player/seek?position_ms={position_ms}"
            ))
            .bearer_auth(&token)
            .header("Content-Length", "0");
        send_empty_ok(req).await
    }

    pub async fn set_volume(&mut self, volume_percent: u8) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let clamped = volume_percent.min(100);
        let req = self
            .http
            .put(format!(
                "{SPOTIFY_API_BASE}/me/player/volume?volume_percent={clamped}"
            ))
            .bearer_auth(&token)
            .header("Content-Length", "0");
        send_empty_ok(req).await
    }

    pub async fn get_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
        let token = self.valid_access_token().await?;
        let res = self
            .http
            .get(format!("{SPOTIFY_API_BASE}/me/player/devices"))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Spotify devices ({status}): {body}"));
        }

        let v: Value = res.json().await.map_err(|e| e.to_string())?;
        let devices = v["devices"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| {
                        Some(DeviceInfo {
                            id: d["id"].as_str()?.to_string(),
                            name: d["name"].as_str()?.to_string(),
                            device_type: d["type"].as_str().unwrap_or("Unknown").to_string(),
                            is_active: d["is_active"].as_bool().unwrap_or(false),
                            volume_percent: d["volume_percent"].as_u64().map(|n| n.min(100) as u8),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(devices)
    }

    pub async fn get_library_albums(&mut self) -> Result<Vec<AlbumItem>, String> {
        let token = self.valid_access_token().await?;
        let mut items = Vec::new();

        // 1. User's saved albums
        if let Ok(res) = self
            .http
            .get(format!("{SPOTIFY_API_BASE}/me/albums?limit=16"))
            .bearer_auth(&token)
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(v) = res.json::<Value>().await {
                    if let Some(arr) = v["items"].as_array() {
                        for entry in arr {
                            let album = &entry["album"];
                            let (Some(id), Some(title), Some(uri)) = (
                                album["id"].as_str(),
                                album["name"].as_str(),
                                album["uri"].as_str(),
                            ) else {
                                continue;
                            };
                            let cover_url = album["images"]
                                .as_array()
                                .and_then(|imgs| imgs.first())
                                .and_then(|i| i["url"].as_str())
                                .unwrap_or("")
                                .to_string();
                            if cover_url.is_empty() {
                                continue;
                            }
                            let artist = album["artists"]
                                .as_array()
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|x| x["name"].as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                })
                                .unwrap_or_default();

                            items.push(AlbumItem {
                                id: id.to_string(),
                                title: title.to_string(),
                                artist,
                                cover_url,
                                uri: uri.to_string(),
                                kind: "album".to_string(),
                            });
                        }
                    }
                }
            }
        }

        // 2. User's playlists (especially handy if user has few saved albums)
        if let Ok(res) = self
            .http
            .get(format!("{SPOTIFY_API_BASE}/me/playlists?limit=12"))
            .bearer_auth(&token)
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(v) = res.json::<Value>().await {
                    if let Some(arr) = v["items"].as_array() {
                        for pl in arr {
                            let (Some(id), Some(title), Some(uri)) = (
                                pl["id"].as_str(),
                                pl["name"].as_str(),
                                pl["uri"].as_str(),
                            ) else {
                                continue;
                            };
                            let cover_url = pl["images"]
                                .as_array()
                                .and_then(|imgs| imgs.first())
                                .and_then(|i| i["url"].as_str())
                                .unwrap_or("")
                                .to_string();
                            if cover_url.is_empty() {
                                continue;
                            }
                            let owner = pl["owner"]["display_name"]
                                .as_str()
                                .unwrap_or("Playlist")
                                .to_string();

                            items.push(AlbumItem {
                                id: id.to_string(),
                                title: title.to_string(),
                                artist: owner,
                                cover_url,
                                uri: uri.to_string(),
                                kind: "playlist".to_string(),
                            });
                        }
                    }
                }
            }
        }

        Ok(items)
    }
}

async fn send_empty_ok(req: reqwest::RequestBuilder) -> Result<(), String> {
    let res = req.send().await.map_err(|e| e.to_string())?;
    if res.status().is_success() {
        Ok(())
    } else {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        Err(format!("Spotify API ({status}): {body}"))
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random_urlsafe(bytes_len: usize) -> String {
    let mut bytes = vec![0u8; bytes_len];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
