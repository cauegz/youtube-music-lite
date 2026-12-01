//! Sistema de logs leve em arquivo (`ytm-lite.log`) para diagnóstico de `yt-dlp`, `mpv` e backend.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const LOG_FILE_NAME: &str = "ytm-lite.log";
const LOG_BACKUP_NAME: &str = "ytm-lite.log.1";
const MAX_LOG_SIZE_BYTES: u64 = 512 * 1024;

struct LoggerState {
    path: PathBuf,
    lock: Mutex<()>,
}

static LOGGER: OnceLock<LoggerState> = OnceLock::new();

/// Inicializa o logger gravando em `<data_dir>/ytm-lite.log`, rotacionando se exceder 512 KB.
pub fn init(data_dir: &Path) {
    let _ = fs::create_dir_all(data_dir);
    let path = data_dir.join(LOG_FILE_NAME);
    rotate_if_needed(&path, MAX_LOG_SIZE_BYTES);

    let _ = LOGGER.set(LoggerState {
        path,
        lock: Mutex::new(()),
    });
}

/// Retorna o caminho do arquivo de log ativo, se inicializado.
pub fn log_path() -> Option<&'static Path> {
    LOGGER.get().map(|state| state.path.as_path())
}

pub fn info(message: &str) {
    write_entry("INFO", message);
}

pub fn warn(message: &str) {
    write_entry("WARN", message);
}

pub fn error(message: &str) {
    write_entry("ERROR", message);
}

fn rotate_if_needed(path: &Path, max_bytes: u64) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() >= max_bytes {
        let backup = path.with_file_name(LOG_BACKUP_NAME);
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(path, backup);
    }
}

fn write_entry(level: &str, message: &str) {
    let Some(state) = LOGGER.get() else {
        return;
    };

    let Ok(_guard) = state.lock.lock() else {
        return;
    };

    let _ = append_line(&state.path, level, message);
}

fn append_line(path: &Path, level: &str, message: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let ts = format_utc_timestamp(SystemTime::now());
    let sanitized = message.replace('\r', "");
    writeln!(file, "[{ts}][{level}] {sanitized}")
}

/// Formata `SystemTime` como `YYYY-MM-DD HH:MM:SS UTC` sem dependências externas.
pub fn format_utc_timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

// Algoritmo civil_from_days (Howard Hinnant) para conversão de dias desde 1970-01-01.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_unix_epoch_and_known_date() {
        assert_eq!(format_utc_timestamp(UNIX_EPOCH), "1970-01-01 00:00:00 UTC");
        let sample = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        assert_eq!(format_utc_timestamp(sample), "2023-11-14 22:13:20 UTC");
    }

    #[test]
    fn appends_and_rotates_log_file() {
        let dir = std::env::temp_dir().join(format!(
            "ytm_lite_log_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let log_file = dir.join(LOG_FILE_NAME);

        append_line(&log_file, "INFO", "linha 1").unwrap();
        append_line(&log_file, "ERROR", "linha 2").unwrap();

        let content = fs::read_to_string(&log_file).unwrap();
        assert!(content.contains("[INFO] linha 1"));
        assert!(content.contains("[ERROR] linha 2"));

        rotate_if_needed(&log_file, 1);
        assert!(!log_file.exists());
        assert!(dir.join(LOG_BACKUP_NAME).exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
