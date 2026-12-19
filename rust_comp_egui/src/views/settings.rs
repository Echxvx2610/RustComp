use eframe::egui;

use crate::state::AppState;

pub fn mostrar(ctx: &egui::Context, estado: &mut AppState) -> bool {
    let dialogo = egui::Modal::new(egui::Id::new("configuracion")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.0).min(540.0));
        ui.heading("Configuración");
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 125.0).max(100.0))
            .show(ui, |ui| {
                let configuracion = &mut estado.configuracion;
                ui.heading("Resultados CSV");
                ui.strong("Carpeta base");
                if let Some(ruta) = configuracion.carpeta_resultados() {
                    ui.label(ruta.display().to_string());
                }
                if ui.button("Elegir carpeta…").clicked()
                    && let Some(carpeta) = rfd::FileDialog::new()
                        .set_title("Carpeta base de los CSV")
                        .pick_folder()
                    && let Err(error) = configuracion.guardar_carpeta(carpeta)
                {
                    configuracion.aviso = Some(error);
                }
                let mut abrir = configuracion.abrir_csv;
                if ui
                    .checkbox(
                        &mut abrir,
                        "Abrir el CSV automáticamente después de guardarlo",
                    )
                    .changed()
                    && let Err(error) = configuracion.guardar_apertura_csv(abrir)
                {
                    configuracion.aviso = Some(error);
                }
                ui.separator();
                ui.heading("Apariencia");
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(
                            estado.configuracion.tema == egui::ThemePreference::System,
                            "Sistema",
                        )
                        .clicked()
                    {
                        estado.elegir_tema(ctx, egui::ThemePreference::System);
                    }
                    for (etiqueta, tema) in [
                        ("Claro", egui::ThemePreference::Light),
                        ("Oscuro", egui::ThemePreference::Dark),
                    ] {
                        if ui
                            .selectable_label(estado.configuracion.tema == tema, etiqueta)
                            .clicked()
                        {
                            estado.elegir_tema(ctx, tema);
                        }
                    }
                });
                ui.separator();
                ui.heading("Reportes e impresión");
                let configuracion = &mut estado.configuracion;
                ui.strong("Carpeta de salida PDF");
                if let Some(ruta) = configuracion.carpeta_pdf() {
                    ui.label(ruta.display().to_string());
                }
                if ui.button("Elegir carpeta de PDF…").clicked()
                    && let Some(carpeta) = rfd::FileDialog::new().pick_folder()
                    && let Err(error) = configuracion.guardar_carpeta_pdf(carpeta)
                {
                    configuracion.aviso = Some(error);
                }
                ui.strong("Plantillas de Feeder Setup de Fuji");
                if let Some(ruta) = configuracion.plantillas_fuji() {
                    ui.label(ruta.display().to_string());
                }
                if ui.button("Elegir carpeta Definition…").clicked()
                    && let Some(carpeta) = rfd::FileDialog::new().pick_folder()
                    && let Err(error) = configuracion.guardar_plantillas_fuji(carpeta)
                {
                    configuracion.aviso = Some(error);
                }
                ui.label("Selección de impresora pendiente.");
                if let Some(aviso) = &configuracion.aviso {
                    ui.colored_label(ui.visuals().warn_fg_color, aviso);
                }
            });
        ui.separator();
        ui.button("Cerrar").clicked()
    });
    dialogo.inner || dialogo.should_close()
}
