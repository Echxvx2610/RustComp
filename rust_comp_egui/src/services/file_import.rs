use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

use calamine::{Data, Reader, Xlsx, open_workbook};
use core_lib::bom_check::ENCABEZADOS_REVISION_BOM;
use eframe::egui;

use crate::{
    services::activity::{Nivel, Operacion},
    state::{AppState, Tab},
};

const BOM_PLACEMENT: [&str; 2] = ["Level", "Description"];
const PLACEMENT: [&str; 7] = [
    "Ref.",
    "Board",
    "Part Number",
    "Skip",
    "Assign",
    "Pos X",
    "Pos Y",
];

#[derive(Debug, PartialEq, Eq)]
struct Compatibilidad {
    bom: bool,
    revision_bom: bool,
    placement: bool,
}

impl Compatibilidad {
    fn detectar(tiene: impl Fn(&str) -> bool) -> Self {
        let revision_bom = ENCABEZADOS_REVISION_BOM.into_iter().all(&tiene);
        Self {
            bom: revision_bom && BOM_PLACEMENT.into_iter().all(&tiene),
            revision_bom,
            placement: PLACEMENT.into_iter().all(tiene),
        }
    }
}

pub struct Archivo {
    pub ruta: PathBuf,
    identidad: PathBuf,
    compatibilidad: Compatibilidad,
}

impl Archivo {
    pub fn nombre(&self) -> String {
        nombre(&self.ruta)
    }

    pub fn admite(&self, tab: Tab, campo: usize) -> bool {
        if tab == Tab::Bom {
            self.compatibilidad.revision_bom
        } else if campo == 0 {
            self.compatibilidad.bom
        } else {
            self.compatibilidad.placement
        }
    }
}

fn nombre(ruta: &Path) -> String {
    ruta.file_name()
        .unwrap_or(ruta.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug)]
struct Rechazo {
    nombre: String,
    motivo: &'static str,
    detalle: String,
}

fn inspeccionar(ruta: PathBuf) -> Result<Archivo, Rechazo> {
    let resultado = || -> Result<_, (&'static str, String)> {
        if !ruta
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
        {
            return Err(("extension", "Selecciona un archivo .xlsx.".into()));
        }
        let identidad = ruta
            .canonicalize()
            .map_err(|error| ("acceso", format!("No se pudo acceder al archivo: {error}")))?;
        let mut libro: Xlsx<_> = open_workbook(&identidad)
            .map_err(|error| ("lectura", format!("No se pudo abrir el Excel: {error}")))?;
        let hoja = libro
            .worksheet_range_at(0)
            .ok_or_else(|| ("sin_hojas", "El Excel no contiene hojas.".into()))?
            .map_err(|error| {
                (
                    "lectura",
                    format!("No se pudo leer la primera hoja: {error}"),
                )
            })?;
        let encabezados = hoja
            .rows()
            .next()
            .ok_or_else(|| ("hoja_vacia", "La primera hoja está vacía.".into()))?;
        let compatibilidad = Compatibilidad::detectar(|requerido| {
            encabezados
                .iter()
                .any(|celda| matches!(celda, Data::String(texto) if texto == requerido))
        });
        if !compatibilidad.revision_bom && !compatibilidad.placement {
            return Err((
                "encabezados",
                "La primera hoja no tiene los encabezados requeridos para un BOM o placement."
                    .into(),
            ));
        }
        Ok(Archivo {
            ruta: ruta.clone(),
            identidad,
            compatibilidad,
        })
    };
    resultado().map_err(|(motivo, detalle)| Rechazo {
        nombre: nombre(&ruta),
        motivo,
        detalle,
    })
}

#[derive(Clone, Copy)]
pub enum OrigenImportacion {
    Selector,
    Arrastre,
}

impl OrigenImportacion {
    fn codigo(self) -> &'static str {
        match self {
            Self::Selector => "selector",
            Self::Arrastre => "arrastre",
        }
    }
}

#[derive(Default)]
pub struct Importador {
    trabajo: Option<Inspeccion>,
    lote: Option<Operacion>,
    cola: VecDeque<(Operacion, Option<usize>, Archivo)>,
    decision: Option<Decision>,
}

type Resultados = Vec<Result<Archivo, Rechazo>>;

struct Inspeccion {
    operacion: Operacion,
    campo: Option<usize>,
    recepcion: Receiver<Resultados>,
}

struct Decision {
    operacion: Operacion,
    archivo: Archivo,
    campos: Vec<usize>,
    reemplazar: Option<usize>,
}

impl Importador {
    pub fn ocupado(&self) -> bool {
        self.trabajo.is_some() || !self.cola.is_empty() || self.decision.is_some()
    }

    pub fn inspeccionando(&self, tab: Tab) -> bool {
        self.trabajo
            .as_ref()
            .is_some_and(|trabajo| trabajo.operacion.tab == tab)
    }

    pub fn iniciar(
        &mut self,
        ctx: &egui::Context,
        estado: &mut AppState,
        campo: Option<usize>,
        rutas: Vec<PathBuf>,
        origen: OrigenImportacion,
    ) {
        if self.ocupado() || rutas.is_empty() {
            return;
        }
        let tab = estado.tab;
        let cantidad = rutas.len();
        let operacion = estado.actividad.operacion(tab);
        estado.actividad.registrar_operacion(
            operacion,
            Nivel::Info,
            "importacion.inicio",
            format!("Validando {cantidad} archivo(s) Excel"),
            &[
                ("origen", origen.codigo()),
                ("archivos", &cantidad.to_string()),
            ],
        );
        estado.comparaciones[tab.indice()].errores.clear();
        let (envio, recepcion) = mpsc::channel();
        let ctx = ctx.clone();
        let trabajo = std::thread::Builder::new()
            .name("importar-excel".into())
            .spawn(move || {
                let resultados =
                    std::panic::catch_unwind(|| rutas.into_iter().map(inspeccionar).collect())
                        .unwrap_or_else(|_| {
                            vec![Err(Rechazo {
                                nombre: String::new(),
                                motivo: "error_inesperado",
                                detalle:
                                    "Ocurrió un error inesperado al inspeccionar los archivos."
                                        .into(),
                            })]
                        });
                let _ = envio.send(resultados);
                ctx.request_repaint();
            });
        match trabajo {
            Ok(_) => {
                self.lote = Some(operacion);
                self.trabajo = Some(Inspeccion {
                    operacion,
                    campo,
                    recepcion,
                })
            }
            Err(error) => {
                estado.actividad.registrar_operacion(
                    operacion,
                    Nivel::Error,
                    "importacion.error",
                    "No se pudo iniciar la importación",
                    &[("fase", "inicio")],
                );
                estado.comparaciones[tab.indice()]
                    .errores
                    .push(format!("No se pudo iniciar la importación: {error}"));
            }
        }
    }

    pub fn actualizar(&mut self, estado: &mut AppState) {
        if let Some(trabajo) = &self.trabajo {
            let comparacion = &mut estado.comparaciones[trabajo.operacion.tab.indice()];
            match trabajo.recepcion.try_recv() {
                Ok(resultados) => {
                    for resultado in resultados {
                        match resultado {
                            Ok(archivo) => {
                                self.cola
                                    .push_back((trabajo.operacion, trabajo.campo, archivo))
                            }
                            Err(error) => {
                                estado.actividad.registrar_operacion(
                                    trabajo.operacion,
                                    Nivel::Aviso,
                                    "importacion.rechazo",
                                    "Archivo rechazado durante la validación",
                                    &[("archivo", &error.nombre), ("motivo", error.motivo)],
                                );
                                let detalle = if error.nombre.is_empty() {
                                    error.detalle
                                } else {
                                    format!("{}: {}", error.nombre, error.detalle)
                                };
                                comparacion.errores.push(detalle);
                            }
                        }
                    }
                    self.trabajo = None;
                }
                Err(TryRecvError::Disconnected) => {
                    estado.actividad.registrar_operacion(
                        trabajo.operacion,
                        Nivel::Error,
                        "importacion.error",
                        "Inspección de archivos interrumpida",
                        &[("fase", "inspeccion")],
                    );
                    comparacion
                        .errores
                        .push("La inspección se interrumpió.".into());
                    self.trabajo = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        while self.decision.is_none() {
            let Some((operacion, campo, archivo)) = self.cola.pop_front() else {
                break;
            };
            let tab = operacion.tab;
            let comparacion = &mut estado.comparaciones[tab.indice()];
            if comparacion
                .archivos
                .iter()
                .flatten()
                .any(|seleccionado| seleccionado.identidad == archivo.identidad)
            {
                estado.actividad.registrar_operacion(
                    operacion,
                    Nivel::Aviso,
                    "importacion.rechazo",
                    "Archivo duplicado descartado",
                    &[("archivo", &archivo.nombre()), ("motivo", "duplicado")],
                );
                comparacion.errores.push(format!(
                    "{}: el archivo ya está seleccionado.",
                    archivo.nombre()
                ));
                continue;
            }
            let campos: Vec<_> = (0..2)
                .filter(|&indice| {
                    campo.is_none_or(|campo| indice == campo) && archivo.admite(tab, indice)
                })
                .collect();
            match campos.as_slice() {
                [] => {
                    let destino = campo.map_or(tab.titulo(), |indice| tab.archivos()[indice]);
                    estado.actividad.registrar_operacion(
                        operacion,
                        Nivel::Aviso,
                        "importacion.rechazo",
                        format!("Archivo incompatible con {destino}"),
                        &[
                            ("archivo", &archivo.nombre()),
                            ("motivo", "rol_incompatible"),
                            ("destino", destino),
                        ],
                    );
                    comparacion.errores.push(format!(
                        "{}: el archivo no es compatible con {destino}.",
                        archivo.nombre()
                    ));
                }
                &[indice] if comparacion.archivos[indice].is_none() => {
                    let rol = tab.archivos()[indice];
                    estado.actividad.registrar_operacion(
                        operacion,
                        Nivel::Exito,
                        "importacion.asignacion",
                        format!("{rol}: archivo reconocido"),
                        &[
                            ("archivo", &archivo.nombre()),
                            ("rol", rol),
                            ("asignacion", "automatica"),
                        ],
                    );
                    comparacion.archivos[indice] = Some(archivo);
                }
                _ => {
                    let reemplazar = match campos.as_slice() {
                        &[indice] => Some(indice),
                        _ => None,
                    };
                    estado.actividad.registrar_operacion(
                        operacion,
                        Nivel::Info,
                        "importacion.confirmacion",
                        "Importación pendiente de confirmación",
                        &[
                            ("archivo", &archivo.nombre()),
                            (
                                "motivo",
                                if reemplazar.is_some() {
                                    "reemplazo"
                                } else {
                                    "elegir_rol"
                                },
                            ),
                        ],
                    );
                    self.decision = Some(Decision {
                        operacion,
                        archivo,
                        campos,
                        reemplazar,
                    });
                }
            }
        }
        if !self.ocupado()
            && let Some(operacion) = self.lote.take()
        {
            estado.actividad.registrar_operacion(
                operacion,
                Nivel::Info,
                "importacion.fin",
                "Importación terminada",
                &[("duracion_ms", &operacion.duracion_ms())],
            );
        }
    }

    pub fn mostrar_dialogo(&mut self, ctx: &egui::Context, estado: &mut AppState) {
        let Some(mut decision) = self.decision.take() else {
            return;
        };
        let comparacion = &mut estado.comparaciones[decision.operacion.tab.indice()];
        let dialogo = egui::Modal::new(egui::Id::new("asignar_excel")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            if let Some(indice) = decision.reemplazar {
                ui.heading("Reemplazar archivo");
                if let Some(anterior) = &comparacion.archivos[indice] {
                    ui.label(format!(
                        "¿Reemplazar {} por {}?",
                        anterior.nombre(),
                        decision.archivo.nombre()
                    ));
                }
            } else {
                ui.heading("Asignar archivo");
                ui.label(decision.archivo.nombre());
            }
            ui.add_space(6.0);
            let mut accion = Accion::Esperar;
            ui.horizontal_wrapped(|ui| {
                if ui.button("Descartar").clicked() {
                    accion = Accion::Descartar;
                }
                if let Some(indice) = decision.reemplazar {
                    if ui.button("Reemplazar").clicked() {
                        accion = Accion::Asignar(indice);
                    }
                } else {
                    for &indice in &decision.campos {
                        if ui
                            .button(decision.operacion.tab.archivos()[indice])
                            .clicked()
                        {
                            accion = Accion::Elegir(indice);
                        }
                    }
                }
            });
            accion
        });
        match dialogo.inner {
            Accion::Asignar(indice) => {
                let rol = decision.operacion.tab.archivos()[indice];
                let anterior = comparacion.archivos[indice]
                    .as_ref()
                    .map_or_else(String::new, Archivo::nombre);
                estado.actividad.registrar_operacion(
                    decision.operacion,
                    Nivel::Exito,
                    "importacion.reemplazo",
                    format!("{rol}: archivo reemplazado"),
                    &[
                        ("archivo", &decision.archivo.nombre()),
                        ("anterior", &anterior),
                        ("rol", rol),
                    ],
                );
                comparacion.archivos[indice] = Some(decision.archivo);
            }
            Accion::Elegir(indice) if comparacion.archivos[indice].is_none() => {
                let rol = decision.operacion.tab.archivos()[indice];
                estado.actividad.registrar_operacion(
                    decision.operacion,
                    Nivel::Exito,
                    "importacion.asignacion",
                    format!("{rol}: archivo asignado"),
                    &[
                        ("archivo", &decision.archivo.nombre()),
                        ("rol", rol),
                        ("asignacion", "manual"),
                    ],
                );
                comparacion.archivos[indice] = Some(decision.archivo);
            }
            Accion::Elegir(indice) => {
                decision.reemplazar = Some(indice);
                self.decision = Some(decision);
            }
            Accion::Esperar if !dialogo.should_close() => self.decision = Some(decision),
            _ => estado.actividad.registrar_operacion(
                decision.operacion,
                Nivel::Info,
                "importacion.descartada",
                "Importación descartada",
                &[("archivo", &decision.archivo.nombre())],
            ),
        }
        if self.decision.is_none() {
            self.actualizar(estado);
            ctx.request_repaint();
        }
    }
}

enum Accion {
    Esperar,
    Descartar,
    Elegir(usize),
    Asignar(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exige_encabezados_exactos_y_ambas_coordenadas() {
        let encabezado_bom = |nombre: &str| {
            ENCABEZADOS_REVISION_BOM.contains(&nombre) || BOM_PLACEMENT.contains(&nombre)
        };
        assert!(Compatibilidad::detectar(encabezado_bom).bom);
        assert!(
            !Compatibilidad::detectar(|nombre| {
                encabezado_bom(nombre) && nombre != "Designators "
            })
            .bom
        );
        assert!(Compatibilidad::detectar(|nombre| PLACEMENT.contains(&nombre)).placement);
        assert!(
            !Compatibilidad::detectar(|nombre| PLACEMENT.contains(&nombre) && nombre != "Pos Y")
                .placement
        );
    }

    #[test]
    fn admite_un_bom_de_revision_con_los_tres_encabezados_del_motor() {
        let compatibilidad =
            Compatibilidad::detectar(|nombre| ENCABEZADOS_REVISION_BOM.contains(&nombre));
        assert!(compatibilidad.revision_bom);
        assert!(!compatibilidad.bom);
        assert!(!compatibilidad.placement);
    }

    #[test]
    fn clasifica_los_excel_de_referencia() {
        let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src/data");
        let bom = inspeccionar(datos.join("31179-1D-BOM.xlsx")).unwrap();
        let placement = inspeccionar(datos.join("31179-1D-PLMT.xlsx")).unwrap();
        for tab in [Tab::Flexa, Tab::Nexim] {
            assert!(bom.admite(tab, 0));
            assert!(placement.admite(tab, 1));
            assert!(!bom.admite(tab, 1));
            assert!(!placement.admite(tab, 0));
        }
    }

    #[test]
    fn procesa_flexa_en_segundo_plano_y_respeta_la_pestana_de_origen() {
        use crate::services::comparison::Comparador;
        use std::time::{Duration, Instant};

        let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src/data");
        let rutas = [
            datos.join("31179-1D-BOM.xlsx"),
            datos.join("31179-1D-PLMT.xlsx"),
        ];
        let mut estado = AppState::default();
        for tab in [Tab::Flexa, Tab::Nexim] {
            estado.comparaciones[tab.indice()].archivos =
                std::array::from_fn(|indice| Some(inspeccionar(rutas[indice].clone()).unwrap()));
        }
        let ctx = egui::Context::default();
        let mut comparador = Comparador::default();
        comparador.iniciar(&ctx, &mut estado, Tab::Flexa);
        estado.tab = Tab::Nexim;

        let limite = Instant::now() + Duration::from_secs(10);
        while comparador.resultado().is_none()
            && comparador.advertencias().is_none()
            && Instant::now() < limite
        {
            comparador.actualizar(&ctx, &mut estado);
            std::thread::sleep(Duration::from_millis(10));
        }

        if let Some((origen, avisos)) = comparador.advertencias() {
            assert_eq!(origen.titulo(), "FLEXA");
            assert!(!avisos.is_empty());
            comparador.confirmar(&ctx, &mut estado.actividad, false);
            assert_eq!(
                comparador.resultado().unwrap().titulo,
                "Comparación cancelada"
            );
            assert!(estado.comparaciones[Tab::Flexa.indice()].archivos_validos(Tab::Flexa));
        } else {
            assert_eq!(
                comparador.resultado().unwrap().titulo,
                "Comparación exitosa"
            );
            assert!(
                estado.comparaciones[Tab::Flexa.indice()]
                    .archivos
                    .iter()
                    .all(Option::is_none)
            );
        }
        assert!(estado.comparaciones[Tab::Nexim.indice()].archivos_validos(Tab::Nexim));
    }

    fn archivo(ruta: &str, bom: bool, placement: bool) -> Archivo {
        Archivo {
            ruta: ruta.into(),
            identidad: ruta.into(),
            compatibilidad: Compatibilidad {
                bom,
                revision_bom: bom,
                placement,
            },
        }
    }

    #[test]
    fn importa_en_cualquier_orden_y_pide_confirmacion_para_reemplazar() {
        let mut estado = AppState::default();
        let mut importador = Importador::default();
        let operacion = estado.actividad.operacion(Tab::Flexa);
        importador.cola.extend([
            (operacion, None, archivo("placement.xlsx", false, true)),
            (operacion, None, archivo("bom.xlsx", true, false)),
            (operacion, None, archivo("nuevo.xlsx", true, false)),
        ]);
        importador.actualizar(&mut estado);
        let archivos = &estado.comparaciones[0].archivos;
        assert_eq!(archivos[0].as_ref().unwrap().nombre(), "bom.xlsx");
        assert_eq!(archivos[1].as_ref().unwrap().nombre(), "placement.xlsx");
        assert_eq!(importador.decision.unwrap().reemplazar, Some(0));
    }

    #[test]
    fn distingue_roles_ambiguos_y_rechaza_duplicados() {
        let mut estado = AppState::default();
        let mut importador = Importador::default();
        let operacion = estado.actividad.operacion(Tab::Nexim);
        let revision = estado.actividad.operacion(Tab::Bom);
        importador.cola.extend([
            (operacion, None, archivo("bom.xlsx", true, false)),
            (operacion, None, archivo("bom.xlsx", true, false)),
            (revision, None, archivo("revision.xlsx", true, false)),
        ]);
        importador.actualizar(&mut estado);
        assert_eq!(estado.comparaciones[1].errores.len(), 1);
        assert_eq!(importador.decision.unwrap().campos, vec![0, 1]);
        assert!(estado.comparaciones[2].archivos.iter().all(Option::is_none));
    }
}
