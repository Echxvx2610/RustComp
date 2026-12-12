use core_lib::bom_check::FilaAdvertencia;
use eframe::egui;

use crate::{services::comparison::Aviso, state::Tab, theme};

pub fn advertencias(ctx: &egui::Context, tab: Tab, filas: &[FilaAdvertencia]) -> Option<bool> {
    let marco = egui::Frame::popup(&ctx.style())
        .inner_margin(20)
        .corner_radius(12);
    let dialogo = egui::Modal::new(egui::Id::new("advertencias_placement"))
        .frame(marco)
        .show(ctx, |ui| {
            let disponible = ui.ctx().content_rect();
            let ancho = (disponible.width() - 72.0).min(720.0);
            ui.set_width(ancho);
            ui.heading(format!("Advertencias del placement {}", tab.titulo()));
            let resumen = if filas.len() == 1 {
                "1 fila con advertencias".to_owned()
            } else {
                format!("{} filas con advertencias", filas.len())
            };
            ui.colored_label(theme::texto_secundario(ui), resumen);
            ui.add_space(10.0);
            tabla_advertencias(ui, filas, (disponible.height() - 215.0).clamp(90.0, 320.0));
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let continuar = egui::Button::new(
                    egui::RichText::new("Continuar")
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .fill(ui.visuals().selection.bg_fill)
                .stroke(egui::Stroke::NONE)
                .corner_radius(6)
                .min_size(egui::vec2(100.0, 32.0));
                let continuar = ui.add(continuar).clicked();
                let cancelar = ui
                    .add(
                        egui::Button::new("Cancelar")
                            .corner_radius(6)
                            .min_size(egui::vec2(90.0, 32.0)),
                    )
                    .clicked();

                if continuar {
                    Some(true)
                } else if cancelar {
                    Some(false)
                } else {
                    None
                }
            })
            .inner
        });
    dialogo.inner.or_else(|| {
        (dialogo.is_top_modal
            && !dialogo.any_popup_open
            && ctx
                .input_mut(|entrada| entrada.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        .then_some(false)
    })
}

fn tabla_advertencias(ui: &mut egui::Ui, filas: &[FilaAdvertencia], alto_maximo: f32) {
    const ALTO_FILA: f32 = 32.0;
    const ENCABEZADO: [&str; 6] = [
        "Board",
        "Referencia",
        "No. parte",
        "Pos X",
        "Pos Y",
        "Aviso",
    ];
    let borde = ui.visuals().window_stroke;
    egui::Frame::new()
        .stroke(borde)
        .corner_radius(8)
        .inner_margin(1)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let ancho = ui.available_width();
            let columnas =
                [0.095, 0.15, 0.21, 0.125, 0.125, 0.295].map(|fraccion| (ancho - 14.0) * fraccion);
            fila_advertencia(
                ui,
                ancho,
                &columnas,
                ENCABEZADO,
                ALTO_FILA,
                theme::fondo_seleccion(ui),
                true,
            );
            egui::ScrollArea::vertical()
                .max_height(alto_maximo)
                .auto_shrink([false, true])
                .show_rows(ui, ALTO_FILA, filas.len(), |ui, visibles| {
                    for indice in visibles {
                        let fondo = if indice % 2 == 0 {
                            ui.visuals().window_fill
                        } else {
                            ui.visuals().panel_fill
                        };
                        ui.push_id(indice, |ui| {
                            fila_advertencia(
                                ui,
                                ancho,
                                &columnas,
                                std::array::from_fn(|columna| filas[indice][columna].as_str()),
                                ALTO_FILA,
                                fondo,
                                false,
                            )
                        });
                    }
                });
        });
}

fn fila_advertencia(
    ui: &mut egui::Ui,
    ancho: f32,
    columnas: &[f32; 6],
    celdas: [&str; 6],
    alto: f32,
    fondo: egui::Color32,
    encabezado: bool,
) {
    let (fila, _) = ui.allocate_exact_size(egui::vec2(ancho, alto), egui::Sense::hover());
    ui.painter().rect_filled(fila, 0, fondo);
    let mut x = fila.left() + 7.0;
    for (indice, (texto, ancho)) in celdas.into_iter().zip(columnas).enumerate() {
        let margen = 6.0;
        let rect = egui::Rect::from_min_max(
            egui::pos2(x + margen, fila.top()),
            egui::pos2(x + ancho - margen, fila.bottom()),
        );
        let alineacion = if matches!(indice, 0 | 3 | 4) {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        let texto_rico = egui::RichText::new(texto);
        let texto_rico = if encabezado || indice == 5 {
            texto_rico.strong()
        } else {
            texto_rico
        };
        let mut celda = ui.new_child(egui::UiBuilder::new().id_salt(indice).max_rect(rect));
        celda
            .place(
                rect,
                egui::Label::new(texto_rico).halign(alineacion).truncate(),
            )
            .on_hover_text(texto);
        x += ancho;
    }
}

pub fn resultado(ctx: &egui::Context, aviso: &Aviso) -> bool {
    let dialogo = egui::Modal::new(egui::Id::new("resultado_comparacion")).show(ctx, |ui| {
        ui.set_max_width(500.0);
        ui.heading(aviso.titulo);
        ui.label(&aviso.mensaje);
        if let Some(ruta) = &aviso.ruta {
            let ruta = ruta.display().to_string();
            ui.label(&ruta);
            if ui.button("Copiar ruta del CSV").clicked() {
                ui.ctx().copy_text(ruta);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.button("Aceptar").clicked()
        })
        .inner
    });
    dialogo.inner || dialogo.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muestra_la_tabla_de_avisos_y_las_acciones_en_una_ventana_minima() {
        let ctx = egui::Context::default();
        let fila = [
            "1",
            "R151",
            "114-3301-C4",
            "124.246",
            "38.1508",
            "Posición repetida",
        ]
        .map(str::to_owned);
        let mostrar = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(720.0, 440.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    advertencias(ctx, Tab::Nexim, std::slice::from_ref(&fila));
                },
            )
        };
        let _ = mostrar();
        let salida = mostrar();
        let textos: Vec<_> = salida
            .shapes
            .iter()
            .filter_map(|forma| {
                let egui::Shape::Text(texto) = &forma.shape else {
                    return None;
                };
                let rect = texto.galley.rect.translate(texto.pos.to_vec2());
                forma
                    .clip_rect
                    .intersects(rect)
                    .then(|| texto.galley.text())
            })
            .collect();

        for texto in [
            "Referencia",
            "R151",
            "Posición repetida",
            "Continuar",
            "Cancelar",
        ] {
            assert!(
                textos.contains(&texto),
                "No se ve {texto:?}. Textos: {textos:?}"
            );
        }
    }
}
