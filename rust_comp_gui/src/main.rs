#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};

use std::error::Error;
use std::path::PathBuf;

use core_lib::bom_check::{comparador_run, save_csv, ComparadorResult};
use slint::language::DropEvent;
use std::sync::{Arc, Mutex};

slint::include_modules!();



fn main() -> Result<(), Box<dyn Error>> {
    slint::BackendSelector::new()
    .backend_name("winit".into())
    .select()?;

    let ui = AppWindow::new()?;

    // ── "Cargar BOM": abre el file-picker y escribe la ruta en la UI ─────
    let ui_handle = ui.as_weak();
    ui.on_flexa_request_bom(move || {
        let Some(ui) = ui_handle.upgrade() else { return };

        let path = rfd::FileDialog::new()
            .set_title("Selecciona el archivo BOM")
            .add_filter("Excel", &["xlsx", "xls"])
            .pick_file();

        if let Some(p) = path {
            ui.set_flexa_bom_path(p.to_string_lossy().to_string().into());
            ui.set_flexa_status("".into());
        }
    });
    // ---- "Cargar BOM mediante DropArea" ----
    fn is_excel(p: &std::path::Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("xlsx") | Some("xls")
    )
}

fn first_excel(data: &slint::DataTransfer) -> Option<PathBuf> {
    data.file_paths()
        .ok()
        .and_then(|mut it| it.find(|p| is_excel(p)))
        .map(|p| p.to_path_buf())
}

fn warn_invalid_file(ui: &AppWindow) {
    ui.set_dialog_title("Archivo no válido".into());
    ui.set_dialog_message("Arrastra un archivo .xlsx o .xls".into());
    ui.set_dialog_type("warning".into());
    ui.set_dialog_show_cancel(false);
    ui.set_dialog_visible(true);
}

let ui_handle = ui.as_weak();
ui.on_flexa_bom_dropped(move |event| {
    let Some(ui) = ui_handle.upgrade() else { return };
    match first_excel(&event.data) {
        Some(p) => {
            ui.set_flexa_bom_path(p.to_string_lossy().to_string().into());
            ui.set_flexa_status("".into());
        }
        None => warn_invalid_file(&ui),
    }
});

let ui_handle = ui.as_weak();
ui.on_flexa_plmt_dropped(move |event| {
    let Some(ui) = ui_handle.upgrade() else { return };
    match first_excel(&event.data) {
        Some(p) => {
            ui.set_flexa_plmt_path(p.to_string_lossy().to_string().into());
            ui.set_flexa_status("".into());
        }
        None => warn_invalid_file(&ui),
    }
});


    // ── "Cargar Flexa": ídem para el Placement ────────────────────────────
    let ui_handle = ui.as_weak();
    ui.on_flexa_request_plmt(move || {
        let Some(ui) = ui_handle.upgrade() else { return };

        let path = rfd::FileDialog::new()
            .set_title("Selecciona el archivo Placement (FLEXA)")
            .add_filter("Excel", &["xlsx", "xls"])
            .pick_file();

        if let Some(p) = path {
            ui.set_flexa_plmt_path(p.to_string_lossy().to_string().into());
            ui.set_flexa_status("".into());
        }
    });

    let pending_data: Arc<Mutex<Option<(ComparadorResult, String, String)>>> = Arc::new(Mutex::new(None));

    // ── "Comparar": ejecuta la lógica y guarda el CSV ─────────────────────
    let ui_handle = ui.as_weak();
    let pending_data_clone1 = pending_data.clone();
    ui.on_flexa_run_comparacion(move || {
        let Some(ui) = ui_handle.upgrade() else { return };

        let bom_path  = ui.get_flexa_bom_path().to_string();
        let plmt_path = ui.get_flexa_plmt_path().to_string();

        ui.set_flexa_result_state("loading".into());

        // Ejecutar comparación en hilo separado para no bloquear la UI
        let ui_weak = ui_handle.clone();
        let pd_clone = pending_data_clone1.clone();
        
        std::thread::spawn(move || {
            let resultado = comparador_run(&bom_path, &plmt_path, core_lib::bom_check::TipoComparacion::Flexa);

            // Volvemos al hilo de la UI para actualizar el estado
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ui_weak.upgrade() else { return };

                match resultado {
                    Err(e) => {
                        ui.set_flexa_result_state("none".into());
                        ui.set_dialog_title("Error al procesar archivos".into());
                        ui.set_dialog_message(format!("{e}").into());
                        ui.set_dialog_type("error".into());
                        ui.set_dialog_show_cancel(false);
                        ui.set_dialog_visible(true);
                    }
                    Ok(result) => {
                        let has_warnings = !result.advertencias.is_empty();
                        
                        if has_warnings {
                            // Mostrar advertencias y esperar confirmación
                            let msg = format!("Advertencias encontradas:\n\n{}\n\n¿Deseas continuar y ver las diferencias?", result.advertencias.join("\n\n"));
                            
                            if let Ok(mut pending) = pd_clone.lock() {
                                *pending = Some((result, bom_path, plmt_path));
                            }
                            
                            ui.set_dialog_title("Advertencias de comparación".into());
                            ui.set_dialog_message(msg.into());
                            ui.set_dialog_type("warning".into());
                            ui.set_dialog_show_cancel(true);
                            ui.set_dialog_visible(true);
                        } else {
                            // Sin advertencias, procesar diferencias directamente
                            process_differences(&ui, result, &bom_path, &plmt_path);
                        }
                    }
                }
            });
        });
    });

    let ui_handle_dialog = ui.as_weak();
    let pending_data_clone2 = pending_data.clone();
    ui.on_dialog_accepted(move || {
        let Some(ui) = ui_handle_dialog.upgrade() else { return };
        
        if let Ok(mut pending) = pending_data_clone2.lock() {
            if let Some((result, bom_path, plmt_path)) = pending.take() {
                process_differences(&ui, result, &bom_path, &plmt_path);
            }
        }
    });

    let ui_handle_dialog2 = ui.as_weak();
    let pending_data_clone3 = pending_data.clone();
    ui.on_dialog_rejected(move || {
        let Some(ui) = ui_handle_dialog2.upgrade() else { return };
        // Limpiar el estado loading si el usuario canceló
        if let Ok(mut pending) = pending_data_clone3.lock() {
            *pending = None;
        }
        ui.set_flexa_result_state("none".into());
    });

    // ── "Cancelar/Reiniciar": limpia todo ────────────────────────────────
    let ui_handle = ui.as_weak();
    ui.on_flexa_reset(move || {
        let Some(ui) = ui_handle.upgrade() else { return };
        ui.set_flexa_bom_path("".into());
        ui.set_flexa_plmt_path("".into());
        ui.set_flexa_status("".into());
        ui.set_flexa_result_state("none".into());
    });

    let ui_handle = ui.as_weak();
ui.window().on_winit_window_event(move |_, event| {
    use winit::event::WindowEvent;

    match event {
        WindowEvent::HoveredFile(p) => println!("HOVER: {}", p.display()),
        WindowEvent::DroppedFile(path) => {
    println!("DROPPED: {}", path.display());
    if let Some(ui) = ui_handle.upgrade() {
        if !is_excel(path) {
            warn_invalid_file(&ui);
        } else {
            let es_plmt = path.file_stem()
                .map(|s| s.to_string_lossy().to_uppercase().contains("PLMT"))
                .unwrap_or(false);
            let p: slint::SharedString = path.to_string_lossy().to_string().into();

            if es_plmt || (!ui.get_flexa_bom_path().is_empty() && ui.get_flexa_plmt_path().is_empty()) {
                ui.set_flexa_plmt_path(p);
            } else {
                ui.set_flexa_bom_path(p);
            }
            ui.set_flexa_status("".into());
        }
    }
}
        _ => {}
    }
    EventResult::Propagate
});

    ui.run()?;
    Ok(())
}

fn process_differences(ui: &AppWindow, mut result: core_lib::bom_check::ComparadorResult, bom_path: &str, plmt_path: &str) {
    ui.set_flexa_result_state("none".into()); // Limpia el estado de carga
    let diff_count = result.diferencias.height();
    
    if diff_count == 0 {
        ui.set_dialog_title("¡Comparación Exitosa!".into());
        ui.set_dialog_message("No se encontraron diferencias.\nBOM y Placement coinciden correctamente.".into());
        ui.set_dialog_type("success".into());
        ui.set_dialog_show_cancel(false);
        ui.set_dialog_visible(true);
    } else {
        let plmt_path_obj = std::path::Path::new(plmt_path);
        let plmt_stem = plmt_path_obj.file_stem().unwrap_or_default().to_string_lossy();
        let base_name = plmt_stem.replace("-PLMT", "").replace("_PLMT", "").replace(" PLMT", "");
        let csv_name = format!("{}.csv", base_name);

        let csv_path = PathBuf::from(bom_path)
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(&csv_name);

        let mut msg = format!("Se encontraron {} diferencia(s).", diff_count);
        
        match core_lib::bom_check::save_csv(&mut result.diferencias, csv_path.to_str().unwrap_or("resultado.csv")) {
            Ok(_) => {
                msg.push_str(&format!("\n\n El archivo CSV de diferencias se abrirá automáticamente:\n{}", csv_path.display()));
                let _ = open::that(&csv_path);
            }
            Err(e) => {
                msg.push_str(&format!("\n\n !! Error al guardar CSV: {}", e));
            }
        }

        ui.set_dialog_title("Diferencias Encontradas".into());
        ui.set_dialog_message(msg.into());
        ui.set_dialog_type("error".into());
        ui.set_dialog_show_cancel(false);
        ui.set_dialog_visible(true);
    }
}
