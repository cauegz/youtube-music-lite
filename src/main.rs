#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod config;
mod logger;
mod models;
mod mpv;
mod ui;
mod ytdlp;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::models::{
    AppCache, AppCommand, AppConfig, ManualPlaylistEntry, Playlist, RepeatMode, Track, UiEvent,
};
use crate::mpv::{MpvEvent, MpvManager};
use crate::ui::YtmLiteApp;

enum TaskResult {
    LibrarySynced(Result<AppCache, String>),
    PlaylistLoaded(Result<Playlist, String>),
    SearchCompleted(Result<Vec<Track>, String>),
    DownloadProgress(String),
    DownloadFinished(Result<PathBuf, String>),
}

struct BackendContext {
    data_dir: Option<PathBuf>,
    config: AppConfig,
    cache: AppCache,
    mpv_path: Option<PathBuf>,
    ytdlp_path: Option<PathBuf>,
    mpv: MpvManager,
    queue: Vec<Track>,
    current_index: Option<usize>,
    history: Vec<usize>,
    last_position: f64,
    last_duration: f64,
    rng_state: u64,
}

fn emit_ui(ui_tx: &UnboundedSender<UiEvent>, ctx: &egui::Context, event: UiEvent) {
    if let UiEvent::Error(ref err) = event {
        logger::error(&format!("UI Error: {err}"));
    }
    let _ = ui_tx.send(event);
    ctx.request_repaint();
}

fn next_pseudo_random(state: &mut u64) -> usize {
    if *state == 0 {
        *state = 0x9E37_79B9_7F4A_7C15;
    }
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x as usize
}

/// Calcula o próximo índice da fila considerando `RepeatMode`, `shuffle` e se o avanço é automático (`on_eof`).
pub fn compute_next_index(
    queue_len: usize,
    current_index: Option<usize>,
    repeat_mode: RepeatMode,
    shuffle: bool,
    on_eof: bool,
    rng_seed: usize,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }

    let current = match current_index {
        Some(idx) if idx < queue_len => idx,
        _ => return Some(0),
    };

    if on_eof && repeat_mode == RepeatMode::One {
        return Some(current);
    }

    if shuffle {
        if queue_len == 1 {
            return match repeat_mode {
                RepeatMode::Off if on_eof => None,
                _ => Some(0),
            };
        }
        let offset = 1 + (rng_seed % (queue_len - 1));
        return Some((current + offset) % queue_len);
    }

    if current + 1 < queue_len {
        Some(current + 1)
    } else {
        match repeat_mode {
            RepeatMode::All | RepeatMode::One => Some(0),
            RepeatMode::Off => None,
        }
    }
}

/// Calcula o índice anterior da fila usando histórico recente ou recuo sequencial.
pub fn compute_prev_index(
    queue_len: usize,
    current_index: Option<usize>,
    history: &mut Vec<usize>,
    repeat_mode: RepeatMode,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }

    while let Some(prev) = history.pop() {
        if prev < queue_len && Some(prev) != current_index {
            return Some(prev);
        }
    }

    let current = current_index.unwrap_or(0).min(queue_len - 1);
    if current > 0 {
        Some(current - 1)
    } else if repeat_mode == RepeatMode::All {
        Some(queue_len - 1)
    } else {
        Some(0)
    }
}

fn save_config_safe(data_dir: &Option<PathBuf>, cfg: &AppConfig, ui_tx: &UnboundedSender<UiEvent>, ctx: &egui::Context) {
    if let Some(dir) = data_dir
        && let Err(err) = config::save_config(dir, cfg)
    {
        emit_ui(ui_tx, ctx, UiEvent::Error(err));
    }
}

async fn play_at_index(
    state: &mut BackendContext,
    index: usize,
    record_history: bool,
    ui_tx: &UnboundedSender<UiEvent>,
    ctx: &egui::Context,
) {
    let Some(track) = state.queue.get(index).cloned() else {
        return;
    };

    if record_history && let Some(prev) = state.current_index && prev != index {
        state.history.push(prev);
        if state.history.len() > 100 {
            state.history.remove(0);
        }
    }

    if state.mpv.client().is_none() {
        if state.mpv_path.is_none() {
            emit_ui(
                ui_tx,
                ctx,
                UiEvent::Error("Binário 'mpv' não encontrado no sistema.".to_string()),
            );
            return;
        }
        let cookies = state.config.cookies_mode();
        if let Err(err) = state.mpv.start(&cookies, state.config.volume).await {
            emit_ui(ui_tx, ctx, UiEvent::Error(err));
            return;
        }
    }

    let Some(client) = state.mpv.client() else {
        emit_ui(
            ui_tx,
            ctx,
            UiEvent::Error("Cliente IPC do mpv indisponível.".to_string()),
        );
        return;
    };

    let local_path = config::find_downloaded_track(&track.id, &track.title);
    let target = match &local_path {
        Some(path) => {
            logger::info(&format!(
                "Reproduzindo faixa baixada localmente: '{}'",
                path.display()
            ));
            path.to_string_lossy().into_owned()
        }
        None => track.watch_url(),
    };
    let status_msg = if local_path.is_some() {
        format!("Abrindo arquivo local '{}'...", track.title)
    } else {
        format!("Carregando '{}'...", track.title)
    };
    emit_ui(
        ui_tx,
        ctx,
        UiEvent::BusyStateChanged {
            busy: true,
            message: Some(status_msg),
        },
    );

    if let Err(err) = client.load_file(&target).await {
        emit_ui(
            ui_tx,
            ctx,
            UiEvent::BusyStateChanged {
                busy: false,
                message: None,
            },
        );
        emit_ui(ui_tx, ctx, UiEvent::Error(err));
        return;
    }

    state.current_index = Some(index);
    state.last_position = 0.0;
    state.last_duration = track.duration_secs.unwrap_or(0.0);
    emit_ui(ui_tx, ctx, UiEvent::PlaybackStarted { track });
}

async fn backend_worker(
    mut state: BackendContext,
    mut cmd_rx: UnboundedReceiver<AppCommand>,
    mut mpv_event_rx: UnboundedReceiver<MpvEvent>,
    ui_tx: UnboundedSender<UiEvent>,
    ctx: egui::Context,
) {
    let (task_tx, mut task_rx) = mpsc::unbounded_channel::<TaskResult>();
    let mut active_tasks: usize = 0;
    let mut loading_track = false;

    if state.mpv_path.is_some() {
        let cookies = state.config.cookies_mode();
        if let Err(err) = state.mpv.start(&cookies, state.config.volume).await {
            logger::warn(&format!("Pré-aquecimento do mpv falhou: {err}"));
        }
    }

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    state.mpv.shutdown().await;
                    break;
                };

                match cmd {
                    AppCommand::SyncLibrary => {
                        let Some(ytdlp_path) = state.ytdlp_path.clone() else {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error("Binário 'yt-dlp' não encontrado no sistema.".to_string()));
                            continue;
                        };
                        let Some(data_dir) = state.data_dir.clone() else {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error("Diretório de configuração indisponível para salvar cache.".to_string()));
                            continue;
                        };
                        let cookies = state.config.cookies_mode();
                        let tx = task_tx.clone();
                        active_tasks += 1;
                        emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged {
                            busy: true,
                            message: Some("Sincronizando biblioteca...".to_string()),
                        });
                        tokio::spawn(async move {
                            let res = ytdlp::sync_library_to_cache(&ytdlp_path, &cookies, &data_dir).await;
                            let _ = tx.send(TaskResult::LibrarySynced(res));
                        });
                    }
                    AppCommand::LoadPlaylist { url, is_manual } => {
                        let Some(ytdlp_path) = state.ytdlp_path.clone() else {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error("Binário 'yt-dlp' não encontrado no sistema.".to_string()));
                            continue;
                        };
                        let cookies = state.config.cookies_mode();
                        let tx = task_tx.clone();
                        active_tasks += 1;
                        emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged {
                            busy: true,
                            message: Some("Carregando playlist...".to_string()),
                        });
                        tokio::spawn(async move {
                            let res = ytdlp::fetch_playlist(&ytdlp_path, &cookies, &url, is_manual).await;
                            let _ = tx.send(TaskResult::PlaylistLoaded(res));
                        });
                    }
                    AppCommand::DownloadPlaylist { url, title } => {
                        let Some(ytdlp_path) = state.ytdlp_path.clone() else {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error("Binário 'yt-dlp' não encontrado no sistema.".to_string()));
                            continue;
                        };
                        let cookies = state.config.cookies_mode();
                        let tx = task_tx.clone();
                        active_tasks += 1;
                        emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged {
                            busy: true,
                            message: Some(format!("Baixando '{title}'...")),
                        });
                        tokio::spawn(async move {
                            let progress_tx = tx.clone();
                            let res = ytdlp::download_playlist(
                                &ytdlp_path,
                                &cookies,
                                &url,
                                &title,
                                move |msg| {
                                    let _ = progress_tx.send(TaskResult::DownloadProgress(msg));
                                },
                            )
                            .await;
                            let _ = tx.send(TaskResult::DownloadFinished(res));
                        });
                    }
                    AppCommand::RefreshDownloads => {
                        let mut tracks = config::list_downloaded_tracks();
                        config::enrich_downloaded_tracks(&mut tracks, &state.cache);
                        emit_ui(&ui_tx, &ctx, UiEvent::DownloadsLoaded(tracks));
                    }
                    AppCommand::SearchYtm(query) => {
                        let Some(ytdlp_path) = state.ytdlp_path.clone() else {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error("Binário 'yt-dlp' não encontrado no sistema.".to_string()));
                            continue;
                        };
                        let cookies = state.config.cookies_mode();
                        let tx = task_tx.clone();
                        active_tasks += 1;
                        emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged {
                            busy: true,
                            message: Some(format!("Buscando '{query}'...")),
                        });
                        tokio::spawn(async move {
                            let res = ytdlp::search_tracks(&ytdlp_path, &cookies, &query).await;
                            let _ = tx.send(TaskResult::SearchCompleted(res));
                        });
                    }
                    AppCommand::PlayTrack { tracks, index } => {
                        state.queue = tracks;
                        state.history.clear();
                        loading_track = true;
                        play_at_index(&mut state, index, false, &ui_tx, &ctx).await;
                        if state.current_index != Some(index) {
                            loading_track = false;
                        }
                    }
                    AppCommand::TogglePause => {
                        if let Some(client) = state.mpv.client()
                            && let Err(err) = client.toggle_pause().await
                        {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                        }
                    }
                    AppCommand::Next => {
                        let seed = next_pseudo_random(&mut state.rng_state);
                        if let Some(next_idx) = compute_next_index(
                            state.queue.len(),
                            state.current_index,
                            state.config.repeat_mode,
                            state.config.shuffle,
                            false,
                            seed,
                        ) {
                            play_at_index(&mut state, next_idx, true, &ui_tx, &ctx).await;
                        }
                    }
                    AppCommand::Prev => {
                        if let Some(prev_idx) = compute_prev_index(
                            state.queue.len(),
                            state.current_index,
                            &mut state.history,
                            state.config.repeat_mode,
                        ) {
                            play_at_index(&mut state, prev_idx, false, &ui_tx, &ctx).await;
                        }
                    }
                    AppCommand::Seek(secs) => {
                        if let Some(client) = state.mpv.client()
                            && let Err(err) = client.seek_absolute(secs).await
                        {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                        }
                    }
                    AppCommand::SetVolume(vol) => {
                        let clamped = vol.clamp(0.0, 100.0);
                        state.config.volume = clamped;
                        if let Some(client) = state.mpv.client()
                            && let Err(err) = client.set_volume(clamped).await
                        {
                            emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                        }
                        save_config_safe(&state.data_dir, &state.config, &ui_tx, &ctx);
                    }
                    AppCommand::SetShuffle(enabled) => {
                        state.config.shuffle = enabled;
                        save_config_safe(&state.data_dir, &state.config, &ui_tx, &ctx);
                    }
                    AppCommand::SetRepeat(mode) => {
                        state.config.repeat_mode = mode;
                        save_config_safe(&state.data_dir, &state.config, &ui_tx, &ctx);
                    }
                    AppCommand::UpdateCookies(raw) => {
                        state.config.cookies_source = raw;
                        save_config_safe(&state.data_dir, &state.config, &ui_tx, &ctx);

                        if state.mpv.client().is_some() {
                            let cookies = state.config.cookies_mode();
                            if let Err(err) = state.mpv.restart(&cookies, state.config.volume).await {
                                emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                            } else {
                                emit_ui(&ui_tx, &ctx, UiEvent::PlaybackStopped);
                            }
                        }
                    }
                    AppCommand::Shutdown => {
                        state.mpv.shutdown().await;
                        break;
                    }
                }
            }

            maybe_task = task_rx.recv() => {
                let Some(result) = maybe_task else {
                    continue;
                };
                if let TaskResult::DownloadProgress(msg) = result {
                    emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged {
                        busy: true,
                        message: Some(msg),
                    });
                    continue;
                }
                active_tasks = active_tasks.saturating_sub(1);
                if active_tasks == 0 && !loading_track {
                    emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged { busy: false, message: None });
                }

                match result {
                    TaskResult::LibrarySynced(Ok(new_cache)) => {
                        state.cache = new_cache.clone();
                        emit_ui(&ui_tx, &ctx, UiEvent::LibraryLoaded(new_cache.library_playlists));
                    }
                    TaskResult::LibrarySynced(Err(err)) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                    }
                    TaskResult::PlaylistLoaded(Ok(playlist)) => {
                        state.config.last_playlist_id = Some(playlist.id.clone());
                        if playlist.is_manual
                            && !state.config.manual_playlists.iter().any(|m| m.url == playlist.url)
                        {
                            state.config.manual_playlists.push(ManualPlaylistEntry {
                                id: playlist.id.clone(),
                                title: playlist.title.clone(),
                                url: playlist.url.clone(),
                            });
                        }
                        save_config_safe(&state.data_dir, &state.config, &ui_tx, &ctx);

                        if let Some(existing) = state
                            .cache
                            .library_playlists
                            .iter_mut()
                            .find(|p| p.id == playlist.id || p.url == playlist.url)
                        {
                            *existing = playlist.clone();
                            if let Some(dir) = &state.data_dir {
                                let _ = config::save_cache(dir, &state.cache);
                            }
                        }

                        emit_ui(&ui_tx, &ctx, UiEvent::PlaylistLoaded(playlist));
                    }
                    TaskResult::PlaylistLoaded(Err(err)) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                    }
                    TaskResult::SearchCompleted(Ok(tracks)) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::SearchResults(tracks));
                    }
                    TaskResult::SearchCompleted(Err(err)) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                    }
                    TaskResult::DownloadProgress(_) => {}
                    TaskResult::DownloadFinished(Ok(dir)) => {
                        let mut tracks = config::list_downloaded_tracks();
                        config::enrich_downloaded_tracks(&mut tracks, &state.cache);
                        emit_ui(&ui_tx, &ctx, UiEvent::DownloadsLoaded(tracks));
                        emit_ui(
                            &ui_tx,
                            &ctx,
                            UiEvent::Notice(format!("Download concluído em: {}", dir.display())),
                        );
                    }
                    TaskResult::DownloadFinished(Err(err)) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::Error(err));
                    }
                }
            }

            maybe_mpv = mpv_event_rx.recv() => {
                let Some(mpv_event) = maybe_mpv else {
                    continue;
                };

                match mpv_event {
                    MpvEvent::TimePos(pos) => {
                        if loading_track {
                            loading_track = false;
                            if active_tasks == 0 {
                                emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged { busy: false, message: None });
                            }
                        }
                        state.last_position = pos;
                        emit_ui(&ui_tx, &ctx, UiEvent::ProgressUpdated {
                            position: state.last_position,
                            duration: state.last_duration,
                        });
                    }
                    MpvEvent::Duration(dur) => {
                        if loading_track {
                            loading_track = false;
                            if active_tasks == 0 {
                                emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged { busy: false, message: None });
                            }
                        }
                        state.last_duration = dur;
                        emit_ui(&ui_tx, &ctx, UiEvent::ProgressUpdated {
                            position: state.last_position,
                            duration: state.last_duration,
                        });
                    }
                    MpvEvent::Paused(paused) => {
                        emit_ui(&ui_tx, &ctx, UiEvent::PlaybackStateChanged { paused });
                    }
                    MpvEvent::EndFileEof => {
                        let seed = next_pseudo_random(&mut state.rng_state);
                        if let Some(next_idx) = compute_next_index(
                            state.queue.len(),
                            state.current_index,
                            state.config.repeat_mode,
                            state.config.shuffle,
                            true,
                            seed,
                        ) {
                            loading_track = true;
                            play_at_index(&mut state, next_idx, true, &ui_tx, &ctx).await;
                        } else {
                            loading_track = false;
                            state.current_index = None;
                            emit_ui(&ui_tx, &ctx, UiEvent::PlaybackStopped);
                        }
                    }
                    MpvEvent::EndFileError(msg) => {
                        if loading_track {
                            loading_track = false;
                            if active_tasks == 0 {
                                emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged { busy: false, message: None });
                            }
                        }
                        emit_ui(&ui_tx, &ctx, UiEvent::Error(format!("Erro de reprodução do mpv: {msg}")));
                    }
                    MpvEvent::Disconnected => {
                        if loading_track {
                            loading_track = false;
                            if active_tasks == 0 {
                                emit_ui(&ui_tx, &ctx, UiEvent::BusyStateChanged { busy: false, message: None });
                            }
                        }
                        state.current_index = None;
                        emit_ui(&ui_tx, &ctx, UiEvent::PlaybackStopped);
                    }
                }
            }
        }
    }
}

fn main() -> eframe::Result {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("Falha ao inicializar runtime tokio: {err}");
            return Ok(());
        }
    };
    let rt_handle = runtime.handle().clone();
    let _rt_guard = runtime.enter();

    let mut startup_warnings = Vec::new();
    let data_dir = match config::resolve_data_dir() {
        Ok(dir) => {
            logger::init(&dir);
            Some(dir)
        }
        Err(err) => {
            startup_warnings.push(err);
            None
        }
    };

    let mut cfg = match &data_dir {
        Some(dir) => match config::load_config(dir) {
            Ok(loaded) => loaded,
            Err(err) => {
                startup_warnings.push(err);
                AppConfig::default()
            }
        },
        None => AppConfig::default(),
    };

    if let Some(dir) = &data_dir
        && config::auto_detect_cookies(&mut cfg, config::current_exe_dir().as_deref(), dir)
    {
        let _ = config::save_config(dir, &cfg);
    }

    let cache = match &data_dir {
        Some(dir) => config::load_cache(dir).unwrap_or_default(),
        None => AppCache::default(),
    };

    let mpv_path = config::resolve_binary("mpv", cfg.mpv_path.as_deref());
    let ytdlp_path = config::resolve_binary("yt-dlp", cfg.ytdlp_path.as_deref());

    logger::info(&format!(
        "Startup: data_dir={} | cookies={:?} | mpv={} | ytdlp={} | cached_playlists={}",
        data_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".to_string()),
        cfg.cookies_mode(),
        mpv_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<missing>".to_string()),
        ytdlp_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<missing>".to_string()),
        cache.library_playlists.len()
    ));

    if mpv_path.is_none() {
        startup_warnings.push("Binário 'mpv' não encontrado no PATH ou pasta do executável.".to_string());
    }
    if ytdlp_path.is_none() {
        startup_warnings.push("Binário 'yt-dlp' não encontrado no PATH ou pasta do executável.".to_string());
    }

    let startup_notice = if startup_warnings.is_empty() {
        None
    } else {
        Some(startup_warnings.join(" | "))
    };

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<AppCommand>();
    let (ui_tx, ui_rx) = mpsc::unbounded_channel::<UiEvent>();
    let (mpv_event_tx, mpv_event_rx) = mpsc::unbounded_channel::<MpvEvent>();

    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(123456789);

    let mpv_manager = MpvManager::new(
        mpv_path.clone().unwrap_or_else(|| PathBuf::from("mpv")),
        ytdlp_path.clone(),
        mpv_event_tx,
    );

    let mut downloaded_tracks = config::list_downloaded_tracks();
    config::enrich_downloaded_tracks(&mut downloaded_tracks, &cache);
    let app = YtmLiteApp::new(
        cmd_tx,
        ui_rx,
        &cfg,
        &cache,
        downloaded_tracks,
        startup_notice,
    );

    let backend_ctx = BackendContext {
        data_dir,
        config: cfg,
        cache,
        mpv_path,
        ytdlp_path,
        mpv: mpv_manager,
        queue: Vec::new(),
        current_index: None,
        history: Vec::new(),
        last_position: 0.0,
        last_duration: 0.0,
        rng_state: seed,
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([500.0, 660.0])
        .with_min_inner_size([400.0, 520.0])
        .with_resizable(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/ytm-lite.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "YTM-Lite",
        options,
        Box::new(move |cc| {
            ui::configure_theme(&cc.egui_ctx);
            let egui_ctx = cc.egui_ctx.clone();
            rt_handle.spawn(backend_worker(
                backend_ctx,
                cmd_rx,
                mpv_event_rx,
                ui_tx,
                egui_ctx,
            ));
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_next_index_respects_repeat_modes() {
        assert_eq!(
            compute_next_index(3, Some(0), RepeatMode::Off, false, false, 0),
            Some(1)
        );
        assert_eq!(
            compute_next_index(3, Some(2), RepeatMode::Off, false, true, 0),
            None
        );
        assert_eq!(
            compute_next_index(3, Some(2), RepeatMode::All, false, true, 0),
            Some(0)
        );
        assert_eq!(
            compute_next_index(3, Some(1), RepeatMode::One, false, true, 0),
            Some(1)
        );
        assert_eq!(
            compute_next_index(3, Some(1), RepeatMode::One, false, false, 0),
            Some(2)
        );
    }

    #[test]
    fn compute_next_index_shuffle_avoids_current_when_possible() {
        for seed in 0..10 {
            let next = compute_next_index(5, Some(2), RepeatMode::Off, true, true, seed);
            assert!(next.is_some());
            assert_ne!(next, Some(2));
        }
        assert_eq!(
            compute_next_index(1, Some(0), RepeatMode::Off, true, true, 7),
            None
        );
        assert_eq!(
            compute_next_index(1, Some(0), RepeatMode::All, true, true, 7),
            Some(0)
        );
    }

    #[test]
    fn compute_prev_index_uses_history_and_wrap() {
        let mut history = vec![0, 3];
        assert_eq!(
            compute_prev_index(5, Some(4), &mut history, RepeatMode::Off),
            Some(3)
        );
        assert_eq!(
            compute_prev_index(5, Some(3), &mut history, RepeatMode::Off),
            Some(0)
        );
        assert_eq!(
            compute_prev_index(5, Some(0), &mut history, RepeatMode::Off),
            Some(0)
        );
        assert_eq!(
            compute_prev_index(5, Some(0), &mut history, RepeatMode::All),
            Some(4)
        );
    }

    #[test]
    fn embedded_app_icon_decodes_cleanly() {
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/ytm-lite.png"))
            .expect("assets/ytm-lite.png deve ser um PNG válido");
        assert!(icon.width > 0 && icon.height > 0);
        assert!(!icon.rgba.is_empty());
    }
}
