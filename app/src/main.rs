#![cfg_attr(windows, windows_subsystem = "windows")]

mod autostart;
mod corsair_io;
mod fps_engine;
mod log;
mod menu;
mod overlay;
mod sensors;
mod tray;
mod ui;
mod update;
mod widgets;
mod win;

use std::path::PathBuf;

fn settings_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("Argotherm")
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !win::single_instance() {
        win::show_window(tray::TITLE);
        return Ok(());
    }
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    let demo = args.iter().position(|a| a == "--demo").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let settings = settings_dir();
    log::init(settings.join("logs"));
    log::write(&format!("Démarrage V{}", argotherm_core::VERSION));
    let start_hidden = args.iter().any(|a| a == "--tray");
    ui::run(dir, settings, demo, start_hidden)
}
