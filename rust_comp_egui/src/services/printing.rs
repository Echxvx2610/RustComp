use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

use eframe::egui;
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Impresora {
    pub nombre: String,
    pub predeterminada: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModoPagina {
    #[default]
    Auto,
    UnaCara,
    DobleCara,
}

impl ModoPagina {
    pub const TODOS: [Self; 3] = [Self::Auto, Self::UnaCara, Self::DobleCara];

    pub fn etiqueta(self) -> &'static str {
        match self {
            Self::Auto => "Automático (CP/QP)",
            Self::UnaCara => "Una cara",
            Self::DobleCara => "Doble cara",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModoDuplex {
    #[default]
    DobleCaraLargo,
    DobleCaraCorto,
    UnaCara,
}

impl ModoDuplex {
    pub const TODOS: [Self; 3] = [Self::DobleCaraLargo, Self::DobleCaraCorto, Self::UnaCara];

    pub fn etiqueta(self) -> &'static str {
        match self {
            Self::DobleCaraLargo => "Doble cara (borde largo)",
            Self::DobleCaraCorto => "Doble cara (borde corto)",
            Self::UnaCara => "Una cara",
        }
    }

    #[cfg_attr(windows, allow(dead_code))]
    fn valor_lp(self) -> &'static str {
        match self {
            Self::DobleCaraLargo => "sides=two-sided-long-edge",
            Self::DobleCaraCorto => "sides=two-sided-short-edge",
            Self::UnaCara => "sides=one-sided",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnalisisPdf {
    pub paginas: usize,
    pub filas: usize,
    pub tipo: Option<&'static str>,
    pub modo_detectado: ModoPagina,
    pub error: Option<String>,
}

impl AnalisisPdf {
    pub fn resumen(&self) -> String {
        if let Some(error) = &self.error {
            return format!("No se pudo analizar: {error}");
        }
        let pags = if self.paginas == 1 {
            "1 pág.".to_owned()
        } else {
            format!("{} págs.", self.paginas)
        };
        match (self.tipo, self.modo_detectado) {
            (Some(tipo), ModoPagina::DobleCara) => {
                format!("{pags} · {tipo} · {} filas → Doble cara", self.filas)
            }
            (Some(tipo), ModoPagina::UnaCara) => {
                format!("{pags} · {tipo} · {} filas → Una cara", self.filas)
            }
            _ => format!("{pags} · Regla CP/QP no detectada"),
        }
    }
}

#[derive(Clone)]
pub struct ArchivoPdf {
    pub ruta: PathBuf,
    pub marcado: bool,
    pub modo: ModoPagina,
    pub analisis: Option<AnalisisPdf>,
}

impl ArchivoPdf {
    pub fn nuevo(ruta: PathBuf) -> Self {
        Self {
            ruta,
            marcado: true,
            modo: ModoPagina::Auto,
            analisis: None,
        }
    }

    pub fn nombre(&self) -> std::borrow::Cow<'_, str> {
        self.ruta
            .file_name()
            .unwrap_or(self.ruta.as_os_str())
            .to_string_lossy()
    }
}

#[derive(Clone)]
pub struct SolicitudImpresion {
    pub archivos: Vec<(PathBuf, ModoPagina)>,
    pub salida: PathBuf,
    pub impresora: Option<String>,
    pub copias: u32,
    pub modo_duplex: ModoDuplex,
    pub pagina_blanco_una_cara: bool,
    pub enviar_impresora: bool,
}

#[derive(Clone)]
pub struct ResultadoImpresion {
    pub ruta_pdf: PathBuf,
    pub paginas_totales: usize,
    pub paginas_blanco: usize,
    pub enviado_a: Option<String>,
    pub error_impresion: Option<String>,
}

#[derive(Default)]
pub struct CargadorImpresoras {
    impresoras: Vec<Impresora>,
    error: Option<String>,
    cargado: bool,
    trabajo: Option<Receiver<Result<Vec<Impresora>, String>>>,
}

impl CargadorImpresoras {
    pub fn cargar_si_necesario(&mut self, ctx: &egui::Context) {
        if !self.cargado && self.trabajo.is_none() {
            self.recargar(ctx);
        }
    }

    pub fn recargar(&mut self, ctx: &egui::Context) {
        if self.trabajo.is_some() {
            return;
        }
        self.error = None;
        let (emisor, receptor) = mpsc::channel();
        let ctx = ctx.clone();
        let hilo = std::thread::Builder::new()
            .name("impresoras".into())
            .spawn(move || {
                let _ = emisor.send(listar_impresoras());
                ctx.request_repaint();
            });
        match hilo {
            Ok(_) => self.trabajo = Some(receptor),
            Err(error) => {
                self.cargado = true;
                self.error = Some(format!(
                    "No se pudo iniciar la búsqueda de impresoras: {error}"
                ));
            }
        }
    }

    pub fn actualizar(&mut self) {
        let Some(trabajo) = &self.trabajo else { return };
        match trabajo.try_recv() {
            Ok(Ok(lista)) => {
                self.impresoras = lista;
                self.error = None;
                self.cargado = true;
                self.trabajo = None;
            }
            Ok(Err(error)) => {
                self.impresoras.clear();
                self.error = Some(error);
                self.cargado = true;
                self.trabajo = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.error = Some("La consulta de impresoras se interrumpió.".into());
                self.cargado = true;
                self.trabajo = None;
            }
        }
    }

    pub fn cargando(&self) -> bool {
        self.trabajo.is_some()
    }

    pub fn cargado(&self) -> bool {
        self.cargado
    }

    pub fn lista(&self) -> &[Impresora] {
        &self.impresoras
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn predeterminada_sistema(&self) -> Option<&str> {
        self.impresoras
            .iter()
            .find(|impresora| impresora.predeterminada)
            .map(|impresora| impresora.nombre.as_str())
    }

    pub fn existe(&self, nombre: &str) -> bool {
        self.impresoras
            .iter()
            .any(|impresora| impresora.nombre == nombre)
    }
}

pub fn archivos_pdf(carpeta: &Path) -> Result<Vec<PathBuf>, String> {
    let entradas = fs::read_dir(carpeta)
        .map_err(|error| format!("No se pudo leer la carpeta de PDF: {error}"))?;
    let mut rutas = Vec::new();
    for entrada in entradas {
        let ruta = entrada
            .map_err(|error| format!("No se pudo leer un elemento de la carpeta: {error}"))?
            .path();
        if !ruta.is_file() {
            continue;
        }
        let Some(nombre) = ruta.file_name().and_then(|nombre| nombre.to_str()) else {
            continue;
        };
        let minusculas = nombre.to_ascii_lowercase();
        if minusculas.ends_with(".pdf")
            && !minusculas.ends_with("_blanco.pdf")
            && !minusculas.ends_with("_devices.pdf")
        {
            rutas.push(ruta);
        }
    }
    ordenar_rutas(&mut rutas);
    Ok(rutas)
}

pub fn ordenar_rutas(rutas: &mut [PathBuf]) {
    rutas.sort_by(|a, b| {
        let na = a
            .file_name()
            .unwrap_or(a.as_os_str())
            .to_string_lossy()
            .to_ascii_lowercase();
        let nb = b
            .file_name()
            .unwrap_or(b.as_os_str())
            .to_string_lossy()
            .to_ascii_lowercase();
        na.cmp(&nb).then_with(|| a.cmp(b))
    });
}

pub fn nombre_paquete_pdf(rutas: &[&Path]) -> Option<String> {
    let carpeta = rutas.first()?.parent()?;
    let nombre = carpeta.file_name()?.to_string_lossy();
    (!nombre.is_empty()).then(|| format!("{nombre}_devices.pdf"))
}

pub fn ruta_paquete_pdf(rutas: &[&Path]) -> Option<PathBuf> {
    let carpeta = rutas.first()?.parent()?;
    Some(carpeta.join(nombre_paquete_pdf(rutas)?))
}

// Reglas equivalentes a tools/auto_print.py en la versión de Python.
pub fn contar_filas_feeder_setup(texto: &str) -> usize {
    let Some((_, seccion)) = texto.split_once("Feeder setup") else {
        return 0;
    };
    seccion
        .lines()
        .filter(|linea| linea.contains("1- "))
        .count()
}

pub fn determinar_impresion(texto: &str) -> ModoPagina {
    clasificar_texto(texto).2
}

fn clasificar_texto(texto: &str) -> (usize, Option<&'static str>, ModoPagina) {
    let filas = contar_filas_feeder_setup(texto);
    if texto.contains("CP") {
        let modo = if filas > 29 && filas < 83 {
            ModoPagina::DobleCara
        } else {
            ModoPagina::UnaCara
        };
        (filas, Some("CP"), modo)
    } else if texto.contains("QP") {
        let modo = if filas > 16 {
            ModoPagina::DobleCara
        } else {
            ModoPagina::UnaCara
        };
        (filas, Some("QP"), modo)
    } else {
        (filas, None, ModoPagina::Auto)
    }
}

pub fn analizar_pdf(ruta: &Path) -> AnalisisPdf {
    let doc = match Document::load(ruta) {
        Ok(doc) => doc,
        Err(error) => {
            return AnalisisPdf {
                error: Some(error.to_string()),
                ..Default::default()
            };
        }
    };
    let paginas_map = doc.get_pages();
    let numeros: Vec<u32> = paginas_map.keys().copied().collect();
    let paginas = numeros.len();
    match doc.extract_text(&numeros) {
        Ok(texto) => {
            let (filas, tipo, modo_detectado) = clasificar_texto(&texto);
            AnalisisPdf {
                paginas,
                filas,
                tipo,
                modo_detectado,
                error: None,
            }
        }
        Err(error) => AnalisisPdf {
            paginas,
            error: Some(format!("No se pudo leer el texto ({error})")),
            ..Default::default()
        },
    }
}

pub fn procesar_paquete(solicitud: &SolicitudImpresion) -> Result<ResultadoImpresion, String> {
    if solicitud.archivos.is_empty() {
        return Err("Selecciona al menos un archivo PDF.".into());
    }
    let (paginas_totales, paginas_blanco) = fusionar_pdfs(
        &solicitud.archivos,
        &solicitud.salida,
        solicitud.pagina_blanco_una_cara,
    )?;

    if !solicitud.enviar_impresora {
        return Ok(ResultadoImpresion {
            ruta_pdf: solicitud.salida.clone(),
            paginas_totales,
            paginas_blanco,
            enviado_a: None,
            error_impresion: None,
        });
    }

    match imprimir_archivo(
        &solicitud.salida,
        solicitud.impresora.as_deref(),
        solicitud.copias,
        solicitud.modo_duplex,
    ) {
        Ok(destino) => Ok(ResultadoImpresion {
            ruta_pdf: solicitud.salida.clone(),
            paginas_totales,
            paginas_blanco,
            enviado_a: Some(destino),
            error_impresion: None,
        }),
        Err(error) => Ok(ResultadoImpresion {
            ruta_pdf: solicitud.salida.clone(),
            paginas_totales,
            paginas_blanco,
            enviado_a: None,
            error_impresion: Some(error),
        }),
    }
}

pub fn fusionar_pdfs(
    archivos: &[(PathBuf, ModoPagina)],
    salida: &Path,
    agregar_blanco_una_cara: bool,
) -> Result<(usize, usize), String> {
    let mut fusionado = Document::with_version("1.5");
    let pages_id = fusionado.new_object_id();
    let catalog_id = fusionado.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    let mut paginas_blanco = 0usize;
    let mut siguiente_id = fusionado.max_id + 1;

    for (ruta, modo_solicitado) in archivos {
        let nombre = ruta
            .file_name()
            .unwrap_or(ruta.as_os_str())
            .to_string_lossy();
        let mut doc = Document::load(ruta)
            .map_err(|error| format!("No se pudo abrir '{nombre}': {error}"))?;
        let paginas_doc: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
        if paginas_doc.is_empty() {
            return Err(format!("El PDF '{nombre}' no contiene páginas."));
        }

        let modo_efectivo = if *modo_solicitado == ModoPagina::Auto {
            let numeros: Vec<u32> = paginas_doc.iter().map(|(num, _)| *num).collect();
            doc.extract_text(&numeros)
                .map(|texto| determinar_impresion(&texto))
                .unwrap_or(ModoPagina::Auto)
        } else {
            *modo_solicitado
        };

        // Copiar atributos heredables del árbol de páginas antes de reparentar al documento fusionado.
        let mut atributos_heredados: Vec<(ObjectId, Vec<(Vec<u8>, Object)>)> = Vec::new();
        let mut ultimo_mediabox: Option<Object> = None;
        for &(_, page_id) in &paginas_doc {
            let mut extras = Vec::new();
            for clave in [&b"MediaBox"[..], b"CropBox", b"Resources", b"Rotate"] {
                let tiene = doc.get_dictionary(page_id).is_ok_and(|dic| dic.has(clave));
                let valor = if !tiene {
                    buscar_atributo_heredado(&doc, page_id, clave)
                } else {
                    None
                };
                if clave == b"MediaBox" {
                    ultimo_mediabox = doc
                        .get_dictionary(page_id)
                        .ok()
                        .and_then(|dic| dic.get(clave).ok())
                        .cloned()
                        .or_else(|| valor.clone());
                }
                if let Some(obj) = valor {
                    extras.push((clave.to_vec(), obj));
                }
            }
            atributos_heredados.push((page_id, extras));
        }

        for (page_id, extras) in atributos_heredados {
            if let Ok(dic) = doc.get_dictionary_mut(page_id) {
                for (clave, valor) in extras {
                    dic.set(clave, valor);
                }
            }
        }

        doc.renumber_objects_with(siguiente_id);
        let desplazamiento = siguiente_id - 1;
        siguiente_id = doc.max_id + 1;

        for (id, objeto) in doc.objects {
            fusionado.objects.insert(id, objeto);
        }

        for &(_, original_id) in &paginas_doc {
            let nuevo_id = (original_id.0 + desplazamiento, original_id.1);
            if let Ok(dic) = fusionado.get_dictionary_mut(nuevo_id) {
                dic.set("Parent", pages_id);
            }
            kids.push(Object::Reference(nuevo_id));
        }

        if agregar_blanco_una_cara && modo_efectivo == ModoPagina::UnaCara {
            let mediabox = ultimo_mediabox
                .map(|obj| ajustar_referencia(obj, desplazamiento))
                .unwrap_or_else(|| Object::Array(vec![0.into(), 0.into(), 612.into(), 792.into()]));
            let blanco_id = (siguiente_id, 0);
            siguiente_id += 1;
            let blanco = dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => mediabox,
                "Resources" => Dictionary::new(),
            };
            fusionado
                .objects
                .insert(blanco_id, Object::Dictionary(blanco));
            kids.push(Object::Reference(blanco_id));
            paginas_blanco += 1;
        }
    }

    let paginas_totales = kids.len();
    fusionado.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => paginas_totales as i64,
        }),
    );
    fusionado.objects.insert(
        catalog_id,
        Object::Dictionary(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        }),
    );
    fusionado.trailer.set("Root", catalog_id);
    fusionado.max_id = siguiente_id - 1;

    let mut buffer = Vec::new();
    fusionado
        .save_to(&mut buffer)
        .map_err(|error| format!("No se pudo generar el PDF fusionado: {error}"))?;

    let carpeta = salida
        .parent()
        .ok_or("No se encontró la carpeta de destino del PDF fusionado.")?;
    fs::create_dir_all(carpeta)
        .map_err(|error| format!("No se pudo crear '{}': {error}", carpeta.display()))?;
    let mut temporal = tempfile::Builder::new()
        .suffix(".pdf")
        .tempfile_in(carpeta)
        .map_err(|error| {
            format!(
                "No se pudo preparar el PDF fusionado en '{}': {error}",
                carpeta.display()
            )
        })?;
    temporal
        .write_all(&buffer)
        .map_err(|error| format!("No se pudo escribir '{}': {error}", salida.display()))?;
    temporal
        .persist(salida)
        .map_err(|error| format!("No se pudo guardar '{}': {}", salida.display(), error.error))?;

    Ok((paginas_totales, paginas_blanco))
}

fn buscar_atributo_heredado(doc: &Document, page_id: ObjectId, clave: &[u8]) -> Option<Object> {
    let mut actual = doc
        .get_dictionary(page_id)
        .ok()?
        .get(b"Parent")
        .ok()?
        .as_reference()
        .ok()?;
    for _ in 0..32 {
        let dic = doc.get_dictionary(actual).ok()?;
        if let Ok(valor) = dic.get(clave) {
            return Some(valor.clone());
        }
        actual = dic.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn ajustar_referencia(objeto: Object, desplazamiento: u32) -> Object {
    match objeto {
        Object::Reference((id, generacion)) => Object::Reference((id + desplazamiento, generacion)),
        Object::Array(items) => Object::Array(
            items
                .into_iter()
                .map(|item| ajustar_referencia(item, desplazamiento))
                .collect(),
        ),
        Object::Dictionary(mut dic) => {
            let claves: Vec<Vec<u8>> = dic.iter().map(|(k, _)| k.clone()).collect();
            for clave in claves {
                if let Ok(val) = dic.get(&clave).cloned() {
                    dic.set(clave, ajustar_referencia(val, desplazamiento));
                }
            }
            Object::Dictionary(dic)
        }
        otro => otro,
    }
}

fn imprimir_archivo(
    pdf: &Path,
    impresora: Option<&str>,
    copias: u32,
    modo_duplex: ModoDuplex,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        use winprint::{
            printer::{FilePrinter, PrintOutcome, PrinterDevice, WinPdfPrinter},
            ticket::{
                Copies, FeatureOptionPackWithPredefined, PredefinedDuplexType, PrintCapabilities,
                PrintTicketBuilder,
            },
        };

        let device = match impresora {
            Some(nombre) => PrinterDevice::by_os_name(nombre)
                .map_err(|error| format!("No se pudo abrir la impresora '{nombre}': {error}"))?,
            None => PrinterDevice::user_default()
                .map_err(|error| {
                    format!("No se pudo obtener la impresora predeterminada del sistema: {error}")
                })?
                .ok_or("No hay una impresora predeterminada configurada en el sistema.")?,
        };
        let destino = device.name().to_owned();

        let mut builder = PrintTicketBuilder::new(&device).map_err(|error| {
            format!("No se pudo preparar la configuración de impresión: {error}")
        })?;
        let copias_u16 = copias.clamp(1, u16::MAX as u32) as u16;
        let max_copias = PrintCapabilities::fetch(&device)
            .ok()
            .and_then(|capacidades| {
                let duplex_objetivo = match modo_duplex {
                    ModoDuplex::DobleCaraLargo => PredefinedDuplexType::TwoSidedLongEdge,
                    ModoDuplex::DobleCaraCorto => PredefinedDuplexType::TwoSidedShortEdge,
                    ModoDuplex::UnaCara => PredefinedDuplexType::OneSided,
                };
                if let Some(opcion_duplex) = capacidades
                    .duplexes()
                    .find(|opcion| opcion.as_predefined_name() == Some(duplex_objetivo))
                {
                    let _ = builder.merge(opcion_duplex);
                }
                capacidades.max_copies().map(|c| c.0)
            });
        let copias_final = max_copias.map_or(copias_u16, |max| copias_u16.min(max.max(1)));
        builder
            .merge(Copies(copias_final))
            .map_err(|error| format!("No se pudo aplicar el número de copias: {error}"))?;
        let ticket = builder
            .build()
            .map_err(|error| format!("No se pudo generar el ticket de impresión: {error}"))?;

        let printer = WinPdfPrinter::new(device);
        match printer
            .print(pdf, ticket)
            .map_err(|error| format!("Error al imprimir en '{destino}': {error}"))?
        {
            PrintOutcome::Completed => Ok(destino),
            PrintOutcome::Canceled => Err(format!("La impresión en '{destino}' fue cancelada.")),
        }
    }
    #[cfg(not(windows))]
    {
        let destino = impresora
            .unwrap_or("Impresora predeterminada del sistema")
            .to_owned();
        let args = parametros_lp(pdf, impresora, copias, modo_duplex);
        let salida = super::reports::comando("lp")
            .env("LC_ALL", "C")
            .args(args)
            .output()
            .map_err(|error| format!("No se pudo ejecutar lp: {error}"))?;
        if !salida.status.success() {
            let stderr = String::from_utf8_lossy(&salida.stderr);
            let detalle = stderr.trim();
            return Err(if detalle.is_empty() {
                format!("lp falló al imprimir (estado: {}).", salida.status)
            } else {
                format!("lp falló al imprimir: {detalle}")
            });
        }
        Ok(destino)
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn parametros_lp(
    pdf: &Path,
    impresora: Option<&str>,
    copias: u32,
    modo_duplex: ModoDuplex,
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    if let Some(nombre) = impresora {
        args.push("-d".into());
        args.push(nombre.into());
    }
    args.push("-n".into());
    args.push(copias.max(1).to_string().into());
    args.push("-o".into());
    args.push(modo_duplex.valor_lp().into());
    args.push(pdf.as_os_str().to_owned());
    args
}

pub fn listar_impresoras() -> Result<Vec<Impresora>, String> {
    #[cfg(windows)]
    {
        use winprint::printer::PrinterDevice;

        let predeterminada = PrinterDevice::user_default()
            .ok()
            .flatten()
            .map(|device| device.name().to_owned());
        let mut vistas = HashSet::new();
        let mut impresoras = Vec::new();
        for device in PrinterDevice::all()
            .map_err(|error| format!("No se pudieron consultar las impresoras: {error}"))?
        {
            let nombre = device.name().to_owned();
            if nombre.is_empty() || !vistas.insert(nombre.clone()) {
                continue;
            }
            impresoras.push(Impresora {
                predeterminada: predeterminada.as_deref() == Some(nombre.as_str()),
                nombre,
            });
        }
        ordenar_impresoras(&mut impresoras);
        Ok(impresoras)
    }
    #[cfg(not(windows))]
    {
        let salida = super::reports::comando("lpstat")
            .env("LC_ALL", "C")
            .args(["-p", "-d"])
            .output()
            .map_err(|error| format!("No se pudo ejecutar lpstat: {error}"))?;
        let stdout = String::from_utf8_lossy(&salida.stdout);
        let stderr = String::from_utf8_lossy(&salida.stderr);
        if !salida.status.success() && stdout.trim().is_empty() {
            return Err(format!(
                "No se pudieron consultar las impresoras: {}",
                stderr.trim()
            ));
        }
        let impresoras = parsear_impresoras_lpstat(&stdout);
        if impresoras.is_empty() && !stderr.trim().is_empty() {
            return Err(format!(
                "No se pudieron consultar las impresoras: {}",
                stderr.trim()
            ));
        }
        Ok(impresoras)
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn parsear_impresoras_lpstat(salida: &str) -> Vec<Impresora> {
    let mut predeterminada = None;
    let mut nombres = Vec::new();
    let mut vistas = HashSet::new();
    for linea in salida.lines() {
        let linea = linea.trim();
        if let Some(destino) = linea.strip_prefix("system default destination:") {
            let destino = destino.trim();
            if !destino.is_empty() {
                predeterminada = Some(destino.to_owned());
            }
        } else if let Some(resto) = linea.strip_prefix("printer ")
            && let Some(nombre) = resto.split_whitespace().next()
            && vistas.insert(nombre.to_owned())
        {
            nombres.push(nombre.to_owned());
        }
    }
    let mut impresoras: Vec<_> = nombres
        .into_iter()
        .map(|nombre| Impresora {
            predeterminada: predeterminada.as_deref() == Some(nombre.as_str()),
            nombre,
        })
        .collect();
    ordenar_impresoras(&mut impresoras);
    impresoras
}

fn ordenar_impresoras(impresoras: &mut [Impresora]) {
    impresoras.sort_by(|a, b| {
        b.predeterminada.cmp(&a.predeterminada).then_with(|| {
            a.nombre
                .to_ascii_lowercase()
                .cmp(&b.nombre.to_ascii_lowercase())
                .then_with(|| a.nombre.cmp(&b.nombre))
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{
        Stream,
        content::{Content, Operation},
    };

    fn crear_pdf_texto(ruta: &Path, lineas: &[&str]) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 10.into()]),
            Operation::new("Td", vec![20.into(), 750.into()]),
            Operation::new("TL", vec![12.into()]),
        ];
        for linea in lineas {
            ops.push(Operation::new("Tj", vec![Object::string_literal(*linea)]));
            ops.push(Operation::new("T*", vec![]));
        }
        ops.push(Operation::new("ET", vec![]));
        let content_id = doc.add_object(Stream::new(
            dictionary! {},
            Content { operations: ops }.encode().unwrap(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
        });
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources_id,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(ruta).unwrap();
    }

    #[test]
    fn parsea_impresoras_de_lpstat() {
        let cups = "\
printer Zebra_SMT is idle.  enabled since Mon 21 Dec 2026
printer HP_Linea_2 now printing HP_Linea_2-42.  enabled since Mon 21 Dec 2026
system default destination: HP_Linea_2
";
        let lista = parsear_impresoras_lpstat(cups);
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].nombre, "HP_Linea_2");
        assert!(lista[0].predeterminada);
        assert_eq!(lista[1].nombre, "Zebra_SMT");
        assert!(!lista[1].predeterminada);
    }

    #[test]
    fn replica_reglas_cp_y_qp_de_auto_print() {
        let generar = |maquina: &str, filas: usize| {
            let mut texto = format!("Header {maquina}\nFeeder setup\n");
            for i in 1..=filas {
                texto.push_str(&format!("1- {i:03} PARTE\n"));
            }
            texto
        };
        assert_eq!(contar_filas_feeder_setup("sin sección"), 0);
        assert_eq!(
            determinar_impresion(&generar("CP64321", 29)),
            ModoPagina::UnaCara
        );
        assert_eq!(
            determinar_impresion(&generar("CP64321", 30)),
            ModoPagina::DobleCara
        );
        assert_eq!(
            determinar_impresion(&generar("CP64321", 82)),
            ModoPagina::DobleCara
        );
        assert_eq!(
            determinar_impresion(&generar("CP64321", 83)),
            ModoPagina::UnaCara
        );
        assert_eq!(
            determinar_impresion(&generar("QP3-21", 16)),
            ModoPagina::UnaCara
        );
        assert_eq!(
            determinar_impresion(&generar("QP3-21", 17)),
            ModoPagina::DobleCara
        );
        assert_eq!(determinar_impresion(&generar("OTRA", 20)), ModoPagina::Auto);
    }

    #[test]
    fn filtra_pdfs_temporales_y_calcula_nombre_de_paquete() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("31945");
        fs::create_dir_all(&job).unwrap();
        for nombre in [
            "31945_B_QP3_T.pdf",
            "31945_B_CP1_B.pdf",
            "31945_B_CP1_B_blanco.pdf",
            "31945_devices.pdf",
            "notas.txt",
        ] {
            fs::write(job.join(nombre), b"%PDF-1.7").unwrap();
        }
        let rutas = archivos_pdf(&job).unwrap();
        assert_eq!(rutas.len(), 2);
        assert!(rutas[0].ends_with("31945_B_CP1_B.pdf"));
        assert!(rutas[1].ends_with("31945_B_QP3_T.pdf"));
        let refs: Vec<_> = rutas.iter().map(PathBuf::as_path).collect();
        assert_eq!(
            nombre_paquete_pdf(&refs).as_deref(),
            Some("31945_devices.pdf")
        );
    }

    #[test]
    fn analiza_y_fusiona_pdfs_agregando_pagina_en_blanco_a_una_cara() {
        let dir = tempfile::tempdir().unwrap();
        let cp_una_cara = dir.path().join("CP1_T.pdf");
        let qp_doble_cara = dir.path().join("QP1_T.pdf");
        let salida = dir.path().join("job_devices.pdf");

        let mut lineas_cp = vec!["CP64321", "Feeder setup"];
        let filas_cp: Vec<String> = (1..=10).map(|i| format!("1- {i:03} RES")).collect();
        lineas_cp.extend(filas_cp.iter().map(String::as_str));
        crear_pdf_texto(&cp_una_cara, &lineas_cp);

        let mut lineas_qp = vec!["QP3-21", "Feeder setup"];
        let filas_qp: Vec<String> = (1..=18).map(|i| format!("1- {i:03} CAP")).collect();
        lineas_qp.extend(filas_qp.iter().map(String::as_str));
        crear_pdf_texto(&qp_doble_cara, &lineas_qp);

        let a_cp = analizar_pdf(&cp_una_cara);
        assert_eq!(a_cp.tipo, Some("CP"));
        assert_eq!(a_cp.filas, 10);
        assert_eq!(a_cp.modo_detectado, ModoPagina::UnaCara);

        let a_qp = analizar_pdf(&qp_doble_cara);
        assert_eq!(a_qp.tipo, Some("QP"));
        assert_eq!(a_qp.filas, 18);
        assert_eq!(a_qp.modo_detectado, ModoPagina::DobleCara);

        let (totales, blancos) = fusionar_pdfs(
            &[
                (cp_una_cara, ModoPagina::Auto),
                (qp_doble_cara, ModoPagina::Auto),
            ],
            &salida,
            true,
        )
        .unwrap();
        assert_eq!(totales, 3);
        assert_eq!(blancos, 1);

        let fusionado = Document::load(&salida).unwrap();
        assert_eq!(fusionado.get_pages().len(), 3);
        for (_, page_id) in fusionado.get_pages() {
            assert!(fusionado.get_dictionary(page_id).unwrap().has(b"MediaBox"));
        }
    }

    #[test]
    fn construye_parametros_lp() {
        let ruta = Path::new("paquete.pdf");
        let lp = parametros_lp(ruta, Some("HP_Linea_2"), 3, ModoDuplex::UnaCara);
        assert_eq!(
            lp,
            vec![
                "-d",
                "HP_Linea_2",
                "-n",
                "3",
                "-o",
                "sides=one-sided",
                "paquete.pdf",
            ]
        );
    }
}
