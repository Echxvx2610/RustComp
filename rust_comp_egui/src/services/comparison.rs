use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

use core_lib::bom_check::{ComparacionPreparada, TipoComparacion, preparar_comparacion, save_csv};
use eframe::egui;

use crate::{
    services::activity::{Actividad, Nivel, Operacion},
    state::{AppState, Tab},
};

#[derive(Default)]
pub struct Comparador {
    etapa: Etapa,
    resultado: Option<Aviso>,
}

#[derive(Default)]
enum Etapa {
    #[default]
    Libre,
    Preparando(Trabajo<Pendiente>),
    Revisando(Pendiente),
    Comparando(Trabajo<Resultado>),
}

struct Trabajo<T> {
    operacion: Operacion,
    receptor: Receiver<Result<T, String>>,
}

struct Pendiente {
    operacion: Operacion,
    rutas: [PathBuf; 2],
    preparada: ComparacionPreparada,
}

struct Resultado {
    tab: Tab,
    diferencias: usize,
    informe: Option<Informe>,
}

struct Informe {
    ruta: PathBuf,
    error_apertura: Option<String>,
}

pub struct Aviso {
    pub titulo: &'static str,
    pub mensaje: String,
    pub ruta: Option<PathBuf>,
}

impl Comparador {
    pub fn ocupado(&self) -> bool {
        !matches!(self.etapa, Etapa::Libre) || self.resultado.is_some()
    }

    pub fn progreso(&self, tab: Tab) -> Option<&'static str> {
        match &self.etapa {
            Etapa::Preparando(trabajo) if trabajo.operacion.tab == tab => {
                Some("Revisando los archivos…")
            }
            Etapa::Comparando(trabajo) if trabajo.operacion.tab == tab => {
                Some("Comparando archivos…")
            }
            _ => None,
        }
    }

    pub fn advertencias(&self) -> Option<(Tab, &[core_lib::bom_check::FilaAdvertencia])> {
        if let Etapa::Revisando(pendiente) = &self.etapa {
            Some((pendiente.operacion.tab, &pendiente.preparada.advertencias))
        } else {
            None
        }
    }

    pub fn resultado(&self) -> Option<&Aviso> {
        self.resultado.as_ref()
    }

    pub fn cerrar_resultado(&mut self) {
        self.resultado = None;
    }

    pub fn iniciar(&mut self, ctx: &egui::Context, estado: &mut AppState, tab: Tab) {
        let tipo = match tab {
            Tab::Flexa => TipoComparacion::Flexa,
            Tab::Nexim => TipoComparacion::Nexxim,
            Tab::Bom => TipoComparacion::Bom,
        };
        let comparacion = &mut estado.comparaciones[tab.indice()];
        if self.ocupado() || !comparacion.archivos_validos(tab) {
            return;
        }
        let [Some(bom), Some(destino)] = &comparacion.archivos else {
            return;
        };
        let rutas = [bom.ruta.clone(), destino.ruta.clone()];
        comparacion.errores.clear();
        let operacion = estado.actividad.operacion(tab);
        let [rol_bom, rol_destino] = tab.archivos();
        estado.actividad.registrar_operacion(
            operacion,
            Nivel::Info,
            "comparacion.inicio",
            "Comparación iniciada",
            &[
                (
                    if tab == Tab::Bom {
                        "bom_anterior"
                    } else {
                        "bom"
                    },
                    &nombre_archivo(&rutas[0]),
                ),
                (
                    if tab == Tab::Bom {
                        "bom_reciente"
                    } else {
                        "placement"
                    },
                    &nombre_archivo(&rutas[1]),
                ),
                ("rol_1", rol_bom),
                ("rol_2", rol_destino),
            ],
        );
        match trabajo(ctx, operacion, move || {
            let preparada =
                preparar_comparacion(ruta_texto(&rutas[0])?, ruta_texto(&rutas[1])?, tipo)
                    .map_err(|error| error.to_string())?;
            Ok(Pendiente {
                operacion,
                rutas,
                preparada,
            })
        }) {
            Ok(trabajo) => self.etapa = Etapa::Preparando(trabajo),
            Err(error) => self.error(&mut estado.actividad, operacion, "inicio", error),
        }
    }

    pub fn actualizar(&mut self, ctx: &egui::Context, estado: &mut AppState) {
        match &self.etapa {
            Etapa::Preparando(trabajo) => {
                let operacion = trabajo.operacion;
                match trabajo.recibir() {
                    Some(Ok(pendiente)) if pendiente.preparada.advertencias.is_empty() => {
                        self.ejecutar(ctx, &mut estado.actividad, pendiente);
                    }
                    Some(Ok(pendiente)) => {
                        let cantidad = pendiente.preparada.advertencias.len();
                        let mut motivos = BTreeMap::new();
                        for fila in &pendiente.preparada.advertencias {
                            *motivos.entry(fila[5].as_str()).or_insert(0_usize) += 1;
                        }
                        let resumen = motivos
                            .into_iter()
                            .map(|(motivo, total)| format!("{motivo}: {total}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        estado.actividad.registrar_operacion(
                            operacion,
                            Nivel::Aviso,
                            "comparacion.advertencias",
                            format!("{cantidad} fila(s) requieren revisión"),
                            &[("filas", &cantidad.to_string()), ("motivos", &resumen)],
                        );
                        estado.actividad.registrar_filas_advertencia(
                            operacion,
                            &nombre_archivo(&pendiente.rutas[1]),
                            &pendiente.preparada.advertencias,
                        );
                        self.etapa = Etapa::Revisando(pendiente);
                    }
                    Some(Err(error)) => {
                        self.error(&mut estado.actividad, operacion, "preparacion", error)
                    }
                    None => {}
                }
            }
            Etapa::Comparando(trabajo) => {
                let operacion = trabajo.operacion;
                match trabajo.recibir() {
                    Some(Ok(resultado)) => {
                        self.etapa = Etapa::Libre;
                        estado.comparaciones[operacion.tab.indice()] = Default::default();
                        let total = resultado.diferencias.to_string();
                        let duracion = operacion.duracion_ms();
                        let mut datos = vec![
                            ("diferencias", total.as_str()),
                            ("duracion_ms", duracion.as_str()),
                        ];
                        let nombre_csv;
                        let detalle = if let Some(informe) = &resultado.informe {
                            nombre_csv = nombre_archivo(&informe.ruta);
                            datos.push(("csv", &nombre_csv));
                            format!("{total} diferencia(s) · CSV guardado")
                        } else {
                            "Comparación terminada sin diferencias".to_owned()
                        };
                        estado.actividad.registrar_operacion(
                            operacion,
                            Nivel::Exito,
                            "comparacion.resultado",
                            detalle,
                            &datos,
                        );
                        if let Some(informe) = resultado
                            .informe
                            .as_ref()
                            .filter(|informe| informe.error_apertura.is_some())
                        {
                            estado.actividad.registrar_operacion(
                                operacion,
                                Nivel::Aviso,
                                "comparacion.csv_apertura",
                                "El CSV no se pudo abrir automáticamente",
                                &[("csv", &nombre_archivo(&informe.ruta))],
                            );
                        }
                        self.resultado = Some(resultado.into());
                    }
                    Some(Err(error)) => {
                        self.error(&mut estado.actividad, operacion, "ejecucion", error)
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    pub fn confirmar(&mut self, ctx: &egui::Context, actividad: &mut Actividad, continuar: bool) {
        if !matches!(self.etapa, Etapa::Revisando(_)) {
            return;
        }
        let Etapa::Revisando(pendiente) = std::mem::take(&mut self.etapa) else {
            return;
        };
        if continuar {
            actividad.registrar_operacion(
                pendiente.operacion,
                Nivel::Info,
                "comparacion.continuar",
                "Se aceptaron las advertencias",
                &[],
            );
            self.ejecutar(ctx, actividad, pendiente);
        } else {
            actividad.registrar_operacion(
                pendiente.operacion,
                Nivel::Info,
                "comparacion.cancelacion",
                "Comparación cancelada",
                &[("duracion_ms", &pendiente.operacion.duracion_ms())],
            );
            self.resultado = Some(Aviso {
                titulo: "Comparación cancelada",
                mensaje: "No se realizó la comparación. Los archivos siguen seleccionados.".into(),
                ruta: None,
            });
        }
        ctx.request_repaint();
    }

    fn ejecutar(&mut self, ctx: &egui::Context, actividad: &mut Actividad, pendiente: Pendiente) {
        let operacion = pendiente.operacion;
        match trabajo(ctx, operacion, move || {
            let mut resultado = comparar_y_exportar(pendiente)?;
            if let Some(informe) = &mut resultado.informe {
                informe.error_apertura = open::that(&informe.ruta)
                    .err()
                    .map(|error| error.to_string());
            }
            Ok(resultado)
        }) {
            Ok(trabajo) => self.etapa = Etapa::Comparando(trabajo),
            Err(error) => self.error(actividad, operacion, "inicio_ejecucion", error),
        }
    }

    fn error(
        &mut self,
        actividad: &mut Actividad,
        operacion: Operacion,
        fase: &str,
        error: String,
    ) {
        actividad.registrar_operacion(
            operacion,
            Nivel::Error,
            "comparacion.error",
            "No se pudo completar la comparación",
            &[("fase", fase), ("duracion_ms", &operacion.duracion_ms())],
        );
        self.etapa = Etapa::Libre;
        self.resultado = Some(Aviso {
            titulo: "Error de comparación",
            mensaje: format!("{}: {error}", operacion.tab.titulo()),
            ruta: None,
        });
    }
}

impl<T> Trabajo<T> {
    fn recibir(&self) -> Option<Result<T, String>> {
        match self.receptor.try_recv() {
            Ok(resultado) => Some(resultado),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("El proceso de comparación se interrumpió.".into()))
            }
        }
    }
}

fn trabajo<T: Send + 'static>(
    ctx: &egui::Context,
    operacion: Operacion,
    tarea: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Trabajo<T>, String> {
    let (emisor, receptor) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("comparar-archivos".into())
        .spawn(move || {
            let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(tarea))
                .unwrap_or_else(|_| {
                    Err("El motor encontró un error inesperado al procesar los archivos.".into())
                });
            let _ = emisor.send(resultado);
            ctx.request_repaint();
        })
        .map_err(|error| format!("No se pudo iniciar la comparación: {error}"))?;
    Ok(Trabajo {
        operacion,
        receptor,
    })
}

fn nombre_archivo(ruta: &Path) -> String {
    ruta.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn ruta_texto(ruta: &Path) -> Result<&str, String> {
    ruta.to_str().ok_or_else(|| {
        format!(
            "La ruta no se puede representar como texto: {}",
            ruta.display()
        )
    })
}

fn ruta_informe(tab: Tab, bom: &Path, destino: &Path) -> PathBuf {
    if tab == Tab::Bom {
        let nombre = destino.with_extension("csv");
        return bom.with_file_name(nombre.file_name().unwrap_or_default());
    }
    let base = destino
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace("-PLMT", "")
        .replace("_PLMT", "")
        .replace(" PLMT", "");
    bom.with_file_name(format!("{base}.csv"))
}

fn comparar_y_exportar(pendiente: Pendiente) -> Result<Resultado, String> {
    let mut resultado = pendiente
        .preparada
        .comparar()
        .map_err(|error| error.to_string())?;
    let diferencias = resultado.diferencias.height();
    if diferencias == 0 {
        return Ok(Resultado {
            tab: pendiente.operacion.tab,
            diferencias,
            informe: None,
        });
    }
    let [bom, destino] = &pendiente.rutas;
    let ruta = ruta_informe(pendiente.operacion.tab, bom, destino);
    save_csv(&mut resultado.diferencias, ruta_texto(&ruta)?).map_err(|error| {
        format!(
            "Se encontraron {diferencias} diferencia(s), pero no se pudo guardar el CSV:\n{error}"
        )
    })?;
    Ok(Resultado {
        tab: pendiente.operacion.tab,
        diferencias,
        informe: Some(Informe {
            ruta,
            error_apertura: None,
        }),
    })
}

impl From<Resultado> for Aviso {
    fn from(resultado: Resultado) -> Self {
        match resultado.informe {
            Some(informe) => {
                let mut mensaje = format!(
                    "Se encontraron {} diferencia(s). El CSV se guardó junto al {}.",
                    resultado.diferencias,
                    if resultado.tab == Tab::Bom {
                        "BOM anterior"
                    } else {
                        "BOM"
                    }
                );
                if let Some(error) = informe.error_apertura {
                    mensaje.push_str(&format!("\nNo se pudo abrir automáticamente: {error}"));
                }
                Self {
                    titulo: "Diferencias encontradas",
                    mensaje,
                    ruta: Some(informe.ruta),
                }
            }
            None => Self {
                titulo: "Comparación exitosa",
                mensaje: if resultado.tab == Tab::Bom {
                    "No se encontraron diferencias entre las revisiones de BOM."
                } else {
                    "No se encontraron diferencias entre el BOM y el placement."
                }
                .into(),
                ruta: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exporta_las_diferencias_bom_al_directorio_de_la_revision_anterior() {
        let temporal = tempfile::tempdir().unwrap();
        let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src/data");
        let anterior = temporal.path().join("anterior.xlsx");
        std::fs::copy(datos.join("31179-1D-BOM.xlsx"), &anterior).unwrap();
        let reciente = datos.join("31945-1A-BOM.xlsx");
        let preparada = preparar_comparacion(
            ruta_texto(&anterior).unwrap(),
            ruta_texto(&reciente).unwrap(),
            TipoComparacion::Bom,
        )
        .unwrap();
        assert!(preparada.advertencias.is_empty());

        let resultado = comparar_y_exportar(Pendiente {
            operacion: Actividad::default().operacion(Tab::Bom),
            rutas: [anterior, reciente],
            preparada,
        })
        .unwrap();
        assert!(resultado.diferencias > 0);
        let informe = resultado.informe.unwrap();
        assert_eq!(informe.ruta, temporal.path().join("31945-1A-BOM.csv"));
        let csv = std::fs::read_to_string(informe.ruta).unwrap();
        assert!(csv.starts_with("Operation,Part Number,Reference,Comparacion"));
        assert!(csv.contains("Solo en BOM anterior"));
        assert!(csv.contains("Solo en BOM reciente"));
    }

    #[test]
    fn cancelar_las_advertencias_descarta_la_comparacion_preparada() {
        let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src/data");
        let rutas = [
            datos.join("31179-1D-BOM.xlsx"),
            datos.join("31179-1D-PLMT.xlsx"),
        ];
        let mut preparada = preparar_comparacion(
            ruta_texto(&rutas[0]).unwrap(),
            ruta_texto(&rutas[1]).unwrap(),
            TipoComparacion::Flexa,
        )
        .unwrap();
        preparada
            .advertencias
            .push(std::array::from_fn(|_| "Aviso de prueba".into()));
        let cantidad = preparada.advertencias.len();

        let ctx = egui::Context::default();
        let mut comparador = Comparador::default();
        let mut estado = AppState::default();
        let operacion = estado.actividad.operacion(Tab::Flexa);
        let (emisor, receptor) = mpsc::channel();
        assert!(
            emisor
                .send(Ok(Pendiente {
                    operacion,
                    rutas,
                    preparada
                }))
                .is_ok()
        );
        comparador.etapa = Etapa::Preparando(Trabajo {
            operacion,
            receptor,
        });
        comparador.actualizar(&ctx, &mut estado);
        assert_eq!(comparador.advertencias().unwrap().1.len(), cantidad);

        comparador.confirmar(&ctx, &mut estado.actividad, false);
        assert_eq!(
            estado.actividad.recientes.front().unwrap().detalle,
            "Comparación cancelada",
        );
        assert!(matches!(comparador.etapa, Etapa::Libre));
        assert_eq!(
            comparador.resultado().unwrap().titulo,
            "Comparación cancelada"
        );
    }
}
