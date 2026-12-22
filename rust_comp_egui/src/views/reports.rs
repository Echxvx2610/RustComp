use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

use eframe::egui;

use crate::{
    services::{
        activity::Nivel,
        reports::{self, Generador, Seleccion},
    },
    state::AppState,
    theme,
};

enum Evento {
    Archivo(String, Result<PathBuf, String>),
    Error(String),
    Fin,
}

#[derive(Default)]
pub struct Reportes {
    seleccion: Seleccion,
    marcados: Vec<bool>,
    reemplazar: bool,
    trabajo: Option<Receiver<Evento>>,
    total: usize,
    hechos: usize,
    resultados: Vec<(String, Result<PathBuf, String>)>,
    error: Option<String>,
}

impl Reportes {
    pub fn mostrar(&mut self, ctx: &egui::Context, estado: &mut AppState) -> bool {
        self.recibir(estado);
        let ocupado = self.trabajo.is_some();
        let marco = egui::Frame::popup(&ctx.style())
            .inner_margin(20)
            .corner_radius(10);
        let dialogo = egui::Modal::new(egui::Id::new("reportes_device"))
            .frame(marco)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 92.0).min(620.0));
                ui.heading("Generar Device PDF");
                ui.label("Selecciona un job de Fuji FLEXA o sus archivos XML de Feeder Setup.");
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Elegir carpeta del job…"))
                        .clicked()
                        && let Some(carpeta) = rfd::FileDialog::new().pick_folder()
                    {
                        match reports::archivos_job(&carpeta) {
                            Ok(rutas) => self.seleccionar(rutas),
                            Err(error) => self.error = Some(error),
                        }
                    }
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Elegir XML…"))
                        .clicked()
                        && let Some(rutas) = rfd::FileDialog::new()
                            .add_filter("XML", &["xml"])
                            .pick_files()
                    {
                        self.seleccionar(rutas);
                    }
                });
                if let Some(ruta) = estado.configuracion.carpeta_pdf() {
                    ui.add_space(4.0);
                    ui.colored_label(
                        theme::texto_secundario(ui),
                        format!("Salida: {}", ruta.display()),
                    );
                }
                if estado.configuracion.plantillas_fuji().is_none() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Selecciona las plantillas Fuji en Configuración.",
                    );
                    if ui.button("Abrir configuración").clicked() {
                        estado.configuracion_abierta = true;
                        return true;
                    }
                }

                if self.total > 0 {
                    self.mostrar_progreso(ui, ocupado);
                }
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .max_height(
                        (ctx.content_rect().height() - if self.total > 0 { 355.0 } else { 290.0 })
                            .clamp(90.0, 390.0),
                    )
                    .show(ui, |ui| {
                        if self.total == 0 {
                            self.mostrar_seleccion(ui, ocupado);
                        } else {
                            self.mostrar_resultados(ui);
                            if !ocupado {
                                ui.add_space(14.0);
                                egui::CollapsingHeader::new("Editar selección de devices")
                                    .default_open(false)
                                    .show(ui, |ui| self.mostrar_seleccion(ui, false));
                            }
                        }
                        if let Some(error) = &self.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.add_enabled(
                    !ocupado,
                    egui::Checkbox::new(
                        &mut self.reemplazar,
                        "Reemplazar los PDF con el mismo nombre",
                    ),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let habilitado = !ocupado
                        && self.marcados.iter().any(|marcado| *marcado)
                        && estado.configuracion.plantillas_fuji().is_some();
                    if ui
                        .add_enabled(habilitado, egui::Button::new("Generar PDF"))
                        .clicked()
                    {
                        self.generar(ctx, estado);
                    }
                    ui.add_enabled(!ocupado, egui::Button::new("Cerrar"))
                        .clicked()
                })
                .inner
            });
        !ocupado && self.trabajo.is_none() && (dialogo.inner || dialogo.should_close())
    }

    fn mostrar_seleccion(&mut self, ui: &mut egui::Ui, ocupado: bool) {
        for aviso in &self.seleccion.avisos {
            ui.colored_label(ui.visuals().warn_fg_color, aviso);
        }
        if self.seleccion.pares.is_empty() {
            return;
        }
        theme::superficie(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong("Devices");
                let seleccionados = self.marcados.iter().filter(|&&marcado| marcado).count();
                ui.colored_label(
                    theme::texto_secundario(ui),
                    format!("{seleccionados} de {} seleccionados", self.marcados.len()),
                );
                if ui
                    .add_enabled(
                        !ocupado,
                        egui::Button::new("Seleccionar todos").frame(false),
                    )
                    .clicked()
                {
                    self.marcados.fill(true);
                }
                if ui
                    .add_enabled(!ocupado, egui::Button::new("Quitar selección").frame(false))
                    .clicked()
                {
                    self.marcados.fill(false);
                }
            });
            ui.separator();

            let columnas = if self.marcados.len() > 4 && ui.available_width() >= 340.0 {
                2
            } else {
                1
            };
            egui::Grid::new("seleccion_devices")
                .num_columns(columnas)
                .spacing([24.0, 5.0])
                .show(ui, |ui| {
                    for (indice, (par, marcado)) in self
                        .seleccion
                        .pares
                        .iter()
                        .zip(&mut self.marcados)
                        .enumerate()
                    {
                        let lado = if par.lado == 'T' { "TOP" } else { "BOTTOM" };
                        ui.add_enabled(
                            !ocupado,
                            egui::Checkbox::new(marcado, format!("{} · {lado}", par.maquina)),
                        );
                        if (indice + 1) % columnas == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
    }

    fn mostrar_progreso(&self, ui: &mut egui::Ui, ocupado: bool) {
        ui.add_space(14.0);
        let guardados = self
            .resultados
            .iter()
            .filter(|(_, resultado)| resultado.is_ok())
            .count();
        let errores = self.hechos - guardados;
        let pendientes = self.total - self.hechos;
        let estado = if ocupado {
            "Generando"
        } else {
            "Lote finalizado"
        };
        ui.strong(format!(
            "{estado} · {} de {} procesados",
            self.hechos, self.total
        ));
        ui.add(egui::ProgressBar::new(self.hechos as f32 / self.total as f32).desired_height(8.0));
        ui.colored_label(
            theme::texto_secundario(ui),
            format!("{guardados} guardados · {errores} con error · {pendientes} sin procesar"),
        );
    }

    fn mostrar_resultados(&mut self, ui: &mut egui::Ui) {
        theme::superficie(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Resultados PDF");
            for (device, resultado) in &self.resultados {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                match resultado {
                    Ok(ruta) => {
                        let nombre = ruta
                            .file_name()
                            .unwrap_or(ruta.as_os_str())
                            .to_string_lossy();
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(theme::exito(ui), "Guardado");
                            ui.label(&*nombre).on_hover_text(ruta.display().to_string());
                            if ui
                                .link("Abrir PDF")
                                .on_hover_text(ruta.display().to_string())
                                .clicked()
                                && let Err(error) = open::that_detached(ruta)
                            {
                                self.error = Some(format!("No se pudo abrir el PDF: {error}"));
                            }
                        });
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, format!("{device} · Error"));
                        ui.label(error);
                    }
                }
            }
        });
    }

    fn seleccionar(&mut self, rutas: Vec<PathBuf>) {
        self.seleccion = reports::agrupar(rutas);
        self.marcados = vec![true; self.seleccion.pares.len()];
        self.total = 0;
        self.hechos = 0;
        self.resultados.clear();
        self.error = None;
    }

    fn generar(&mut self, ctx: &egui::Context, estado: &mut AppState) {
        let (Some(definiciones), Some(salida)) = (
            estado.configuracion.plantillas_fuji(),
            estado.configuracion.carpeta_pdf(),
        ) else {
            self.error = Some("Configura las carpetas de plantillas y PDF.".into());
            return;
        };
        let pares: Vec<_> = self
            .seleccion
            .pares
            .iter()
            .zip(&self.marcados)
            .filter(|(_, marcado)| **marcado)
            .map(|(par, _)| par.clone())
            .collect();
        if pares.is_empty() {
            return;
        }
        let reemplazar = std::mem::take(&mut self.reemplazar);
        self.total = pares.len();
        self.hechos = 0;
        self.resultados.clear();
        self.error = None;
        let (emisor, receptor) = mpsc::channel();
        let ctx = ctx.clone();
        let resultado = std::thread::Builder::new()
            .name("reportes-pdf".into())
            .spawn(move || {
                let enviar = |evento| {
                    let _ = emisor.send(evento);
                    ctx.request_repaint();
                };
                match Generador::nuevo(definiciones, salida) {
                    Ok(mut generador) => {
                        for par in pares {
                            let nombre = format!("{} {}", par.maquina, par.lado);
                            enviar(Evento::Archivo(nombre, generador.generar(&par, reemplazar)));
                        }
                    }
                    Err(error) => enviar(Evento::Error(error)),
                }
                enviar(Evento::Fin);
            });
        match resultado {
            Ok(_) => {
                self.trabajo = Some(receptor);
                estado.actividad.registrar_evento(
                    None,
                    Nivel::Info,
                    "reportes.inicio",
                    format!("Generando {} reporte(s) PDF", self.total),
                    &[],
                );
            }
            Err(error) => {
                self.error = Some(format!(
                    "No se pudo iniciar la generación de reportes: {error}"
                ))
            }
        }
    }

    fn recibir(&mut self, estado: &mut AppState) {
        let Some(trabajo) = &self.trabajo else { return };
        loop {
            match trabajo.try_recv() {
                Ok(Evento::Archivo(nombre, resultado)) => {
                    if let Err(error) = &resultado {
                        estado.actividad.registrar_evento(
                            None,
                            Nivel::Error,
                            "reportes.error",
                            format!("Error al generar {nombre}"),
                            &[("detalle", error)],
                        );
                    }
                    self.hechos += 1;
                    self.resultados.push((nombre, resultado));
                }
                Ok(Evento::Error(error)) => self.error = Some(error),
                Ok(Evento::Fin) => {
                    let generados = self
                        .resultados
                        .iter()
                        .filter(|(_, resultado)| resultado.is_ok())
                        .count();
                    estado.actividad.registrar_evento(
                        None,
                        if generados == self.total {
                            Nivel::Exito
                        } else {
                            Nivel::Aviso
                        },
                        "reportes.fin",
                        format!("Se guardaron {generados} de {} reporte(s) PDF", self.total),
                        &[],
                    );
                    self.trabajo = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("La generación de reportes se interrumpió.".into());
                    self.trabajo = None;
                    break;
                }
            }
        }
    }
}
