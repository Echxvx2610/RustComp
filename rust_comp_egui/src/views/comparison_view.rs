use eframe::egui::{self, Align, Layout, RichText};

use crate::{
    components::icons::{self, Iconos},
    services::file_import::Archivo,
    state::{ComparisonState, Tab},
    theme,
};

pub enum Accion {
    Seleccionar(Option<usize>),
    Quitar(usize),
    Limpiar,
    Comparar,
}

pub fn mostrar(
    ui: &mut egui::Ui,
    tab: Tab,
    estado: &ComparisonState,
    iconos: &Iconos,
    ocupado: bool,
    progreso: Option<&str>,
    arrastre: Option<bool>,
) -> Option<Accion> {
    let mut accion = None;
    let habilitado = !ocupado;
    let titulo = match tab {
        Tab::Bom => "Comparación BOM vs BOM".to_owned(),
        _ => format!("Comparación {}", tab.titulo()),
    };
    ui.label(RichText::new(titulo).size(22.0).strong());
    ui.label(
        RichText::new(tab.descripcion())
            .size(15.0)
            .color(theme::texto_secundario(ui)),
    );
    ui.add_space(12.0);
    if zona_importacion(ui, iconos, habilitado, arrastre) {
        accion = Some(Accion::Seleccionar(None));
    }
    ui.add_space(12.0);

    let campos = tab.archivos();
    let dibujar_tarjeta = |ui: &mut egui::Ui, indice: usize, ancho, accion: &mut Option<Accion>| {
        let archivo: Option<&Archivo> = estado.archivos[indice].as_ref();
        let compatible = archivo.is_some_and(|archivo| archivo.admite(tab, indice));
        if let Some(cambio) = tarjeta(
            ui,
            campos[indice],
            archivo,
            compatible,
            ancho,
            iconos,
            habilitado,
        ) {
            *accion = Some(match cambio {
                AccionTarjeta::Seleccionar => Accion::Seleccionar(Some(indice)),
                AccionTarjeta::Quitar => Accion::Quitar(indice),
            });
        }
    };
    let hay_archivos = estado.archivos.iter().any(Option::is_some);
    if ui.available_width() >= 560.0 {
        let disponible = ui.available_rect_before_wrap();
        let separacion = 44.0;
        let ancho_tarjeta = (disponible.width() - separacion) / 2.0;
        let mut fila =
            egui::Rect::from_min_size(disponible.min, egui::vec2(disponible.width(), 0.0));
        for indice in 0..2 {
            let x = fila.left() + indice as f32 * (ancho_tarjeta + separacion);
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, fila.top()),
                egui::vec2(ancho_tarjeta, 0.0),
            );
            let mut tarjeta_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("tarjeta", indice))
                    .max_rect(rect),
            );
            dibujar_tarjeta(&mut tarjeta_ui, indice, ancho_tarjeta, &mut accion);
            fila.max.y = fila.bottom().max(tarjeta_ui.min_rect().bottom());
        }
        let centro = egui::Rect::from_center_size(fila.center(), egui::vec2(28.0, 28.0));
        let mut intercambio_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("intercambio")
                .max_rect(centro),
        );
        ilustracion_intercambio(&mut intercambio_ui, iconos);
        ui.advance_cursor_after_rect(fila);
    } else {
        let ancho = ui.available_width();
        dibujar_tarjeta(ui, 0, ancho, &mut accion);
        ui.vertical_centered(|ui| {
            ui.add(icons::imagen(
                &iconos.intercambiar,
                17.0,
                theme::texto_secundario(ui),
            ));
        });
        dibujar_tarjeta(ui, 1, ancho, &mut accion);
    }

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if let Some(progreso) = progreso {
            ui.spinner();
            ui.label(progreso);
        } else {
            let incompatible = estado.archivos.iter().enumerate().any(|(indice, archivo)| {
                archivo
                    .as_ref()
                    .is_some_and(|archivo| !archivo.admite(tab, indice))
            });
            let (mensaje, color) = if incompatible {
                (
                    "Revisa los roles de los archivos",
                    ui.visuals().error_fg_color,
                )
            } else if estado.archivos_validos(tab) {
                ("Listo para comparar", theme::exito(ui))
            } else {
                ("Esperando archivos", theme::texto_secundario(ui))
            };
            ui.colored_label(color, mensaje);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(
                    habilitado && estado.archivos_validos(tab),
                    egui::Button::new(
                        RichText::new("Comparar archivos")
                            .color(egui::Color32::WHITE)
                            .strong(),
                    )
                    .fill(ui.visuals().selection.bg_fill)
                    .min_size(egui::vec2(0.0, 34.0)),
                )
                .on_disabled_hover_text(if ocupado {
                    "Hay una operación en curso."
                } else if tab == Tab::Bom {
                    "Selecciona el BOM anterior y el reciente."
                } else {
                    "Selecciona un BOM y un placement compatibles."
                })
                .clicked()
            {
                accion = Some(Accion::Comparar);
            }
            if ui
                .add_enabled(
                    habilitado && (hay_archivos || !estado.errores.is_empty()),
                    egui::Button::new("Limpiar").min_size(egui::vec2(0.0, 34.0)),
                )
                .clicked()
            {
                accion = Some(Accion::Limpiar);
            }
        });
    });
    if !estado.errores.is_empty() {
        ui.add_space(8.0);
        for error in &estado.errores {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
    accion
}

fn zona_importacion(
    ui: &mut egui::Ui,
    iconos: &Iconos,
    habilitado: bool,
    arrastre: Option<bool>,
) -> bool {
    let color = theme::acento(ui);
    let mut marco = theme::superficie(ui)
        .fill(theme::fondo_acento(ui))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(16, 18));
    if arrastre == Some(true) {
        marco = marco
            .stroke(egui::Stroke::new(2.0_f32, color))
            .fill(theme::fondo_seleccion(ui));
    }
    marco
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add(icons::imagen(&iconos.cargar, 26.0, color));
                ui.add_space(6.0);
                let titulo = match arrastre {
                    Some(true) => "Suelta los archivos Excel aquí",
                    Some(false) => "Arrastra tus archivos Excel",
                    None => "Importar archivos Excel",
                };
                ui.label(RichText::new(titulo).size(17.0).strong().color(color));
                ui.add_enabled(habilitado, egui::Button::new("Seleccionar archivos .xlsx"))
                    .clicked()
            })
            .inner
        })
        .inner
}

fn ilustracion_intercambio(ui: &mut egui::Ui, iconos: &Iconos) {
    ui.centered_and_justified(|ui| {
        ui.add(icons::imagen(
            &iconos.intercambiar,
            17.0,
            theme::texto_secundario(ui),
        ));
    });
}

enum AccionTarjeta {
    Seleccionar,
    Quitar,
}

fn tarjeta(
    ui: &mut egui::Ui,
    titulo: &str,
    archivo: Option<&Archivo>,
    compatible: bool,
    ancho: f32,
    iconos: &Iconos,
    habilitado: bool,
) -> Option<AccionTarjeta> {
    ui.allocate_ui_with_layout(egui::vec2(ancho, 0.0), Layout::top_down(Align::Min), |ui| {
        theme::superficie(ui)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(titulo.to_uppercase())
                        .size(12.0)
                        .strong()
                        .color(theme::texto_secundario(ui)),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme::fondo_acento(ui))
                        .corner_radius(8)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.add(icons::imagen(&iconos.hoja, 18.0, theme::acento(ui)));
                        });
                    ui.vertical(|ui| {
                        let nombre = archivo
                            .map_or_else(|| "Sin archivo seleccionado".into(), Archivo::nombre);
                        let etiqueta =
                            ui.add(egui::Label::new(RichText::new(nombre).strong()).truncate());
                        if let Some(archivo) = archivo {
                            etiqueta.on_hover_text(archivo.ruta.display().to_string());
                            let (texto, color) = if compatible {
                                ("Archivo reconocido", theme::exito(ui))
                            } else {
                                ("No compatible con este campo", ui.visuals().error_fg_color)
                            };
                            ui.colored_label(color, texto);
                        } else {
                            ui.colored_label(
                                theme::texto_secundario(ui),
                                "Pendiente de seleccionar",
                            );
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    let texto = if archivo.is_some() {
                        "Cambiar archivo"
                    } else {
                        "Seleccionar archivo"
                    };
                    let seleccionar = ui
                        .add_enabled(habilitado, egui::Button::new(texto).frame(false))
                        .clicked();
                    let quitar = ui
                        .with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let icono =
                                icons::imagen(&iconos.eliminar, 17.0, theme::texto_secundario(ui))
                                    .alt_text("Quitar archivo");
                            ui.add_enabled(
                                habilitado && archivo.is_some(),
                                egui::Button::image(icono).frame(false),
                            )
                            .on_hover_text("Quitar archivo")
                            .clicked()
                        })
                        .inner;
                    if seleccionar {
                        Some(AccionTarjeta::Seleccionar)
                    } else if quitar {
                        Some(AccionTarjeta::Quitar)
                    } else {
                        None
                    }
                })
                .inner
            })
            .inner
    })
    .inner
}
