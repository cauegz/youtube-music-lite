use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::models::{AppCache, AppConfig};

const APP_DIR_NAME: &str = "ytm-lite";
const CONFIG_FILE_NAME: &str = "config.json";
const CACHE_FILE_NAME: &str = "cache.json";
const COOKIES_FILE_NAME: &str = "cookies.txt";

/// Retorna o diretório pai do executável atual, se disponível.
pub fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Resolve o diretório de dados da aplicação (`config.json` e `cache.json`).
///
/// Usa o diretório do executável em modo portátil se `config.json` existir ao lado dele;
/// caso contrário, usa `%APPDATA%\ytm-lite` no Windows ou `$XDG_CONFIG_HOME/ytm-lite`
/// (`$HOME/.config/ytm-lite`) no Linux.
pub fn resolve_data_dir() -> Result<PathBuf, String> {
    let exe_dir = current_exe_dir();

    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA");
        let userprofile = std::env::var_os("USERPROFILE");
        resolve_data_dir_windows(
            exe_dir.as_deref(),
            appdata.as_deref(),
            userprofile.as_deref(),
        )
    }

    #[cfg(not(windows))]
    {
        let xdg_config_home = std::env::var_os("XDG_CONFIG_HOME");
        let home = std::env::var_os("HOME");
        resolve_data_dir_unix(exe_dir.as_deref(), xdg_config_home.as_deref(), home.as_deref())
    }
}

fn is_portable_dir(exe_dir: Option<&Path>) -> Option<PathBuf> {
    let dir = exe_dir?;
    if dir.join(CONFIG_FILE_NAME).is_file() {
        Some(dir.to_path_buf())
    } else {
        None
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn resolve_data_dir_windows(
    exe_dir: Option<&Path>,
    appdata: Option<&OsStr>,
    userprofile: Option<&OsStr>,
) -> Result<PathBuf, String> {
    if let Some(portable) = is_portable_dir(exe_dir) {
        return Ok(portable);
    }

    if let Some(appdata_dir) = appdata.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(appdata_dir).join(APP_DIR_NAME));
    }

    if let Some(profile) = userprofile.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(profile)
            .join("AppData")
            .join("Roaming")
            .join(APP_DIR_NAME));
    }

    Err("Não foi possível determinar %APPDATA% para armazenar a configuração.".to_string())
}

#[cfg_attr(windows, allow(dead_code))]
fn resolve_data_dir_unix(
    exe_dir: Option<&Path>,
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf, String> {
    if let Some(portable) = is_portable_dir(exe_dir) {
        return Ok(portable);
    }

    if let Some(xdg) = xdg_config_home.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(xdg).join(APP_DIR_NAME));
    }

    if let Some(home_dir) = home.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home_dir).join(".config").join(APP_DIR_NAME));
    }

    Err("Não foi possível determinar $XDG_CONFIG_HOME ou $HOME para armazenar a configuração.".to_string())
}

/// Se `cookies_source` estiver vazio, procura `cookies.txt` ao lado do executável
/// ou no diretório de dados e preenche automaticamente se encontrado.
pub fn auto_detect_cookies(
    config: &mut AppConfig,
    exe_dir: Option<&Path>,
    data_dir: &Path,
) -> bool {
    if !config.cookies_source.trim().is_empty() {
        return false;
    }

    let candidate_dirs = exe_dir
        .into_iter()
        .chain(std::iter::once(data_dir));

    for dir in candidate_dirs {
        let candidate = dir.join(COOKIES_FILE_NAME);
        if candidate.is_file() {
            config.cookies_source = candidate.to_string_lossy().into_owned();
            return true;
        }
    }

    false
}

/// Descobre um binário externo seguindo a ordem:
/// 1. `override_path` explícito (se existente e arquivo válido);
/// 2. diretório do executável (`<exe_dir>/<name>[.exe]`);
/// 3. diretórios listados na variável `PATH`;
/// 4. no Windows, locais padrão de gerenciadores de pacotes (`WinGet`, `Scoop`, `Chocolatey`, `Program Files`).
pub fn resolve_binary(name: &str, override_path: Option<&str>) -> Option<PathBuf> {
    let exe_dir = current_exe_dir();
    let path_var = std::env::var_os("PATH");
    if let Some(found) =
        resolve_binary_in(name, override_path, exe_dir.as_deref(), path_var.as_deref())
    {
        return Some(found);
    }

    #[cfg(windows)]
    {
        let bin_name = binary_filename(name);
        let local_appdata = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let user_profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        let program_data = std::env::var_os("ProgramData").map(PathBuf::from);
        let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
        return find_binary_in_windows_roots(
            &bin_name,
            local_appdata.as_deref(),
            user_profile.as_deref(),
            program_data.as_deref(),
            program_files.as_deref(),
        );
    }

    #[cfg(not(windows))]
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
fn find_binary_in_windows_roots(
    bin_name: &str,
    local_appdata: Option<&Path>,
    user_profile: Option<&Path>,
    program_data: Option<&Path>,
    program_files: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(local) = local_appdata {
        let winget_root = local.join("Microsoft").join("WinGet");
        let link_candidate = winget_root.join("Links").join(bin_name);
        if link_candidate.is_file() {
            return Some(link_candidate);
        }

        let packages_dir = winget_root.join("Packages");
        if let Ok(entries) = fs::read_dir(&packages_dir) {
            for entry in entries.flatten() {
                let pkg_path = entry.path();
                if !pkg_path.is_dir() {
                    continue;
                }
                let direct = pkg_path.join(bin_name);
                if direct.is_file() {
                    return Some(direct);
                }
                if let Ok(sub_entries) = fs::read_dir(&pkg_path) {
                    for sub in sub_entries.flatten() {
                        let sub_path = sub.path();
                        if sub_path.is_dir() {
                            let nested = sub_path.join(bin_name);
                            if nested.is_file() {
                                return Some(nested);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(profile) = user_profile {
        let scoop_shim = profile.join("scoop").join("shims").join(bin_name);
        if scoop_shim.is_file() {
            return Some(scoop_shim);
        }
    }

    if let Some(pdata) = program_data {
        let choco_bin = pdata.join("chocolatey").join("bin").join(bin_name);
        if choco_bin.is_file() {
            return Some(choco_bin);
        }
    }

    let stem = bin_name.strip_suffix(".exe").unwrap_or(bin_name);
    if let Some(pf) = program_files {
        let pf_candidate = pf.join(stem).join(bin_name);
        if pf_candidate.is_file() {
            return Some(pf_candidate);
        }
    }

    None
}

fn binary_filename(name: &str) -> String {
    if cfg!(windows) {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") {
            name.to_string()
        } else {
            format!("{name}.exe")
        }
    } else {
        name.to_string()
    }
}

fn resolve_binary_in(
    name: &str,
    override_path: Option<&str>,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(raw_override) = override_path.map(str::trim).filter(|s| !s.is_empty()) {
        let candidate = PathBuf::from(raw_override);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let bin_name = binary_filename(name);

    if let Some(dir) = exe_dir {
        let candidate = dir.join(&bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Some(paths) = path_var {
        for dir in std::env::split_paths(paths) {
            let candidate = dir.join(&bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    if !path.exists() {
        return Ok(T::default());
    }

    let content = fs::read_to_string(path)
        .map_err(|e| format!("Falha ao ler '{}': {e}", path.display()))?;

    if content.trim().is_empty() {
        return Ok(T::default());
    }

    serde_json::from_str(&content)
        .map_err(|e| format!("Falha ao interpretar JSON em '{}': {e}", path.display()))
}

fn write_json_pretty<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Falha ao criar diretório '{}': {e}", parent.display()))?;
    }

    let serialized = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Falha ao serializar JSON para '{}': {e}", path.display()))?;

    fs::write(path, serialized)
        .map_err(|e| format!("Falha ao gravar '{}': {e}", path.display()))
}

/// Carrega `config.json` do diretório de dados, retornando defaults se ainda não existir.
pub fn load_config(data_dir: &Path) -> Result<AppConfig, String> {
    read_json_or_default(&data_dir.join(CONFIG_FILE_NAME))
}

/// Persiste `AppConfig` em `config.json` dentro do diretório de dados.
pub fn save_config(data_dir: &Path, config: &AppConfig) -> Result<(), String> {
    write_json_pretty(&data_dir.join(CONFIG_FILE_NAME), config)
}

/// Carrega `cache.json` do diretório de dados, retornando cache vazio se ainda não existir.
pub fn load_cache(data_dir: &Path) -> Result<AppCache, String> {
    read_json_or_default(&data_dir.join(CACHE_FILE_NAME))
}

/// Persiste `AppCache` em `cache.json` dentro do diretório de dados.
pub fn save_cache(data_dir: &Path, cache: &AppCache) -> Result<(), String> {
    write_json_pretty(&data_dir.join(CACHE_FILE_NAME), cache)
}

/// Remove caracteres inválidos para nomes de pasta em Windows/Linux.
pub fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Playlist".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Resolve a pasta padrão de download de músicas (`Music/ytm-lite/<playlist>`).
pub fn resolve_music_download_dir(playlist_title: &str) -> Result<PathBuf, String> {
    let root = resolve_music_root_dir()?;
    Ok(root.join(sanitize_folder_name(playlist_title)))
}

/// Resolve a pasta raiz de downloads do app (`Music/ytm-lite`).
pub fn resolve_music_root_dir() -> Result<PathBuf, String> {
    let base = resolve_music_base_dir(
        std::env::var_os("USERPROFILE").as_deref(),
        std::env::var_os("XDG_MUSIC_DIR").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
    .ok_or_else(|| "Não foi possível localizar a pasta Músicas do usuário.".to_string())?;

    Ok(base.join("ytm-lite"))
}

fn is_audio_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "m4a" | "opus" | "webm" | "ogg" | "mp3" | "aac" | "flac" | "wav"
    )
}

/// Procura um arquivo local já baixado para a faixa (`[id]` no nome ou título compatível) em `Music/ytm-lite`.
pub fn find_downloaded_track(track_id: &str, track_title: &str) -> Option<PathBuf> {
    let root = resolve_music_root_dir().ok()?;
    find_downloaded_track_in_dir(&root, track_id, track_title)
}

pub fn find_downloaded_track_in_dir(
    root_dir: &Path,
    track_id: &str,
    track_title: &str,
) -> Option<PathBuf> {
    if !root_dir.is_dir() {
        return None;
    }

    let id_marker = format!("[{track_id}]");
    let clean_title = sanitize_folder_name(track_title).to_lowercase();
    let mut fallback_title_match: Option<PathBuf> = None;

    let mut dirs_to_scan = vec![root_dir.to_path_buf()];
    if let Ok(entries) = fs::read_dir(root_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs_to_scan.push(path);
            }
        }
    }

    for dir in dirs_to_scan {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_audio_extension(&path) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };

            if !track_id.is_empty() && stem.contains(&id_marker) {
                return Some(path);
            }

            if fallback_title_match.is_none()
                && !clean_title.is_empty()
                && clean_title != "playlist"
            {
                let stem_lower = stem.to_lowercase();
                if stem_lower == clean_title
                    || stem_lower.ends_with(&format!(" - {clean_title}"))
                {
                    fallback_title_match = Some(path);
                }
            }
        }
    }

    fallback_title_match
}

fn parse_downloaded_filename(stem: &str) -> (String, String) {
    let mut id = String::new();
    let mut title_part = stem.trim();

    if let Some(open_idx) = title_part.rfind(" [")
        && title_part.ends_with(']')
    {
        let candidate_id = &title_part[open_idx + 2..title_part.len() - 1];
        if !candidate_id.is_empty() {
            id = candidate_id.to_string();
            title_part = title_part[..open_idx].trim();
        }
    }

    // Remove prefixo numérico padrão do template: "01 - Título"
    if let Some((prefix, rest)) = title_part.split_once(" - ")
        && !prefix.is_empty()
        && prefix.chars().all(|c| c.is_ascii_digit())
    {
        title_part = rest.trim();
    }

    let title = if title_part.is_empty() {
        stem.to_string()
    } else {
        title_part.to_string()
    };
    (id, title)
}

/// Lista todas as faixas de áudio baixadas em `Music/ytm-lite`.
pub fn list_downloaded_tracks() -> Vec<crate::models::Track> {
    let Ok(root) = resolve_music_root_dir() else {
        return Vec::new();
    };
    list_downloaded_tracks_in_dir(&root)
}

pub fn list_downloaded_tracks_in_dir(root_dir: &Path) -> Vec<crate::models::Track> {
    if !root_dir.is_dir() {
        return Vec::new();
    }

    let mut dirs_to_scan = vec![(root_dir.to_path_buf(), "Local".to_string())];
    if let Ok(entries) = fs::read_dir(root_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let folder = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Playlist")
                    .to_string();
                dirs_to_scan.push((path, folder));
            }
        }
    }
    dirs_to_scan.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));

    let mut tracks = Vec::new();
    for (dir, folder_label) in dirs_to_scan {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut dir_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_audio_extension(p))
            .collect();
        dir_files.sort();

        for path in dir_files {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let (id, title) = parse_downloaded_filename(stem);
            let duration_secs = parse_audio_duration_secs(&path);
            tracks.push(crate::models::Track {
                id,
                title,
                artist: Some(folder_label.clone()),
                duration_secs,
            });
        }
    }

    tracks
}

/// Preenche `duration_secs` ausente nas faixas baixadas usando o cache de playlists.
pub fn enrich_downloaded_tracks(tracks: &mut [crate::models::Track], cache: &AppCache) {
    let mut durations_by_id = std::collections::HashMap::new();
    for playlist in &cache.library_playlists {
        for track in &playlist.tracks {
            if !track.id.is_empty()
                && let Some(dur) = track.duration_secs
                && dur > 0.0
            {
                durations_by_id.entry(track.id.as_str()).or_insert(dur);
            }
        }
    }

    for track in tracks {
        if track.duration_secs.is_none()
            && !track.id.is_empty()
            && let Some(&dur) = durations_by_id.get(track.id.as_str())
        {
            track.duration_secs = Some(dur);
        }
    }
}

fn parse_audio_duration_secs(path: &Path) -> Option<f64> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mut file = fs::File::open(path).ok()?;
    match ext.as_str() {
        "m4a" | "mp4" => parse_mp4_duration_secs(&mut file),
        "webm" | "mkv" => parse_webm_duration_secs(&mut file),
        _ => None,
    }
}

fn parse_mp4_duration_secs<R: std::io::Read + std::io::Seek>(reader: &mut R) -> Option<f64> {
    use std::io::SeekFrom;

    let end = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    find_mp4_mvhd_duration(reader, 0, end, 0)
}

fn find_mp4_mvhd_duration<R: std::io::Read + std::io::Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: u8,
) -> Option<f64> {
    use std::io::SeekFrom;

    if depth > 4 {
        return None;
    }

    let mut pos = start;
    while pos + 8 <= end {
        reader.seek(SeekFrom::Start(pos)).ok()?;
        let mut header = [0u8; 8];
        reader.read_exact(&mut header).ok()?;
        let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
        let box_type = &header[4..8];

        let (box_size, header_len) = if size32 == 1 {
            if pos + 16 > end {
                return None;
            }
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext).ok()?;
            (u64::from_be_bytes(ext), 16u64)
        } else if size32 == 0 {
            (end - pos, 8u64)
        } else {
            (size32, 8u64)
        };

        if box_size < header_len || pos + box_size > end {
            return None;
        }

        let payload_start = pos + header_len;
        let box_end = pos + box_size;

        if box_type == b"moov" {
            if let Some(dur) = find_mp4_mvhd_duration(reader, payload_start, box_end, depth + 1) {
                return Some(dur);
            }
        } else if box_type == b"mvhd" {
            return parse_mvhd_box(reader, payload_start, box_end);
        }

        pos = box_end;
    }
    None
}

fn parse_mvhd_box<R: std::io::Read + std::io::Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
) -> Option<f64> {
    use std::io::SeekFrom;

    reader.seek(SeekFrom::Start(start)).ok()?;
    let len = end.checked_sub(start)?;
    if len < 20 {
        return None;
    }
    let mut head = [0u8; 4];
    reader.read_exact(&mut head).ok()?;
    let version = head[0];

    match version {
        0 => {
            let mut buf = [0u8; 16];
            reader.read_exact(&mut buf).ok()?;
            let timescale = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]) as f64;
            let duration = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]) as f64;
            if timescale > 0.0 && duration > 0.0 {
                Some(duration / timescale)
            } else {
                None
            }
        }
        1 => {
            if len < 32 {
                return None;
            }
            let mut buf = [0u8; 28];
            reader.read_exact(&mut buf).ok()?;
            let timescale = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]) as f64;
            let duration = u64::from_be_bytes([
                buf[20], buf[21], buf[22], buf[23], buf[24], buf[25], buf[26], buf[27],
            ]) as f64;
            if timescale > 0.0 && duration > 0.0 {
                Some(duration / timescale)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_webm_duration_secs<R: std::io::Read + std::io::Seek>(reader: &mut R) -> Option<f64> {
    use std::io::SeekFrom;

    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut buf = vec![0u8; 32 * 1024];
    let n = reader.read(&mut buf).ok()?;
    buf.truncate(n);
    parse_webm_duration_from_slice(&buf)
}

fn parse_webm_duration_from_slice(data: &[u8]) -> Option<f64> {
    let mut pos = 0usize;
    while pos < data.len() {
        let (id, id_len) = read_ebml_id(&data[pos..])?;
        pos += id_len;
        let (size, size_len, unknown_size) = read_ebml_size(&data[pos..])?;
        pos += size_len;

        if id == 0x1853_8067 {
            // Segment: desce para os filhos
            let end = if unknown_size {
                data.len()
            } else {
                pos.saturating_add(size as usize).min(data.len())
            };
            return parse_webm_segment(&data[pos..end]);
        }

        if unknown_size {
            break;
        }
        pos = pos.checked_add(size as usize)?;
    }
    None
}

fn parse_webm_segment(data: &[u8]) -> Option<f64> {
    let mut pos = 0usize;
    while pos < data.len() {
        let (id, id_len) = read_ebml_id(&data[pos..])?;
        pos += id_len;
        let (size, size_len, unknown_size) = read_ebml_size(&data[pos..])?;
        pos += size_len;

        if id == 0x1549_A966 {
            let end = if unknown_size {
                data.len()
            } else {
                pos.saturating_add(size as usize).min(data.len())
            };
            return parse_webm_info(&data[pos..end]);
        }

        if unknown_size {
            break;
        }
        pos = pos.checked_add(size as usize)?;
    }
    None
}

fn parse_webm_info(data: &[u8]) -> Option<f64> {
    let mut pos = 0usize;
    let mut timecode_scale: u64 = 1_000_000;
    let mut raw_duration: Option<f64> = None;

    while pos < data.len() {
        let (id, id_len) = read_ebml_id(&data[pos..])?;
        pos += id_len;
        let (size, size_len, unknown_size) = read_ebml_size(&data[pos..])?;
        pos += size_len;
        if unknown_size {
            break;
        }
        let elem_len = size as usize;
        let end = pos.checked_add(elem_len)?;
        if end > data.len() {
            break;
        }
        let payload = &data[pos..end];
        if id == 0x2AD7_B1 && !payload.is_empty() && payload.len() <= 8 {
            let mut val = 0u64;
            for &b in payload {
                val = (val << 8) | (b as u64);
            }
            if val > 0 {
                timecode_scale = val;
            }
        } else if id == 0x4489 {
            raw_duration = match payload.len() {
                4 => Some(f32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as f64),
                8 => Some(f64::from_be_bytes([
                    payload[0], payload[1], payload[2], payload[3], payload[4], payload[5],
                    payload[6], payload[7],
                ])),
                _ => None,
            };
        }
        pos = end;
    }

    raw_duration
        .filter(|d| *d > 0.0)
        .map(|d| d * (timecode_scale as f64) / 1_000_000_000.0)
}

fn read_ebml_id(data: &[u8]) -> Option<(u32, usize)> {
    let first = *data.first()?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if len > 4 || len > data.len() {
        return None;
    }
    let mut val = 0u32;
    for &b in &data[..len] {
        val = (val << 8) | (b as u32);
    }
    Some((val, len))
}

fn read_ebml_size(data: &[u8]) -> Option<(u64, usize, bool)> {
    let first = *data.first()?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || len > data.len() {
        return None;
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let mut val = (first & mask) as u64;
    let mut all_ones = (first & mask) == mask;
    for &b in &data[1..len] {
        val = (val << 8) | (b as u64);
        if b != 0xFF {
            all_ones = false;
        }
    }
    Some((val, len, all_ones))
}

fn resolve_music_base_dir(
    user_profile: Option<&std::ffi::OsStr>,
    xdg_music: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if cfg!(windows) {
        return user_profile
            .filter(|v| !v.is_empty())
            .map(|p| PathBuf::from(p).join("Music"));
    }

    if let Some(music) = xdg_music.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(music));
    }

    home.filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join("Music"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "ytm_lite_test_{prefix}_{}_{}",
                std::process::id(),
                unique
            ));
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolve_data_dir_prefers_portable_when_config_exists() {
        let exe_dir = TempDirGuard::new("portable");
        fs::write(exe_dir.path().join(CONFIG_FILE_NAME), "{}").expect("write config.json");

        let win = resolve_data_dir_windows(
            Some(exe_dir.path()),
            Some(OsStr::new("C:\\Users\\test\\AppData\\Roaming")),
            None,
        )
        .expect("windows portable");
        assert_eq!(win, exe_dir.path());

        let unix = resolve_data_dir_unix(
            Some(exe_dir.path()),
            Some(OsStr::new("/home/test/.config")),
            Some(OsStr::new("/home/test")),
        )
        .expect("unix portable");
        assert_eq!(unix, exe_dir.path());
    }

    #[test]
    fn resolve_data_dir_uses_os_config_dirs_when_not_portable() {
        let exe_dir = TempDirGuard::new("non_portable");

        let win = resolve_data_dir_windows(
            Some(exe_dir.path()),
            Some(OsStr::new("C:\\Users\\test\\AppData\\Roaming")),
            None,
        )
        .expect("windows appdata");
        assert_eq!(
            win,
            PathBuf::from("C:\\Users\\test\\AppData\\Roaming").join("ytm-lite")
        );

        let unix_xdg = resolve_data_dir_unix(
            Some(exe_dir.path()),
            Some(OsStr::new("/tmp/xdg_cfg")),
            Some(OsStr::new("/home/test")),
        )
        .expect("unix xdg");
        assert_eq!(unix_xdg, PathBuf::from("/tmp/xdg_cfg/ytm-lite"));

        let unix_home =
            resolve_data_dir_unix(Some(exe_dir.path()), None, Some(OsStr::new("/home/test")))
                .expect("unix home fallback");
        assert_eq!(unix_home, PathBuf::from("/home/test/.config/ytm-lite"));
    }

    #[test]
    fn auto_detect_cookies_fills_when_empty() {
        let exe_dir = TempDirGuard::new("cookies_exe");
        let data_dir = TempDirGuard::new("cookies_data");
        let cookie_file = data_dir.path().join(COOKIES_FILE_NAME);
        fs::write(&cookie_file, "# Netscape HTTP Cookie File").expect("write cookies");

        let mut cfg = AppConfig::default();
        assert!(auto_detect_cookies(
            &mut cfg,
            Some(exe_dir.path()),
            data_dir.path()
        ));
        assert_eq!(cfg.cookies_source, cookie_file.to_string_lossy());

        // Não sobrescreve se já estiver preenchido.
        cfg.cookies_source = "browser:firefox".to_string();
        assert!(!auto_detect_cookies(
            &mut cfg,
            Some(exe_dir.path()),
            data_dir.path()
        ));
        assert_eq!(cfg.cookies_source, "browser:firefox");
    }

    #[test]
    fn resolve_binary_respects_priority_override_exe_then_path() {
        let root = TempDirGuard::new("bins");
        let exe_dir = root.path().join("exe");
        let path_dir = root.path().join("path");
        let override_dir = root.path().join("override");
        fs::create_dir_all(&exe_dir).expect("mkdir exe");
        fs::create_dir_all(&path_dir).expect("mkdir path");
        fs::create_dir_all(&override_dir).expect("mkdir override");

        let bin_name = binary_filename("mpv");
        let path_bin = path_dir.join(&bin_name);
        let exe_bin = exe_dir.join(&bin_name);
        let override_bin = override_dir.join("custom-mpv.exe");

        fs::write(&path_bin, b"path").expect("write path bin");
        let joined_path = std::env::join_paths([&path_dir]).expect("join PATH");

        // 1. Apenas no PATH
        let found_path = resolve_binary_in("mpv", None, Some(&exe_dir), Some(joined_path.as_os_str()));
        assert_eq!(found_path, Some(path_bin));

        // 2. Diretório do executável tem prioridade sobre PATH
        fs::write(&exe_bin, b"exe").expect("write exe bin");
        let found_exe = resolve_binary_in("mpv", None, Some(&exe_dir), Some(joined_path.as_os_str()));
        assert_eq!(found_exe, Some(exe_bin));

        // 3. Override explícito tem prioridade máxima
        fs::write(&override_bin, b"override").expect("write override bin");
        let found_override = resolve_binary_in(
            "mpv",
            Some(override_bin.to_string_lossy().as_ref()),
            Some(&exe_dir),
            Some(joined_path.as_os_str()),
        );
        assert_eq!(found_override, Some(override_bin));
    }

    #[test]
    fn find_binary_in_windows_roots_detects_winget_and_scoop() {
        let root = TempDirGuard::new("win_roots");
        let local = root.path().join("LocalAppData");
        let profile = root.path().join("UserProfile");
        let winget_links = local.join("Microsoft").join("WinGet").join("Links");
        let winget_pkg = local
            .join("Microsoft")
            .join("WinGet")
            .join("Packages")
            .join("mpv-player.mpv-CI.MSVC_test");
        let scoop_shims = profile.join("scoop").join("shims");

        fs::create_dir_all(&winget_links).expect("links dir");
        fs::create_dir_all(&winget_pkg).expect("pkg dir");
        fs::create_dir_all(&scoop_shims).expect("scoop dir");

        let ytdlp_link = winget_links.join("yt-dlp.exe");
        let mpv_pkg = winget_pkg.join("mpv.exe");
        fs::write(&ytdlp_link, b"yt-dlp").expect("write ytdlp");
        fs::write(&mpv_pkg, b"mpv").expect("write mpv");

        assert_eq!(
            find_binary_in_windows_roots("yt-dlp.exe", Some(&local), Some(&profile), None, None),
            Some(ytdlp_link)
        );
        assert_eq!(
            find_binary_in_windows_roots("mpv.exe", Some(&local), Some(&profile), None, None),
            Some(mpv_pkg)
        );
    }

    #[test]
    fn config_and_cache_save_and_load_round_trip() {
        let data_dir = TempDirGuard::new("persistence");

        // Arquivo inexistente retorna default sem erro
        let initial = load_config(data_dir.path()).expect("default config");
        assert_eq!(initial, AppConfig::default());

        let mut updated = initial;
        updated.volume = 55.0;
        updated.shuffle = true;
        updated.cookies_source = "cookies.txt".to_string();
        save_config(data_dir.path(), &updated).expect("save config");

        let reloaded = load_config(data_dir.path()).expect("reload config");
        assert_eq!(reloaded, updated);

        let cache = AppCache {
            library_playlists: Vec::new(),
            updated_at_epoch: Some(1_700_000_000),
        };
        save_cache(data_dir.path(), &cache).expect("save cache");
        let reloaded_cache = load_cache(data_dir.path()).expect("reload cache");
        assert_eq!(reloaded_cache, cache);
    }

    #[test]
    fn sanitize_folder_name_replaces_invalid_chars() {
        assert_eq!(sanitize_folder_name("Rock / Pop: 2026?"), "Rock _ Pop_ 2026_");
        assert_eq!(sanitize_folder_name("...   "), "Playlist");
    }

    #[test]
    fn find_downloaded_track_prefers_id_ignores_part_and_falls_back_to_title() {
        let root = TempDirGuard::new("dl_lookup");
        let pl_dir = root.path().join("Minha Playlist");
        fs::create_dir_all(&pl_dir).unwrap();

        // Arquivo .part incompleto deve ser ignorado
        fs::write(pl_dir.join("01 - Song A [idA].m4a.part"), b"partial").unwrap();
        assert_eq!(
            find_downloaded_track_in_dir(root.path(), "idA", "Song A"),
            None
        );

        // Match exato por [id]
        let exact = pl_dir.join("01 - Song A [idA].opus");
        fs::write(&exact, b"audio").unwrap();
        assert_eq!(
            find_downloaded_track_in_dir(root.path(), "idA", "Outro Titulo"),
            Some(exact)
        );

        // Fallback por título para downloads antigos sem [id]
        let legacy = pl_dir.join("02 - Midnight City.m4a");
        fs::write(&legacy, b"audio").unwrap();
        assert_eq!(
            find_downloaded_track_in_dir(root.path(), "idMissing", "Midnight City"),
            Some(legacy)
        );
    }

    #[test]
    fn list_downloaded_tracks_parses_id_title_and_folder() {
        let root = TempDirGuard::new("dl_list");
        let pl_dir = root.path().join("Synthwave");
        fs::create_dir_all(&pl_dir).unwrap();
        fs::write(pl_dir.join("01 - Nightcall [vid123].opus"), b"audio").unwrap();
        fs::write(pl_dir.join("02 - Legacy Track.m4a"), b"audio").unwrap();
        fs::write(pl_dir.join("03 - Incomplete [vid999].m4a.part"), b"part").unwrap();

        let tracks = list_downloaded_tracks_in_dir(root.path());
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id, "vid123");
        assert_eq!(tracks[0].title, "Nightcall");
        assert_eq!(tracks[0].artist.as_deref(), Some("Synthwave"));
        assert_eq!(tracks[1].id, "");
        assert_eq!(tracks[1].title, "Legacy Track");
    }

    #[test]
    fn parses_mp4_mvhd_duration_secs() {
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&28u32.to_be_bytes());
        mvhd.extend_from_slice(b"mvhd");
        mvhd.extend_from_slice(&[0u8; 4]); // version 0 + flags
        mvhd.extend_from_slice(&[0u8; 8]); // creation/mod time
        mvhd.extend_from_slice(&1000u32.to_be_bytes()); // timescale = 1000
        mvhd.extend_from_slice(&185_500u32.to_be_bytes()); // duration = 185.5s

        let mut moov = Vec::new();
        moov.extend_from_slice(&((8 + mvhd.len()) as u32).to_be_bytes());
        moov.extend_from_slice(b"moov");
        moov.extend_from_slice(&mvhd);

        let mut cursor = std::io::Cursor::new(moov);
        let dur = parse_mp4_duration_secs(&mut cursor).expect("deve extrair duração MP4");
        assert!((dur - 185.5).abs() < 0.001);
    }

    #[test]
    fn parses_webm_info_duration_secs() {
        // Info: TimecodeScale(0x2AD7B1, 1_000_000) + Duration(0x4489, f64 212_000.0)
        let mut info_payload = Vec::new();
        info_payload.extend_from_slice(&[0x2A, 0xD7, 0xB1, 0x83]); // size 3
        info_payload.extend_from_slice(&[0x0F, 0x42, 0x40]); // 1_000_000
        info_payload.extend_from_slice(&[0x44, 0x89, 0x88]); // size 8
        info_payload.extend_from_slice(&212_000.0f64.to_be_bytes());

        let mut segment_payload = Vec::new();
        segment_payload.extend_from_slice(&[0x15, 0x49, 0xA9, 0x66]); // Info ID
        segment_payload.push(0x80 | (info_payload.len() as u8));
        segment_payload.extend_from_slice(&info_payload);

        let mut webm = Vec::new();
        webm.extend_from_slice(&[0x18, 0x53, 0x80, 0x67]); // Segment ID
        webm.push(0x80 | (segment_payload.len() as u8));
        webm.extend_from_slice(&segment_payload);

        let dur = parse_webm_duration_from_slice(&webm).expect("deve extrair duração WebM");
        assert!((dur - 212.0).abs() < 0.001);
    }

    #[test]
    fn enrich_downloaded_tracks_fills_missing_duration_from_cache() {
        let mut downloaded = vec![
            crate::models::Track {
                id: "abc".to_string(),
                title: "Musica A".to_string(),
                artist: Some("legais".to_string()),
                duration_secs: None,
            },
            crate::models::Track {
                id: "def".to_string(),
                title: "Musica B".to_string(),
                artist: Some("legais".to_string()),
                duration_secs: Some(99.0),
            },
        ];
        let cache = AppCache {
            library_playlists: vec![crate::models::Playlist {
                id: "PL1".to_string(),
                title: "legais".to_string(),
                url: "https://music.youtube.com/playlist?list=PL1".to_string(),
                is_manual: false,
                tracks: vec![
                    crate::models::Track {
                        id: "abc".to_string(),
                        title: "Musica A".to_string(),
                        artist: Some("Artista".to_string()),
                        duration_secs: Some(245.0),
                    },
                    crate::models::Track {
                        id: "def".to_string(),
                        title: "Musica B".to_string(),
                        artist: Some("Artista".to_string()),
                        duration_secs: Some(150.0),
                    },
                ],
            }],
            updated_at_epoch: None,
        };

        enrich_downloaded_tracks(&mut downloaded, &cache);
        assert_eq!(downloaded[0].duration_secs, Some(245.0));
        assert_eq!(downloaded[1].duration_secs, Some(99.0));
    }
}
