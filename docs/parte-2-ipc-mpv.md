# Parte 2 — Gerenciador do `mpv` e Cliente IPC Assíncrono

## Objetivo
Implementar em `src/mpv.rs` o ciclo de vida completo do processo externo `mpv` e a comunicação assíncrona bidirecional via IPC JSON sobre Named Pipes (Windows) e Unix Domain Sockets (Linux).

## Arquivo Envolvido
- `src/mpv.rs`

## Especificação Detalhada

### 1. Inicialização do Processo `mpv`
- Argumentos obrigatórios:
  - `--no-video`
  - `--idle=yes`
  - `--ytdl-format=bestaudio`
  - `--input-ipc-server=<IPC_PATH>`
  - `--volume=<VOLUME_INICIAL>`
  - Se houver `CookiesMode::File(path)`: `--ytdl-raw-options=cookies=<path>`
  - Se houver `CookiesMode::Browser(browser)` no Linux: `--ytdl-raw-options=cookies-from-browser=<browser>`
  - Se `yt-dlp` tiver caminho customizado (não apenas no `PATH`): `--script-opts=ytdl_hook-ytdl_path=<YTDLP_PATH>`
- **Windows (`#[cfg(windows)]`):**
  - `IPC_PATH` = `\\.\pipe\ytm_lite_ipc`
  - Aplicar `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`) de `std::os::windows::process::CommandExt` no `tokio::process::Command`.
- **Linux (`#[cfg(unix)]`):**
  - `IPC_PATH` = `/tmp/ytm_lite_ipc.sock`
  - Antes de iniciar o `mpv`, remover `/tmp/ytm_lite_ipc.sock` se ele já existir (`let _ = std::fs::remove_file(...)`).

### 2. Conexão IPC com Retry/Backoff
- Logo após spawnar o processo filho:
  - Fazer loop de até **15 tentativas** com intervalo de **100ms** (`tokio::time::sleep`).
  - **Windows:** `tokio::net::windows::named_pipe::ClientOptions::new().open(r"\\.\pipe\ytm_lite_ipc")`.
  - **Linux:** `tokio::net::UnixStream::connect("/tmp/ytm_lite_ipc.sock").await`.
  - Se todas as tentativas falharem, matar o `Child` e retornar erro descritivo.

### 3. Protocolo de Leitura e Escrita
- Dividir o stream IPC em leitor (`BufReader` com `lines()`) e escritor (`WriteHalf`) usando `tokio::io::split`.
- **Escrita:**
  - Toda mensagem JSON deve terminar estritamente com `\n`: `serde_json::to_string(&cmd)? + "\n"`.
  - Comandos principais a encapsular em métodos do `MpvClient`:
    - `load_file(url: &str)` -> `{"command": ["loadfile", url, "replace"]}`
    - `set_pause(paused: bool)` -> `{"command": ["set_property", "pause", paused]}`
    - `toggle_pause()` -> `{"command": ["cycle", "pause"]}`
    - `seek_absolute(secs: f64)` -> `{"command": ["set_property", "time-pos", secs]}`
    - `set_volume(vol: f32)` -> `{"command": ["set_property", "volume", vol]}`
    - `quit()` -> `{"command": ["quit"]}`
- **Observação de Propriedades (enviado logo após conectar):**
  - `{"command": ["observe_property", 1, "time-pos"]}`
  - `{"command": ["observe_property", 2, "duration"]}`
  - `{"command": ["observe_property", 3, "pause"]}`
- **Leitura (Task em background):**
  - Ler linhas JSON emitidas pelo `mpv` e converter em eventos internos (`MpvEvent`):
    - `property-change` com `name == "time-pos"` -> atualiza posição.
    - `property-change` com `name == "duration"` -> atualiza duração.
    - `property-change` com `name == "pause"` -> atualiza estado de pausa.
    - `event == "end-file"` com `reason == "eof"` -> sinaliza fim natural da faixa para o gerenciador de fila avançar.
    - `event == "end-file"` com `reason == "error"` -> reporta erro de reprodução para a UI.

### 4. Reinício e Encerramento Limpo (`Drop`)
- Implementar método `restart(cookies: &CookiesMode, volume: f32)` para quando o usuário alterar cookies.
- Implementar `Drop` na struct que detém o `tokio::process::Child` (ou `std::process::Child`):
  - Tentar enviar `quit` se o canal ainda estiver ativo.
  - Chamar `start_kill()` / `kill()` no processo filho para garantir que nenhum processo `mpv` órfão permaneça após fechar a janela.

## Critérios de Aceite
- `src/mpv.rs` compila em Windows e Linux (`#[cfg(windows)]` e `#[cfg(unix)]` isolados corretamente).
- Não há uso de `unwrap()` ou `panic!()` nas operações de spawn, conexão e I/O.
- Ao dropar o gerenciador ou enviar `Shutdown`, o processo `mpv` é encerrado imediatamente.
