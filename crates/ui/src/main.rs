//! Desktop runner for Car Player (`cargo run -p player-ui`): opens the exact same Rust `egui` UI
//! and Antigravity snow effect in a phone-proportioned resizable window on Windows/Linux/macOS.
// a released Snowbeat.exe opens without a console window beside it
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use player_ui::{CoreContext, PlayerApp};

fn main() -> eframe::Result {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // run from the repo (cargo run): keep data under target/; a downloaded build: the user's app-data folder
    let in_repo = cwd.join("Cargo.toml").is_file() && cwd.join("crates").is_dir();
    let data_dir = if in_repo {
        cwd.join("target").join("desktop-data")
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("Snowbeat")
    } else {
        std::env::var_os("HOME").map_or_else(|| cwd.join("snowbeat-data"), |h| PathBuf::from(h).join(".local/share/snowbeat"))
    };

    // Default to user's Music directory if it exists and has audio, otherwise fall back to `test-fixtures`
    // so launching straight from the repo works out of the box.
    let music = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| PathBuf::from(h).join("Music"));
    let user_music = music.clone().filter(|p| p.is_dir() && (!in_repo || !player_core::scan(p).is_empty()));
    let default_music = user_music.or(if in_repo { Some(cwd.join("test-fixtures")) } else { music }).unwrap_or_else(|| cwd.clone());

    let lastfm_dir = Some(cwd.join("lastfm_export")).filter(|p| p.is_dir());
    let core = CoreContext::new(data_dir, default_music, lastfm_dir);

    let icon_rgba = player_ui::generate_app_icon_rgba(64);
    let icon = egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    // CARPLAYER_SHOT=file.png [CARPLAYER_SIZE=WxH]: play the first song, save one frame of the app's own drawing,
    // and quit (for checking layouts without screenshotting the desktop)
    let shot = std::env::var_os("CARPLAYER_SHOT").map(PathBuf::from);
    let size = std::env::var("CARPLAYER_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])))
        .unwrap_or([430.0, 820.0]);
    if shot.is_some() {
        let _ = core.play_item("all");
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Snowbeat")
            .with_icon(std::sync::Arc::new(icon))
            .with_inner_size(size)
            .with_min_inner_size([340.0, 300.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Snowbeat",
        options,
        Box::new(move |_cc| {
            let app = PlayerApp::new(core);
            Ok(match shot {
                Some(file) => Box::new(Shot { app, file, frames: 0 }) as Box<dyn eframe::App>,
                None => Box::new(app),
            })
        }),
    )
}

struct Shot {
    app: PlayerApp,
    file: PathBuf,
    frames: u32,
}

impl eframe::App for Shot {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        let ctx = ui.ctx().clone();
        self.frames += 1;
        if self.frames == 400 { // after the splash has faded
            let (file, c) = (self.file.clone(), ctx.clone());
            ctx.request_screenshot(move |img| {
                let [w, h] = img.resolution();
                let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    let _ = buf.save(&file);
                }
                c.send_viewport_cmd(egui::ViewportCommand::Close);
                c.request_repaint();
            });
        }
        ctx.request_repaint();
    }
}
