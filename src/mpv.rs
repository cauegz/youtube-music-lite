use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, WriteHalf};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;

use crate::logger;
use crate::models::CookiesMode;

#[cfg(windows)]
const IPC_PATH: &str = r"\\.\pipe\ytm_lite_ipc";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(unix)]
const IPC_PATH: &str = "/tmp/ytm_lite_ipc.sock";

const IPC_MAX_ATTEMPTS: usize = 15;
const IPC_RETRY_DELAY: Duration = Duration::from_millis(100);

#[cfg(windows)]
type IpcStream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(unix)]
type IpcStream = tokio::net::UnixStream;

/// Eventos emitidos pelo cliente IPC do `mpv` para o backend da aplicação.
#[derive(Debug, Clone, PartialEq)]
pub enum MpvEvent {
    TimePos(f64),
    Duration(f64),
    Paused(bool),
    EndFileEof,
    EndFileError(String),
    Disconnected,
}

/// Cliente assíncrono para envio de comandos JSON ao `mpv` via IPC.
#[derive(Clone)]
pub struct MpvClient {
    writer: Arc<Mutex<WriteHalf<IpcStream>>>,
}

impl MpvClient {
    fn new(writer: WriteHalf<IpcStream>) -> Self {
        Self {
            writer: Arc::new(Mutex::new(writer)),
        }
    }

    async fn send_command(&self, command: &[Value]) -> Result<(), String> {
        let payload = serialize_ipc_command(command)?;
        let mut writer = self.writer.lock().await;
        writer
            .write_all(payload.as_bytes())
            .await
            .map_err(|e| format!("Falha ao enviar comando IPC ao mpv: {e}"))?;
        writer
            .flush()
            .await
            .map_err(|e| format!("Falha ao liberar buffer IPC do mpv: {e}"))?;
        Ok(())
    }

    /// Carrega e inicia a reprodução de uma URL substituindo a faixa atual.
    pub async fn load_file(&self, url: &str) -> Result<(), String> {
        self.send_command(&[json!("loadfile"), json!(url), json!("replace")])
            .await
    }

    /// Alterna entre pausado e reproduzindo.
    pub async fn toggle_pause(&self) -> Result<(), String> {
        self.send_command(&[json!("cycle"), json!("pause")]).await
    }

    /// Realiza seek absoluto em segundos.
    pub async fn seek_absolute(&self, secs: f64) -> Result<(), String> {
        let clamped = if secs.is_finite() && secs >= 0.0 {
            secs
        } else {
            0.0
        };
        self.send_command(&[json!("set_property"), json!("time-pos"), json!(clamped)])
            .await
    }

    /// Ajusta o volume do `mpv` (`0.0..=100.0`).
    pub async fn set_volume(&self, volume: f32) -> Result<(), String> {
        let clamped = volume.clamp(0.0, 100.0);
        self.send_command(&[json!("set_property"), json!("volume"), json!(clamped)])
            .await
    }

    /// Envia comando de encerramento gracioso ao `mpv`.
    pub async fn quit(&self) -> Result<(), String> {
        self.send_command(&[json!("quit")]).await
    }

    /// Registra observadores de propriedades essenciais (`time-pos`, `duration`, `pause`).
    pub async fn observe_default_properties(&self) -> Result<(), String> {
        self.send_command(&[json!("observe_property"), json!(1), json!("time-pos")])
            .await?;
        self.send_command(&[json!("observe_property"), json!(2), json!("duration")])
            .await?;
        self.send_command(&[json!("observe_property"), json!(3), json!("pause")])
            .await
    }

    fn try_send_quit_nonblocking(&self) {
        use std::pin::Pin;
        use std::task::{Context, Waker};
        use tokio::io::AsyncWrite;

        if let Ok(mut writer) = self.writer.try_lock()
            && let Ok(payload) = serialize_ipc_command(&[json!("quit")])
        {
            let mut cx = Context::from_waker(Waker::noop());
            let _ = Pin::new(&mut *writer).poll_write(&mut cx, payload.as_bytes());
        }
    }
}

/// Gerencia o ciclo de vida do processo filho `mpv` e sua tarefa leitora de IPC.
pub struct MpvManager {
    mpv_path: PathBuf,
    ytdlp_path: Option<PathBuf>,
    child: Option<Child>,
    client: Option<MpvClient>,
    reader_task: Option<JoinHandle<()>>,
    event_tx: mpsc::UnboundedSender<MpvEvent>,
}

impl MpvManager {
    /// Cria um novo gerenciador sem iniciar o processo `mpv` imediatamente.
    pub fn new(
        mpv_path: PathBuf,
        ytdlp_path: Option<PathBuf>,
        event_tx: mpsc::UnboundedSender<MpvEvent>,
    ) -> Self {
        Self {
            mpv_path,
            ytdlp_path,
            child: None,
            client: None,
            reader_task: None,
            event_tx,
        }
    }

    /// Retorna o cliente IPC ativo, se o `mpv` estiver em execução.
    pub fn client(&self) -> Option<&MpvClient> {
        self.client.as_ref()
    }

    /// Inicia o processo `mpv`, conecta ao IPC com retry/backoff e registra observadores.
    pub async fn start(&mut self, cookies: &CookiesMode, volume: f32) -> Result<(), String> {
        self.shutdown().await;

        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(IPC_PATH);
        }

        let args = build_mpv_args(IPC_PATH, cookies, volume, self.ytdlp_path.as_deref());
        logger::info(&format!(
            "Iniciando mpv: path='{}' ipc='{}' cookies={:?} volume={:.0}",
            self.mpv_path.display(),
            IPC_PATH,
            cookies,
            volume
        ));
        let mut cmd = Command::new(&self.mpv_path);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|e| {
            let msg = format!(
                "Falha ao iniciar processo mpv em '{}': {e}",
                self.mpv_path.display()
            );
            logger::error(&msg);
            msg
        })?;

        let stream = match connect_ipc_with_retry(&mut child).await {
            Ok(stream) => stream,
            Err(err) => {
                logger::error(&format!("Falha ao conectar IPC do mpv: {err}"));
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Err(err);
            }
        };

        let (read_half, write_half) = tokio::io::split(stream);
        let client = MpvClient::new(write_half);

        let event_tx = self.event_tx.clone();
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(read_half).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(event) = parse_mpv_event(&line)
                    && event_tx.send(event).is_err()
                {
                    break;
                }
            }
            let _ = event_tx.send(MpvEvent::Disconnected);
        });

        if let Err(err) = client.observe_default_properties().await {
            reader_task.abort();
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Err(err);
        }

        self.child = Some(child);
        self.client = Some(client);
        self.reader_task = Some(reader_task);
        Ok(())
    }

    /// Reinicia o `mpv` aplicando novos cookies e volume (ex.: ao alterar `cookies.txt`).
    pub async fn restart(&mut self, cookies: &CookiesMode, volume: f32) -> Result<(), String> {
        self.shutdown().await;
        self.start(cookies, volume).await
    }

    /// Encerra graciosamente o `mpv` e limpa recursos associados.
    pub async fn shutdown(&mut self) {
        if let Some(client) = self.client.take() {
            let _ = client.quit().await;
        }

        if let Some(handle) = self.reader_task.take() {
            handle.abort();
        }

        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }

        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(IPC_PATH);
        }
    }
}

impl Drop for MpvManager {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            client.try_send_quit_nonblocking();
        }

        if let Some(handle) = self.reader_task.take() {
            handle.abort();
        }

        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
        }

        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(IPC_PATH);
        }
    }
}

/// Constrói a lista de argumentos CLI para inicializar o `mpv` em modo headless.
pub fn build_mpv_args(
    ipc_path: &str,
    cookies: &CookiesMode,
    volume: f32,
    ytdlp_path: Option<&Path>,
) -> Vec<String> {
    let clamped_volume = volume.clamp(0.0, 100.0);
    let mut args = vec![
        "--no-config".to_string(),
        "--no-video".to_string(),
        "--audio-display=no".to_string(),
        "--terminal=no".to_string(),
        "--idle=yes".to_string(),
        "--cache=yes".to_string(),
        "--demuxer-max-bytes=8MiB".to_string(),
        "--demuxer-max-back-bytes=2MiB".to_string(),
        "--ytdl-format=bestaudio".to_string(),
        format!("--input-ipc-server={ipc_path}"),
        format!("--volume={clamped_volume:.0}"),
    ];

    let mut raw_opts = vec!["no-playlist=".to_string()];
    match cookies {
        CookiesMode::File(path) => {
            raw_opts.push(format!("cookies={}", path.to_string_lossy()));
        }
        CookiesMode::Browser(browser) => {
            #[cfg(unix)]
            raw_opts.push(format!("cookies-from-browser={browser}"));
            #[cfg(not(unix))]
            let _ = browser;
        }
        CookiesMode::None => {}
    }
    args.push(format!("--ytdl-raw-options={}", raw_opts.join(",")));

    if let Some(path) = ytdlp_path {
        args.push(format!(
            "--script-opts=ytdl_hook-ytdl_path={}",
            path.to_string_lossy()
        ));
    }

    args
}

async fn connect_ipc_with_retry(child: &mut Child) -> Result<IpcStream, String> {
    let mut last_err = String::from("tempo esgotado");

    for attempt in 0..IPC_MAX_ATTEMPTS {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "O processo mpv encerrou prematuramente ({status}) antes de abrir o IPC."
            ));
        }

        match try_connect_ipc().await {
            Ok(stream) => return Ok(stream),
            Err(err) => {
                last_err = err;
                if attempt + 1 < IPC_MAX_ATTEMPTS {
                    tokio::time::sleep(IPC_RETRY_DELAY).await;
                }
            }
        }
    }

    Err(format!(
        "Não foi possível conectar ao IPC do mpv após {IPC_MAX_ATTEMPTS} tentativas: {last_err}"
    ))
}

#[cfg(windows)]
async fn try_connect_ipc() -> Result<IpcStream, String> {
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(IPC_PATH)
        .map_err(|e| e.to_string())
}

#[cfg(unix)]
async fn try_connect_ipc() -> Result<IpcStream, String> {
    tokio::net::UnixStream::connect(IPC_PATH)
        .await
        .map_err(|e| e.to_string())
}

/// Serializa um comando IPC do `mpv` garantindo terminação estrita com `\n`.
pub fn serialize_ipc_command(command: &[Value]) -> Result<String, String> {
    let mut json_line = serde_json::to_string(&json!({ "command": command }))
        .map_err(|e| format!("Falha ao serializar comando IPC: {e}"))?;
    json_line.push('\n');
    Ok(json_line)
}

/// Faz o parse de uma linha JSON emitida pelo `mpv` para `MpvEvent`.
pub fn parse_mpv_event(line: &str) -> Option<MpvEvent> {
    let value: Value = serde_json::from_str(line).ok()?;
    let event = value.get("event")?.as_str()?;

    match event {
        "property-change" => {
            let name = value.get("name")?.as_str()?;
            let data = value.get("data")?;
            match name {
                "time-pos" => data.as_f64().map(MpvEvent::TimePos),
                "duration" => data.as_f64().map(MpvEvent::Duration),
                "pause" => data.as_bool().map(MpvEvent::Paused),
                _ => None,
            }
        }
        "end-file" => {
            let reason = value.get("reason")?.as_str()?;
            match reason {
                "eof" => Some(MpvEvent::EndFileEof),
                "error" => {
                    let detail = value
                        .get("file_error")
                        .and_then(Value::as_str)
                        .unwrap_or("Erro ao reproduzir faixa no mpv");
                    Some(MpvEvent::EndFileError(detail.to_string()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_mpv_args_handles_cookies_and_custom_ytdlp() {
        let args_none = build_mpv_args(
            r"\\.\pipe\ytm_lite_ipc",
            &CookiesMode::None,
            120.0,
            None,
        );
        assert!(args_none.contains(&"--no-config".to_string()));
        assert!(args_none.contains(&"--no-video".to_string()));
        assert!(args_none.contains(&"--audio-display=no".to_string()));
        assert!(args_none.contains(&"--terminal=no".to_string()));
        assert!(args_none.contains(&"--idle=yes".to_string()));
        assert!(args_none.contains(&"--cache=yes".to_string()));
        assert!(args_none.contains(&"--demuxer-max-bytes=8MiB".to_string()));
        assert!(args_none.contains(&"--demuxer-max-back-bytes=2MiB".to_string()));
        assert!(args_none.contains(&"--ytdl-format=bestaudio".to_string()));
        assert!(args_none.contains(&r"--input-ipc-server=\\.\pipe\ytm_lite_ipc".to_string()));
        assert!(args_none.contains(&"--volume=100".to_string()));
        assert!(args_none.contains(&"--ytdl-raw-options=no-playlist=".to_string()));

        let args_file = build_mpv_args(
            "/tmp/ytm_lite_ipc.sock",
            &CookiesMode::File(PathBuf::from("/tmp/cookies.txt")),
            45.0,
            Some(Path::new("/usr/local/bin/yt-dlp")),
        );
        assert!(args_file.contains(&"--volume=45".to_string()));
        assert!(
            args_file.contains(&"--ytdl-raw-options=no-playlist=,cookies=/tmp/cookies.txt".to_string())
        );
        assert!(args_file.contains(&"--script-opts=ytdl_hook-ytdl_path=/usr/local/bin/yt-dlp".to_string()));

        #[cfg(unix)]
        {
            let args_browser = build_mpv_args(
                "/tmp/ytm_lite_ipc.sock",
                &CookiesMode::Browser("firefox".to_string()),
                80.0,
                None,
            );
            assert!(
                args_browser.contains(
                    &"--ytdl-raw-options=no-playlist=,cookies-from-browser=firefox".to_string()
                )
            );
        }
    }

    #[test]
    fn serialize_ipc_command_ends_with_newline() {
        let cmd = serialize_ipc_command(&[
            json!("loadfile"),
            json!("https://music.youtube.com/watch?v=abc"),
            json!("replace"),
        ])
        .expect("serialize loadfile");
        assert!(cmd.ends_with('\n'));
        assert_eq!(cmd.matches('\n').count(), 1);
        let parsed: Value = serde_json::from_str(cmd.trim_end()).expect("valid json");
        assert_eq!(
            parsed,
            json!({
                "command": ["loadfile", "https://music.youtube.com/watch?v=abc", "replace"]
            })
        );
    }

    #[test]
    fn parse_mpv_event_handles_properties_and_end_file() {
        assert_eq!(
            parse_mpv_event(r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#),
            Some(MpvEvent::TimePos(12.5))
        );
        assert_eq!(
            parse_mpv_event(r#"{"event":"property-change","id":2,"name":"duration","data":210.0}"#),
            Some(MpvEvent::Duration(210.0))
        );
        assert_eq!(
            parse_mpv_event(r#"{"event":"property-change","id":3,"name":"pause","data":true}"#),
            Some(MpvEvent::Paused(true))
        );
        assert_eq!(
            parse_mpv_event(r#"{"event":"property-change","id":1,"name":"time-pos","data":null}"#),
            None
        );
        assert_eq!(
            parse_mpv_event(r#"{"event":"end-file","reason":"eof"}"#),
            Some(MpvEvent::EndFileEof)
        );
        assert_eq!(
            parse_mpv_event(
                r#"{"event":"end-file","reason":"error","file_error":"loading failed"}"#
            ),
            Some(MpvEvent::EndFileError("loading failed".to_string()))
        );
        assert_eq!(
            parse_mpv_event(r#"{"request_id":0,"error":"success"}"#),
            None
        );
        assert_eq!(parse_mpv_event("not json"), None);
    }
}
