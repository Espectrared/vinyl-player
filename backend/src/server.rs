use axum::{
    Json, Router,
    body::Body,
    extract::{Query, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use crate::core::{
    config::{AppConfig, UserPrefs},
    local,
    models::{AuthStatus, ConfigRequest, PlayRequest, PlayerState, SeekRequest, VolumeRequest},
    spotify::SpotifyClient,
};

const EMBEDDED_INDEX_HTML: &str = include_str!("../../index.html");

struct SharedState {
    config: RwLock<AppConfig>,
    spotify: Mutex<SpotifyClient>,
}

type AppState = Arc<SharedState>;

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub fn build_router(config: AppConfig) -> Router {
    let state: AppState = Arc::new(SharedState {
        config: RwLock::new(config.clone()),
        spotify: Mutex::new(SpotifyClient::new(config)),
    });

    Router::new()
        .route("/", get(serve_index))
        .route("/api/health", get(health))
        .route("/api/prefs", get(get_prefs).post(save_prefs))
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/config", post(save_config))
        .route("/api/auth/login", get(auth_login))
        .route("/callback", get(auth_callback))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/player/state", get(player_state))
        .route("/api/player/play", post(player_play))
        .route("/api/player/pause", post(player_pause))
        .route("/api/player/next", post(player_next))
        .route("/api/player/previous", post(player_prev))
        .route("/api/player/seek", post(player_seek))
        .route("/api/player/volume", post(player_volume))
        .route("/api/player/devices", get(player_devices))
        .route("/api/library/albums", get(library_albums))
        .layer(middleware::from_fn(cors_middleware))
        .with_state(state)
}

fn is_allowed_origin(origin: &str) -> bool {
    origin == "tauri://localhost"
        || origin == "http://tauri.localhost"
        || origin == "https://tauri.localhost"
        || origin.starts_with("http://127.0.0.1:")
        || origin == "http://127.0.0.1"
        || origin.starts_with("http://localhost:")
        || origin == "http://localhost"
}

async fn cors_middleware(req: Request<Body>, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .filter(|o| is_allowed_origin(o))
        .and_then(|o| HeaderValue::from_str(o).ok());

    let mut res = if req.method() == Method::OPTIONS {
        Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::NO_CONTENT.into_response())
    } else {
        next.run(req).await
    };
    let headers = res.headers_mut();
    if let Some(allowed) = origin {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, allowed);
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type"),
    );
    res
}

pub async fn run_server(config: AppConfig) -> Result<(), String> {
    let bind_addr = format!("{}:{}", config.host, config.port);
    let redirect_uri = config.redirect_uri();
    let app = build_router(config);

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| format!("Failed to bind {bind_addr}: {e}"))?;

    println!("Vinyl Player daemon listening on http://{bind_addr}");
    println!("Spotify Redirect URI: {redirect_uri}");

    axum::serve(listener, app)
        .await
        .map_err(|e| format!("Server error: {e}"))
}

async fn serve_index() -> impl IntoResponse {
    if let Ok(live) =
        std::fs::read_to_string("../index.html").or_else(|_| std::fs::read_to_string("index.html"))
    {
        return Html(live);
    }
    Html(EMBEDDED_INDEX_HTML.to_string())
}

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "service": "vinyl-player-daemon" }))
}

async fn get_prefs(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(cfg.load_prefs())
}

async fn save_prefs(
    State(state): State<AppState>,
    Json(prefs): Json<UserPrefs>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    match cfg.save_prefs(&prefs) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))),
    }
}

async fn auth_status(State(state): State<AppState>) -> impl IntoResponse {
    let sp = state.spotify.lock().await;
    let status = AuthStatus {
        configured: sp.is_configured(),
        authenticated: sp.is_authenticated(),
        redirect_uri: sp.config.redirect_uri(),
        mpris_available: local::is_available().await,
        client_id_hint: sp.client_id_hint(),
    };
    Json(status)
}

async fn save_config(
    State(state): State<AppState>,
    Json(payload): Json<ConfigRequest>,
) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    match sp.config.save_client_id(payload.client_id) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
    }
}

async fn auth_login(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    match sp.start_pkce_auth() {
        Ok(url) => Redirect::temporary(&url).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            )],
            format!("Configura tu SPOTIFY_CLIENT_ID primero: {e}"),
        )
            .into_response(),
    }
}

async fn auth_callback(
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
) -> impl IntoResponse {
    if let Some(err) = q.error {
        return Redirect::temporary(&format!("/?spotify_error={}", urlencoding::encode(&err)))
            .into_response();
    }
    let (Some(code), Some(st)) = (q.code, q.state) else {
        return Redirect::temporary("/?spotify_error=missing_code").into_response();
    };
    let mut sp = state.spotify.lock().await;
    match sp.exchange_code(&code, &st).await {
        Ok(()) => Redirect::temporary("/?spotify=connected").into_response(),
        Err(e) => Redirect::temporary(&format!("/?spotify_error={}", urlencoding::encode(&e)))
            .into_response(),
    }
}

async fn auth_logout(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    sp.logout();
    Json(json!({ "ok": true }))
}

async fn player_state(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() {
        match sp.get_playback_state().await {
            Ok(Some(ps)) => return (StatusCode::OK, Json(json!(ps))),
            Ok(None) => {
                drop(sp);
                if let Some(local_state) = local::get_state().await {
                    return (StatusCode::OK, Json(json!(local_state)));
                }
                return (
                    StatusCode::OK,
                    Json(json!(PlayerState {
                        source: "spotify_idle".to_string(),
                        is_playing: false,
                        progress_ms: 0,
                        volume_percent: None,
                        device_name: None,
                        track: None,
                        error: Some(
                            "Conectado a Spotify, pero no hay reproducción activa. Dale Play a una canción en tu Spotify."
                                .to_string(),
                        ),
                    })),
                );
            }
            Err(e) => {
                eprintln!("[Spotify API error] {e}");
                drop(sp);
                if let Some(local_state) = local::get_state().await {
                    return (StatusCode::OK, Json(json!(local_state)));
                }
                return (
                    StatusCode::OK,
                    Json(json!(PlayerState {
                        source: "spotify_error".to_string(),
                        is_playing: false,
                        progress_ms: 0,
                        volume_percent: None,
                        device_name: None,
                        track: None,
                        error: Some(e),
                    })),
                );
            }
        }
    }
    drop(sp);

    if let Some(local_state) = local::get_state().await {
        return (StatusCode::OK, Json(json!(local_state)));
    }

    (
        StatusCode::OK,
        Json(json!(PlayerState {
            source: "none".to_string(),
            is_playing: false,
            progress_ms: 0,
            volume_percent: None,
            device_name: None,
            track: None,
            error: None,
        })),
    )
}

async fn player_play(
    State(state): State<AppState>,
    payload: Option<Json<PlayRequest>>,
) -> impl IntoResponse {
    let (context_uri, uris, device_id) = match payload {
        Some(Json(p)) => (p.context_uri, p.uris, p.device_id),
        None => (None, None, None),
    };

    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() {
        match sp.play(context_uri, uris, device_id).await {
            Ok(()) => {
                return (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "source": "spotify_api" })),
                );
            }
            Err(e) => {
                drop(sp);
                if local::play().await.is_ok() {
                    return (StatusCode::OK, Json(json!({ "ok": true, "source": "local" })));
                }
                return (StatusCode::BAD_GATEWAY, Json(json!({ "error": e })));
            }
        }
    }
    drop(sp);

    match local::play().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_pause(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() && sp.pause().await.is_ok() {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "source": "spotify_api" })),
        );
    }
    drop(sp);

    match local::pause().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_next(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() && sp.next_track().await.is_ok() {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "source": "spotify_api" })),
        );
    }
    drop(sp);

    match local::next_track().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_prev(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() && sp.prev_track().await.is_ok() {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "source": "spotify_api" })),
        );
    }
    drop(sp);

    match local::prev_track().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_seek(
    State(state): State<AppState>,
    Json(payload): Json<SeekRequest>,
) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() && sp.seek(payload.position_ms).await.is_ok() {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "source": "spotify_api" })),
        );
    }
    drop(sp);

    match local::seek(payload.position_ms).await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_volume(
    State(state): State<AppState>,
    Json(payload): Json<VolumeRequest>,
) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if sp.is_authenticated() && sp.set_volume(payload.volume_percent).await.is_ok() {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "source": "spotify_api" })),
        );
    }
    drop(sp);

    match local::set_volume(payload.volume_percent).await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "source": "local" }))),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))),
    }
}

async fn player_devices(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if !sp.is_authenticated() {
        return (StatusCode::OK, Json(json!({ "devices": [] })));
    }
    match sp.get_devices().await {
        Ok(devices) => (StatusCode::OK, Json(json!({ "devices": devices }))),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))),
    }
}

async fn library_albums(State(state): State<AppState>) -> impl IntoResponse {
    let mut sp = state.spotify.lock().await;
    if !sp.is_authenticated() {
        return (StatusCode::OK, Json(json!({ "items": [] })));
    }
    match sp.get_library_albums().await {
        Ok(items) => (StatusCode::OK, Json(json!({ "items": items }))),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::mpris::parse_mpris_metadata;

    #[test]
    fn cors_allows_local_and_tauri_origins_only() {
        assert!(is_allowed_origin("http://127.0.0.1:8888"));
        assert!(is_allowed_origin("http://localhost:5173"));
        assert!(is_allowed_origin("tauri://localhost"));
        assert!(is_allowed_origin("http://tauri.localhost"));
        assert!(is_allowed_origin("https://tauri.localhost"));
        assert!(!is_allowed_origin("https://evil.example.com"));
        assert!(!is_allowed_origin("http://127.0.0.1.evil.com"));
        assert!(!is_allowed_origin("*"));
    }

    #[test]
    fn mpris_metadata_parses_combined_format() {
        let raw = "Playing||/org/mpris/track/1||Track Title||Artist Name||Album Name||https://i.scdn.co/img.jpg||240000000||60000000||0.75";
        let state = parse_mpris_metadata(raw, "Spotify Desktop (Local)".to_string()).unwrap();
        assert!(state.is_playing);
        assert_eq!(state.progress_ms, 60_000);
        assert_eq!(state.volume_percent, Some(75));
        let track = state.track.unwrap();
        assert_eq!(track.title, "Track Title");
        assert_eq!(track.artist, "Artist Name");
        assert_eq!(track.duration_ms, 240_000);
    }

    #[test]
    fn user_prefs_round_trip() {
        let dir = std::env::temp_dir().join(format!("vinyl-player-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cfg = AppConfig {
            host: "127.0.0.1".to_string(),
            port: 8888,
            spotify_client_id: None,
            config_dir: dir.clone(),
        };
        let prefs = UserPrefs {
            theme: "midnight".to_string(),
            mode: "disc".to_string(),
        };
        cfg.save_prefs(&prefs).unwrap();
        let loaded = cfg.load_prefs();
        assert_eq!(loaded.theme, "midnight");
        assert_eq!(loaded.mode, "disc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
