#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::error::Error;
use std::path::{Path, PathBuf};

use core_lib::bom_check::{
    ComparacionPreparada, ComparadorResult, TipoComparacion, preparar_comparacion, save_csv,
};
use std::sync::{Arc, Mutex};

slint::include_modules!();

// ===========================================================================
//  VISTAS: estado compartido entre pestañas
// ===========================================================================

/// Pestañas de la aplicación. Cada variante agrupa el estado (rutas,
/// mensajes) y los callbacks de una vista concreta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vista {
    /// Tab 0 — comparación BOM contra Placement FLEXA.
    Flexa,
    /// Tab 1 — comparación BOM contra Placement NEXIM.
    Nexim,
    /// Tab 2 — comparación BOM contra BOM (bloque pendiente de implementar).
    Bom,
}

impl Vista {
    /// Tipo de comparación que ejecuta el core para esta vista.
    fn tipo(self) -> TipoComparacion {
        match self {
            Vista::Flexa => TipoComparacion::Flexa,
            Vista::Nexim => TipoComparacion::Nexxim,
            Vista::Bom => TipoComparacion::Bom,
        }
    }

    /// Nombre de la plataforma, para los títulos de los diálogos.
    fn etiqueta(self) -> &'static str {
        match self {
            Vista::Flexa => "FLEXA",
            Vista::Nexim => "NEXIM",
            Vista::Bom => "BOM",
        }
    }

    /// Ruta del archivo BOM cargada en la vista.
    fn bom_path(self, ui: &AppWindow) -> String {
        match self {
            Vista::Flexa => ui.get_flexa_bom_path().to_string(),
            Vista::Nexim => ui.get_nexim_bom_path().to_string(),
            Vista::Bom => ui.get_bom_old_path().to_string(),
        }
    }

    /// Escribe la ruta del archivo BOM de la vista.
    fn set_bom_path(self, ui: &AppWindow, path: &str) {
        match self {
            Vista::Flexa => ui.set_flexa_bom_path(path.into()),
            Vista::Nexim => ui.set_nexim_bom_path(path.into()),
            Vista::Bom => ui.set_bom_old_path(path.into()),
        }
    }

    /// Ruta del archivo de placement (PLMT) cargada en la vista.
    fn target_path(self, ui: &AppWindow) -> String {
        match self {
            Vista::Flexa => ui.get_flexa_plmt_path().to_string(),
            Vista::Nexim => ui.get_nexim_plmt_path().to_string(),
            Vista::Bom => ui.get_bom_new_path().to_string(),
        }
    }

    /// Escribe la ruta del archivo de placement de la vista.
    fn set_target_path(self, ui: &AppWindow, path: &str) {
        match self {
            Vista::Flexa => ui.set_flexa_plmt_path(path.into()),
            Vista::Nexim => ui.set_nexim_plmt_path(path.into()),
            Vista::Bom => ui.set_bom_new_path(path.into()),
        }
    }

    /// Mensaje de estado de la vista.
    fn set_status(self, ui: &AppWindow, status: &str) {
        match self {
            Vista::Flexa => ui.set_flexa_status(status.into()),
            Vista::Nexim => ui.set_nexim_status(status.into()),
            Vista::Bom => ui.set_bom_status(status.into()),
        }
    }

    /// Estado del resultado: "none" | "ok" | "error" | "loading".
    fn set_result_state(self, ui: &AppWindow, state: &str) {
        match self {
            Vista::Flexa => ui.set_flexa_result_state(state.into()),
            Vista::Nexim => ui.set_nexim_result_state(state.into()),
            Vista::Bom => ui.set_bom_result_state(state.into()),
        }
    }
}

/// Archivos validados, pendientes de confirmación para compararlos.
struct PendingComparacion {
    vista: Vista,
    preparada: ComparacionPreparada,
    bom_path: String,
    target_path: String,
}

// ===========================================================================
//  HELPERS COMPARTIDOS POR TODAS LAS VISTAS
// ===========================================================================

/// Abre el selector de archivos Excel y devuelve la ruta elegida.
fn pick_excel(titulo: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(titulo)
        .add_filter("Excel", &["xlsx", "xls"])
        .pick_file()
}

/// Vista asociada a la pestaña activa del `AppWindow`.
fn vista_activa(ui: &AppWindow) -> Option<Vista> {
    match ui.get_active_tab() {
        0 => Some(Vista::Flexa),
        1 => Some(Vista::Nexim),
        2 => Some(Vista::Bom),
        _ => None,
    }
}

/// Lanza la comparación de la vista indicada en un hilo aparte y actualiza
/// la interfaz al terminar.
fn lanzar_comparacion(
    ui_weak: slint::Weak<AppWindow>,
    vista: Vista,
    pending: Arc<Mutex<Option<PendingComparacion>>>,
) {
    let Some(ui) = ui_weak.upgrade() else { return };

    let bom_path = vista.bom_path(&ui);
    let target_path = vista.target_path(&ui);

    vista.set_result_state(&ui, "loading");

    let ui_weak_hilo = ui_weak.clone();
    std::thread::spawn(move || {
        let resultado = preparar_comparacion(&bom_path, &target_path, vista.tipo());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_weak_hilo.upgrade() else {
                return;
            };
            match resultado {
                Err(error) => mostrar_error(&ui, vista, &error),
                Ok(preparada) => {
                    let comparacion = PendingComparacion {
                        vista,
                        preparada,
                        bom_path,
                        target_path,
                    };
                    if comparacion.preparada.advertencias.is_empty() {
                        comparar_archivos(ui_weak_hilo, comparacion);
                        return;
                    }

                    let filas: Vec<slint::ModelRc<slint::StandardListViewItem>> = comparacion
                        .preparada
                        .advertencias
                        .iter()
                        .map(|fila| {
                            slint::VecModel::from_slice(
                                &fila
                                    .iter()
                                    .map(|celda| {
                                        slint::StandardListViewItem::from(
                                            slint::SharedString::from(celda.as_str()),
                                        )
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        })
                        .collect();

                    if let Ok(mut pendiente) = pending.lock() {
                        *pendiente = Some(comparacion);
                        ui.set_dialog_rows(slint::VecModel::from_slice(&filas));
                        ui.set_dialog_title("Revisa las advertencias del placement".into());
                        ui.set_dialog_message(
                            "Revisa los componentes marcados antes de continuar.".into(),
                        );
                        ui.set_dialog_type("warning".into());
                        ui.set_dialog_show_cancel(true);
                        ui.set_dialog_visible(true);
                    }
                }
            }
        });
    });
}

fn mostrar_error(ui: &AppWindow, vista: Vista, error: &dyn Error) {
    vista.set_result_state(ui, "none");
    ui.set_dialog_title("Error al procesar archivos".into());
    ui.set_dialog_message(
        format!(
            "Error al comparar el BOM contra {}:\n{error}",
            vista.etiqueta()
        )
        .into(),
    );
    ui.set_dialog_type("error".into());
    ui.set_dialog_show_cancel(false);
    ui.set_dialog_visible(true);
}

fn comparar_archivos(ui_weak: slint::Weak<AppWindow>, comparacion: PendingComparacion) {
    let PendingComparacion {
        vista,
        preparada,
        bom_path,
        target_path,
    } = comparacion;
    std::thread::spawn(move || {
        let resultado = preparada.comparar();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            match resultado {
                Ok(result) => process_differences(&ui, vista, result, &bom_path, &target_path),
                Err(error) => mostrar_error(&ui, vista, &error),
            }
        });
    });
}

/// Muestra las diferencias encontradas y guarda el CSV junto al BOM.
fn process_differences(
    ui: &AppWindow,
    vista: Vista,
    mut result: ComparadorResult,
    bom_path: &str,
    target_path: &str,
) {
    vista.set_result_state(ui, "none"); // Limpia el estado de carga
    let diff_count = result.diferencias.height();

    if diff_count == 0 {
        vista.set_bom_path(ui, "");
        vista.set_target_path(ui, "");
        vista.set_status(ui, "");

        ui.set_dialog_title("¡Comparación Exitosa!".into());
        ui.set_dialog_message(
            format!(
                "No se encontraron diferencias.\nEl BOM y el archivo {} coinciden correctamente.",
                vista.etiqueta()
            )
            .into(),
        );
        ui.set_dialog_type("success".into());
        ui.set_dialog_show_cancel(false);
        ui.set_dialog_visible(true);
    } else {
        let target_path_obj = Path::new(target_path);
        let target_stem = target_path_obj
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let base_name = target_stem
            .replace("-PLMT", "")
            .replace("_PLMT", "")
            .replace(" PLMT", "");
        let csv_name = format!("{}.csv", base_name);

        let csv_path = PathBuf::from(bom_path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&csv_name);

        let mut msg = format!("Se encontraron {} diferencia(s).", diff_count);

        match save_csv(
            &mut result.diferencias,
            csv_path.to_str().unwrap_or("resultado.csv"),
        ) {
            Ok(_) => {
                // Limpiar las rutas solo después de guardar las diferencias.
                vista.set_bom_path(ui, "");
                vista.set_target_path(ui, "");
                vista.set_status(ui, "");

                msg.push_str(&format!(
                    "\n\n El archivo CSV de diferencias se abrirá automáticamente:\n{}",
                    csv_path.display()
                ));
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

fn main() -> Result<(), Box<dyn Error>> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .select()?;

    let ui = AppWindow::new()?;
    slint_kit::install(&ui);

    // Comparación pendiente de confirmación (cuando el core devuelve advertencias)
    let pending_data: Arc<Mutex<Option<PendingComparacion>>> = Arc::new(Mutex::new(None));

    // =========================================================================
    //  COMPARACIÓN FLEXA  (active-tab = 0)
    // =========================================================================

    // ── "Cargar BOM": abre el file-picker y escribe la ruta en la UI ─────
    let ui_handle = ui.as_weak();
    ui.on_flexa_request_bom(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        if let Some(p) = pick_excel("Selecciona el archivo BOM") {
            Vista::Flexa.set_bom_path(&ui, &p.to_string_lossy());
            Vista::Flexa.set_status(&ui, "");
        }
    });

    // ── "Cargar Flexa": ídem para el Placement ────────────────────────────
    let ui_handle = ui.as_weak();
    ui.on_flexa_request_plmt(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        if let Some(p) = pick_excel("Selecciona el archivo Placement (FLEXA)") {
            Vista::Flexa.set_target_path(&ui, &p.to_string_lossy());
            Vista::Flexa.set_status(&ui, "");
        }
    });

    // ── "Comparar": ejecuta la lógica y guarda el CSV ─────────────────────
    let ui_handle = ui.as_weak();
    let pending_clone = pending_data.clone();
    ui.on_flexa_run_comparacion(move || {
        lanzar_comparacion(ui_handle.clone(), Vista::Flexa, pending_clone.clone());
    });

    // ── "Cancelar/Reiniciar": limpia todo ────────────────────────────────
    let ui_handle = ui.as_weak();
    ui.on_flexa_reset(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        Vista::Flexa.set_bom_path(&ui, "");
        Vista::Flexa.set_target_path(&ui, "");
        Vista::Flexa.set_status(&ui, "");
        Vista::Flexa.set_result_state(&ui, "none");
    });

    // =========================================================================
    //  COMPARACIÓN NEXIM  (active-tab = 1)
    // =========================================================================

    // ── "Cargar BOM": abre el file-picker y escribe la ruta en la UI ─────
    let ui_handle = ui.as_weak();
    ui.on_nexim_request_bom(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        if let Some(p) = pick_excel("Selecciona el archivo BOM") {
            Vista::Nexim.set_bom_path(&ui, &p.to_string_lossy());
            Vista::Nexim.set_status(&ui, "");
        }
    });

    // ── "Cargar Nexim": abre el selector del archivo de placement ─────────
    let ui_handle = ui.as_weak();
    ui.on_nexim_request_plmt(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        if let Some(p) = pick_excel("Selecciona el archivo Placement (NEXIM)") {
            Vista::Nexim.set_target_path(&ui, &p.to_string_lossy());
            Vista::Nexim.set_status(&ui, "");
        }
    });

    // ── "Comparar": ejecuta la lógica y guarda el CSV ─────────────────────
    let ui_handle = ui.as_weak();
    let pending_clone = pending_data.clone();
    ui.on_nexim_run_comparacion(move || {
        lanzar_comparacion(ui_handle.clone(), Vista::Nexim, pending_clone.clone());
    });

    // ── "Cancelar/Reiniciar": limpia todo ────────────────────────────────
    let ui_handle = ui.as_weak();
    ui.on_nexim_reset(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        Vista::Nexim.set_bom_path(&ui, "");
        Vista::Nexim.set_target_path(&ui, "");
        Vista::Nexim.set_status(&ui, "");
        Vista::Nexim.set_result_state(&ui, "none");
    });

    // =========================================================================
    //  COMPARACIÓN BOM  (active-tab = 2) — pendiente de implementar
    // =========================================================================
    // TODO: añadir la variante `Vista::Bom` al enum y cablear aquí los
    //       callbacks on_bom_request_bom_old / on_bom_request_bom_new /
    //       on_bom_run_comparacion / on_bom_reset.

    // =========================================================================
    //  DIÁLOGO GLOBAL  (compartido por todas las vistas)
    // =========================================================================

    // ── "Aceptar": el usuario confirma ver las diferencias ───────────────
    let ui_handle = ui.as_weak();
    let pending_clone = pending_data.clone();
    ui.on_dialog_accepted(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        if let Ok(mut pending) = pending_clone.lock() {
            if let Some(p) = pending.take() {
                ui.set_dialog_rows(Default::default());
                comparar_archivos(ui.as_weak(), p);
            }
        }
    });

    // ── "Cancelar": se descarta la comparación pendiente ──────────────────
    let ui_handle = ui.as_weak();
    let pending_clone = pending_data.clone();
    ui.on_dialog_rejected(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };

        // Limpiar el estado loading de la vista que generó el diálogo
        if let Ok(mut pending) = pending_clone.lock() {
            if let Some(p) = pending.take() {
                ui.set_dialog_rows(Default::default());
                p.vista.set_result_state(&ui, "none");
                ui.set_dialog_title("Comparación cancelada".into());
                ui.set_dialog_message("No se realizó la comparación. Puedes volver a intentarlo con los mismos archivos.".into());
                ui.set_dialog_type("info".into());
                ui.set_dialog_show_cancel(false);
                ui.set_dialog_visible(true);
            }
        }
    });

    // Intercambia los dos archivos seleccionados en la pestaña activa.
    let weak = ui.as_weak();
    ui.on_swap_files(move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_dialog_visible()
            || ui.get_flexa_result_state() == "loading"
            || ui.get_nexim_result_state() == "loading"
            || ui.get_bom_result_state() == "loading"
        {
            return;
        }
        if let Some(vista) = vista_activa(&ui) {
            let first = vista.bom_path(&ui);
            let second = vista.target_path(&ui);
            vista.set_bom_path(&ui, &second);
            vista.set_target_path(&ui, &first);
            vista.set_status(&ui, "");
        }
    });
    // Selección manual de BOM vs BOM; el motor sigue pendiente.
    let weak = ui.as_weak();
    ui.on_bom_request_bom_old(move || {
        if let Some(ui) = weak.upgrade() {
            if let Some(p) = pick_excel("Selecciona el BOM anterior") {
                Vista::Bom.set_bom_path(&ui, &p.to_string_lossy());
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_bom_request_bom_new(move || {
        if let Some(ui) = weak.upgrade() {
            if let Some(p) = pick_excel("Selecciona el BOM reciente") {
                Vista::Bom.set_target_path(&ui, &p.to_string_lossy());
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_bom_reset(move || {
        if let Some(ui) = weak.upgrade() {
            Vista::Bom.set_bom_path(&ui, "");
            Vista::Bom.set_target_path(&ui, "");
            Vista::Bom.set_status(&ui, "");
        }
    });

    ui.run()?;
    Ok(())
}
