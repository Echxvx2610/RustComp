#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod components;
mod services;
mod state;
#[cfg(target_os = "linux")]
mod tema_portal;
mod theme;
mod views;

use eframe::egui;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let icono = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))?;
    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([720.0, 440.0])
            .with_icon(icono),
        ..Default::default()
    };

    eframe::run_native(
        "Comparador - Rust",
        opciones,
        Box::new(|contexto| Ok(Box::new(app::RustCompApp::new(contexto)))),
    )?;
    Ok(())
}
