//! Interface `egui` e integração com o backend (Parte 4).

use std::time::Duration;

use eframe::egui;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::models::{
    AppCache, AppCommand, AppConfig, Playlist, RepeatMode, Track, UiEvent, format_duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Playlists,
    Tracks,
    Downloads,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerIcon {
    Prev,
    Play,
    Pause,
    Next,
}

fn player_icon_button(
    ui: &mut egui::Ui,
    icon: PlayerIcon,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    let size = egui::vec2(30.0, 24.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let visuals = if enabled {
            ui.style().interact(&response)
        } else {
            &ui.style().visuals.widgets.noninteractive
        };

        ui.painter().rect(
            rect,
            visuals.corner_radius,
            visuals.bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );

        let color = visuals.fg_stroke.color;
        let c = rect.center();
        let half = 5.5;

        match icon {
            PlayerIcon::Play => {
                let pts = vec![
                    egui::pos2(c.x - 4.0, c.y - half),
                    egui::pos2(c.x + 5.5, c.y),
                    egui::pos2(c.x - 4.0, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
            }
            PlayerIcon::Pause => {
                let bar_w = 3.0;
                let left = egui::Rect::from_min_max(
                    egui::pos2(c.x - 4.5, c.y - half),
                    egui::pos2(c.x - 4.5 + bar_w, c.y + half),
                );
                let right = egui::Rect::from_min_max(
                    egui::pos2(c.x + 1.5, c.y - half),
                    egui::pos2(c.x + 1.5 + bar_w, c.y + half),
                );
                ui.painter().rect_filled(left, 1.0, color);
                ui.painter().rect_filled(right, 1.0, color);
            }
            PlayerIcon::Prev => {
                let bar = egui::Rect::from_min_max(
                    egui::pos2(c.x - 6.0, c.y - half),
                    egui::pos2(c.x - 3.8, c.y + half),
                );
                ui.painter().rect_filled(bar, 1.0, color);
                let pts = vec![
                    egui::pos2(c.x + 5.5, c.y - half),
                    egui::pos2(c.x - 2.5, c.y),
                    egui::pos2(c.x + 5.5, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
            }
            PlayerIcon::Next => {
                let pts = vec![
                    egui::pos2(c.x - 5.5, c.y - half),
                    egui::pos2(c.x + 2.5, c.y),
                    egui::pos2(c.x - 5.5, c.y + half),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
                let bar = egui::Rect::from_min_max(
                    egui::pos2(c.x + 3.8, c.y - half),
                    egui::pos2(c.x + 6.0, c.y + half),
                );
                ui.painter().rect_filled(bar, 1.0, color);
            }
        }
    }

    response.on_hover_text(tooltip)
}

/// Estado completo da interface gráfica `YTM-Lite`.
pub struct YtmLiteApp {
    cmd_tx: UnboundedSender<AppCommand>,
    ui_rx: UnboundedReceiver<UiEvent>,

    // Configuração e entradas editáveis
    cookies_input: String,
    search_input: String,
    manual_url_input: String,

    // Dados carregados
    playlists: Vec<Playlist>,
    selected_playlist_idx: Option<usize>,
    downloaded_tracks: Vec<Track>,
    search_results: Vec<Track>,
    active_tab: ActiveTab,

    // Estado do player
    current_track: Option<Track>,
    is_paused: bool,
    position_secs: f64,
    duration_secs: f64,
    seek_preview: Option<f64>,
    volume: f32,
    shuffle: bool,
    repeat_mode: RepeatMode,

    // Feedback não-bloqueante
    busy: bool,
    busy_message: Option<String>,
    status_notice: Option<String>,
    status_error: Option<String>,
    startup_notice: Option<String>,
    shutdown_sent: bool,
}

impl YtmLiteApp {
    /// Cria a UI já populada com configuração e cache local.
    pub fn new(
        cmd_tx: UnboundedSender<AppCommand>,
        ui_rx: UnboundedReceiver<UiEvent>,
        config: &AppConfig,
        cache: &AppCache,
        downloaded_tracks: Vec<Track>,
        startup_notice: Option<String>,
    ) -> Self {
        let mut playlists = cache.library_playlists.clone();
        for manual in &config.manual_playlists {
            if !playlists.iter().any(|p| p.url == manual.url) {
                playlists.push(Playlist {
                    id: manual.id.clone(),
                    title: manual.title.clone(),
                    url: manual.url.clone(),
                    is_manual: true,
                    tracks: Vec::new(),
                });
            }
        }

        let selected_playlist_idx = config
            .last_playlist_id
            .as_ref()
            .and_then(|last_id| playlists.iter().position(|p| &p.id == last_id))
            .or_else(|| if playlists.is_empty() { None } else { Some(0) });

        Self {
            cmd_tx,
            ui_rx,
            cookies_input: config.cookies_source.clone(),
            search_input: String::new(),
            manual_url_input: String::new(),
            playlists,
            selected_playlist_idx,
            downloaded_tracks,
            search_results: Vec::new(),
            active_tab: ActiveTab::Playlists,
            current_track: None,
            is_paused: true,
            position_secs: 0.0,
            duration_secs: 0.0,
            seek_preview: None,
            volume: config.volume.clamp(0.0, 100.0),
            shuffle: config.shuffle,
            repeat_mode: config.repeat_mode,
            busy: false,
            busy_message: None,
            status_notice: None,
            status_error: None,
            startup_notice,
            shutdown_sent: false,
        }
    }

    fn send_cmd(&mut self, cmd: AppCommand) {
        if self.cmd_tx.send(cmd).is_err() {
            self.status_error = Some("Canal de comunicação com o backend encerrado.".to_string());
        }
    }

    fn send_shutdown_once(&mut self) {
        if !self.shutdown_sent {
            self.shutdown_sent = true;
            let _ = self.cmd_tx.send(AppCommand::Shutdown);
        }
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.ui_rx.try_recv() {
            match event {
                UiEvent::LibraryLoaded(loaded) => {
                    let selected_id = self
                        .selected_playlist_idx
                        .and_then(|idx| self.playlists.get(idx))
                        .map(|p| p.id.clone());

                    let manual_existing: Vec<Playlist> = self
                        .playlists
                        .iter()
                        .filter(|p| p.is_manual)
                        .cloned()
                        .collect();

                    let mut merged = loaded;
                    for manual in manual_existing {
                        if !merged.iter().any(|p| p.url == manual.url) {
                            merged.push(manual);
                        }
                    }

                    // Preserva faixas já carregadas em memória quando o ID bate.
                    for item in &mut merged {
                        if item.tracks.is_empty()
                            && let Some(prev) = self.playlists.iter().find(|p| p.id == item.id)
                        {
                            item.tracks = prev.tracks.clone();
                        }
                    }

                    self.playlists = merged;
                    self.selected_playlist_idx = selected_id
                        .and_then(|id| self.playlists.iter().position(|p| p.id == id))
                        .or_else(|| {
                            if self.playlists.is_empty() {
                                None
                            } else {
                                Some(0)
                            }
                        });
                    self.status_error = None;
                }
                UiEvent::PlaylistLoaded(loaded) => {
                    if let Some(pos) = self
                        .playlists
                        .iter()
                        .position(|p| p.url == loaded.url || p.id == loaded.id)
                    {
                        self.playlists[pos] = loaded;
                        self.selected_playlist_idx = Some(pos);
                    } else {
                        self.playlists.push(loaded);
                        self.selected_playlist_idx = Some(self.playlists.len() - 1);
                    }
                    self.active_tab = ActiveTab::Tracks;
                    self.status_error = None;
                }
                UiEvent::SearchResults(tracks) => {
                    self.search_results = tracks;
                    self.active_tab = ActiveTab::Search;
                    self.status_error = None;
                }
                UiEvent::DownloadsLoaded(tracks) => {
                    self.downloaded_tracks = tracks;
                }
                UiEvent::PlaybackStarted { track } => {
                    self.duration_secs = track.duration_secs.unwrap_or(0.0);
                    self.position_secs = 0.0;
                    self.seek_preview = None;
                    self.current_track = Some(track);
                    self.is_paused = false;
                    self.status_error = None;
                }
                UiEvent::PlaybackStateChanged { paused } => {
                    self.is_paused = paused;
                }
                UiEvent::ProgressUpdated { position, duration } => {
                    if self.seek_preview.is_none() {
                        self.position_secs = position.max(0.0);
                    }
                    if duration > 0.0 {
                        self.duration_secs = duration;
                    }
                }
                UiEvent::PlaybackStopped => {
                    self.current_track = None;
                    self.is_paused = true;
                    self.position_secs = 0.0;
                    self.duration_secs = 0.0;
                    self.seek_preview = None;
                }
                UiEvent::BusyStateChanged { busy, message } => {
                    self.busy = busy;
                    self.busy_message = message;
                }
                UiEvent::Notice(msg) => {
                    self.status_notice = Some(msg);
                    self.status_error = None;
                }
                UiEvent::Error(err) => {
                    self.status_error = Some(err);
                }
            }
        }
    }

    fn render_top_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_controls").show(ui, |ui| {
            ui.add_space(4.0);

            // Linha 1: Cookies + Sync
            ui.horizontal(|ui| {
                ui.label("Cookies:");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.cookies_input)
                        .desired_width(215.0)
                        .hint_text("cookies.txt ou browser:firefox"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let value = self.cookies_input.trim().to_string();
                    self.send_cmd(AppCommand::UpdateCookies(value));
                }
                if ui.button("Salvar").clicked() {
                    let value = self.cookies_input.trim().to_string();
                    self.send_cmd(AppCommand::UpdateCookies(value));
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Sync Biblioteca"))
                    .clicked()
                {
                    self.send_cmd(AppCommand::SyncLibrary);
                }
            });

            // Linha 2: Filtro local + Busca YTM
            ui.horizontal(|ui| {
                ui.label("Busca:");
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_input)
                        .desired_width(280.0)
                        .hint_text("Filtrar faixas ou buscar no YouTube Music..."),
                );
                let enter_pressed =
                    search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui
                    .add_enabled(!self.busy, egui::Button::new("Buscar YTM"))
                    .clicked()
                    || enter_pressed)
                    && !self.search_input.trim().is_empty()
                {
                    let query = self.search_input.trim().to_string();
                    self.send_cmd(AppCommand::SearchYtm(query));
                }
                if !self.search_input.is_empty() && ui.button("Limpar").clicked() {
                    self.search_input.clear();
                }
            });

            // Linha 3: Adicionar playlist manual por URL
            ui.horizontal(|ui| {
                ui.label("Playlist URL:");
                let url_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.manual_url_input)
                        .desired_width(290.0)
                        .hint_text("https://music.youtube.com/playlist?list=..."),
                );
                let enter_url =
                    url_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui
                    .add_enabled(!self.busy, egui::Button::new("+ Carregar"))
                    .clicked()
                    || enter_url)
                    && !self.manual_url_input.trim().is_empty()
                {
                    let url = self.manual_url_input.trim().to_string();
                    self.manual_url_input.clear();
                    self.send_cmd(AppCommand::LoadPlaylist {
                        url,
                        is_manual: true,
                    });
                }
            });

            // Barra de status / erro / busy não-bloqueante
            if self.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.busy_message.as_deref().unwrap_or("Processando..."));
                });
            }

            if let Some(err) = self.status_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(240, 100, 100), err);
                    if ui.small_button("×").clicked() {
                        self.status_error = None;
                    }
                });
            } else if let Some(notice) = self.status_notice.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(110, 210, 130), notice);
                    if ui.small_button("×").clicked() {
                        self.status_notice = None;
                    }
                });
            } else if let Some(notice) = self.startup_notice.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(230, 185, 90), notice);
                    if ui.small_button("×").clicked() {
                        self.startup_notice = None;
                    }
                });
            }

            ui.add_space(4.0);
        });
    }

    fn render_bottom_player(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("bottom_player").show(ui, |ui| {
            ui.add_space(6.0);

            if let Some(track) = &self.current_track {
                ui.label(egui::RichText::new(&track.title).strong());
                if let Some(artist) = &track.artist {
                    ui.label(egui::RichText::new(artist).small().weak());
                }
            } else {
                ui.label(egui::RichText::new("Nenhuma faixa em reprodução").weak());
            }

            // Barra de progresso + tempo
            let max_dur = self.duration_secs.max(1.0);
            let mut display_pos = self.seek_preview.unwrap_or(self.position_secs);
            display_pos = display_pos.clamp(0.0, max_dur);

            ui.horizontal(|ui| {
                ui.monospace(format_duration(Some(display_pos)));
                let slider = ui.add_enabled(
                    self.current_track.is_some() && self.duration_secs > 0.0,
                    egui::Slider::new(&mut display_pos, 0.0..=max_dur)
                        .show_value(false)
                        .trailing_fill(true),
                );
                if slider.dragged() {
                    self.seek_preview = Some(display_pos);
                } else if slider.drag_stopped() {
                    self.seek_preview = None;
                    self.position_secs = display_pos;
                    self.send_cmd(AppCommand::Seek(display_pos));
                } else if slider.changed() {
                    self.position_secs = display_pos;
                    self.send_cmd(AppCommand::Seek(display_pos));
                }
                ui.monospace(format_duration(if self.duration_secs > 0.0 {
                    Some(self.duration_secs)
                } else {
                    None
                }));
            });

            // Controles de transporte e volume
            ui.horizontal(|ui| {
                let has_track = self.current_track.is_some();

                if player_icon_button(ui, PlayerIcon::Prev, has_track, "Anterior").clicked() {
                    self.send_cmd(AppCommand::Prev);
                }

                let (play_icon, play_tip) = if self.is_paused {
                    (PlayerIcon::Play, "Reproduzir")
                } else {
                    (PlayerIcon::Pause, "Pausar")
                };
                if player_icon_button(ui, play_icon, has_track, play_tip).clicked() {
                    self.send_cmd(AppCommand::TogglePause);
                }

                if player_icon_button(ui, PlayerIcon::Next, has_track, "Próxima").clicked() {
                    self.send_cmd(AppCommand::Next);
                }

                ui.separator();

                let shuffle_btn = egui::Button::new("Shuffle").selected(self.shuffle);
                if ui.add(shuffle_btn).clicked() {
                    self.shuffle = !self.shuffle;
                    let enabled = self.shuffle;
                    self.send_cmd(AppCommand::SetShuffle(enabled));
                }

                let repeat_label = match self.repeat_mode {
                    RepeatMode::Off => "Repeat: Off",
                    RepeatMode::All => "Repeat: All",
                    RepeatMode::One => "Repeat: One",
                };
                if ui
                    .add(egui::Button::new(repeat_label).selected(self.repeat_mode != RepeatMode::Off))
                    .clicked()
                {
                    self.repeat_mode = match self.repeat_mode {
                        RepeatMode::Off => RepeatMode::All,
                        RepeatMode::All => RepeatMode::One,
                        RepeatMode::One => RepeatMode::Off,
                    };
                    let mode = self.repeat_mode;
                    self.send_cmd(AppCommand::SetRepeat(mode));
                }

                ui.separator();
                ui.label("Vol");
                let vol_resp = ui.add(
                    egui::Slider::new(&mut self.volume, 0.0..=100.0)
                        .show_value(false)
                        .fixed_decimals(0),
                );
                if vol_resp.changed() {
                    let vol = self.volume;
                    self.send_cmd(AppCommand::SetVolume(vol));
                }
            });

            ui.add_space(6.0);
        });
    }

    fn render_central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            // Abas principais
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Playlists,
                    format!("Playlists ({})", self.playlists.len()),
                );
                let tracks_count = self
                    .selected_playlist_idx
                    .and_then(|idx| self.playlists.get(idx))
                    .map(|p| p.tracks.len())
                    .unwrap_or(0);
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Tracks,
                    format!("Faixas ({tracks_count})"),
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Downloads,
                    format!("Baixadas ({})", self.downloaded_tracks.len()),
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Search,
                    format!("Busca YTM ({})", self.search_results.len()),
                );
            });
            ui.separator();

            match self.active_tab {
                ActiveTab::Playlists => self.render_playlists_tab(ui),
                ActiveTab::Tracks => self.render_tracks_tab(ui),
                ActiveTab::Downloads => self.render_downloads_tab(ui),
                ActiveTab::Search => self.render_search_tab(ui),
            }
        });
    }

    fn render_playlists_tab(&mut self, ui: &mut egui::Ui) {
        if self.playlists.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    "Nenhuma playlist carregada.\nConfigure cookies.txt e clique em 'Sync Biblioteca', ou carregue uma URL manualmente.",
                );
            });
            return;
        }

        let query = self.search_input.trim().to_lowercase();
        let filtered_indices: Vec<usize> = self
            .playlists
            .iter()
            .enumerate()
            .filter(|(_, p)| query.is_empty() || p.title.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();

        let row_height = 28.0;
        let mut clicked_playlist: Option<(usize, String, bool)> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, filtered_indices.len(), |ui, range| {
                for row in range {
                    let idx = filtered_indices[row];
                    let playlist = &self.playlists[idx];
                    let selected = self.selected_playlist_idx == Some(idx);
                    let suffix = if playlist.is_manual { " [Manual]" } else { "" };
                    let label = if playlist.tracks.is_empty() {
                        format!("{}{}", playlist.title, suffix)
                    } else {
                        format!("{}{} ({})", playlist.title, suffix, playlist.tracks.len())
                    };

                    if ui.selectable_label(selected, label).clicked() {
                        clicked_playlist =
                            Some((idx, playlist.url.clone(), playlist.is_manual));
                    }
                }
            });

        if let Some((idx, url, is_manual)) = clicked_playlist {
            self.selected_playlist_idx = Some(idx);
            let needs_fetch = self
                .playlists
                .get(idx)
                .map(|p| p.tracks.is_empty())
                .unwrap_or(true);
            if needs_fetch {
                self.send_cmd(AppCommand::LoadPlaylist { url, is_manual });
            } else {
                self.active_tab = ActiveTab::Tracks;
            }
        }
    }

    fn render_tracks_tab(&mut self, ui: &mut egui::Ui) {
        let Some(playlist_idx) = self.selected_playlist_idx else {
            ui.label("Selecione uma playlist na aba Playlists.");
            return;
        };
        let Some(playlist) = self.playlists.get(playlist_idx) else {
            ui.label("Playlist não encontrada.");
            return;
        };

        let playlist_title = playlist.title.clone();
        let playlist_url = playlist.url.clone();
        let playlist_is_manual = playlist.is_manual;
        let all_tracks = playlist.tracks.clone();

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&playlist_title).strong());
            if ui
                .add_enabled(!self.busy, egui::Button::new("Recarregar"))
                .clicked()
            {
                self.send_cmd(AppCommand::LoadPlaylist {
                    url: playlist_url.clone(),
                    is_manual: playlist_is_manual,
                });
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("Baixar"))
                .clicked()
            {
                self.send_cmd(AppCommand::DownloadPlaylist {
                    url: playlist_url,
                    title: playlist_title.clone(),
                });
            }
        });
        ui.add_space(4.0);

        if all_tracks.is_empty() {
            ui.label("Esta playlist ainda não possui faixas carregadas.");
            return;
        }

        self.render_track_list(ui, &all_tracks);
    }

    fn render_downloads_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Músicas Baixadas").strong());
            if ui.button("Atualizar").clicked() {
                self.send_cmd(AppCommand::RefreshDownloads);
            }
        });
        ui.add_space(4.0);

        if self.downloaded_tracks.is_empty() {
            ui.label("Nenhuma música baixada encontrada em Music/ytm-lite.");
            return;
        }

        let tracks = self.downloaded_tracks.clone();
        self.render_track_list(ui, &tracks);
    }

    fn render_search_tab(&mut self, ui: &mut egui::Ui) {
        if self.search_results.is_empty() {
            ui.label("Digite um termo na barra acima e clique em 'Buscar YTM'.");
            return;
        }

        let results = self.search_results.clone();
        self.render_track_list(ui, &results);
    }

    fn render_track_list(&mut self, ui: &mut egui::Ui, source_tracks: &[Track]) {
        let query = self.search_input.trim().to_lowercase();
        let filtered_indices: Vec<usize> = source_tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| {
                if query.is_empty() {
                    return true;
                }
                track.title.to_lowercase().contains(&query)
                    || track
                        .artist
                        .as_deref()
                        .map(|a| a.to_lowercase().contains(&query))
                        .unwrap_or(false)
            })
            .map(|(idx, _)| idx)
            .collect();

        let current_track = self.current_track.as_ref();
        let row_height = 28.0;
        let mut play_index: Option<usize> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, filtered_indices.len(), |ui, range| {
                for row in range {
                    let original_idx = filtered_indices[row];
                    let track = &source_tracks[original_idx];
                    let is_current = current_track
                        .map(|cur| {
                            if !cur.id.is_empty() && !track.id.is_empty() {
                                cur.id == track.id
                            } else {
                                cur.title == track.title
                            }
                        })
                        .unwrap_or(false);
                    let artist_text = track.artist.as_deref().unwrap_or("Desconhecido");
                    let dur_text = track.formatted_duration();
                    let label = format!("{} — {}  [{}]", track.title, artist_text, dur_text);

                    if ui.selectable_label(is_current, label).clicked() {
                        play_index = Some(original_idx);
                    }
                }
            });

        if let Some(index) = play_index {
            self.send_cmd(AppCommand::PlayTrack {
                tracks: source_tracks.to_vec(),
                index,
            });
        }
    }
}

impl eframe::App for YtmLiteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_events();

        if ui.ctx().input(|i| i.viewport().close_requested()) {
            self.send_shutdown_once();
        }

        self.render_top_panel(ui);
        self.render_bottom_player(ui);
        self.render_central_panel(ui);

        if !self.is_paused && self.current_track.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl Drop for YtmLiteApp {
    fn drop(&mut self) {
        self.send_shutdown_once();
    }
}
