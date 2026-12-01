# Parte 3 — Extração com `yt-dlp`, Cache Local e Busca

## Objetivo
Implementar em `src/ytdlp.rs` a integração assíncrona com o binário `yt-dlp` para carregar as playlists da biblioteca do usuário, extrair faixas de uma playlist específica e realizar buscas no YouTube Music, além da persistência em cache (`src/config.rs`).

## Arquivos Envolvidos
- `src/ytdlp.rs`
- `src/config.rs` (funções de leitura/gravação de `cache.json`)

## Especificação Detalhada

### 1. Invocação Segura do `yt-dlp`
- Usar `tokio::process::Command` apontando para o caminho resolvido em `config.rs`.
- **Windows (`#[cfg(windows)]`):** aplicar `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`) em **toda** chamada.
- Flags base comuns:
  - `--flat-playlist`
  - `--dump-single-json`
  - `--no-warnings`
- Flags de cookies conforme `CookiesMode`:
  - `CookiesMode::File(path)` -> `--cookies <path>`
  - `CookiesMode::Browser(name)` (Linux) -> `--cookies-from-browser <name>`
  - `CookiesMode::None` -> sem flag de cookies (funciona apenas para playlists públicas e busca).

### 2. Casos de Uso em `src/ytdlp.rs`
1. **Carregar Biblioteca de Playlists do Usuário (`fetch_user_library`):**
   - URL alvo: `https://music.youtube.com/library/playlists`
   - Requer cookies válidos. Se `yt-dlp` retornar erro indicando autenticação necessária/cookie expirado, retornar mensagem clara para a UI.
   - Fazer parse do JSON (`entries`) gerando `Vec<Playlist>` (cada entrada possui `id`, `title`, e URL `https://music.youtube.com/playlist?list=<id>`).
2. **Carregar Faixas de uma Playlist (`fetch_playlist`):**
   - Recebe a URL da playlist (ex: `https://music.youtube.com/playlist?list=...`).
   - Faz parse do JSON raiz (`title`, `id`, `entries`) convertendo cada `entry` com `id` válido em `Track` (`id`, `title`, `artist` via `uploader`/`channel`/`artist`, `duration_secs` via `duration`).
   - Filtrar entradas inválidas ou vídeos indisponíveis sem título/ID.
3. **Busca no YouTube Music (`search_tracks`):**
   - Recebe `query: &str` e limite padrão (ex: `15`).
   - Invoca `yt-dlp` com `ytsearch15:<query>` (ou extração equivalente compatível com `yt-dlp --flat-playlist --dump-single-json`).
   - Retorna `Vec<Track>` pronto para ser exibido na aba/visão de busca e reproduzido ao clicar.

### 3. Parse Resiliente do JSON do `yt-dlp`
- Criar structs internas de desserialização com `#[serde(default)]` e `Option<...>` para todos os campos variáveis do `yt-dlp` (`entries`, `title`, `id`, `duration`, `uploader`, `channel`, `artist`, `url`), evitando falhas quando um campo vier nulo ou ausente.
- Se `yt-dlp` sair com código diferente de zero, capturar `stderr` e propagar uma mensagem resumida e legível para a barra de status da UI.

### 4. Cache Local (`src/config.rs`)
- Salvar `AppCache` em `cache.json` no diretório de configuração resolvido.
- Ao iniciar o app, carregar `cache.json` imediatamente (se existir) para popular a lista de playlists sem bloquear a UI.
- Após `SyncLibrary` ou `LoadPlaylist` bem-sucedido, atualizar o `cache.json` em background.

## Critérios de Aceite
- Testes unitários com JSON real/mockado do `yt-dlp` validando parse de:
  - Biblioteca de playlists (`entries` com playlists).
  - Playlist de faixas (`entries` com duração, artista/uploader e ID).
  - Resultado de `ytsearch`.
- Nenhuma chamada síncrona de `Command` e nenhum `unwrap()` em I/O ou parse.
