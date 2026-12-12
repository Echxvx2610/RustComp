use std::{
    collections::VecDeque,
    fs::{OpenOptions, create_dir_all},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::Instant,
};

use chrono::{DateTime, Local, SecondsFormat};
use core_lib::bom_check::FilaAdvertencia;
use eframe::egui;

use crate::state::Tab;

const MAX_RECIENTES: usize = 40;

#[derive(Clone, Copy)]
pub enum Nivel {
    Info,
    Exito,
    Aviso,
    Error,
}

impl Nivel {
    pub fn etiqueta(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Exito => "Éxito",
            Self::Aviso => "Aviso",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Operacion {
    pub tab: Tab,
    numero: u64,
    inicio: Instant,
}

impl Operacion {
    pub fn duracion_ms(self) -> String {
        self.inicio.elapsed().as_millis().to_string()
    }
}

pub struct Evento {
    instante: DateTime<Local>,
    pub tab: Option<Tab>,
    pub nivel: Nivel,
    pub detalle: String,
}

impl Evento {
    pub fn hora(&self) -> String {
        self.instante.format("%H:%M:%S").to_string()
    }

    fn linea(
        &self,
        usuario: &str,
        sesion: &str,
        operacion: Option<Operacion>,
        codigo: &str,
        datos: &[(&str, &str)],
    ) -> String {
        use std::fmt::Write as _;

        let mut linea = format!(
            "{}\t{}\t{}\t{}\t{}\tsesion={sesion}\tevento={codigo}",
            self.instante.to_rfc3339_opts(SecondsFormat::Millis, false),
            campo(usuario),
            self.nivel.etiqueta(),
            self.tab.map_or("Aplicación", Tab::titulo),
            campo(&self.detalle),
        );
        if let Some(operacion) = operacion {
            let _ = write!(linea, "\toperacion={}", operacion.numero);
        }
        for (clave, valor) in datos {
            let _ = write!(linea, "\t{clave}={}", campo(valor));
        }
        linea.push('\n');
        linea
    }
}

fn campo(texto: &str) -> String {
    texto.replace(['\n', '\r', '\t'], " ")
}

#[derive(Default)]
pub struct Actividad {
    pub usuario: String,
    pub recientes: VecDeque<Evento>,
    destino: Option<Registro>,
    observacion: Option<String>,
    sesion: String,
    siguiente_operacion: u64,
}

struct Registro {
    ruta: PathBuf,
    listo: bool,
    emisor: Option<Sender<String>>,
    notificaciones: Receiver<io::Result<()>>,
    hilo: Option<JoinHandle<()>>,
}

impl Drop for Registro {
    fn drop(&mut self) {
        drop(self.emisor.take());
        if let Some(hilo) = self.hilo.take() {
            let _ = hilo.join();
        }
    }
}

impl Actividad {
    pub fn iniciar(ctx: &egui::Context) -> Self {
        let mut actividad = Self {
            usuario: usuario_actual(),
            sesion: id_sesion(),
            ..Default::default()
        };
        if let Some(ruta) = ruta_local() {
            match iniciar_registro(ctx, ruta) {
                Ok(registro) => actividad.destino = Some(registro),
                Err(error) => {
                    actividad.observacion = Some(format!("No se pudo iniciar el registro: {error}"))
                }
            }
        } else {
            actividad.observacion = Some("No se encontró una carpeta de datos del usuario.".into());
        }
        actividad.registrar_evento(
            None,
            Nivel::Info,
            "sesion.inicio",
            "Sesión iniciada",
            &[("version", env!("CARGO_PKG_VERSION"))],
        );
        actividad
    }

    pub fn operacion(&mut self, tab: Tab) -> Operacion {
        self.siguiente_operacion += 1;
        Operacion {
            tab,
            numero: self.siguiente_operacion,
            inicio: Instant::now(),
        }
    }

    pub fn registrar_evento(
        &mut self,
        tab: Option<Tab>,
        nivel: Nivel,
        codigo: &str,
        detalle: impl Into<String>,
        datos: &[(&str, &str)],
    ) {
        self.anotar(tab, nivel, detalle.into(), None, codigo, datos);
    }

    pub fn registrar_operacion(
        &mut self,
        operacion: Operacion,
        nivel: Nivel,
        codigo: &str,
        detalle: impl Into<String>,
        datos: &[(&str, &str)],
    ) {
        self.anotar(
            Some(operacion.tab),
            nivel,
            detalle.into(),
            Some(operacion),
            codigo,
            datos,
        );
    }

    pub fn registrar_filas_advertencia(
        &self,
        operacion: Operacion,
        placement: &str,
        filas: &[FilaAdvertencia],
    ) {
        let Some(emisor) = self
            .destino
            .as_ref()
            .and_then(|registro| registro.emisor.as_ref())
        else {
            return;
        };
        let evento = Evento {
            instante: Local::now(),
            tab: Some(operacion.tab),
            nivel: Nivel::Aviso,
            detalle: "Advertencia del placement".into(),
        };
        let mut lote = String::new();
        for [board, referencia, parte, x, y, motivo] in filas {
            lote.push_str(&evento.linea(
                &self.usuario,
                &self.sesion,
                Some(operacion),
                "comparacion.advertencia_detalle",
                &[
                    ("placement", placement),
                    ("board", board),
                    ("referencia", referencia),
                    ("numero_parte", parte),
                    ("pos_x", x),
                    ("pos_y", y),
                    ("motivo", motivo),
                ],
            ));
        }
        if !lote.is_empty() {
            let _ = emisor.send(lote);
        }
    }

    fn anotar(
        &mut self,
        tab: Option<Tab>,
        nivel: Nivel,
        detalle: String,
        operacion: Option<Operacion>,
        codigo: &str,
        datos: &[(&str, &str)],
    ) {
        let evento = Evento {
            instante: Local::now(),
            tab,
            nivel,
            detalle,
        };
        if let Some(emisor) = self
            .destino
            .as_ref()
            .and_then(|registro| registro.emisor.as_ref())
        {
            // El hilo informa por separado de un error al abrir o escribir el archivo.
            let _ =
                emisor.send(evento.linea(&self.usuario, &self.sesion, operacion, codigo, datos));
        }
        self.recientes.push_front(evento);
        self.recientes.truncate(MAX_RECIENTES);
    }

    pub fn actualizar(&mut self) {
        if let Some(registro) = &mut self.destino {
            for resultado in registro.notificaciones.try_iter() {
                match resultado {
                    Ok(()) => registro.listo = true,
                    Err(error) => {
                        registro.listo = false;
                        self.observacion =
                            Some(format!("No se pudo guardar el registro local: {error}"));
                    }
                }
            }
        }
    }

    pub fn ruta(&self) -> Option<&Path> {
        self.destino
            .as_ref()
            .filter(|registro| registro.listo)
            .map(|registro| registro.ruta.as_path())
    }

    pub fn observacion(&self) -> Option<&str> {
        self.observacion.as_deref()
    }

    pub fn abrir(&mut self) {
        if let Some(ruta) = self.ruta() {
            self.observacion = open::that_detached(ruta)
                .err()
                .map(|error| format!("No se pudo abrir el registro: {error}"));
        }
    }
}

fn id_sesion() -> String {
    let instante = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    format!("{instante:x}-{:x}", std::process::id())
}

fn iniciar_registro(ctx: &egui::Context, ruta: PathBuf) -> io::Result<Registro> {
    let (emisor, recepcion) = mpsc::channel::<String>();
    let (avisos, notificaciones) = mpsc::channel();
    let archivo = ruta.clone();
    let ctx = ctx.clone();
    let hilo = thread::Builder::new()
        .name("actividad".into())
        .spawn(move || {
            let resultado = escribir_registro(&archivo, recepcion, || {
                let _ = avisos.send(Ok(()));
                ctx.request_repaint();
            });
            if let Err(error) = resultado {
                let _ = avisos.send(Err(error));
                ctx.request_repaint();
            }
        })?;
    Ok(Registro {
        ruta,
        listo: false,
        emisor: Some(emisor),
        notificaciones,
        hilo: Some(hilo),
    })
}

fn escribir_registro(
    ruta: &Path,
    recepcion: Receiver<String>,
    listo: impl FnOnce(),
) -> io::Result<()> {
    if let Some(carpeta) = ruta.parent() {
        create_dir_all(carpeta)?;
    }
    let mut opciones = OpenOptions::new();
    opciones.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    let mut archivo = opciones.open(ruta)?;
    listo();
    for linea in recepcion {
        archivo.write_all(linea.as_bytes())?;
    }
    archivo.flush()
}

fn ruta_local() -> Option<PathBuf> {
    #[cfg(windows)]
    let raiz = std::env::var_os("LOCALAPPDATA")
        .filter(|ruta| !ruta.is_empty())
        .map(PathBuf::from);

    #[cfg(not(windows))]
    let raiz = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|ruta| ruta.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|ruta| !ruta.is_empty())
                .map(|home| PathBuf::from(home).join(".local/state"))
        });

    raiz.map(|ruta| ruta.join("RustComp").join("actividad.log"))
}

#[cfg(windows)]
fn usuario_actual() -> String {
    use windows_sys::Win32::{
        Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible},
        System::WindowsProgramming::GetUserNameW,
    };

    let mut buffer = [0u16; 512];
    let mut longitud = buffer.len() as u32;
    // Las APIs escriben en el búfer proporcionado y devuelven una cadena UTF-16 terminada en NUL.
    let dominio = unsafe { GetUserNameExW(NameSamCompatible, buffer.as_mut_ptr(), &mut longitud) };
    if !dominio {
        longitud = buffer.len() as u32;
        // El segundo intento obtiene la cuenta local si el nombre de dominio no está disponible.
        if unsafe { GetUserNameW(buffer.as_mut_ptr(), &mut longitud) } == 0 {
            return "Usuario desconocido".into();
        }
    }
    let fin = buffer
        .iter()
        .position(|&unidad| unidad == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..fin])
}

#[cfg(not(windows))]
fn usuario_actual() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .filter(|usuario| !usuario.is_empty())
        .unwrap_or_else(|| "Usuario desconocido".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrega_sesiones_y_correlaciona_eventos_sin_partir_las_lineas() {
        let temporal = tempfile::tempdir().unwrap();
        let ruta = temporal.path().join("RustComp/actividad.log");
        let ctx = egui::Context::default();
        for sesion in ["sesion-a", "sesion-b"] {
            let mut actividad = Actividad {
                usuario: "DOMINIO\\operador".into(),
                sesion: sesion.into(),
                destino: Some(iniciar_registro(&ctx, ruta.clone()).unwrap()),
                ..Default::default()
            };
            let operacion = actividad.operacion(Tab::Flexa);
            actividad.registrar_operacion(
                operacion,
                Nivel::Info,
                "comparacion.inicio",
                "Comparación iniciada",
                &[("bom", "Listado\trevisión.xlsx")],
            );
            actividad.registrar_operacion(
                operacion,
                Nivel::Info,
                "comparacion.cancelacion",
                "Comparación cancelada",
                &[],
            );
        }
        let texto = std::fs::read_to_string(ruta).unwrap();
        let lineas: Vec<_> = texto.lines().collect();
        assert_eq!(lineas.len(), 4);
        for (sesion, eventos) in ["sesion-a", "sesion-b"]
            .into_iter()
            .zip(lineas.chunks_exact(2))
        {
            assert!(
                eventos
                    .iter()
                    .all(|evento| evento.contains(&format!("\tsesion={sesion}\t")))
            );
            assert!(
                eventos
                    .iter()
                    .all(|evento| evento.contains("\toperacion=1"))
            );
            assert!(eventos[0].contains("DOMINIO\\operador\tInfo\tFLEXA\tComparación iniciada"));
            assert!(eventos[0].ends_with("\tbom=Listado revisión.xlsx"));
            assert!(eventos[1].contains("\tevento=comparacion.cancelacion\t"));
        }
    }
    #[test]
    fn escribe_cada_aviso_del_placement_sin_llenar_el_panel() {
        let temporal = tempfile::tempdir().unwrap();
        let ruta = temporal.path().join("actividad.log");
        let mut actividad = Actividad {
            sesion: "sesion-avisos".into(),
            destino: Some(iniciar_registro(&egui::Context::default(), ruta.clone()).unwrap()),
            ..Default::default()
        };
        let operacion = actividad.operacion(Tab::Nexim);
        let filas = [
            [
                "1",
                "R151",
                "114-3301-C4",
                "124.246",
                "38.1508",
                "Posición repetida",
            ],
            [
                "1",
                "R93",
                "114-8452-C4",
                "124.246",
                "38.1508",
                "Posición repetida",
            ],
            [
                "2",
                "U3",
                "014-22097-15",
                "-72.885",
                "129.857",
                "Skip = Yes",
            ],
            [
                "2",
                "Y6",
                "046-0170-01",
                "-96.037",
                "107.594",
                "Assign vacío",
            ],
        ]
        .map(|fila| fila.map(str::to_owned));

        actividad.registrar_filas_advertencia(operacion, "programa.xlsx", &filas);
        assert!(actividad.recientes.is_empty());
        drop(actividad);

        let registro = std::fs::read_to_string(ruta).unwrap();
        let lineas: Vec<_> = registro.lines().collect();
        assert_eq!(lineas.len(), filas.len());
        for (linea, [_, referencia, _, _, _, motivo]) in lineas.into_iter().zip(filas) {
            assert!(linea.contains("\tevento=comparacion.advertencia_detalle\toperacion=1\t"));
            assert!(linea.contains("\tplacement=programa.xlsx\t"));
            assert!(linea.contains(&format!("\treferencia={referencia}\t")));
            assert!(linea.ends_with(&format!("\tmotivo={motivo}")));
        }
        assert!(registro.contains("\tnumero_parte=114-3301-C4\tpos_x=124.246\tpos_y=38.1508\t"));
    }
}
