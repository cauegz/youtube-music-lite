//! Wrapper assíncrono do `yt-dlp` para biblioteca, playlists, busca e cache (Parte 3).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tokio::process::Command;

use crate::config;
use crate::models::{AppCache, CookiesMode, Playlist, Track};

const YTM_LIBRARY_PLAYLISTS_URL: &str = "https://music.youtube.com/library/playlists";
const SEARCH_LIMIT: usize = 15;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawYtdlpResponse {
    id: Option<String>,
    title: Option<String>,
    webpage_url: Option<String>,
    original_url: Option<String>,
    url: Option<String>,
    entries: Vec<Option<RawYtdlpEntry>>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawYtdlpEntry {
    id: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    url: Option<String>,
    webpage_url: Option<String>,
}

/// Constrói a lista de argumentos para invocar o `yt-dlp` em modo JSON plano.
pub fn build_ytdlp_args(cookies: &CookiesMode, target: &str) -> Vec<String> {
    let mut args = vec![
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        "--no-warnings".to_string(),
    ];

    match cookies {
        CookiesMode::File(path) => {
            args.push("--cookies".to_string());
            args.push(path.to_string_lossy().into_owned());
        }
        CookiesMode::Browser(browser) => {
            args.push("--cookies-from-browser".to_string());
            args.push(browser.clone());
        }
        CookiesMode::None => {}
    }

    args.push(target.to_string());
    args
}

/// Classifica o erro retornado pelo `yt-dlp` em uma mensagem amigável para a barra de status.
pub fn classify_ytdlp_error(status_code: Option<i32>, stderr: &str) -> String {
    let lower = stderr.to_lowercase();

    if lower.contains("sign in")
        || lower.contains("confirm you're not a bot")
        || lower.contains("cookies")
        || lower.contains("authentication")
        || lower.contains("http error 401")
        || lower.contains("http error 403")
    {
        return "Erro de autenticação no yt-dlp: verifique se o arquivo cookies.txt é válido e não expirou."
            .to_string();
    }

    if lower.contains("private playlist") || lower.contains("this playlist is private") {
        return "Playlist privada: configure cookies válidos para acessá-la.".to_string();
    }

    if lower.contains("failed to resolve")
        || lower.contains("unable to download")
        || lower.contains("urlerror")
        || lower.contains("timed out")
        || lower.contains("connection")
    {
        return "Erro de rede ao consultar o YouTube Music.".to_string();
    }

    let last_line = stderr
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or("erro desconhecido");

    let truncated: String = last_line.chars().take(180).collect();
    match status_code {
        Some(code) => format!("yt-dlp falhou (código {code}): {truncated}"),
        None => format!("yt-dlp falhou: {truncated}"),
    }
}

fn non_empty_string(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn is_unavailable_title(title: &str) -> bool {
    matches!(
        title.trim(),
        "[Deleted video]" | "[Private video]" | "[Unavailable video]"
    )
}

fn entry_to_track(entry: RawYtdlpEntry) -> Option<Track> {
    let id = non_empty_string(entry.id)?;
    let title = non_empty_string(entry.title).unwrap_or_else(|| "Faixa desconhecida".to_string());

    if is_unavailable_title(&title) {
        return None;
    }

    let artist = non_empty_string(entry.artist)
        .or_else(|| non_empty_string(entry.uploader))
        .or_else(|| non_empty_string(entry.channel));

    let duration_secs = entry
        .duration
        .filter(|duration| duration.is_finite() && *duration >= 0.0);

    Some(Track {
        id,
        title,
        artist,
        duration_secs,
    })
}

fn normalize_playlist_url(id: &str, raw_url: Option<String>) -> String {
    if let Some(url) = non_empty_string(raw_url)
        && (url.starts_with("http://") || url.starts_with("https://"))
    {
        return url;
    }

    format!("https://music.youtube.com/playlist?list={id}")
}

/// Faz o parse do JSON retornado pelo `yt-dlp` para a biblioteca de playlists do usuário.
pub fn parse_library_json(json: &str) -> Result<Vec<Playlist>, String> {
    let parsed: RawYtdlpResponse = serde_json::from_str(json)
        .map_err(|err| format!("Falha ao interpretar JSON da biblioteca do yt-dlp: {err}"))?;

    let mut playlists = Vec::new();
    for entry in parsed.entries.into_iter().flatten() {
        let Some(id) = non_empty_string(entry.id) else {
            continue;
        };
        let title =
            non_empty_string(entry.title).unwrap_or_else(|| "Playlist sem título".to_string());
        let url = normalize_playlist_url(&id, entry.webpage_url.or(entry.url));

        playlists.push(Playlist {
            id,
            title,
            url,
            is_manual: false,
            tracks: Vec::new(),
        });
    }

    Ok(playlists)
}

/// Faz o parse do JSON retornado pelo `yt-dlp` para uma playlist específica com suas faixas.
pub fn parse_playlist_json(
    json: &str,
    fallback_url: &str,
    is_manual: bool,
) -> Result<Playlist, String> {
    let parsed: RawYtdlpResponse = serde_json::from_str(json)
        .map_err(|err| format!("Falha ao interpretar JSON da playlist do yt-dlp: {err}"))?;

    let id = non_empty_string(parsed.id).unwrap_or_else(|| fallback_url.to_string());
    let title = non_empty_string(parsed.title).unwrap_or_else(|| "Playlist".to_string());
    let url = non_empty_string(parsed.webpage_url)
        .or_else(|| non_empty_string(parsed.original_url))
        .or_else(|| non_empty_string(parsed.url))
        .unwrap_or_else(|| fallback_url.to_string());

    let tracks = parsed
        .entries
        .into_iter()
        .flatten()
        .filter_map(entry_to_track)
        .collect();

    Ok(Playlist {
        id,
        title,
        url,
        is_manual,
        tracks,
    })
}

/// Faz o parse do JSON retornado pelo `yt-dlp` para resultados de busca (`ytsearch15:`).
pub fn parse_search_json(json: &str) -> Result<Vec<Track>, String> {
    let parsed: RawYtdlpResponse = serde_json::from_str(json)
        .map_err(|err| format!("Falha ao interpretar JSON de busca do yt-dlp: {err}"))?;

    Ok(parsed
        .entries
        .into_iter()
        .flatten()
        .filter_map(entry_to_track)
        .collect())
}

async fn run_ytdlp_raw(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
    target: &str,
) -> Result<String, String> {
    let args = build_ytdlp_args(cookies, target);
    let mut cmd = Command::new(ytdlp_path);
    cmd.args(&args);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await.map_err(|err| {
        format!(
            "Não foi possível executar o yt-dlp em '{}': {err}",
            ytdlp_path.display()
        )
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_ytdlp_error(output.status.code(), &stderr));
    }

    String::from_utf8(output.stdout)
        .map_err(|err| format!("Saída do yt-dlp não está em UTF-8 válido: {err}"))
}

/// Busca as playlists da biblioteca privada do usuário no YouTube Music.
pub async fn fetch_user_library(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
) -> Result<Vec<Playlist>, String> {
    if matches!(cookies, CookiesMode::None) {
        return Err(
            "Configure um arquivo cookies.txt para sincronizar sua biblioteca privada.".to_string(),
        );
    }

    let json = run_ytdlp_raw(ytdlp_path, cookies, YTM_LIBRARY_PLAYLISTS_URL).await?;
    parse_library_json(&json)
}

/// Carrega os metadados e a lista de faixas de uma playlist do YouTube Music.
pub async fn fetch_playlist(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
    url: &str,
    is_manual: bool,
) -> Result<Playlist, String> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err("URL da playlist não pode estar vazia.".to_string());
    }

    let json = run_ytdlp_raw(ytdlp_path, cookies, trimmed_url).await?;
    parse_playlist_json(&json, trimmed_url, is_manual)
}

/// Busca faixas no YouTube Music/YouTube via `ytsearch15:<query>`.
pub async fn search_tracks(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
    query: &str,
) -> Result<Vec<Track>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let target = format!("ytsearch{SEARCH_LIMIT}:{trimmed}");
    let json = run_ytdlp_raw(ytdlp_path, cookies, &target).await?;
    parse_search_json(&json)
}

/// Sincroniza a biblioteca do usuário via `yt-dlp` e persiste o resultado em `cache.json`.
pub async fn sync_library_to_cache(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
    data_dir: &Path,
) -> Result<AppCache, String> {
    let library_playlists = fetch_user_library(ytdlp_path, cookies).await?;
    let updated_at_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs());

    let cache = AppCache {
        library_playlists,
        updated_at_epoch,
    };

    config::save_cache(data_dir, &cache)?;
    Ok(cache)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn builds_ytdlp_args_for_all_cookies_modes() {
        let file_args = build_ytdlp_args(
            &CookiesMode::File(PathBuf::from("C:/temp/cookies.txt")),
            "https://music.youtube.com/playlist?list=PL123",
        );
        assert_eq!(
            file_args,
            vec![
                "--flat-playlist",
                "--dump-single-json",
                "--no-warnings",
                "--cookies",
                "C:/temp/cookies.txt",
                "https://music.youtube.com/playlist?list=PL123",
            ]
        );

        let browser_args =
            build_ytdlp_args(&CookiesMode::Browser("firefox".to_string()), "ytsearch15:lofi");
        assert_eq!(
            browser_args,
            vec![
                "--flat-playlist",
                "--dump-single-json",
                "--no-warnings",
                "--cookies-from-browser",
                "firefox",
                "ytsearch15:lofi",
            ]
        );

        let none_args = build_ytdlp_args(&CookiesMode::None, "ytsearch15:jazz");
        assert_eq!(
            none_args,
            vec![
                "--flat-playlist",
                "--dump-single-json",
                "--no-warnings",
                "ytsearch15:jazz",
            ]
        );
    }

    #[test]
    fn parses_playlist_json_resiliently() {
        let payload = r#"{
            "id": "PL999",
            "title": "Foco Trabalho",
            "webpage_url": "https://music.youtube.com/playlist?list=PL999",
            "entries": [
                {
                    "id": "track1",
                    "title": "Midnight City",
                    "artist": "M83",
                    "duration": 243.0
                },
                {
                    "id": "track2",
                    "title": "Synthwave Mix",
                    "uploader": "Artist Channel",
                    "duration": null
                },
                null,
                {
                    "id": "deleted1",
                    "title": "[Deleted video]"
                },
                {
                    "id": "",
                    "title": "Sem ID"
                }
            ]
        }"#;

        let playlist =
            parse_playlist_json(payload, "https://music.youtube.com/playlist?list=PL999", true)
                .expect("playlist JSON deve fazer parse");

        assert_eq!(playlist.id, "PL999");
        assert_eq!(playlist.title, "Foco Trabalho");
        assert!(playlist.is_manual);
        assert_eq!(playlist.tracks.len(), 2);

        assert_eq!(playlist.tracks[0].id, "track1");
        assert_eq!(playlist.tracks[0].artist.as_deref(), Some("M83"));
        assert_eq!(playlist.tracks[0].duration_secs, Some(243.0));

        assert_eq!(playlist.tracks[1].id, "track2");
        assert_eq!(playlist.tracks[1].artist.as_deref(), Some("Artist Channel"));
        assert_eq!(playlist.tracks[1].duration_secs, None);
    }

    #[test]
    fn parses_library_json_and_normalizes_urls() {
        let payload = r#"{
            "id": "library_playlists",
            "entries": [
                {
                    "id": "LM",
                    "title": "Liked Music"
                },
                {
                    "id": "PLABC",
                    "title": "Treino",
                    "url": "https://music.youtube.com/playlist?list=PLABC"
                },
                {
                    "id": null,
                    "title": "Entrada inválida"
                }
            ]
        }"#;

        let playlists = parse_library_json(payload).expect("library JSON deve fazer parse");
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id, "LM");
        assert_eq!(
            playlists[0].url,
            "https://music.youtube.com/playlist?list=LM"
        );
        assert!(!playlists[0].is_manual);
        assert_eq!(playlists[1].title, "Treino");
        assert_eq!(
            playlists[1].url,
            "https://music.youtube.com/playlist?list=PLABC"
        );
    }

    #[test]
    fn parses_search_json() {
        let payload = r#"{
            "id": "ytsearch15:nujabes",
            "entries": [
                {
                    "id": "abc123",
                    "title": "Feather",
                    "channel": "Nujabes Topic",
                    "duration": 175.5
                }
            ]
        }"#;

        let tracks = parse_search_json(payload).expect("search JSON deve fazer parse");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "abc123");
        assert_eq!(tracks[0].title, "Feather");
        assert_eq!(tracks[0].artist.as_deref(), Some("Nujabes Topic"));
        assert_eq!(tracks[0].duration_secs, Some(175.5));
    }

    #[test]
    fn classifies_common_ytdlp_errors() {
        let auth_err = classify_ytdlp_error(
            Some(1),
            "ERROR: Sign in to confirm you're not a bot. Use --cookies",
        );
        assert!(auth_err.contains("autenticação") || auth_err.contains("cookies.txt"));

        let private_err = classify_ytdlp_error(Some(1), "ERROR: This playlist is private.");
        assert!(private_err.contains("Playlist privada"));

        let generic_err = classify_ytdlp_error(Some(2), "WARNING: algo\nERROR: Formato inválido");
        assert!(generic_err.contains("código 2"));
        assert!(generic_err.contains("Formato inválido"));
    }
}
