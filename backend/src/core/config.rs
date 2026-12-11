use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredConfig {
    pub spotify_client_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPrefs {
    pub theme: String,
    pub mode: String,
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            theme: "cream".to_string(),
            mode: "vinyl".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: u64, // Unix epoch seconds
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub spotify_client_id: Option<String>,
    pub config_dir: PathBuf,
}

impl AppConfig {
    pub fn load() -> Self {
        let host = std::env::var("VINYL_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = std::env::var("VINYL_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8888);

        let config_dir = default_config_dir();
        let _ = fs::create_dir_all(&config_dir);

        let stored = load_stored_config(&config_dir);
        let env_client = std::env::var("SPOTIFY_CLIENT_ID")
            .ok()
            .filter(|s| !s.trim().is_empty());

        Self {
            host,
            port,
            spotify_client_id: env_client.or(stored.spotify_client_id),
            config_dir,
        }
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://{}:{}/callback", self.host, self.port)
    }

    pub fn tokens_path(&self) -> PathBuf {
        self.config_dir.join("tokens.json")
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    pub fn prefs_path(&self) -> PathBuf {
        self.config_dir.join("prefs.json")
    }

    pub fn load_prefs(&self) -> UserPrefs {
        fs::read_to_string(self.prefs_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_prefs(&self, prefs: &UserPrefs) -> Result<(), String> {
        write_private_json(&self.prefs_path(), prefs)
    }

    pub fn save_client_id(&mut self, client_id: String) -> Result<(), String> {
        let trimmed = client_id.trim().to_string();
        if trimmed.is_empty() {
            return Err("client_id vacío".to_string());
        }
        self.spotify_client_id = Some(trimmed.clone());
        let stored = StoredConfig {
            spotify_client_id: Some(trimmed),
        };
        write_private_json(&self.config_path(), &stored)
    }

    pub fn load_tokens(&self) -> Option<StoredTokens> {
        let raw = fs::read_to_string(self.tokens_path()).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save_tokens(&self, tokens: &StoredTokens) -> Result<(), String> {
        write_private_json(&self.tokens_path(), tokens)
    }

    pub fn clear_tokens(&self) {
        let _ = fs::remove_file(self.tokens_path());
    }
}

fn default_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("vinyl-player");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("vinyl-player");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("vinyl-player");
    }
    PathBuf::from(".vinyl-player")
}

fn load_stored_config(dir: &PathBuf) -> StoredConfig {
    let path = dir.join("config.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_private_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<(), String> {
    let data = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, data).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
