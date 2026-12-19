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
};

enum Evento {
    Archivo(String, Result<PathBuf, String>),
    Error(String),
    Fin,
}

#[derive(Default)]
pub struct Reportes {
    seleccion: Seleccion,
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
        let dialogo = egui::Modal::new(egui::Id::new("reportes_device")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).min(600.0));
            ui.heading("Generar Device PDF");
            ui.label("Selecciona un job de Fuji FLEXA o sus archivos XML de Feeder Setup.");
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
                ui.label(format!("Salida: {}", ruta.display()));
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

            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 260.0).clamp(90.0, 280.0))
                .show(ui, |ui| {
                    for aviso in &self.seleccion.avisos {
                        ui.colored_label(ui.visuals().warn_fg_color, aviso);
                    }
                    for par in &self.seleccion.pares {
                        ui.label(format!("{} · {} · Listo", par.maquina, par.lado));
                    }
                    for (nombre, resultado) in &self.resultados {
                        match resultado {
                            Ok(ruta) => {
                                if ui
                                    .link(ruta.display().to_string())
                                    .on_hover_text("Abrir PDF")
                                    .clicked()
                                    && let Err(error) = open::that_detached(ruta)
                                {
                                    self.error = Some(format!("No se pudo abrir el PDF: {error}"));
                                }
                            }
                            Err(error) => {
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    format!("{nombre}: {error}"),
                                );
                            }
                        }
                    }
                });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if ocupado {
                ui.add(
                    egui::ProgressBar::new(self.hechos as f32 / self.total.max(1) as f32)
                        .text(format!("{} de {} procesados", self.hechos, self.total)),
                );
            }
            ui.add_enabled(
                !ocupado,
                egui::Checkbox::new(
                    &mut self.reemplazar,
                    "Reemplazar los PDF con el mismo nombre",
                ),
            );
            ui.horizontal(|ui| {
                let habilitado = !ocupado
                    && !self.seleccion.pares.is_empty()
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

    fn seleccionar(&mut self, rutas: Vec<PathBuf>) {
        self.seleccion = reports::agrupar(rutas);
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
        let pares = self.seleccion.pares.clone();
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
