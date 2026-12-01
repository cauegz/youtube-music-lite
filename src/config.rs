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
/// 3. diretórios listados na variável `PATH`.
pub fn resolve_binary(name: &str, override_path: Option<&str>) -> Option<PathBuf> {
    let exe_dir = current_exe_dir();
    let path_var = std::env::var_os("PATH");
    resolve_binary_in(name, override_path, exe_dir.as_deref(), path_var.as_deref())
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
}
