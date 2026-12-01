# Parte 4 — Interface `egui`, Fila de Reprodução e Integração

## Objetivo
Construir a interface gráfica em `src/ui.rs` utilizando `eframe`/`egui` (`glow`) e conectar o loop de eventos entre UI e runtime `tokio` em `src/main.rs`.

## Arquivos Envolvidos
- `src/ui.rs`
- `src/main.rs`

## Especificação Detalhada

### 1. Janela e Loop Principal (`src/main.rs`)
- Configurar `eframe::NativeOptions`:
  - `viewport`: tamanho inicial `500.0 x 660.0`, mínimo `380.0 x 520.0`, redimensionável.
  - Tema escuro padrão (`egui::Visuals::dark()`).
- Inicializar runtime `tokio` multi-thread e canais `mpsc`:
  - `cmd_tx: tokio::sync::mpsc::UnboundedSender<AppCommand>` (UI -> Backend)
  - `evt_rx: std::sync::mpsc::Receiver<UiEvent>` (Backend -> UI)
- Spawanar o **Backend Coordinator** no `tokio`:
  - Gerencia a fila de reprodução (`queue: Vec<Track>`, `current_index: Option<usize>`, `shuffle_order`, `repeat_mode`).
  - Coordena `MpvManager` (`src/mpv.rs`) e chamadas `ytdlp` (`src/ytdlp.rs`).
  - Escuta `MpvEvent::EndFileEof` para avançar automaticamente para a próxima faixa.
  - Ao receber `AppCommand::Shutdown` (ou fechamento da janela via `on_exit`), encerra o `mpv` de forma limpa.

### 2. Layout da Interface (`src/ui.rs`)
Janela dividida em 3 áreas bem definidas:

1. **Topo (Navegação, Pesquisa e Cookies):**
   - Abas de navegação: **Playlists** | **Faixas** | **Buscar**.
   - Botão **Sincronizar** (recarrega biblioteca via `yt-dlp`) e toggle **Config/Cookies** (painel colapsável).
   - No painel colapsável de Cookies/Config:
     - Campo de texto para caminho do `cookies.txt`.
     - No Linux (`#[cfg(unix)]`), botões rápidos para preencher `browser:firefox` / `browser:chrome`.
     - Campo para adicionar URL de playlist manualmente (+ botão "Adicionar").
   - **Campo de Pesquisa:**
     - Sempre acessível na barra superior: digitar filtra instantaneamente a lista atual (playlists ou faixas); pressionar `Enter` ou clicar em **Buscar no YTM** dispara `AppCommand::SearchYtm`.

2. **Centro (Conteúdo Virtualizado):**
   - Usar `egui::ScrollArea::vertical().show_rows(...)` para manter baixo uso de CPU e memória mesmo em playlists grandes.
   - **Visão Playlists:** lista as playlists da biblioteca e manuais (nome + quantidade de faixas em cache); clicar em uma seleciona e abre a visão **Faixas** (carregando via `yt-dlp` em background se ainda não tiver faixas em cache).
   - **Visão Faixas:** lista as faixas da playlist ativa (filtradas pelo campo de busca se preenchido), destacando a música em reprodução; clicar em uma faixa inicia a reprodução (`PlayTrack`).
   - **Visão Buscar:** exibe os resultados da busca remota no YouTube Music; clicar em uma faixa inicia a reprodução.

3. **Rodapé Fixo (Player e Barra de Status):**
   - Nome da música atual e artista (ou "Nenhuma faixa tocando").
   - Barra de progresso interativa (`Slider` / barra clicável) com tempo decorrido e duração total (`mm:ss / mm:ss`). Ao soltar o slider, envia `AppCommand::Seek`.
   - Controles de transporte: `Shuffle`, `Prev`, `Play/Pause`, `Next`, `Repeat` (`Off`/`All`/`One`) e slider de `Volume`.
   - Barra de status discreta exibindo estado de carregamento (`busy`) ou mensagens de erro sem bloquear a interface.

### 3. Repaint Sob Demanda
- Dentro de `eframe::App::update`:
  - Drenar todos os eventos pendentes de `evt_rx.try_recv()` no início do frame.
  - Se estiver reproduzindo (não pausado) ou em estado `busy`, chamar `ctx.request_repaint_after(Duration::from_millis(250))`.
  - Quando pausado e ocioso, não agendar repaints contínuos (CPU ~0%).

## Critérios de Aceite
- Interface 100% responsiva durante carregamento de playlists ou buscas (zero travamentos no `update()`).
- Ao fechar a janela, o processo `mpv` filho é encerrado sem deixar órfãos.
- Consumo de CPU em repouso/pausa próximo de 0%.
