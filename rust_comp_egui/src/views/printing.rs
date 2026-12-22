use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

use eframe::egui;

use crate::{
    components::icons::{self, Iconos},
    services::{
        activity::Nivel,
        printing::{
            self, AnalisisPdf, ArchivoPdf, CargadorImpresoras, ModoDuplex, ModoPagina,
            ResultadoImpresion, SolicitudImpresion,
        },
    },
    state::AppState,
    theme,
};

enum EventoAnalisis {
    Resultado(PathBuf, AnalisisPdf),
    Fin,
}

pub struct Impresion {
    inicializado: bool,
    archivos: Vec<ArchivoPdf>,
    impresora: Option<String>,
    copias: u32,
    modo_duplex: ModoDuplex,
    pagina_blanco_una_cara: bool,
    error: Option<String>,
    aviso: Option<String>,
    resultado: Option<ResultadoImpresion>,
    analisis: Option<Receiver<EventoAnalisis>>,
    trabajo: Option<Receiver<Result<ResultadoImpresion, String>>>,
}

impl Default for Impresion {
    fn default() -> Self {
        Self {
            inicializado: false,
            archivos: Vec::new(),
            impresora: None,
            copias: 1,
            modo_duplex: ModoDuplex::DobleCaraLargo,
            pagina_blanco_una_cara: true,
            error: None,
            aviso: None,
            resultado: None,
            analisis: None,
            trabajo: None,
        }
    }
}

impl Impresion {
    pub fn mostrar(
        &mut self,
        ctx: &egui::Context,
        estado: &mut AppState,
        impresoras: &mut CargadorImpresoras,
        iconos: &Iconos,
    ) -> bool {
        self.recibir_analisis();
        self.recibir_trabajo(estado);

        if !self.inicializado {
            self.impresora = estado
                .configuracion
                .impresora_predeterminada()
                .map(str::to_owned);
            self.inicializado = true;
            self.error = None;
            self.aviso = None;
            impresoras.cargar_si_necesario(ctx);
        }

        let ocupado = self.trabajo.is_some();
        let marco = egui::Frame::popup(&ctx.style())
            .inner_margin(20)
            .corner_radius(10);
        let dialogo = egui::Modal::new(egui::Id::new("imprimir_devices"))
            .frame(marco)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 92.0).min(700.0));
                ui.heading("Imprimir Device PDF");
                ui.label(
                    "Selecciona los reportes PDF y la impresora para preparar el paquete de impresión.",
                );
                ui.add_space(8.0);

                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Elegir carpeta de PDF…"))
                        .clicked()
                    {
                        let mut selector = rfd::FileDialog::new()
                            .set_title("Seleccionar carpeta con reportes PDF");
                        if let Some(carpeta) = estado
                            .configuracion
                            .carpeta_pdf()
                            .filter(|ruta| ruta.is_dir())
                        {
                            selector = selector.set_directory(carpeta);
                        }
                        if let Some(carpeta) = selector.pick_folder() {
                            match printing::archivos_pdf(&carpeta) {
                                Ok(rutas) => self.cargar_archivos(ctx, rutas),
                                Err(error) => self.error = Some(error),
                            }
                        }
                    }
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Elegir PDF…"))
                        .clicked()
                    {
                        let mut selector = rfd::FileDialog::new()
                            .set_title("Seleccionar reportes PDF")
                            .add_filter("PDF", &["pdf"]);
                        if let Some(carpeta) = estado
                            .configuracion
                            .carpeta_pdf()
                            .filter(|ruta| ruta.is_dir())
                        {
                            selector = selector.set_directory(carpeta);
                        }
                        if let Some(mut rutas) = selector.pick_files() {
                            printing::ordenar_rutas(&mut rutas);
                            self.cargar_archivos(ctx, rutas);
                        }
                    }
                });

                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 250.0).clamp(140.0, 460.0))
                    .show(ui, |ui| {
                        self.mostrar_impresora_y_opciones(ui, ctx, estado, impresoras, ocupado);
                        ui.add_space(10.0);
                        self.mostrar_archivos(ui, iconos, ocupado);
                        if ocupado {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Preparando y procesando el paquete PDF…");
                            });
                        }
                        if let Some(resultado) = self.resultado.clone() {
                            ui.add_space(8.0);
                            self.mostrar_resultado(ui, &resultado);
                        }
                        if let Some(error) = &self.error {
                            ui.add_space(8.0);
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        if let Some(aviso) = &self.aviso {
                            ui.add_space(8.0);
                            ui.colored_label(theme::exito(ui), aviso);
                        }
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let seleccionados = self.archivos.iter().filter(|a| a.marcado).count();
                    let habilitado = !ocupado && seleccionados > 0;
                    if ui
                        .add_enabled(habilitado, egui::Button::new("Imprimir"))
                        .clicked()
                    {
                        self.iniciar(ctx, estado, true);
                    }
                    if ui
                        .add_enabled(habilitado, egui::Button::new("Solo guardar PDF"))
                        .clicked()
                    {
                        self.iniciar(ctx, estado, false);
                    }
                    let cerrar = ui
                        .add_enabled(!ocupado, egui::Button::new("Cerrar"))
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(
                            theme::texto_secundario(ui),
                            format!("{seleccionados} de {} seleccionados", self.archivos.len()),
                        );
                    });
                    cerrar
                })
                .inner
            });

        let cerrar = !ocupado && (dialogo.inner || dialogo.should_close());
        if cerrar {
            self.inicializado = false;
        }
        cerrar
    }

    fn mostrar_impresora_y_opciones(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        estado: &mut AppState,
        impresoras: &mut CargadorImpresoras,
        ocupado: bool,
    ) {
        theme::superficie(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Impresora");
            ui.add_space(4.0);
            ui.add_enabled_ui(!ocupado, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let etiqueta = etiqueta_impresora(self.impresora.as_deref(), impresoras);
                    egui::ComboBox::from_id_salt("impresion_selector_impresora")
                        .width((ui.available_width() - 120.0).clamp(200.0, 380.0))
                        .selected_text(etiqueta)
                        .show_ui(ui, |ui| {
                            let etiqueta_sistema =
                                etiqueta_sistema(impresoras.predeterminada_sistema());
                            ui.selectable_value(&mut self.impresora, None, etiqueta_sistema);
                            if let Some(elegida) = self.impresora.clone()
                                && impresoras.cargado()
                                && !impresoras.existe(&elegida)
                            {
                                ui.selectable_value(
                                    &mut self.impresora,
                                    Some(elegida.clone()),
                                    format!("{elegida} (no disponible)"),
                                );
                            }
                            for impresora in impresoras.lista() {
                                let texto = if impresora.predeterminada {
                                    format!("{} · del sistema", impresora.nombre)
                                } else {
                                    impresora.nombre.clone()
                                };
                                ui.selectable_value(
                                    &mut self.impresora,
                                    Some(impresora.nombre.clone()),
                                    texto,
                                );
                            }
                        });
                    if ui
                        .add_enabled(!impresoras.cargando(), egui::Button::new("Actualizar"))
                        .clicked()
                    {
                        impresoras.recargar(ctx);
                    }
                });
            });

            if impresoras.cargando() {
                ui.colored_label(theme::texto_secundario(ui), "Buscando impresoras…");
            } else if let Some(error) = impresoras.error() {
                ui.colored_label(ui.visuals().warn_fg_color, error);
            } else if impresoras.cargado() && impresoras.lista().is_empty() {
                ui.colored_label(
                    theme::texto_secundario(ui),
                    "No se detectaron impresoras instaladas.",
                );
            }

            if let Some(elegida) = self.impresora.as_deref()
                && impresoras.cargado()
                && impresoras.error().is_none()
                && !impresoras.existe(elegida)
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "La impresora seleccionada no aparece disponible en este equipo.",
                );
            }

            let cambio_predeterminada =
                self.impresora.as_deref() != estado.configuracion.impresora_predeterminada();
            if ui
                .add_enabled(
                    !ocupado && cambio_predeterminada,
                    egui::Button::new("Guardar como predeterminada"),
                )
                .clicked()
            {
                match estado
                    .configuracion
                    .guardar_impresora_predeterminada(self.impresora.clone())
                {
                    Ok(()) => {
                        let nombre = self.impresora.as_deref().unwrap_or("Impresora del sistema");
                        estado.actividad.registrar_evento(
                            None,
                            Nivel::Info,
                            "impresion.predeterminada",
                            format!("Impresora predeterminada guardada: {nombre}"),
                            &[],
                        );
                        self.error = None;
                        self.aviso = Some(format!("Impresora predeterminada guardada: {nombre}."));
                    }
                    Err(error) => {
                        self.aviso = None;
                        self.error = Some(error);
                    }
                }
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
            ui.strong("Opciones del paquete");
            ui.add_space(4.0);
            ui.add_enabled_ui(!ocupado, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Copias:");
                    ui.add(egui::DragValue::new(&mut self.copias).range(1..=99));
                    ui.add_space(12.0);
                    ui.label("Impresión:");
                    egui::ComboBox::from_id_salt("impresion_modo_duplex")
                        .selected_text(self.modo_duplex.etiqueta())
                        .show_ui(ui, |ui| {
                            for modo in ModoDuplex::TODOS {
                                ui.selectable_value(&mut self.modo_duplex, modo, modo.etiqueta());
                            }
                        });
                });
                ui.checkbox(
                    &mut self.pagina_blanco_una_cara,
                    "Agregar página en blanco en archivos de una cara (CP/QP)",
                );
            });
        });
    }

    fn mostrar_archivos(&mut self, ui: &mut egui::Ui, iconos: &Iconos, ocupado: bool) {
        theme::superficie(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong("Archivos PDF");
                if !self.archivos.is_empty() {
                    if ui
                        .add_enabled(
                            !ocupado,
                            egui::Button::new("Seleccionar todos").frame(false),
                        )
                        .clicked()
                    {
                        for archivo in &mut self.archivos {
                            archivo.marcado = true;
                        }
                    }
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Quitar selección").frame(false))
                        .clicked()
                    {
                        for archivo in &mut self.archivos {
                            archivo.marcado = false;
                        }
                    }
                    if ui
                        .add_enabled(!ocupado, egui::Button::new("Limpiar").frame(false))
                        .clicked()
                    {
                        self.archivos.clear();
                        self.analisis = None;
                        self.resultado = None;
                    }
                }
            });

            if self.archivos.is_empty() {
                ui.colored_label(
                    theme::texto_secundario(ui),
                    "Todavía no hay archivos PDF seleccionados.",
                );
                return;
            }

            let rutas_marcadas: Vec<_> = self
                .archivos
                .iter()
                .filter(|archivo| archivo.marcado)
                .map(|archivo| archivo.ruta.as_path())
                .collect();
            if let Some(paquete) = printing::nombre_paquete_pdf(&rutas_marcadas) {
                ui.colored_label(
                    theme::texto_secundario(ui),
                    format!("Paquete previsto: {paquete}"),
                );
            }
            if self.analisis.is_some() {
                ui.colored_label(theme::texto_secundario(ui), "Analizando reglas CP/QP…");
            }

            let total = self.archivos.len();
            let mut mover: Option<(usize, usize)> = None;
            let mut quitar: Option<usize> = None;

            for (indice, archivo) in self.archivos.iter_mut().enumerate() {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let nombre = archivo.nombre().into_owned();
                    let ruta = archivo.ruta.display().to_string();
                    ui.vertical(|ui| {
                        ui.add_enabled(
                            !ocupado,
                            egui::Checkbox::new(&mut archivo.marcado, &nombre),
                        )
                        .on_hover_text(ruta);
                        if let Some(analisis) = &archivo.analisis {
                            let color = if analisis.error.is_some() {
                                ui.visuals().warn_fg_color
                            } else {
                                theme::texto_secundario(ui)
                            };
                            ui.colored_label(color, format!("    {}", analisis.resumen()));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if boton_icono(ui, &iconos.cerrar, !ocupado, "Quitar").clicked() {
                            quitar = Some(indice);
                        }
                        if boton_icono(ui, &iconos.bajar, !ocupado && indice + 1 < total, "Bajar")
                            .clicked()
                        {
                            mover = Some((indice, indice + 1));
                        }
                        if boton_icono(ui, &iconos.subir, !ocupado && indice > 0, "Subir").clicked()
                        {
                            mover = Some((indice, indice - 1));
                        }
                        ui.add_enabled_ui(!ocupado, |ui| {
                            egui::ComboBox::from_id_salt(("impresion_modo_archivo", indice))
                                .width(155.0)
                                .selected_text(archivo.modo.etiqueta())
                                .show_ui(ui, |ui| {
                                    for modo in ModoPagina::TODOS {
                                        ui.selectable_value(
                                            &mut archivo.modo,
                                            modo,
                                            modo.etiqueta(),
                                        );
                                    }
                                });
                        });
                    });
                });
            }

            if let Some((desde, hacia)) = mover {
                self.archivos.swap(desde, hacia);
            }
            if let Some(indice) = quitar {
                self.archivos.remove(indice);
            }
        });
    }

    fn mostrar_resultado(&mut self, ui: &mut egui::Ui, resultado: &ResultadoImpresion) {
        theme::superficie(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let nombre = resultado
                .ruta_pdf
                .file_name()
                .unwrap_or(resultado.ruta_pdf.as_os_str())
                .to_string_lossy();
            let detalle_blancas = if resultado.paginas_blanco == 0 {
                String::new()
            } else if resultado.paginas_blanco == 1 {
                " · 1 en blanco".to_owned()
            } else {
                format!(" · {} en blanco", resultado.paginas_blanco)
            };
            ui.horizontal_wrapped(|ui| {
                if resultado.error_impresion.is_some() {
                    ui.colored_label(ui.visuals().warn_fg_color, "PDF generado");
                } else {
                    ui.colored_label(theme::exito(ui), "Listo");
                }
                ui.label(format!(
                    "{nombre} ({} páginas{detalle_blancas})",
                    resultado.paginas_totales
                ))
                .on_hover_text(resultado.ruta_pdf.display().to_string());
                if ui
                    .link("Abrir PDF")
                    .on_hover_text(resultado.ruta_pdf.display().to_string())
                    .clicked()
                    && let Err(error) = open::that_detached(&resultado.ruta_pdf)
                {
                    self.error = Some(format!("No se pudo abrir el PDF: {error}"));
                }
            });
            if let Some(destino) = &resultado.enviado_a {
                ui.colored_label(theme::exito(ui), format!("Enviado a: {destino}"));
            }
            if let Some(error) = &resultado.error_impresion {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    }

    fn cargar_archivos(&mut self, ctx: &egui::Context, rutas: Vec<PathBuf>) {
        self.error = None;
        self.aviso = None;
        self.resultado = None;
        self.analisis = None;
        if rutas.is_empty() {
            self.archivos.clear();
            self.error = Some("No se encontraron archivos PDF en la selección.".into());
            return;
        }
        self.archivos = rutas.iter().cloned().map(ArchivoPdf::nuevo).collect();
        let (emisor, receptor) = mpsc::channel();
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("analizar-pdf".into())
            .spawn(move || {
                for ruta in rutas {
                    let analisis = printing::analizar_pdf(&ruta);
                    if emisor
                        .send(EventoAnalisis::Resultado(ruta, analisis))
                        .is_err()
                    {
                        return;
                    }
                    ctx.request_repaint();
                }
                let _ = emisor.send(EventoAnalisis::Fin);
                ctx.request_repaint();
            })
            .is_ok()
        {
            self.analisis = Some(receptor);
        }
    }

    fn iniciar(&mut self, ctx: &egui::Context, estado: &mut AppState, enviar_impresora: bool) {
        let seleccionados: Vec<_> = self
            .archivos
            .iter()
            .filter(|archivo| archivo.marcado)
            .map(|archivo| (archivo.ruta.clone(), archivo.modo))
            .collect();
        if seleccionados.is_empty() {
            return;
        }
        let refs: Vec<_> = seleccionados
            .iter()
            .map(|(ruta, _)| ruta.as_path())
            .collect();
        let Some(salida) = printing::ruta_paquete_pdf(&refs) else {
            self.error = Some("No se pudo determinar la ruta del PDF fusionado.".into());
            return;
        };

        let solicitud = SolicitudImpresion {
            archivos: seleccionados,
            salida,
            impresora: self.impresora.clone(),
            copias: self.copias,
            modo_duplex: self.modo_duplex,
            pagina_blanco_una_cara: self.pagina_blanco_una_cara,
            enviar_impresora,
        };
        let cantidad = solicitud.archivos.len();
        let accion = if enviar_impresora {
            "imprimiendo"
        } else {
            "fusionando"
        };
        self.error = None;
        self.aviso = None;
        self.resultado = None;

        let (emisor, receptor) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("imprimir-devices".into())
            .spawn(move || {
                let _ = emisor.send(printing::procesar_paquete(&solicitud));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.trabajo = Some(receptor);
                estado.actividad.registrar_evento(
                    None,
                    Nivel::Info,
                    "impresion.inicio",
                    format!("Procesando {cantidad} PDF(s) ({accion})"),
                    &[],
                );
            }
            Err(error) => {
                self.error = Some(format!("No se pudo iniciar la impresión: {error}"));
            }
        }
    }

    fn recibir_analisis(&mut self) {
        let Some(receptor) = &self.analisis else {
            return;
        };
        loop {
            match receptor.try_recv() {
                Ok(EventoAnalisis::Resultado(ruta, analisis)) => {
                    if let Some(archivo) = self.archivos.iter_mut().find(|a| a.ruta == ruta) {
                        archivo.analisis = Some(analisis);
                    }
                }
                Ok(EventoAnalisis::Fin) | Err(TryRecvError::Disconnected) => {
                    self.analisis = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }

    fn recibir_trabajo(&mut self, estado: &mut AppState) {
        let Some(receptor) = &self.trabajo else {
            return;
        };
        match receptor.try_recv() {
            Ok(Ok(resultado)) => {
                let nivel = if resultado.error_impresion.is_some() {
                    Nivel::Aviso
                } else {
                    Nivel::Exito
                };
                let detalle = match (&resultado.enviado_a, &resultado.error_impresion) {
                    (Some(destino), _) => format!(
                        "Paquete enviado a {destino} ({} págs.)",
                        resultado.paginas_totales
                    ),
                    (None, Some(error)) => format!("PDF fusionado, error al imprimir: {error}"),
                    (None, None) => format!(
                        "PDF fusionado guardado ({} págs.)",
                        resultado.paginas_totales
                    ),
                };
                estado
                    .actividad
                    .registrar_evento(None, nivel, "impresion.fin", detalle, &[]);
                self.resultado = Some(resultado);
                self.trabajo = None;
            }
            Ok(Err(error)) => {
                estado.actividad.registrar_evento(
                    None,
                    Nivel::Error,
                    "impresion.error",
                    "Error al procesar paquete PDF",
                    &[("detalle", &error)],
                );
                self.error = Some(error);
                self.trabajo = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.error = Some("El proceso de impresión se interrumpió.".into());
                self.trabajo = None;
            }
        }
    }
}

fn boton_icono(
    ui: &mut egui::Ui,
    textura: &egui::TextureHandle,
    habilitado: bool,
    descripcion: &str,
) -> egui::Response {
    let color = if habilitado {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.add_enabled(
        habilitado,
        egui::Button::image(icons::imagen(textura, 14.0, color)).min_size(egui::vec2(26.0, 26.0)),
    )
    .on_hover_text(descripcion)
}

pub fn etiqueta_sistema(predeterminada_sistema: Option<&str>) -> String {
    match predeterminada_sistema {
        Some(nombre) => format!("Impresora del sistema ({nombre})"),
        None => "Impresora del sistema".into(),
    }
}

pub fn etiqueta_impresora(elegida: Option<&str>, impresoras: &CargadorImpresoras) -> String {
    match elegida {
        None => etiqueta_sistema(impresoras.predeterminada_sistema()),
        Some(nombre) if impresoras.cargado() && !impresoras.existe(nombre) => {
            format!("{nombre} (no disponible)")
        }
        Some(nombre) => nombre.to_owned(),
    }
}
