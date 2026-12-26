//! EZF app entry: window setup, theme, and the worker thread.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod attract;
mod bridge;
mod fonts;
mod gif;
mod images;
mod input;
mod motion;
mod screens;
mod single;
mod sound;
mod startup_log;
mod startup_window;
mod theme;
mod video;
mod widgets;

use app::{EzfApp, Startup};
use eframe::egui;
use std::sync::Arc;

fn main() -> eframe::Result {
    // Failures before the window shows must leave a note, because a release
    // build has no console.
    startup_log::install_panic_hook();
    let startup_launch = ezf_core::startup::is_startup_launch(std::env::args().skip(1));
    // One EZF per Windows session. A second copy brings the running window
    // back, unless Windows started this copy at sign-in.
    let _instance = match single::claim() {
        Some(guard) => guard,
        None => {
            if !startup_launch {
                single::focus_running();
            }
            return Ok(());
        }
    };
    let startup = Startup::load(startup_launch);
    let fullscreen = startup.fullscreen;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("EZF")
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([960.0, 540.0])
        .with_fullscreen(fullscreen);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../assets/logo.png")) {
        let icon = icon.to_rgba8();
        let (width, height) = icon.dimensions();
        viewport = viewport.with_icon(Arc::new(egui::IconData {
            rgba: icon.into_raw(),
            width,
            height,
        }));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "EZF",
        options,
        Box::new(move |cc| Ok(Box::new(EzfApp::new(cc, startup)))),
    );
    if let Err(err) = &result {
        startup_log::write(&format!("window startup failed: {err}"));
    }
    result
}
