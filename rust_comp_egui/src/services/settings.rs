use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use eframe::egui::ThemePreference;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(remote = "ThemePreference")]
enum TemaJson {
    #[serde(rename = "sistema")]
    System,
    #[serde(rename = "claro")]
    Light,
    #[serde(rename = "oscuro")]
    Dark,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Configuracion {
    #[serde(rename = "carpeta_resultados")]
    carpeta_base: Option<PathBuf>,
    pub abrir_csv: bool,
    carpeta_pdf: Option<PathBuf>,
    plantillas_fuji: Option<PathBuf>,
    impresora_predeterminada: Option<String>,
    #[serde(with = "TemaJson")]
    pub tema: ThemePreference,
    #[serde(skip)]
    pub aviso: Option<String>,
}

impl Default for Configuracion {
    fn default() -> Self {
        Self {
            carpeta_base: None,
            abrir_csv: true,
            carpeta_pdf: None,
            plantillas_fuji: None,
            impresora_predeterminada: None,
            tema: ThemePreference::System,
            aviso: None,
        }
    }
}

impl Configuracion {
    pub fn cargar() -> Self {
        carpeta_datos().map_or_else(Self::default, |carpeta| Self::cargar_desde(&carpeta))
    }

    fn cargar_desde(carpeta: &Path) -> Self {
        match fs::read(carpeta.join("config.json")) {
            Ok(datos) => match serde_json::from_slice::<Self>(&datos) {
                Ok(mut configuracion) => {
                    if configuracion
                        .carpeta_base
                        .as_ref()
                        .is_some_and(|ruta| !ruta.is_absolute())
                    {
                        configuracion.carpeta_base = None;
                        configuracion.aviso =
                            Some("La carpeta de resultados debe ser una ruta absoluta.".into());
                    }
                    configuracion
                }
                Err(error) => Self {
                    aviso: Some(format!("No se pudo interpretar config.json: {error}")),
                    ..Self::default()
                },
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::migrar(carpeta),
            Err(error) => Self {
                aviso: Some(format!("No se pudo leer config.json: {error}")),
                ..Self::default()
            },
        }
    }

    fn migrar(carpeta: &Path) -> Self {
        let mut configuracion = Self::default();
        let mut encontrados = false;
        for archivo in ["carpeta-resultados.txt", "abrir-csv.txt", "tema.txt"] {
            let valor = match fs::read_to_string(carpeta.join(archivo)) {
                Ok(valor) => valor,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    configuracion.aviso = Some(format!("No se pudo importar {archivo}: {error}"));
                    continue;
                }
            };
            let valido = match archivo {
                "carpeta-resultados.txt" if Path::new(&valor).is_absolute() => {
                    configuracion.carpeta_base = Some(valor.into());
                    true
                }
                "abrir-csv.txt" => valor
                    .trim()
                    .parse()
                    .map(|abrir| configuracion.abrir_csv = abrir)
                    .is_ok(),
                "tema.txt" => match valor.trim() {
                    "sistema" => true,
                    "claro" => {
                        configuracion.tema = ThemePreference::Light;
                        true
                    }
                    "oscuro" => {
                        configuracion.tema = ThemePreference::Dark;
                        true
                    }
                    _ => false,
                },
                _ => false,
            };
            if valido {
                encontrados = true;
            } else {
                configuracion.aviso = Some(format!("La preferencia de {archivo} no es válida."));
            }
        }
        if encontrados && let Err(error) = configuracion.guardar_en(carpeta) {
            configuracion.aviso = Some(error);
        }
        configuracion
    }

    pub fn carpeta_resultados(&self) -> Option<PathBuf> {
        self.carpeta_base
            .clone()
            .or_else(|| carpeta_datos().map(|ruta| ruta.join("Resultados")))
    }

    pub fn guardar_carpeta(&mut self, carpeta: PathBuf) -> Result<(), String> {
        if !carpeta.is_absolute() || !carpeta.is_dir() {
            return Err("Selecciona una carpeta existente.".into());
        }
        self.actualizar(|configuracion| configuracion.carpeta_base = Some(carpeta))
    }

    pub fn carpeta_pdf(&self) -> Option<PathBuf> {
        self.carpeta_pdf
            .clone()
            .or_else(|| carpeta_datos().map(|ruta| ruta.join("Reportes PDF")))
    }

    pub fn plantillas_fuji(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        return self.plantillas_fuji.clone().or_else(|| {
            let ruta = PathBuf::from(r"C:\FujiFlexa\Client\Report\Definition");
            ruta.is_dir().then_some(ruta)
        });
        #[cfg(not(windows))]
        self.plantillas_fuji.clone()
    }

    pub fn guardar_carpeta_pdf(&mut self, carpeta: PathBuf) -> Result<(), String> {
        if !carpeta.is_absolute() || !carpeta.is_dir() {
            return Err("Selecciona una carpeta existente.".into());
        }
        self.actualizar(|configuracion| configuracion.carpeta_pdf = Some(carpeta))
    }

    pub fn guardar_plantillas_fuji(&mut self, carpeta: PathBuf) -> Result<(), String> {
        use super::reports::{CSS, XSL_CABECERA, XSL_TABLA};
        if !carpeta.is_absolute()
            || ![CSS, XSL_CABECERA, XSL_TABLA]
                .iter()
                .all(|archivo| carpeta.join(archivo).is_file())
        {
            return Err("Selecciona la carpeta Definition de Fuji que contiene los dos XSL de Feeder Setup y su CSS.".into());
        }
        self.actualizar(|configuracion| configuracion.plantillas_fuji = Some(carpeta))
    }

    pub fn impresora_predeterminada(&self) -> Option<&str> {
        self.impresora_predeterminada.as_deref()
    }

    pub fn guardar_impresora_predeterminada(
        &mut self,
        impresora: Option<String>,
    ) -> Result<(), String> {
        let impresora = impresora
            .map(|nombre| nombre.trim().to_owned())
            .filter(|nombre| !nombre.is_empty());
        self.actualizar(|configuracion| configuracion.impresora_predeterminada = impresora)
    }

    pub fn guardar_apertura_csv(&mut self, abrir: bool) -> Result<(), String> {
        self.actualizar(|configuracion| configuracion.abrir_csv = abrir)
    }

    pub fn guardar_tema(&mut self, tema: ThemePreference) -> Result<(), String> {
        self.actualizar(|configuracion| configuracion.tema = tema)
    }

    fn actualizar(&mut self, cambio: impl FnOnce(&mut Self)) -> Result<(), String> {
        let carpeta = carpeta_datos().ok_or("No se encontró la carpeta de datos de RustComp.")?;
        let mut configuracion = self.clone();
        cambio(&mut configuracion);
        configuracion.guardar_en(&carpeta)?;
        configuracion.aviso = None;
        *self = configuracion;
        Ok(())
    }

    fn guardar_en(&self, carpeta: &Path) -> Result<(), String> {
        let guardar = || -> std::io::Result<()> {
            fs::create_dir_all(carpeta)?;
            let mut temporal = tempfile::NamedTempFile::new_in(carpeta)?;
            serde_json::to_writer_pretty(&mut temporal, self)?;
            temporal.write_all(b"\n")?;
            temporal
                .persist(carpeta.join("config.json"))
                .map_err(|error| error.error)?;
            Ok(())
        };
        guardar().map_err(|error| format!("No se pudo guardar config.json: {error}"))
    }
}

pub(super) fn carpeta_datos() -> Option<PathBuf> {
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

    raiz.map(|ruta| ruta.join("RustComp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migra_los_tres_ajustes_y_prefiere_el_json_en_el_siguiente_inicio() {
        let temporal = tempfile::tempdir().unwrap();
        let carpeta = temporal.path();
        fs::write(
            carpeta.join("carpeta-resultados.txt"),
            carpeta.to_str().unwrap(),
        )
        .unwrap();
        fs::write(carpeta.join("abrir-csv.txt"), "false").unwrap();
        fs::write(carpeta.join("tema.txt"), "oscuro").unwrap();

        let mut configuracion = Configuracion::cargar_desde(carpeta);
        assert_eq!(configuracion.tema, ThemePreference::Dark);
        assert!(carpeta.join("config.json").is_file());
        configuracion.tema = ThemePreference::Light;
        configuracion.guardar_en(carpeta).unwrap();

        let recuperada = Configuracion::cargar_desde(carpeta);
        assert_eq!(recuperada.tema, ThemePreference::Light);
        assert_eq!(recuperada.carpeta_resultados().as_deref(), Some(carpeta));
        assert!(!recuperada.abrir_csv);
        assert_eq!(recuperada.impresora_predeterminada(), None);
        configuracion.impresora_predeterminada = Some("HP LaserJet".into());
        configuracion.guardar_en(carpeta).unwrap();
        let recuperada = Configuracion::cargar_desde(carpeta);
        assert_eq!(recuperada.impresora_predeterminada(), Some("HP LaserJet"));
    }
}
