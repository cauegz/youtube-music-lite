# Decisões de Arquitetura — YTM-Lite

Este documento registra todas as decisões técnicas e de produto definidas para o **YTM-Lite**.

## 1. Descoberta de Binários (`mpv` e `yt-dlp`)
- **Estratégia em 3 níveis:**
  1. Override explícito no `config.json` (campos opcionais `mpv_path` e `ytdlp_path`), se preenchido e existente.
  2. Diretório onde está o executável do `ytm-lite` (`std::env::current_exe()?.parent()`), buscando `mpv.exe`/`yt-dlp.exe` no Windows ou `mpv`/`yt-dlp` no Linux.
  3. Fallback para o `PATH` do sistema.
- Se algum binário não for encontrado, o aplicativo **não entra em pânico**: emite um erro amigável na barra de status da UI informando qual binário está ausente.

## 2. Persistência (`config.json`) e Cache Local
- **Modo Híbrido (SO + Portátil):**
  - Se existir um `config.json` no mesmo diretório do executável, o app opera em **modo portátil** (lê e grava `config.json` e `cache.json` ao lado do executável).
  - Caso contrário, utiliza o diretório de configuração padrão do sistema:
    - **Windows:** `%APPDATA%\ytm-lite\`
    - **Linux:** `$XDG_CONFIG_HOME/ytm-lite/` (ou `~/.config/ytm-lite/`)
- **Dados persistidos em `config.json`:**
  - `cookies_source`: caminho para `cookies.txt` ou string `browser:<nome>` (no Linux).
  - `volume`: último volume (`0.0..=100.0`, padrão `80.0`).
  - `last_playlist_id` / `last_playlist_url`: última playlist selecionada.
  - `manual_playlists`: lista de playlists adicionadas manualmente pelo usuário via URL.
  - `shuffle` e `repeat_mode` (`Off` | `All` | `One`).
  - `mpv_path` e `ytdlp_path` opcionais.
- **Cache Local (`cache.json`):**
  - Armazena as playlists da biblioteca e suas faixas já carregadas para que o aplicativo abra instantaneamente.
  - Um botão **Atualizar / Sincronizar** na UI dispara re-extração em background via `yt-dlp`.

## 3. Autenticação e Cookies
- **Interface sem dependências pesadas de diálogo de arquivo:**
  - Não adicionar crate `rfd` para manter binário e consumo de RAM enxutos.
  - Campo de texto editável para o caminho do `cookies.txt`, com detecção automática de `cookies.txt` na pasta do app/executável ou no diretório de configuração caso o campo esteja vazio.
  - No Linux (`#[cfg(unix)]`), oferecer seleção rápida opcional para `browser:firefox` e `browser:chrome` (repassado como `--cookies-from-browser` ao `yt-dlp`).
- **Reinício automático do `mpv`:**
  - Como o `mpv` recebe `--ytdl-raw-options=cookies=<COOKIE_PATH>` na inicialização, sempre que a configuração de cookies mudar na UI, o backend deve encerrar o `mpv` atual e reiniciá-lo com os novos cookies.

## 4. Reprodução, Fila e IPC do `mpv`
- **Gerenciamento de fila no Rust (não `loadlist` no `mpv`):**
  - O estado da fila (faixa atual, índice, ordem embaralhada, `RepeatMode`) vive no runtime `tokio` / estado da aplicação em Rust.
  - O `mpv` recebe apenas a faixa corrente via `{"command": ["loadfile", "<URL>", "replace"]}`.
- **Observação de eventos e propriedades via IPC:**
  - Observar `time-pos`, `duration` e `pause` (`observe_property`).
  - Escutar o evento `end-file`: quando `reason == "eof"`, avançar automaticamente para a próxima faixa respeitando `shuffle` e `repeat_mode` (`One` repete a atual; `All` volta ao início ao fim da lista; `Off` para ao fim).
  - Suportar `Play/Pause`, `Next`, `Prev`, `Seek` (absoluto via `set_property` `time-pos`) e `Volume` (`set_property` `volume`).

## 5. Playlists do Usuário e Pesquisa
- **Playlists do Usuário:**
  - Carregamento automático da biblioteca autenticada via `yt-dlp` apontando para `https://music.youtube.com/library/playlists` (usando cookies).
  - Suporte complementar para adicionar/remover playlists manualmente por URL (útil para playlists públicas ou quando a extração da biblioteca falhar).
- **Campo de Pesquisa Dual:**
  - **Filtro local instantâneo:** filtra as faixas da playlist atualmente aberta em memória sem chamar subprocessos.
  - **Busca no YouTube Music:** ao pressionar `Enter` ou clicar em "Buscar no YTM", executa `yt-dlp` com prefixo de busca (ex: `ytsearch15:<query>` ou URL de busca) e exibe os resultados prontos para reprodução imediata.

## 6. Interface e Orçamento de Recursos
- **Janela e Layout (`~500x660` redimensionável):**
  - **Topo:** Barra compacta de navegação entre visões (**Playlists**, **Faixas**, **Buscar**), campo de pesquisa, configuração rápida de cookies (colapsável) e botão de sincronização.
  - **Centro:** Lista virtualizada (`ScrollArea::show_rows`) com as playlists do usuário ou com as faixas da playlist selecionada / resultados da busca.
  - **Rodapé fixo (Player):** Informações da música atual (título e artista), barra de progresso clicável/arrastável com tempo atual/total, controles (`Shuffle`, `Prev`, `Play/Pause`, `Next`, `Repeat`), controle de volume e barra de status não-bloqueante para erros/carregamento.
- **Orçamento de Memória:**
  - Meta de referência próxima a **45 MB** (GUI + `mpv`), com tolerância para exceder levemente quando necessário para manter o cache de playlists, biblioteca e resultados de busca em memória.
  - Continua obrigatório: `eframe`/`egui` apenas com backend `glow`, sem WebViews, sem `wgpu`, e repaint sob demanda (`request_repaint_after(250ms)` apenas durante reprodução ativa).
