# AGENTS.md — YTM-Lite (Cross-Platform Native Audio Player)

## 1. Visão Geral e Objetivo do Projeto
- **Propósito:** Player de áudio desktop ultraleve para **Windows e Linux** focado em reproduzir playlists privadas e públicas do YouTube Music Premium sem uso de navegador web.
- **Orçamento de Recursos:** O consumo total de RAM (processo GUI Rust + processo filho `mpv`) deve ter como meta permanecer próximo de **45 MB** em reprodução contínua (sendo aceitável exceder levemente esse limite quando necessário para manter listas de playlists, cache e busca).
- **Plataformas Alvo:** Windows 10/11 (`x86_64-pc-windows-msvc`) e Linux (`x86_64-unknown-linux-gnu`, Wayland e X11).

## 2. Stack Tecnológica Obrigatória
- **Linguagem:** Rust (Edition 2024).
- **GUI:** `eframe` `0.38.0` / `egui` `0.38.0` utilizando **exclusivamente o backend `glow` (OpenGL)** com `default-features = false`. **Proibido** ativar `wgpu` ou introduzir WebViews (`tauri`, `wry`, `electron`).
- **Backend de Áudio:** Binário externo `mpv` executado em modo headless (`--no-video --idle=yes`) controlado via IPC JSON sobre Named Pipes (Windows) ou Unix Domain Sockets (Linux).
- **Extração de Metadados:** Binário externo `yt-dlp` com suporte a cookies autenticados (`--cookies` ou `--cookies-from-browser`).
- **Concorrência:** `tokio` (multi-thread runtime) comunicando-se com a thread principal da UI via canais `std::sync::mpsc` ou `tokio::sync::mpsc`.

## 3. Arquitetura de Módulos
Mantenha a separação estrita de responsabilidades em `src/`:
- `build.rs`: Incorporação do ícone da aplicação (`assets/ytm-lite.ico`) no executável Windows via `winresource`.
- `src/main.rs`: Inicialização do runtime `tokio`, configuração da janela `eframe` (tamanho compacto padrão `500x660` redimensionável, ícone da janela) e loop principal de renderização/orquestração do backend.
- `src/models.rs`: Structs de domínio (`Track`, `Playlist`, `AppConfig`, `AppCache`, `AppCommand`, `UiEvent`) derivando `Serialize` e `Deserialize`.
- `src/config.rs`: Descoberta de binários (`mpv`/`yt-dlp`), autodetecção de `cookies.txt`, resolução de caminhos (`config.json` portátil ou diretório do SO), cache local de playlists/faixas e indexação de faixas baixadas em `Music/ytm-lite` (incluindo leitura de duração).
- `src/logger.rs`: Registro de logs da aplicação em `ytm-lite.log` no diretório de dados com rotação automática.
- `src/ytdlp.rs`: Wrapper assíncrono para invocar `yt-dlp` (`--flat-playlist --dump-single-json`) para biblioteca, playlists, busca e download de playlists (`bestaudio`) com relato de progresso.
- `src/mpv.rs`: Gerenciador multiplataforma do ciclo de vida do processo `mpv` e cliente assíncrono de leitura/escrita no canal IPC.
- `src/ui.rs`: Interface `egui` com tema escuro moderno e ícones vetoriais (`egui::Painter`), cabeçalho com gavetas retráteis (`Cookies` e `+ URL`), busca unificada (filtro local + busca no YouTube Music), abas segmentadas (`Playlists`, `Faixas`, `Baixadas`, `Busca`), listas virtualizadas e player fixo no rodapé com música atual, transporte, shuffle/repeat e volume.

## 4. Regras Multiplataforma (Invariantes)
1. **Ocultação de Janelas de Console (Apenas Windows):**
   - Toda invocação de subprocesso (`mpv` e `yt-dlp`) via `std::process::Command` ou `tokio::process::Command` **DEVE** aplicar `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW` de `std::os::windows::process::CommandExt`) isolada sob `#[cfg(windows)]`.
   - O `src/main.rs` deve incluir `#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]` para que o binário final `release` no Windows abra sem terminal acoplado.
2. **Abstração de IPC em `src/mpv.rs`:**
   - **Windows (`#[cfg(windows)]`):** Iniciar `mpv` com `--input-ipc-server=\\.\pipe\ytm_lite_ipc` e conectar via `tokio::net::windows::named_pipe::ClientOptions`.
   - **Linux (`#[cfg(unix)]`):** Remover `/tmp/ytm_lite_ipc.sock` se existir antes de iniciar, passar `--input-ipc-server=/tmp/ytm_lite_ipc.sock` ao `mpv` e conectar via `tokio::net::UnixStream::connect`.
   - Em ambos os sistemas, implementar um loop de retry/backoff (ex: 15 tentativas a cada 100ms) logo após spawnar o processo, pois o socket/pipe leva alguns milissegundos para ser registrado pelo SO.
   - Toda mensagem enviada ao `mpv` deve terminar estritamente com `\n` (`serde_json::to_string(&cmd)? + "\n"`).
3. **Encerramento Limpo (Drop):** Ao fechar a janela da GUI, enviar o comando `{"command": ["quit"]}` ao IPC e chamar `.kill()` no `Child` do `mpv` na implementação de `Drop` para nunca deixar processos órfãos em segundo plano em nenhum SO.

## 5. Integração com YouTube Music Premium
- **Extração de Playlist:**
  - Com arquivo `cookies.txt`: `yt-dlp --flat-playlist --dump-single-json --no-warnings --cookies <COOKIE_PATH> "<PLAYLIST_URL>"`
  - No Linux (opcional, se o campo de cookies indicar `browser:firefox` ou `browser:chrome`): `yt-dlp --flat-playlist --dump-single-json --no-warnings --cookies-from-browser <BROWSER> "<PLAYLIST_URL>"`
- **Reprodução via mpv:**
  Passar a URL direta da faixa (`https://music.youtube.com/watch?v=<ID>`) ao `mpv` via comando IPC `loadfile`, inicializando o `mpv` com:
  `mpv --no-video --idle=yes --ytdl-format=bestaudio --ytdl-raw-options=cookies=<COOKIE_PATH> --input-ipc-server=<IPC_PATH>`
- **Persistência de Configuração:** Salvar o último caminho/modo de cookies, último volume e última URL de playlist em um arquivo `config.json` próximo ao executável ou no diretório de configuração do sistema.

## 6. Diretrizes de Código e Performance
- **Zero Bloqueio na UI:** Nunca execute chamadas de rede, leitura de disco pesada ou `Command::output()` dentro de `eframe::App::update()`. Despache tarefas para o `tokio` e atualize o estado da UI por troca de mensagens.
- **Repaint Sob Demanda:** Use `ctx.request_repaint_after(Duration::from_millis(250))` apenas durante reprodução ativa para atualizar a barra de progresso; mantenha a CPU próxima de 0% quando pausado.
- **Tratamento de Erros:** Exiba erros de execução (ex: cookie expirado, binário `yt-dlp` ou `mpv` ausente no `PATH`) em uma barra de status não-bloqueante na própria interface, nunca usando `unwrap()` ou `panic!()` em operações de I/O.