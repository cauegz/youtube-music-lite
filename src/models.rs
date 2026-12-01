use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Formata uma duração em segundos no padrão `mm:ss` (ou `--:--` se ausente/inválida).
pub fn format_duration(secs: Option<f64>) -> String {
    match secs {
        Some(value) if value.is_finite() && value >= 0.0 => {
            let total_secs = value.round() as u64;
            let mins = total_secs / 60;
            let rem_secs = total_secs % 60;
            format!("{mins:02}:{rem_secs:02}")
        }
        _ => "--:--".to_string(),
    }
}

/// Representa uma faixa/vídeo do YouTube Music.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration_secs: Option<f64>,
}

impl Track {
    /// Retorna a URL direta da faixa no YouTube Music para reprodução via `mpv`.
    pub fn watch_url(&self) -> String {
        format!("https://music.youtube.com/watch?v={}", self.id)
    }

    /// Retorna a duração da faixa formatada em `mm:ss`.
    pub fn formatted_duration(&self) -> String {
        format_duration(self.duration_secs)
    }
}

/// Representa uma playlist (da biblioteca do usuário ou adicionada manualmente).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_manual: bool,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

/// Entrada persistida de playlist adicionada manualmente pelo usuário via URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualPlaylistEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub url: String,
}

/// Modo de repetição da fila de reprodução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

/// Origem de cookies utilizada pelo `yt-dlp` e `mpv`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CookiesMode {
    File(PathBuf),
    Browser(String),
    #[default]
    None,
}

impl CookiesMode {
    /// Interpreta a string de configuração de cookies (`cookies.txt` ou `browser:<nome>`).
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::None;
        }

        if let Some(browser) = trimmed
            .strip_prefix("browser:")
            .or_else(|| trimmed.strip_prefix("BROWSER:"))
        {
            let browser_name = browser.trim();
            if browser_name.is_empty() {
                return Self::None;
            }
            return Self::Browser(browser_name.to_string());
        }

        Self::File(PathBuf::from(trimmed))
    }
}

fn default_volume() -> f32 {
    80.0
}

/// Configuração persistida da aplicação em `config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub cookies_source: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
    pub last_playlist_id: Option<String>,
    pub manual_playlists: Vec<ManualPlaylistEntry>,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub mpv_path: Option<String>,
    pub ytdlp_path: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            cookies_source: String::new(),
            volume: default_volume(),
            last_playlist_id: None,
            manual_playlists: Vec::new(),
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            mpv_path: None,
            ytdlp_path: None,
        }
    }
}

impl AppConfig {
    /// Converte `cookies_source` em `CookiesMode`.
    pub fn cookies_mode(&self) -> CookiesMode {
        CookiesMode::parse(&self.cookies_source)
    }
}

/// Cache local das playlists e faixas da biblioteca persistido em `cache.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppCache {
    pub library_playlists: Vec<Playlist>,
    pub updated_at_epoch: Option<u64>,
}

/// Comandos enviados pela UI (`egui`) para o backend assíncrono (`tokio`).
#[derive(Debug, Clone)]
pub enum AppCommand {
    SyncLibrary,
    LoadPlaylist { url: String, is_manual: bool },
    DownloadPlaylist { url: String, title: String },
    RefreshDownloads,
    SearchYtm(String),
    PlayTrack { tracks: Vec<Track>, index: usize },
    TogglePause,
    Next,
    Prev,
    Seek(f64),
    SetVolume(f32),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    UpdateCookies(String),
    Shutdown,
}

/// Eventos enviados pelo backend assíncrono (`tokio`) para atualização da UI (`egui`).
#[derive(Debug, Clone)]
pub enum UiEvent {
    LibraryLoaded(Vec<Playlist>),
    PlaylistLoaded(Playlist),
    DownloadsLoaded(Vec<Track>),
    SearchResults(Vec<Track>),
    PlaybackStarted { track: Track },
    PlaybackStateChanged { paused: bool },
    ProgressUpdated { position: f64, duration: f64 },
    PlaybackStopped,
    BusyStateChanged { busy: bool, message: Option<String> },
    Notice(String),
    Error(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_watch_url_formats_correctly() {
        let track = Track {
            id: "dQw4w9WgXcQ".to_string(),
            title: "Test Track".to_string(),
            artist: Some("Test Artist".to_string()),
            duration_secs: Some(212.0),
        };
        assert_eq!(
            track.watch_url(),
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(track.formatted_duration(), "03:32");
    }

    #[test]
    fn format_duration_handles_edge_cases() {
        assert_eq!(format_duration(None), "--:--");
        assert_eq!(format_duration(Some(-5.0)), "--:--");
        assert_eq!(format_duration(Some(f64::NAN)), "--:--");
        assert_eq!(format_duration(Some(0.0)), "00:00");
        assert_eq!(format_duration(Some(65.4)), "01:05");
        assert_eq!(format_duration(Some(3605.0)), "60:05");
    }

    #[test]
    fn cookies_mode_parses_file_browser_and_empty() {
        assert_eq!(CookiesMode::parse(""), CookiesMode::None);
        assert_eq!(CookiesMode::parse("   "), CookiesMode::None);
        assert_eq!(CookiesMode::parse("browser:"), CookiesMode::None);

        assert_eq!(
            CookiesMode::parse("browser:firefox"),
            CookiesMode::Browser("firefox".to_string())
        );
        assert_eq!(
            CookiesMode::parse("  browser:chrome  "),
            CookiesMode::Browser("chrome".to_string())
        );
        assert_eq!(
            CookiesMode::parse("C:\\ytm\\cookies.txt"),
            CookiesMode::File(PathBuf::from("C:\\ytm\\cookies.txt"))
        );
        assert_eq!(
            CookiesMode::parse("cookies.txt"),
            CookiesMode::File(PathBuf::from("cookies.txt"))
        );
    }

    #[test]
    fn app_config_serde_uses_safe_defaults() {
        let parsed: AppConfig = serde_json::from_str("{}").expect("valid empty json");
        assert_eq!(parsed, AppConfig::default());
        assert_eq!(parsed.volume, 80.0);
        assert_eq!(parsed.repeat_mode, RepeatMode::Off);
        assert!(!parsed.shuffle);
        assert_eq!(parsed.cookies_mode(), CookiesMode::None);

        let partial: AppConfig =
            serde_json::from_str(r#"{"cookies_source":"cookies.txt","shuffle":true}"#)
                .expect("valid partial json");
        assert_eq!(partial.cookies_source, "cookies.txt");
        assert!(partial.shuffle);
        assert_eq!(partial.volume, 80.0);
        assert_eq!(partial.repeat_mode, RepeatMode::Off);
    }

    #[test]
    fn app_config_round_trip_preserves_values() {
        let cfg = AppConfig {
            cookies_source: "browser:firefox".to_string(),
            volume: 65.5,
            last_playlist_id: Some("PL123".to_string()),
            manual_playlists: vec![ManualPlaylistEntry {
                id: "PL999".to_string(),
                title: "Favoritas".to_string(),
                url: "https://music.youtube.com/playlist?list=PL999".to_string(),
            }],
            shuffle: true,
            repeat_mode: RepeatMode::All,
            mpv_path: Some("/usr/bin/mpv".to_string()),
            ytdlp_path: None,
        };

        let json = serde_json::to_string(&cfg).expect("serialize");
        let restored: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, cfg);
    }
}
