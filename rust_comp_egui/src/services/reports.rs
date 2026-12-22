use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use barcoders::sym::code128::Code128;
use roxmltree::{Document, Node};
use url::Url;

pub const XSL_CABECERA: &str = "FeederReportHead.xsl";
pub const XSL_TABLA: &str = "FeederReportUnit.xsl";
pub const CSS: &str = "Feeder Setup_IndexReportStyle.css";

#[derive(Clone)]
pub struct Par {
    pub maquina: String,
    pub lado: char,
    cabecera: PathBuf,
    tabla: PathBuf,
}

#[derive(Default)]
pub struct Seleccion {
    pub pares: Vec<Par>,
    pub avisos: Vec<String>,
}

pub fn archivos_job(carpeta: &Path) -> Result<Vec<PathBuf>, String> {
    fs::read_dir(carpeta)
        .and_then(|entradas| {
            entradas
                .map(|entrada| entrada.map(|entrada| entrada.path()))
                .collect()
        })
        .map_err(|error| format!("No se pudo leer la carpeta del job: {error}"))
}

pub fn agrupar(archivos: Vec<PathBuf>) -> Seleccion {
    let mut resultado = Seleccion::default();
    let mut grupos = BTreeMap::<(PathBuf, String, char), [Vec<PathBuf>; 2]>::new();
    for ruta in archivos {
        let Some(nombre) = ruta.file_name().and_then(|nombre| nombre.to_str()) else {
            continue;
        };
        let Some((maquina, sufijo)) = nombre.rsplit_once("_FeederReport") else {
            continue;
        };
        let (indice, lado) = match sufijo {
            "Head_T.xml" => (0, 'T'),
            "Head_B.xml" => (0, 'B'),
            "Unit_T.xml" => (1, 'T'),
            "Unit_B.xml" => (1, 'B'),
            _ => continue,
        };
        if !ruta.is_file() {
            resultado
                .avisos
                .push(format!("Archivo no disponible: {}", ruta.display()));
            continue;
        }
        let carpeta = ruta.parent().unwrap_or_else(|| Path::new("."));
        let grupo = grupos
            .entry((carpeta.to_path_buf(), maquina.to_owned(), lado))
            .or_default();
        if !grupo[indice].contains(&ruta) {
            grupo[indice].push(ruta);
        }
    }
    for ((carpeta, maquina, lado), [mut cabeceras, mut tablas]) in grupos {
        if cabeceras.len() == 1 && tablas.len() == 1 {
            resultado.pares.push(Par {
                maquina,
                lado,
                cabecera: cabeceras.remove(0),
                tabla: tablas.remove(0),
            });
        } else {
            resultado.avisos.push(format!(
                "{maquina} {lado} · {} · {} cabecera(s), {} tabla(s)",
                carpeta.display(),
                cabeceras.len(),
                tablas.len(),
            ));
        }
    }
    if resultado.pares.is_empty() && resultado.avisos.is_empty() {
        resultado
            .avisos
            .push("No se encontraron archivos FeederReport de FLEXA.".into());
    }
    resultado
}

pub struct Generador {
    definiciones: PathBuf,
    salida: PathBuf,
    navegador: PathBuf,
    temporal: tempfile::TempDir,
    generados: HashSet<PathBuf>,
}

impl Generador {
    pub fn nuevo(definiciones: PathBuf, salida: PathBuf) -> Result<Self, String> {
        for archivo in [XSL_CABECERA, XSL_TABLA, CSS] {
            if !definiciones.join(archivo).is_file() {
                return Err(format!("Falta {archivo} en la carpeta de plantillas Fuji."));
            }
        }
        let navegador = navegador()?;
        let temporal = tempfile::tempdir()
            .map_err(|error| format!("No se pudo crear la carpeta temporal: {error}"))?;
        fs::write(
            temporal.path().join("logo.png"),
            include_bytes!("../../assets/logo.png"),
        )
        .map_err(|error| format!("No se pudo preparar el logo: {error}"))?;
        Ok(Self {
            definiciones,
            salida,
            navegador,
            temporal,
            generados: HashSet::new(),
        })
    }

    pub fn generar(&mut self, par: &Par, reemplazar: bool) -> Result<PathBuf, String> {
        let (html, carpeta, nombre) = self.producir_html(par)?;
        let salida = self.salida.join(carpeta);
        fs::create_dir_all(&salida)
            .map_err(|error| format!("No se pudo crear '{}': {error}", salida.display()))?;
        let pdf = salida.join(format!("{nombre}.pdf"));
        if self.generados.contains(&pdf) {
            return Err(format!("Otro par del lote ya generó {}.", pdf.display()));
        }
        if pdf.exists() && !reemplazar {
            return Err(format!(
                "Ya existe {}. Autoriza el reemplazo para volver a generarlo.",
                pdf.display()
            ));
        }

        // Crear HTML, perfil y PDF temporal en un directorio local por reporte evita
        // bloqueos de perfil, archivos abiertos por Rust y escritura directa en red o OneDrive.
        let trabajo = tempfile::Builder::new()
            .prefix("trabajo-")
            .tempdir_in(self.temporal.path())
            .map_err(|error| format!("No se pudo preparar la carpeta temporal: {error}"))?;
        let html_ruta = trabajo.path().join("reporte.html");
        fs::write(&html_ruta, html)
            .map_err(|error| format!("No se pudo guardar el HTML temporal: {error}"))?;
        let url = url_archivo(&html_ruta)?;
        let perfil = trabajo.path().join("perfil");
        let pdf_generado = trabajo.path().join("reporte.pdf");
        let resultado = comando(&self.navegador)
            .arg("--headless")
            .arg("--disable-gpu")
            .arg("--disable-background-networking")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--no-pdf-header-footer")
            .arg(parametro_ruta("--user-data-dir=", &perfil))
            .arg(parametro_ruta("--print-to-pdf=", &pdf_generado))
            .arg(url.as_str())
            .output()
            .map_err(|error| format!("No se pudo ejecutar el navegador: {error}"))?;
        let datos = validar_pdf(&self.navegador, &resultado, &pdf_generado)?;
        publicar_pdf(&salida, &pdf, &datos, reemplazar)?;
        self.generados.insert(pdf.clone());
        Ok(pdf)
    }

    fn producir_html(&self, par: &Par) -> Result<(String, String, String), String> {
        let cabecera = leer_xml(&par.cabecera)?;
        let doc = Document::parse(&cabecera)
            .map_err(|error| format!("Cabecera XML inválida: {error}"))?;
        if !doc.root_element().has_tag_name("FeederReportHeader") {
            return Err("La cabecera no contiene FeederReportHeader.".into());
        }
        let mut encabezados = doc
            .root_element()
            .children()
            .filter(|nodo| nodo.has_tag_name("Header"))
            .filter(|nodo| valor(*nodo, "McName") != Some("McName"));
        let encabezado = encabezados
            .next()
            .ok_or("La cabecera no contiene datos de la máquina.")?;
        if encabezados.next().is_some() {
            return Err("La cabecera contiene más de un bloque de datos.".into());
        }
        let maquina = requerido(encabezado, "McName")?;
        let lado = requerido(encabezado, "BoardSide")?;
        if maquina != par.maquina || !lado.starts_with(par.lado) {
            return Err(
                "La máquina o el lado de la cabecera no coincide con el nombre del par.".into(),
            );
        }
        let receta = requerido(encabezado, "prgName")?
            .split('_')
            .next()
            .unwrap_or("");
        let revision = requerido(encabezado, "JobRevision")?;
        let job = requerido(encabezado, "JobName")?;
        let nombre = format!("{receta}_{revision}_{maquina}_{}", par.lado);
        validar_nombre(receta)?;
        validar_nombre(&nombre)?;

        let tabla = leer_xml(&par.tabla)?;
        let doc =
            Document::parse(&tabla).map_err(|error| format!("Tabla XML inválida: {error}"))?;
        if !doc.root_element().has_tag_name("FeederReportUnit") {
            return Err("La tabla no contiene FeederReportUnit.".into());
        }
        let codigo_fuji = format!("*{job}%O{revision}%O{maquina}%O{}*", par.lado);
        let codigo = format!("{job}_{revision}_{maquina}_{}", par.lado);
        let barras = codigo_128(&codigo)?;
        let cabecera = transformar(&par.cabecera, &self.definiciones.join(XSL_CABECERA))?;
        let (antes, despues) = cuerpo(&cabecera)?
            .split_once(&escapar(&codigo_fuji))
            .ok_or("El XSL de cabecera no produjo el código de barras esperado.")?;
        let tabla = transformar(&par.tabla, &self.definiciones.join(XSL_TABLA))?;
        let base = Url::from_directory_path(
            par.cabecera
                .parent()
                .ok_or("No se encontró la carpeta del job.")?,
        )
        .map_err(|_| "No se pudo representar la carpeta del job como URL.")?;
        let css = fs::read(self.definiciones.join(CSS))
            .map_err(|error| format!("No se pudo leer el CSS de Fuji: {error}"))?;
        let css = String::from_utf8_lossy(&css);
        let logo = url_archivo(&self.temporal.path().join("logo.png"))?;
        let tabla = cuerpo(&tabla)?;
        // El HTML original de Fuji usa modo de compatibilidad. Sus selectores
        // .UNIT y .HEAD deben coincidir con las clases unit y head del XSL.
        // Incluir la hoja aquí evita que el navegador bloquee su carga local.
        let html = format!(
            r#"<html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src file: data:; style-src file: 'unsafe-inline'; font-src file:; base-uri file:">
<base href="{base}"><style>
{css}
html {{ print-color-adjust: exact; -webkit-print-color-adjust: exact; }}
</style>
<title>Feeder Setup Report</title></head>
<body><img class="logo" src="{logo}" width="70" alt="Navico Group">
<h1>Feeder Setup Report</h1><blockquote>
<hr><div id="Target1">{antes}{barras}{despues}</div>
<hr><div id="Target2">{tabla}</div><hr>
</blockquote></body></html>"#
        );
        Ok((html, receta.into(), nombre))
    }
}

fn leer_xml(ruta: &Path) -> Result<String, String> {
    fs::read_to_string(ruta)
        .map_err(|error| format!("No se pudo leer '{}': {error}", ruta.display()))
}

fn valor<'a>(nodo: Node<'a, '_>, campo: &str) -> Option<&'a str> {
    nodo.children()
        .find(|hijo| hijo.has_tag_name(campo))
        .and_then(|hijo| hijo.text())
        .map(str::trim)
        .filter(|texto| !texto.is_empty())
}

fn requerido<'a>(nodo: Node<'a, '_>, campo: &str) -> Result<&'a str, String> {
    valor(nodo, campo).ok_or_else(|| format!("Falta el campo {campo} en la cabecera del feeder."))
}

fn validar_nombre(nombre: &str) -> Result<(), String> {
    if nombre.is_empty()
        || nombre.ends_with(['.', ' '])
        || nombre
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
    {
        return Err(
            "La receta, revisión o máquina contiene caracteres inválidos para el nombre del PDF."
                .into(),
        );
    }
    Ok(())
}

fn escapar(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn codigo_128(codigo: &str) -> Result<String, String> {
    if !codigo.bytes().all(|byte| (32..=126).contains(&byte)) {
        return Err(
            "El identificador contiene caracteres incompatibles con el Code 128 del reporte."
                .into(),
        );
    }
    let datos = Code128::new(format!("\u{0181}{codigo}"))
        .map_err(|error| format!("No se pudo generar el código de barras: {error:?}"))?
        .encode();
    let ancho = datos.len() + 20;
    let mut svg = format!(
        r#"<svg aria-label="{}" width="300" height="25" viewBox="0 0 {ancho} 25" preserveAspectRatio="none" shape-rendering="crispEdges"><rect width="{ancho}" height="25" fill="white"/>"#,
        escapar(codigo).replace('"', "&quot;")
    );
    for (i, _) in datos.iter().enumerate().filter(|(_, barra)| **barra == 1) {
        let _ = write!(svg, r#"<rect x="{}" width="1" height="25"/>"#, i + 10);
    }
    svg.push_str("</svg>");
    Ok(svg)
}

fn cuerpo(html: &str) -> Result<&str, String> {
    html.split_once("<body")
        .and_then(|(_, cuerpo)| cuerpo.split_once('>'))
        .and_then(|(_, cuerpo)| cuerpo.rsplit_once("</body>"))
        .map(|(cuerpo, _)| cuerpo)
        .ok_or_else(|| "La plantilla XSL no produjo un cuerpo de reporte válido.".into())
}

fn url_archivo(ruta: &Path) -> Result<Url, String> {
    Url::from_file_path(ruta).map_err(|_| {
        format!(
            "No se pudo representar '{}' como URL local.",
            ruta.display()
        )
    })
}

fn validar_pdf(navegador: &Path, resultado: &Output, pdf_ruta: &Path) -> Result<Vec<u8>, String> {
    let datos = fs::read(pdf_ruta);
    if resultado.status.success() {
        match datos {
            Ok(bytes) if bytes.starts_with(b"%PDF-") => return Ok(bytes),
            datos => return Err(error_navegador(navegador, resultado, &datos)),
        }
    }
    Err(error_navegador(navegador, resultado, &datos))
}

fn error_navegador(
    navegador: &Path,
    resultado: &Output,
    datos: &std::io::Result<Vec<u8>>,
) -> String {
    let nombre = navegador.file_name().map_or_else(
        || navegador.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut detalles = vec![format!("navegador: {nombre}")];
    if !resultado.status.success() {
        detalles.push(format!("estado: {}", resultado.status));
    }
    match datos {
        Ok(bytes) if bytes.is_empty() => detalles.push("archivo temporal vacío".into()),
        Ok(bytes) if !bytes.starts_with(b"%PDF-") => {
            detalles.push(format!("encabezado PDF inválido ({} bytes)", bytes.len()))
        }
        Ok(_) => {}
        Err(error) => detalles.push(format!("no se pudo leer el PDF temporal: {error}")),
    }
    let stderr = String::from_utf8_lossy(&resultado.stderr);
    let stderr = stderr.trim();
    if !stderr.is_empty() {
        detalles.push(format!("stderr: {stderr}"));
    } else {
        let stdout = String::from_utf8_lossy(&resultado.stdout);
        let stdout = stdout.trim();
        if !stdout.is_empty() {
            detalles.push(format!("stdout: {stdout}"));
        }
    }
    format!("El navegador no generó el PDF ({})", detalles.join(" · "))
}

fn publicar_pdf(salida: &Path, pdf: &Path, datos: &[u8], reemplazar: bool) -> Result<(), String> {
    let mut pdf_temporal = tempfile::Builder::new()
        .suffix(".pdf")
        .tempfile_in(salida)
        .map_err(|error| {
            format!(
                "No se pudo preparar el PDF en '{}': {error}",
                salida.display()
            )
        })?;
    pdf_temporal
        .write_all(datos)
        .map_err(|error| format!("No se pudo escribir '{}': {error}", pdf.display()))?;
    let guardado = if reemplazar {
        pdf_temporal.persist(pdf)
    } else {
        pdf_temporal.persist_noclobber(pdf)
    };
    guardado.map_err(|error| format!("No se pudo guardar '{}': {}", pdf.display(), error.error))?;
    Ok(())
}

fn parametro_ruta(prefijo: &str, ruta: &Path) -> OsString {
    let mut valor = OsString::from(prefijo);
    valor.push(ruta);
    valor
}

pub(super) fn comando(programa: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut comando = Command::new(programa);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        comando.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    comando
}

fn transformar(xml: &Path, xsl: &Path) -> Result<String, String> {
    #[cfg(windows)]
    let salida = comando("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
            $ErrorActionPreference = 'Stop';
            [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false);
            $transform = [System.Xml.Xsl.XslCompiledTransform]::new();
            $transform.Load($env:RUSTCOMP_XSL);
            $transform.Transform($env:RUSTCOMP_XML, $null, [Console]::Out);
        "#,
        ])
        .env("RUSTCOMP_XSL", xsl)
        .env("RUSTCOMP_XML", xml)
        .output();
    #[cfg(not(windows))]
    let salida = comando("xsltproc")
        .args(["--nonet", "--nowrite"])
        .arg(xsl)
        .arg(xml)
        .output();

    let salida =
        salida.map_err(|error| format!("No se pudo iniciar el transformador XSL: {error}"))?;
    if !salida.status.success() {
        return Err(format!(
            "Error al aplicar '{}': {}",
            xsl.display(),
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    String::from_utf8(salida.stdout)
        .map_err(|error| format!("La transformación no produjo HTML UTF-8: {error}"))
}

fn navegador() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        for variable in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            if let Some(raiz) = std::env::var_os(variable) {
                for partes in [
                    ["Microsoft", "Edge", "Application", "msedge.exe"],
                    ["Google", "Chrome", "Application", "chrome.exe"],
                ] {
                    let mut candidato = PathBuf::from(&raiz);
                    candidato.extend(partes);
                    if candidato.is_file() {
                        return Ok(candidato);
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    if let Some(path) = std::env::var_os("PATH") {
        for carpeta in std::env::split_paths(&path) {
            for nombre in [
                "google-chrome",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
            ] {
                let candidato = carpeta.join(nombre);
                if candidato.is_file() {
                    return Ok(candidato);
                }
            }
        }
    }
    Err("No se encontró Edge, Chrome o Chromium para exportar el PDF.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrupa_por_maquina_y_lado_sin_depender_del_orden() {
        let dir = tempfile::tempdir().unwrap();
        let rutas = [
            "CP1_FeederReportUnit_T.xml",
            "CP2_FeederReportHead_T.xml",
            "CP1_FeederReportHead_B.xml",
            "CP1_FeederReportHead_T.xml",
            "CP1_FeederReportUnit_B.xml",
            "CP1_PartReportHead_B.xml",
        ]
        .map(|nombre| {
            let ruta = dir.path().join(nombre);
            fs::write(&ruta, "").unwrap();
            ruta
        });
        let seleccion = agrupar(rutas.into_iter().rev().collect());
        assert_eq!(seleccion.pares.len(), 2);
        assert_eq!(seleccion.avisos.len(), 1);
        assert!(seleccion.avisos[0].contains("CP2 T"));
        for par in seleccion.pares {
            assert_eq!(par.maquina, "CP1");
            assert!(
                par.cabecera
                    .ends_with(format!("CP1_FeederReportHead_{}.xml", par.lado))
            );
            assert!(
                par.tabla
                    .ends_with(format!("CP1_FeederReportUnit_{}.xml", par.lado))
            );
        }
    }

    #[test]
    fn valida_pdf_y_reporta_diagnostico_cuando_falla() {
        let estado = |exito: bool| {
            #[cfg(windows)]
            let mut cmd = {
                let mut cmd = Command::new("cmd");
                cmd.args(["/C", if exito { "exit 0" } else { "exit 1" }]);
                cmd
            };
            #[cfg(not(windows))]
            let mut cmd = Command::new(if exito { "true" } else { "false" });
            cmd.status().unwrap()
        };

        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("reporte.pdf");
        let navegador = Path::new("msedge.exe");
        let salida_ok = Output {
            status: estado(true),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };

        let err_faltante = validar_pdf(navegador, &salida_ok, &pdf).unwrap_err();
        assert!(err_faltante.contains("msedge.exe"));
        assert!(err_faltante.contains("no se pudo leer el PDF temporal"));

        fs::write(&pdf, b"").unwrap();
        let err_vacio = validar_pdf(navegador, &salida_ok, &pdf).unwrap_err();
        assert!(err_vacio.contains("archivo temporal vacío"));

        fs::write(&pdf, b"no-es-pdf").unwrap();
        let err_invalido = validar_pdf(navegador, &salida_ok, &pdf).unwrap_err();
        assert!(err_invalido.contains("encabezado PDF inválido (9 bytes)"));

        let salida_error = Output {
            status: estado(false),
            stdout: b"detalle stdout".to_vec(),
            stderr: Vec::new(),
        };
        let err_estado = validar_pdf(navegador, &salida_error, &pdf).unwrap_err();
        assert!(err_estado.contains("estado:"));
        assert!(err_estado.contains("stdout: detalle stdout"));

        fs::write(&pdf, b"%PDF-1.7\ncontenido").unwrap();
        let bytes = validar_pdf(navegador, &salida_ok, &pdf).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn publica_pdf_respetando_reemplazo() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("salida.pdf");
        publicar_pdf(dir.path(), &pdf, b"%PDF-1.7-uno", false).unwrap();
        assert_eq!(fs::read(&pdf).unwrap(), b"%PDF-1.7-uno");

        assert!(publicar_pdf(dir.path(), &pdf, b"%PDF-1.7-dos", false).is_err());
        assert_eq!(fs::read(&pdf).unwrap(), b"%PDF-1.7-uno");

        publicar_pdf(dir.path(), &pdf, b"%PDF-1.7-dos", true).unwrap();
        assert_eq!(fs::read(&pdf).unwrap(), b"%PDF-1.7-dos");
    }

    #[test]
    #[ignore = "Requiere la muestra local de Fuji, sus plantillas y un navegador"]
    fn genera_ocho_pdf_fuji_de_job0117() {
        let recursos = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../core/base_python/comparador/ui/resources/devices_flexa");
        let recursos = recursos.canonicalize().unwrap();
        let seleccion = agrupar(archivos_job(&recursos.join("job0117")).unwrap());
        assert_eq!(seleccion.pares.len(), 8);
        assert!(seleccion.avisos.is_empty());
        let salida = tempfile::tempdir().unwrap();
        let destino = std::env::var_os("RUSTCOMP_PDF_PRUEBA")
            .map_or_else(|| salida.path().to_path_buf(), PathBuf::from);
        let mut generador = Generador::nuevo(recursos.join("Definition"), destino).unwrap();
        for par in &seleccion.pares {
            let (html, _, _) = generador.producir_html(par).unwrap();
            assert!(html.contains("Feeder setup"));
            assert!(html.contains("aria-label="));
            assert!(html.contains("Job properties"));
            assert!(html.contains("<style>"));
            assert!(html.contains("TD.UNIT"));
            assert!(!html.to_ascii_lowercase().contains("<!doctype"));
            let pdf = generador.generar(par, false).unwrap();
            assert!(fs::metadata(pdf).unwrap().len() > 1_000);
        }
    }
}
