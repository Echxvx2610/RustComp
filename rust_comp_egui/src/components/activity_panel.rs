use eframe::egui::{self, Align, Color32, Layout, RichText};

use crate::{
    services::activity::{Actividad, Nivel},
    theme,
};

pub fn mostrar(ctx: &egui::Context, actividad: &Actividad) {
    let estilo = ctx.style();
    egui::TopBottomPanel::bottom("actividad")
        .frame(
            egui::Frame::new()
                .fill(estilo.visuals.window_fill)
                .stroke(estilo.visuals.window_stroke)
                .inner_margin(egui::Margin::symmetric(16, 10)),
        )
        .show(ctx, |ui| {
            let disponible = ui.available_rect_before_wrap();
            let ancho = disponible.width().min(theme::ANCHO_CONTENIDO);
            let x = disponible.center().x - ancho / 2.0;
            let rect = egui::Rect::from_min_max(
                egui::pos2(x, disponible.top()),
                egui::pos2(x + ancho, disponible.bottom()),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_width(ancho);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Actividad reciente").strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let color = theme::texto_secundario(ui);
                        ui.add(
                            egui::Label::new(RichText::new(&actividad.usuario).color(color))
                                .truncate(),
                        )
                        .on_hover_text(&actividad.usuario);
                    });
                });
                ui.separator();
                let alto = (ctx.content_rect().height() * 0.16).clamp(52.0, 118.0);
                egui::ScrollArea::vertical()
                    .id_salt("actividad_reciente")
                    .max_height(alto)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for evento in &actividad.recientes {
                            ui.horizontal_wrapped(|ui| {
                                let secundario = theme::texto_secundario(ui);
                                ui.colored_label(secundario, evento.hora());
                                ui.label(
                                    RichText::new(evento.nivel.etiqueta())
                                        .color(color_nivel(ui, evento.nivel))
                                        .strong(),
                                );
                                if let Some(tab) = evento.tab {
                                    ui.colored_label(secundario, tab.titulo());
                                }
                                ui.label(&evento.detalle);
                            });
                        }
                    });
                if let Some(aviso) = actividad.observacion() {
                    ui.colored_label(ui.visuals().warn_fg_color, aviso);
                }
            });
        });
}

fn color_nivel(ui: &egui::Ui, nivel: Nivel) -> Color32 {
    match nivel {
        Nivel::Info => theme::acento(ui),
        Nivel::Exito => theme::exito(ui),
        Nivel::Aviso => ui.visuals().warn_fg_color,
        Nivel::Error => ui.visuals().error_fg_color,
    }
}
