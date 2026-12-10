//! Desktop runner for Car Player (`cargo run -p player-ui`): opens the exact same Rust `egui` UI
//! and Antigravity snow effect in a phone-proportioned resizable window on Windows/Linux/macOS.

use std::path::PathBuf;

use player_ui::{CoreContext, PlayerApp};

fn main() -> eframe::Result {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let data_dir = cwd.join("target").join("desktop-data");

    // Default to user's Music directory if it exists and has audio, otherwise fall back to `test-fixtures`
    // so launching straight from the repo works out of the box.
    let user_music = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join("Music"))
        .filter(|p| p.is_dir() && !player_core::scan(p).is_empty());
    let default_music = user_music.unwrap_or_else(|| cwd.join("test-fixtures"));

    let lastfm_dir = Some(cwd.join("lastfm_export")).filter(|p| p.is_dir());
    let core = CoreContext::new(data_dir, default_music, lastfm_dir);

    let icon_rgba = player_ui::generate_app_icon_rgba(64);
    let icon = egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Player")
            .with_icon(std::sync::Arc::new(icon))
            .with_inner_size([430.0, 820.0])
            .with_min_inner_size([340.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native("Player", options, Box::new(move |_cc| Ok(Box::new(PlayerApp::new(core)))))
}
