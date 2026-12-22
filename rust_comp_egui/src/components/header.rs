use eframe::egui::{self, Layout, RichText, TextureHandle};

use super::icons::{self, Iconos};

use crate::{
    state::{AppState, Tab},
    theme,
};

const MARGEN_TABS: i8 = 4;
const SEPARACION_TABS: f32 = 2.0;

pub fn mostrar(
    ui: &mut egui::Ui,
    estado: &mut AppState,
    logo: Option<&TextureHandle>,
    iconos: &Iconos,
) {
    let (fila, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::hover());
    let fuente = egui::TextStyle::Button.resolve(ui.style());
    let relleno = ui.spacing().button_padding.x * 2.0;
    let anchos = ui.fonts_mut(|fuentes| {
        Tab::TODOS.map(|tab| {
            fuentes
                .layout_no_wrap(tab.titulo().into(), fuente.clone(), egui::Color32::WHITE)
                .size()
                .x
                .ceil()
                + relleno
        })
    });
    let ancho_tabs = anchos.iter().sum::<f32>()
        + SEPARACION_TABS * (Tab::TODOS.len() - 1) as f32
        + 2.0 * f32::from(MARGEN_TABS);
    let tabs = egui::Rect::from_center_size(fila.center(), egui::vec2(ancho_tabs, 40.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(tabs), |ui| {
        pestanas(ui, estado, anchos)
    });

    let izquierda =
        egui::Rect::from_min_max(fila.min, egui::pos2(tabs.left() - 12.0, fila.bottom()));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(izquierda)
            .layout(Layout::left_to_right(egui::Align::Center)),
        |ui| marca(ui, logo),
    );

    let derecha = egui::Rect::from_min_max(egui::pos2(tabs.right() + 12.0, fila.top()), fila.max);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(derecha)
            .layout(Layout::right_to_left(egui::Align::Center)),
        |ui| acciones(ui, estado, iconos),
    );
}

fn marca(ui: &mut egui::Ui, logo: Option<&TextureHandle>) {
    ui.horizontal(|ui| {
        if let Some(logo) = logo {
            egui::Frame::new()
                .fill(egui::Color32::WHITE)
                .corner_radius(6)
                .inner_margin(4)
                .show(ui, |ui| {
                    ui.image((logo.id(), egui::vec2(104.0, 35.0)));
                });
        }
        if logo.is_none() {
            ui.label(RichText::new("RustComp").strong());
        }
    });
}

fn pestanas(ui: &mut egui::Ui, estado: &mut AppState, anchos: [f32; Tab::TODOS.len()]) {
    egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .corner_radius(8)
        .inner_margin(MARGEN_TABS)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SEPARACION_TABS;
                for (tab, ancho) in Tab::TODOS.into_iter().zip(anchos) {
                    let activa = estado.tab == tab;
                    let color = if activa {
                        theme::acento(ui)
                    } else {
                        theme::texto_secundario(ui)
                    };
                    let estilo = RichText::new(tab.titulo()).color(color);
                    let boton = if activa {
                        egui::Button::new(estilo.strong())
                            .fill(theme::fondo_seleccion(ui))
                            .stroke(egui::Stroke::new(1.0_f32, theme::acento(ui)))
                    } else {
                        egui::Button::new(estilo).frame(false)
                    }
                    .selected(activa)
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .corner_radius(6)
                    .min_size(egui::vec2(ancho, 32.0));
                    if ui.add(boton).clicked() {
                        estado.tab = tab;
                    }
                }
            });
        });
}

fn acciones(ui: &mut egui::Ui, estado: &mut AppState, iconos: &Iconos) {
    ui.menu_button(RichText::new("···").size(22.0).strong(), |ui| {
        ui.label(RichText::new("Reportes").strong());
        if ui.button("Generar Device PDF…").clicked() {
            estado.reportes_abiertos = true;
            ui.close();
        }
        if ui.button("Imprimir Device…").clicked() {
            estado.impresion_abierta = true;
            ui.close();
        }
        ui.separator();
        for (grupo, acciones) in [(
            "Herramientas",
            &["Ensamble supercargado", "Ensamble a una máquina"][..],
        )] {
            ui.label(RichText::new(grupo).strong());
            for accion in acciones {
                ui.add_enabled(false, egui::Button::new(*accion));
            }
            ui.separator();
        }
        ui.label(RichText::new("Actividad").strong());
        if ui
            .add_enabled(
                estado.actividad.ruta().is_some(),
                egui::Button::new("Abrir registro"),
            )
            .clicked()
        {
            estado.actividad.abrir();
            ui.close();
        }
        ui.separator();
        if ui.button("Configuración…").clicked() {
            estado.configuracion_abierta = true;
            ui.close();
        }
        ui.separator();
        ui.label(RichText::new("Tema").strong());
        if ui
            .selectable_label(
                estado.configuracion.tema == egui::ThemePreference::System,
                "Sistema",
            )
            .clicked()
        {
            estado.elegir_tema(ui.ctx(), egui::ThemePreference::System);
            ui.close();
        }
        for (tema, etiqueta, icono) in [
            (egui::ThemePreference::Light, "Claro", &iconos.sol),
            (egui::ThemePreference::Dark, "Oscuro", &iconos.luna),
        ] {
            let seleccionado = estado.configuracion.tema == tema;
            let imagen = icons::imagen(icono, 16.0, theme::acento(ui));
            let opcion = egui::Button::image_and_text(imagen, etiqueta)
                .frame(seleccionado)
                .selected(seleccionado);
            if ui.add(opcion).clicked() {
                estado.elegir_tema(ui.ctx(), tema);
                ui.close();
            }
        }
        ui.separator();
        ui.label(RichText::new("Información").strong());
        if ui.button("Acerca de RustComp").clicked() {
            estado.acerca_de_abierto = true;
            ui.close();
        }
    })
    .response
    .on_hover_text("Menú");
}
