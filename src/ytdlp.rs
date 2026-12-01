//! Wrapper assíncrono do `yt-dlp` para biblioteca, playlists, busca e cache (Parte 3).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::config;
use crate::logger;
use crate::models::{AppCache, CookiesMode, Playlist, Track};

const YTM_ORIGIN: &str = "https://music.youtube.com";
const YTM_INNERTUBE_BROWSE_URL: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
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
            args.push("--extractor-args".to_string());
            args.push("youtubetab:skip=authcheck".to_string());
            args.push("--cookies".to_string());
            args.push(path.to_string_lossy().into_owned());
        }
        CookiesMode::Browser(browser) => {
            args.push("--extractor-args".to_string());
            args.push("youtubetab:skip=authcheck".to_string());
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
    let last_line = stderr
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or("erro desconhecido");
    let truncated: String = last_line.chars().take(180).collect();

    if lower.contains("does not look like a netscape") {
        return "Formato de cookies.txt inválido: exporte no formato Netscape HTTP Cookie File."
            .to_string();
    }

    if lower.contains("no such file")
        || lower.contains("cannot find the path")
        || lower.contains("file not found")
    {
        return format!("Arquivo não encontrado: {truncated}");
    }

    if lower.contains("sign in")
        || lower.contains("confirm you're not a bot")
        || lower.contains("authentication")
        || lower.contains("http error 401")
        || lower.contains("http error 403")
    {
        return format!(
            "Erro de autenticação no yt-dlp (cookies inválidos/expirados): {truncated}"
        );
    }

    if lower.contains("private playlist") || lower.contains("this playlist is private") {
        return "Playlist privada: configure cookies válidos para acessá-la.".to_string();
    }

    if lower.contains("errno")
        || lower.contains("oserror")
        || lower.contains("invalid argument")
        || lower.contains("permission denied")
        || lower.contains("no space left")
    {
        return format!("Erro de sistema no yt-dlp: {truncated}");
    }

    if lower.contains("failed to resolve")
        || lower.contains("unable to download")
        || lower.contains("urlerror")
        || lower.contains("timed out")
        || lower.contains("connection")
    {
        return "Erro de rede ao consultar o YouTube Music.".to_string();
    }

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

#[cfg(test)]
fn normalize_playlist_url(id: &str, raw_url: Option<String>) -> String {
    if let Some(url) = non_empty_string(raw_url)
        && (url.starts_with("http://") || url.starts_with("https://"))
    {
        return url;
    }

    format!("https://music.youtube.com/playlist?list={id}")
}

/// Faz o parse do JSON retornado pelo `yt-dlp` para a biblioteca de playlists do usuário.
#[cfg(test)]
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
    if let CookiesMode::File(path) = cookies
        && !path.exists()
    {
        let msg = format!("Arquivo de cookies não encontrado em '{}'.", path.display());
        logger::error(&msg);
        return Err(msg);
    }

    let args = build_ytdlp_args(cookies, target);
    logger::info(&format!(
        "Executando yt-dlp: path='{}' target='{}' cookies={:?}",
        ytdlp_path.display(),
        target,
        cookies
    ));

    let mut cmd = Command::new(ytdlp_path);
    cmd.args(&args)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1");

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await.map_err(|err| {
        let msg = format!(
            "Não foi possível executar o yt-dlp em '{}': {err}",
            ytdlp_path.display()
        );
        logger::error(&msg);
        msg
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        logger::error(&format!(
            "yt-dlp falhou (status={:?}, target='{}'):\n{}",
            output.status.code(),
            target,
            stderr.trim()
        ));
        return Err(classify_ytdlp_error(output.status.code(), &stderr));
    }

    String::from_utf8(output.stdout).map_err(|err| {
        let msg = format!("Saída do yt-dlp não está em UTF-8 válido: {err}");
        logger::error(&msg);
        msg
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedCookies {
    cookie_header: String,
    sapisid: Option<String>,
}

fn parse_netscape_cookies(content: &str) -> Result<ParsedCookies, String> {
    let mut pairs = Vec::new();
    let mut sapisid = None;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let line = if let Some(rest) = trimmed.strip_prefix("#HttpOnly_") {
            rest
        } else if trimmed.starts_with('#') {
            continue;
        } else {
            trimmed
        };

        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 7 {
            continue;
        }

        let domain = cols[0].trim().to_ascii_lowercase();
        let name = cols[5].trim();
        let value = cols[6].trim();

        if name.is_empty() {
            continue;
        }

        if domain.ends_with("youtube.com") || domain.ends_with("google.com") {
            if matches!(
                name,
                "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID"
            ) {
                sapisid = Some(value.to_string());
            }
            pairs.push(format!("{name}={value}"));
        }
    }

    if pairs.is_empty() {
        return Err(
            "Nenhum cookie do youtube.com encontrado no arquivo cookies.txt.".to_string(),
        );
    }

    Ok(ParsedCookies {
        cookie_header: pairs.join("; "),
        sapisid,
    })
}

/// Calcula o digest SHA-1 em hexadecimal minúsculo (RFC 3174) sem dependências externas.
pub fn sha1_hex(input: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (input.len() as u64) * 8;
    let mut padded = input.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

fn build_sapisidhash(sapisid: &str, origin: &str, ts: u64) -> String {
    let payload = format!("{ts} {sapisid} {origin}");
    let digest = sha1_hex(payload.as_bytes());
    format!("SAPISIDHASH {ts}_{digest}")
}

fn extract_runs_text(val: &Value) -> Option<String> {
    if let Some(simple) = val.get("simpleText").and_then(Value::as_str) {
        let trimmed = simple.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    let runs = val.get("runs")?.as_array()?;
    let mut joined = String::new();
    for run in runs {
        if let Some(text) = run.get("text").and_then(Value::as_str) {
            joined.push_str(text);
        }
    }
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn collect_innertube_playlists(val: &Value, seen: &mut HashSet<String>, out: &mut Vec<Playlist>) {
    match val {
        Value::Object(map) => {
            if let Some(renderer) = map.get("musicTwoRowItemRenderer")
                && let Some(browse_id) = renderer
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(Value::as_str)
                && let Some(playlist_id) = browse_id.strip_prefix("VL")
                && !playlist_id.is_empty()
                && seen.insert(playlist_id.to_string())
            {
                let title = renderer
                    .get("title")
                    .and_then(extract_runs_text)
                    .unwrap_or_else(|| "Playlist sem título".to_string());
                out.push(Playlist {
                    id: playlist_id.to_string(),
                    title,
                    url: format!("https://music.youtube.com/playlist?list={playlist_id}"),
                    is_manual: false,
                    tracks: Vec::new(),
                });
            }

            for child in map.values() {
                collect_innertube_playlists(child, seen, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_innertube_playlists(item, seen, out);
            }
        }
        _ => {}
    }
}

/// Faz o parse do JSON da API InnerTube (`FEmusic_liked_playlists`) em `Vec<Playlist>`.
pub fn parse_innertube_library_json(json: &str) -> Result<Vec<Playlist>, String> {
    let parsed: Value = serde_json::from_str(json)
        .map_err(|err| format!("Falha ao interpretar JSON da biblioteca do YouTube Music: {err}"))?;

    let mut seen = HashSet::new();
    let mut playlists = Vec::new();
    collect_innertube_playlists(&parsed, &mut seen, &mut playlists);
    Ok(playlists)
}

fn escape_curl_config_value(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

async fn fetch_user_library_innertube(cookies_path: &Path) -> Result<Vec<Playlist>, String> {
    if !cookies_path.exists() {
        let msg = format!(
            "Arquivo de cookies não encontrado em '{}'.",
            cookies_path.display()
        );
        logger::error(&msg);
        return Err(msg);
    }

    let cookie_content = std::fs::read_to_string(cookies_path).map_err(|err| {
        let msg = format!(
            "Não foi possível ler o arquivo de cookies '{}': {err}",
            cookies_path.display()
        );
        logger::error(&msg);
        msg
    })?;

    let parsed = parse_netscape_cookies(&cookie_content)?;
    let sapisid = parsed.sapisid.as_deref().ok_or_else(|| {
        let msg = "Cookie SAPISID/__Secure-3PAPISID ausente no cookies.txt. Exporte os cookies novamente estando logado em music.youtube.com.".to_string();
        logger::error(&msg);
        msg
    })?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let auth_header = build_sapisidhash(sapisid, YTM_ORIGIN, ts);

    let body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241127.01.00"
            }
        },
        "browseId": "FEmusic_liked_playlists"
    })
    .to_string();

    let curl_config = format!(
        "url = \"{YTM_INNERTUBE_BROWSE_URL}\"\n\
         request = \"POST\"\n\
         header = \"Content-Type: application/json\"\n\
         header = \"Origin: {YTM_ORIGIN}\"\n\
         header = \"Referer: {YTM_ORIGIN}/library/playlists\"\n\
         header = \"X-Origin: {YTM_ORIGIN}\"\n\
         header = \"User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36\"\n\
         header = \"Authorization: {auth}\"\n\
         header = \"Cookie: {cookie}\"\n\
         data-raw = \"{data}\"\n",
        auth = escape_curl_config_value(&auth_header),
        cookie = escape_curl_config_value(&parsed.cookie_header),
        data = escape_curl_config_value(&body),
    );

    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    logger::info(&format!(
        "Consultando biblioteca via InnerTube ({curl_bin}) usando '{}'",
        cookies_path.display()
    ));

    let mut cmd = Command::new(curl_bin);
    cmd.args(["--silent", "--show-error", "--fail-with-body", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|err| {
        let msg = format!("Não foi possível executar '{curl_bin}' para sincronizar biblioteca: {err}");
        logger::error(&msg);
        msg
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(curl_config.as_bytes()).await.map_err(|err| {
            let msg = format!("Falha ao enviar requisição para '{curl_bin}': {err}");
            logger::error(&msg);
            msg
        })?;
    }

    let output = child.wait_with_output().await.map_err(|err| {
        let msg = format!("Falha ao aguardar resposta de '{curl_bin}': {err}");
        logger::error(&msg);
        msg
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        logger::error(&format!(
            "InnerTube falhou (status={:?}): {}",
            output.status.code(),
            stderr.trim()
        ));
        return Err(format!(
            "Falha ao consultar biblioteca do YouTube Music: {}",
            stderr.trim()
        ));
    }

    let json = String::from_utf8(output.stdout).map_err(|err| {
        let msg = format!("Resposta InnerTube não está em UTF-8 válido: {err}");
        logger::error(&msg);
        msg
    })?;

    let playlists = parse_innertube_library_json(&json)?;
    logger::info(&format!(
        "Biblioteca sincronizada via InnerTube: {} playlists encontradas.",
        playlists.len()
    ));
    Ok(playlists)
}

/// Busca as playlists da biblioteca privada do usuário no YouTube Music.
pub async fn fetch_user_library(
    _ytdlp_path: &Path,
    cookies: &CookiesMode,
) -> Result<Vec<Playlist>, String> {
    match cookies {
        CookiesMode::File(path) => fetch_user_library_innertube(path).await,
        CookiesMode::Browser(_) => Err(
            "A sincronização completa da biblioteca requer um arquivo cookies.txt; você ainda pode carregar playlists por URL."
                .to_string(),
        ),
        CookiesMode::None => Err(
            "Configure um arquivo cookies.txt para sincronizar sua biblioteca privada.".to_string(),
        ),
    }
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

/// Constrói os argumentos do `yt-dlp` para baixar uma playlist inteira em `bestaudio` nativo.
pub fn build_download_args(
    cookies: &CookiesMode,
    url: &str,
    output_template: &str,
) -> Vec<String> {
    let mut args = vec![
        "-f".to_string(),
        "bestaudio".to_string(),
        "--yes-playlist".to_string(),
        "--ignore-errors".to_string(),
        "--no-overwrites".to_string(),
        "--newline".to_string(),
        "--no-warnings".to_string(),
    ];

    match cookies {
        CookiesMode::File(path) => {
            args.push("--extractor-args".to_string());
            args.push("youtubetab:skip=authcheck".to_string());
            args.push("--cookies".to_string());
            args.push(path.to_string_lossy().into_owned());
        }
        CookiesMode::Browser(browser) => {
            args.push("--extractor-args".to_string());
            args.push("youtubetab:skip=authcheck".to_string());
            args.push("--cookies-from-browser".to_string());
            args.push(browser.clone());
        }
        CookiesMode::None => {}
    }

    args.push("-o".to_string());
    args.push(output_template.to_string());
    args.push(url.to_string());
    args
}

/// Extrai mensagens curtas de progresso a partir de uma linha de `stdout` do `yt-dlp`.
pub fn parse_download_progress_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("[download] Downloading item ") {
        return Some(format!("Baixando faixa {rest}..."));
    }
    if trimmed.starts_with("[download]") && trimmed.contains('%') {
        let compact = trimmed.trim_start_matches("[download]").trim();
        let short: String = compact.chars().take(60).collect();
        return Some(format!("Baixando: {short}"));
    }
    None
}

async fn read_lossy_progress_lines<R>(reader: R, mut on_progress: impl FnMut(String))
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf_reader = BufReader::new(reader);
    let mut raw_line = Vec::new();
    loop {
        raw_line.clear();
        match buf_reader.read_until(b'\n', &mut raw_line).await {
            Ok(0) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&raw_line);
                if let Some(progress_msg) = parse_download_progress_line(&line) {
                    on_progress(progress_msg);
                }
            }
            Err(_) => break,
        }
    }
}

/// Baixa uma playlist para `Music/ytm-lite/<playlist_title>` no formato `bestaudio` nativo.
pub async fn download_playlist(
    ytdlp_path: &Path,
    cookies: &CookiesMode,
    url: &str,
    playlist_title: &str,
    mut on_progress: impl FnMut(String),
) -> Result<PathBuf, String> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err("URL da playlist não pode estar vazia.".to_string());
    }

    if let CookiesMode::File(path) = cookies
        && !path.exists()
    {
        let msg = format!("Arquivo de cookies não encontrado em '{}'.", path.display());
        logger::error(&msg);
        return Err(msg);
    }

    let target_dir = config::resolve_music_download_dir(playlist_title)?;
    std::fs::create_dir_all(&target_dir).map_err(|err| {
        let msg = format!(
            "Não foi possível criar pasta de download '{}': {err}",
            target_dir.display()
        );
        logger::error(&msg);
        msg
    })?;

    let output_template = target_dir
        .join("%(playlist_index)02d - %(title)s [%(id)s].%(ext)s")
        .to_string_lossy()
        .into_owned();

    let args = build_download_args(cookies, trimmed_url, &output_template);
    logger::info(&format!(
        "Iniciando download de playlist: target='{}' dest='{}' cookies={:?}",
        trimmed_url,
        target_dir.display(),
        cookies
    ));

    let mut cmd = Command::new(ytdlp_path);
    cmd.args(&args)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|err| {
        let msg = format!(
            "Não foi possível iniciar o yt-dlp em '{}': {err}",
            ytdlp_path.display()
        );
        logger::error(&msg);
        msg
    })?;

    let stderr_handle = child.stderr.take().map(|mut err_stream| {
        tokio::spawn(async move {
            let mut buf = String::new();
            let _ = err_stream.read_to_string(&mut buf).await;
            buf
        })
    });

    if let Some(stdout) = child.stdout.take() {
        read_lossy_progress_lines(stdout, &mut on_progress).await;
    }

    let status = child.wait().await.map_err(|err| {
        let msg = format!("Falha ao aguardar término do download no yt-dlp: {err}");
        logger::error(&msg);
        msg
    })?;

    let stderr_text = match stderr_handle {
        Some(handle) => handle.await.unwrap_or_default(),
        None => String::new(),
    };

    if !status.success() {
        logger::error(&format!(
            "Download yt-dlp falhou (status={:?}, target='{}'):\n{}",
            status.code(),
            trimmed_url,
            stderr_text.trim()
        ));
        return Err(classify_ytdlp_error(status.code(), &stderr_text));
    }

    logger::info(&format!(
        "Download concluído com sucesso em '{}'",
        target_dir.display()
    ));
    Ok(target_dir)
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
                "--extractor-args",
                "youtubetab:skip=authcheck",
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
                "--extractor-args",
                "youtubetab:skip=authcheck",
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

        let os_err = classify_ytdlp_error(
            Some(120),
            "ERROR: Unable to download video: [Errno 22] Invalid argument\nException ignored while flushing sys.stdout:\nOSError: [Errno 22] Invalid argument",
        );
        assert!(os_err.contains("Erro de sistema"));
        assert!(os_err.contains("Invalid argument"));

        let generic_err = classify_ytdlp_error(Some(2), "WARNING: algo\nERROR: Formato inválido");
        assert!(generic_err.contains("código 2"));
        assert!(generic_err.contains("Formato inválido"));
    }

    #[test]
    fn sha1_matches_rfc3174_vectors() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn parses_netscape_cookies_including_httponly() {
        let content = "\
# Netscape HTTP Cookie File
.youtube.com\tTRUE\t/\tTRUE\t2147483647\tSAPISID\tabcdef/123
#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t2147483647\tSID\txyz987
.example.com\tTRUE\t/\tFALSE\t2147483647\tOTHER\tignore
";
        let parsed = parse_netscape_cookies(content).expect("cookies devem fazer parse");
        assert_eq!(parsed.sapisid.as_deref(), Some("abcdef/123"));
        assert!(parsed.cookie_header.contains("SAPISID=abcdef/123"));
        assert!(parsed.cookie_header.contains("SID=xyz987"));
        assert!(!parsed.cookie_header.contains("OTHER=ignore"));
    }

    #[test]
    fn parses_innertube_library_response() {
        let payload = r#"{
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "gridRenderer": {
                                            "items": [
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Liked Music" }] },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": { "browseId": "VLLM" }
                                                        }
                                                    }
                                                },
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Minha Privada" }] },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": { "browseId": "VLPLxyz123" }
                                                        }
                                                    }
                                                },
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Minha Privada" }] },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": { "browseId": "VLPLxyz123" }
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        }"#;

        let playlists =
            parse_innertube_library_json(payload).expect("innertube JSON deve fazer parse");
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id, "LM");
        assert_eq!(playlists[0].title, "Liked Music");
        assert_eq!(playlists[1].id, "PLxyz123");
        assert_eq!(
            playlists[1].url,
            "https://music.youtube.com/playlist?list=PLxyz123"
        );
    }

    #[test]
    fn builds_download_args_with_bestaudio_and_output_template() {
        let args = build_download_args(
            &CookiesMode::File(PathBuf::from("cookies.txt")),
            "https://music.youtube.com/playlist?list=PL123",
            "C:/Users/test/Music/ytm-lite/Mix/%(playlist_index)02d - %(title)s.%(ext)s",
        );
        assert!(args.windows(2).any(|w| w == ["-f", "bestaudio"]));
        assert!(args.contains(&"--yes-playlist".to_string()));
        assert!(args.contains(&"--no-overwrites".to_string()));
        assert!(args.contains(&"--cookies".to_string()));
    }

    #[test]
    fn parses_download_progress_lines() {
        assert_eq!(
            parse_download_progress_line("[download] Downloading item 3 of 12"),
            Some("Baixando faixa 3 of 12...".to_string())
        );
        assert!(
            parse_download_progress_line("[download]  45.2% of ~3.50MiB at 1.20MiB/s")
                .is_some()
        );
        assert_eq!(parse_download_progress_line("[youtube] Extracting URL"), None);
    }

    #[tokio::test]
    async fn read_lossy_progress_lines_survives_non_utf8_bytes() {
        let mut payload = Vec::new();
        payload.extend_from_slice(b"[download] Destination: m\xe9dia.webm\n");
        payload.extend_from_slice(b"[download] Downloading item 2 of 5\n");
        payload.extend_from_slice(b"[download]  50.0% of ~2.00MiB at 1.00MiB/s\n");

        let mut messages = Vec::new();
        read_lossy_progress_lines(std::io::Cursor::new(payload), |msg| messages.push(msg)).await;

        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0], "Baixando faixa 2 of 5...");
        assert!(messages[1].starts_with("Baixando: 50.0%"));
    }
}
