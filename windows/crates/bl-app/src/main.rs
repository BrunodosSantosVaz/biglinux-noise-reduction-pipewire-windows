//! Filtrar ruídos for Windows: the BigLinux microphone filter (DeepFilterNet3,
//! DPDFNet, GTCRN echo cancellation and the original effect chain) as a
//! desktop app that feeds a virtual audio cable.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod apo;
mod devices;
mod engine;
mod gui;
mod i18n;
mod level;
mod sysinfo;
mod tray;

use std::path::PathBuf;

/// Plugin libraries and the echo model ship beside the executable
/// (`ladspa\*.dll`, `models\*.gguf`); `BL_LADSPA_DIR`/`AEC_GTCRN_GGUF`
/// override them, and on Linux the system plugins are used.
fn resources() -> (bl_chain::SearchPath, PathBuf) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("BL_LADSPA_DIR") {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(exe_dir.join("ladspa"));
    // The DPDFNet plugin reads its weights from DPDFNET_NATIVE_MODEL (on Linux
    // they live in /usr/share/dpdfnet-native); ship them beside the app.
    if std::env::var_os("DPDFNET_NATIVE_MODEL").is_none() {
        let dpdfnet = exe_dir.join("models").join("dpdfnet2_48khz_hr-w8a16");
        // SAFETY: called first thing in main, before any other thread exists.
        unsafe { std::env::set_var("DPDFNET_NATIVE_MODEL", dpdfnet) };
    }
    let model = std::env::var_os("AEC_GTCRN_GGUF").map_or_else(
        || exe_dir.join("models").join(bl_aec::MODEL_FILE),
        PathBuf::from,
    );
    (bl_chain::SearchPath { dirs }, model)
}

fn main() -> eframe::Result {
    // The elevated APO steps run as this same executable with a switch.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = apo::cli(&args) {
        std::process::exit(code);
    }
    env_logger::init();
    i18n::init();
    let (search, model) = resources();
    let engine = engine::Engine::new(search, model);
    // `--tray` (the autostart) opens straight into the notification area.
    let hidden = cfg!(windows) && args.iter().any(|a| a == "--tray");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(i18n::tr("Filter noise"))
            .with_icon(tray::icon_data())
            .with_visible(!hidden)
            .with_inner_size([980.0, 720.0])
            .with_min_inner_size([720.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        &i18n::tr("Filter noise"),
        options,
        Box::new(|cc| Ok(Box::new(gui::App::new(engine, &cc.egui_ctx)))),
    )
}
