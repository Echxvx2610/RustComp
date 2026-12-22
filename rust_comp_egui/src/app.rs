use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{
    components::{activity_panel, comparison_dialog, header, icons::Iconos},
    services::{
        activity::{Actividad, Nivel},
        comparison::Comparador,
        file_import::{Importador, OrigenImportacion},
    },
    state::AppState,
    theme,
    views::comparison_view::{self, Accion},
};

pub struct RustCompApp {
    estado: AppState,
    logo: Option<egui::TextureHandle>,
    iconos: Iconos,
    importador: Importador,
    comparador: Comparador,
    reportes: crate::views::reports::Reportes,
    impresion: crate::views::printing::Impresion,
    impresoras: crate::services::printing::CargadorImpresoras,
    admite_arrastre: bool,
    #[cfg(target_os = "linux")]
    tema_portal: std::sync::mpsc::Receiver<egui::Theme>,
}

impl RustCompApp {
    pub fn new(contexto: &eframe::CreationContext<'_>) -> Self {
        let estado = AppState {
            actividad: Actividad::iniciar(&contexto.egui_ctx),
            configuracion: crate::services::settings::Configuracion::cargar(),
            ..Default::default()
        };
        theme::configurar(&contexto.egui_ctx);
        estado.aplicar_tema(&contexto.egui_ctx);
        let iconos = Iconos::cargar(&contexto.egui_ctx);
        let logo = eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo.png"))
            .ok()
            .map(|imagen| {
                contexto.egui_ctx.load_texture(
                    "Logo corporativo",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [imagen.width as usize, imagen.height as usize],
                        &imagen.rgba,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        Self {
            estado,
            logo,
            iconos,
            importador: Importador::default(),
            comparador: Comparador::default(),
            reportes: Default::default(),
            impresion: Default::default(),
            impresoras: Default::default(),
            admite_arrastre: contexto.window_handle().is_ok_and(|ventana| {
                matches!(
                    ventana.as_raw(),
                    RawWindowHandle::Win32(_) | RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
                )
            }),
            #[cfg(target_os = "linux")]
            tema_portal: crate::tema_portal::observar(contexto.egui_ctx.clone()),
        }
    }
}

impl eframe::App for RustCompApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        if let Some(tema) = self.tema_portal.try_iter().last() {
            self.estado.tema_portal = Some(tema);
            self.estado.aplicar_tema(ctx);
        }

        egui::TopBottomPanel::top("cabecera")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                header::mostrar(ui, &mut self.estado, self.logo.as_ref(), &self.iconos)
            });

        self.estado.actividad.actualizar();
        self.importador.actualizar(&mut self.estado);
        self.comparador.actualizar(ctx, &mut self.estado);
        self.impresoras.actualizar();
        let soltados = ctx.input_mut(|entrada| std::mem::take(&mut entrada.raw.dropped_files));
        let ocupado = self.importador.ocupado()
            || self.comparador.ocupado()
            || self.estado.configuracion_abierta
            || self.estado.reportes_abiertos
            || self.estado.impresion_abierta;
        if !soltados.is_empty() && ocupado {
            self.estado.comparaciones[self.estado.tab.indice()]
                .errores
                .push(
                    "Espera a que termine la operación actual antes de soltar más archivos.".into(),
                );
        } else if !soltados.is_empty() {
            let mut rutas = Vec::new();
            let mut sin_ruta = false;
            for archivo in soltados {
                if let Some(ruta) = archivo.path {
                    rutas.push(ruta);
                } else {
                    sin_ruta = true;
                }
            }
            self.importador.iniciar(
                ctx,
                &mut self.estado,
                None,
                rutas,
                OrigenImportacion::Arrastre,
            );
            if sin_ruta {
                self.estado.comparaciones[self.estado.tab.indice()]
                    .errores
                    .push("No se pudo obtener la ruta de un archivo arrastrado.".into());
            }
        }
        activity_panel::mostrar(ctx, &self.estado.actividad);
        let ocupado = ocupado || self.importador.ocupado();
        let arrastre = self
            .admite_arrastre
            .then(|| !ocupado && ctx.input(|entrada| !entrada.raw.hovered_files.is_empty()));
        let tab = self.estado.tab;
        let progreso = self.comparador.progreso(tab).or_else(|| {
            self.importador
                .inspeccionando(tab)
                .then_some("Validando archivos…")
        });
        let mut accion = None;

        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(theme::MARGEN))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let disponible = ui.available_rect_before_wrap();
                    let ancho = disponible.width().min(theme::ANCHO_CONTENIDO);
                    let inicio = disponible.center().x - ancho / 2.0;
                    let columna = egui::Rect::from_min_max(
                        egui::pos2(inicio, disponible.top()),
                        egui::pos2(inicio + ancho, disponible.bottom()),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(columna), |ui| {
                        ui.set_width(ancho);
                        accion = comparison_view::mostrar(
                            ui,
                            tab,
                            &self.estado.comparaciones[tab.indice()],
                            &self.iconos,
                            ocupado,
                            progreso,
                            arrastre,
                        );
                    });
                });
            });
        if let Some(accion) = accion {
            let comparacion = &mut self.estado.comparaciones[tab.indice()];
            match accion {
                Accion::Seleccionar(campo) => {
                    let selector = rfd::FileDialog::new().add_filter("Excel", &["xlsx"]);
                    let rutas = match campo {
                        Some(indice) => selector
                            .set_title(tab.archivos()[indice])
                            .pick_file()
                            .into_iter()
                            .collect(),
                        None => selector
                            .set_title("Seleccionar archivos Excel")
                            .pick_files()
                            .unwrap_or_default(),
                    };
                    self.importador.iniciar(
                        ctx,
                        &mut self.estado,
                        campo,
                        rutas,
                        OrigenImportacion::Selector,
                    );
                }
                Accion::Quitar(indice) => {
                    let archivo = comparacion.archivos[indice].take();
                    comparacion.errores.clear();
                    if let Some(archivo) = archivo {
                        let rol = tab.archivos()[indice];
                        self.estado.actividad.registrar_evento(
                            Some(tab),
                            Nivel::Info,
                            "seleccion.quitar",
                            format!("{rol}: archivo quitado"),
                            &[("archivo", &archivo.nombre()), ("rol", rol)],
                        );
                    }
                }
                Accion::Limpiar => {
                    let cantidad = comparacion.archivos.iter().flatten().count().to_string();
                    *comparacion = Default::default();
                    self.estado.actividad.registrar_evento(
                        Some(tab),
                        Nivel::Info,
                        "seleccion.limpiar",
                        "Selección limpiada",
                        &[("archivos", &cantidad)],
                    );
                }

                Accion::Comparar => self.comparador.iniciar(ctx, &mut self.estado, tab),
            }
        }

        self.importador.mostrar_dialogo(ctx, &mut self.estado);
        if let Some((tab, avisos)) = self.comparador.advertencias() {
            if let Some(continuar) = comparison_dialog::advertencias(ctx, tab, avisos) {
                self.comparador
                    .confirmar(ctx, &mut self.estado.actividad, continuar);
            }
        } else if let Some(aviso) = self.comparador.resultado()
            && comparison_dialog::resultado(ctx, aviso)
        {
            self.comparador.cerrar_resultado();
        }
        if self.estado.configuracion_abierta
            && !self.importador.ocupado()
            && !self.comparador.ocupado()
            && crate::views::settings::mostrar(ctx, &mut self.estado, &mut self.impresoras)
        {
            self.estado.configuracion_abierta = false;
        }
        if self.estado.reportes_abiertos
            && !self.importador.ocupado()
            && !self.comparador.ocupado()
            && self.reportes.mostrar(ctx, &mut self.estado)
        {
            self.estado.reportes_abiertos = false;
        }
        if self.estado.impresion_abierta
            && !self.importador.ocupado()
            && !self.comparador.ocupado()
            && self
                .impresion
                .mostrar(ctx, &mut self.estado, &mut self.impresoras, &self.iconos)
        {
            self.estado.impresion_abierta = false;
        }
        if self.estado.acerca_de_abierto {
            let dialogo = egui::Modal::new(egui::Id::new("acerca_de")).show(ctx, |ui| {
                ui.heading("Acerca de RustComp");
                ui.label("Herramienta interna para la revisión de programas contra las listas de materiales.");
                ui.label(concat!("Versión ", env!("CARGO_PKG_VERSION")));
                ui.button("Cerrar").clicked()
            });
            if dialogo.inner || dialogo.should_close() {
                self.estado.acerca_de_abierto = false;
            }
        }
    }
}
