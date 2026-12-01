#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod config;
mod models;
mod mpv;
mod ui;
mod ytdlp;

use eframe::egui;

struct BootstrapApp {
    status: String,
}

impl eframe::App for BootstrapApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("YTM-Lite");
            ui.label(&self.status);
        });
    }
}

fn main() -> eframe::Result {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("Falha ao inicializar runtime tokio: {err}");
            return Ok(());
        }
    };
    let _rt_guard = runtime.enter();

    let status = match config::resolve_data_dir() {
        Ok(data_dir) => {
            let mut cfg = config::load_config(&data_dir).unwrap_or_default();
            config::auto_detect_cookies(&mut cfg, config::current_exe_dir().as_deref(), &data_dir);
            let mpv_found = config::resolve_binary("mpv", cfg.mpv_path.as_deref()).is_some();
            let ytdlp_found = config::resolve_binary("yt-dlp", cfg.ytdlp_path.as_deref()).is_some();
            format!(
                "Base inicializada | mpv: {} | yt-dlp: {}",
                if mpv_found { "ok" } else { "ausente" },
                if ytdlp_found { "ok" } else { "ausente" }
            )
        }
        Err(err) => format!("Aviso de configuração: {err}"),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([500.0, 660.0])
            .with_min_inner_size([400.0, 520.0])
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "YTM-Lite",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(BootstrapApp { status }))
        }),
    )
}
