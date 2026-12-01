# Parte 1 — Fundação, Modelos de Domínio e Configuração

## Objetivo
Estabelecer os contratos de dados compartilhados entre UI e backend, configurar a resolução de caminhos (`config.json`, `cache.json` e binários externos) e preparar a inicialização do `main.rs` com `tokio` + `eframe` (`glow`).

## Arquivos Envolvidos
- `Cargo.toml`
- `src/models.rs`
- `src/config.rs`
- `src/main.rs` (esqueleto inicial)

## Especificação Detalhada

### 1. `Cargo.toml`
- Manter `eframe = { version = "0.38.0", default-features = false, features = ["default_fonts", "glow", "wayland", "x11"] }` e `egui = "0.38.0"`.
- Manter `serde` (`derive`) e `serde_json`.
- Opcionalmente enxugar `tokio` para as features estritamente necessárias (`rt-multi-thread`, `process`, `io-util`, `net`, `sync`, `time`, `macros`) para reduzir tempo de compilação e binário.

### 2. `src/models.rs`
Definir as structs e enums principais derivando `Debug, Clone, Serialize, Deserialize`:
- `Track`:
  - `id: String` (ID do vídeo/faixa no YouTube Music)
  - `title: String`
  - `artist: Option<String>`
  - `duration_secs: Option<f64>`
  - Métodos auxiliares: `watch_url(&self) -> String` retornando `https://music.youtube.com/watch?v={id}`, e formatação `mm:ss`.
- `Playlist`:
  - `id: String`
  - `title: String`
  - `url: String`
  - `is_manual: bool` (diferencia playlists da biblioteca automática das adicionadas manualmente)
  - `tracks: Vec<Track>`
- `RepeatMode`: `Off`, `All`, `One`.
- `CookiesMode`:
  - `File(PathBuf)`
  - `Browser(String)` (usado no Linux quando o texto começar com `browser:`)
  - `None`
- `AppConfig` e `AppCache`:
  - `AppConfig`: `cookies_source: String`, `volume: f32`, `last_playlist_id: Option<String>`, `manual_playlists: Vec<ManualPlaylistEntry>`, `shuffle: bool`, `repeat_mode: RepeatMode`, `mpv_path: Option<String>`, `ytdlp_path: Option<String>`.
  - `AppCache`: `library_playlists: Vec<Playlist>`, `updated_at_epoch: Option<u64>`.
- Canais entre UI e Backend:
  - `AppCommand`: `SyncLibrary`, `LoadPlaylist { url: String, is_manual: bool }`, `SearchYtm(String)`, `PlayTrack { tracks: Vec<Track>, index: usize }`, `TogglePause`, `Next`, `Prev`, `Seek(f64)`, `SetVolume(f32)`, `SetShuffle(bool)`, `SetRepeat(RepeatMode)`, `UpdateCookies(String)`, `Shutdown`.
  - `UiEvent`: `LibraryLoaded(Vec<Playlist>)`, `PlaylistLoaded(Playlist)`, `SearchResults(Vec<Track>)`, `PlaybackStarted { track: Track, index: usize }`, `PlaybackStateChanged { paused: bool }`, `ProgressUpdated { position: f64, duration: f64 }`, `PlaybackStopped`, `BusyStateChanged { busy: bool, message: Option<String> }`, `Error(String)`.

### 3. `src/config.rs`
- **Resolução de diretório de dados:**
  1. Verificar se existe `config.json` no diretório de `std::env::current_exe()?.parent()`. Se existir, usar esse diretório (modo portátil).
  2. Caso contrário:
     - Windows: `std::env::var_os("APPDATA")` + `\ytm-lite`
     - Linux: `std::env::var_os("XDG_CONFIG_HOME")` ou `$HOME/.config` + `/ytm-lite`
- **Auto-detecção inicial de cookies:**
  - Se `cookies_source` estiver vazio no `config.json`, verificar se existe `cookies.txt` ao lado do executável ou no diretório de configuração e preencher automaticamente se encontrado.
- **Descoberta de binários (`resolve_binary(name: &str, override_path: Option<&str>) -> Option<PathBuf>`):**
  1. Se `override_path` for `Some(p)` e `Path::new(p).is_file()`, retornar `Some`.
  2. Verificar `<exe_dir>/<name>` (com `.exe` no Windows).
  3. Verificar nos diretórios da variável `PATH` do sistema.
- **Leitura e gravação segura:** usar `serde_json`, nunca `unwrap()`, retornando `Result` tratado.

### 4. `src/main.rs` (Esqueleto)
- Incluir `#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]` no topo.
- Declarar os módulos (`mod config; mod models; mod mpv; mod ui; mod ytdlp;`).

## Critérios de Aceite
- `cargo check` compila sem warnings críticos.
- Testes unitários em `config.rs` e `models.rs` validam:
  - Parse de `CookiesMode` (`cookies.txt` vs `browser:firefox`).
  - Formatação de URL da faixa (`https://music.youtube.com/watch?v=...`).
  - Serialização e desserialização de `AppConfig` com valores default seguros.
