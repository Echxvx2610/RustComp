#[derive(Default)]
pub struct AppState {
    pub tema_manual: bool,
    pub tema_portal: Option<eframe::egui::Theme>,
    pub tab: Tab,
    pub acerca_de_abierto: bool,
    pub actividad: crate::services::activity::Actividad,
    pub comparaciones: [ComparisonState; 3],
}

impl AppState {
    pub fn seguir_tema_del_sistema(&mut self, ctx: &eframe::egui::Context) {
        use eframe::egui::ThemePreference;
        self.tema_manual = false;
        ctx.set_theme(self.tema_portal.map_or(ThemePreference::System, Into::into));
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Flexa,
    Nexim,
    Bom,
}

impl Tab {
    pub const TODOS: [Self; 3] = [Self::Flexa, Self::Nexim, Self::Bom];

    pub fn indice(self) -> usize {
        match self {
            Self::Flexa => 0,
            Self::Nexim => 1,
            Self::Bom => 2,
        }
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Self::Flexa => "FLEXA",
            Self::Nexim => "NEXIM",
            Self::Bom => "BOM",
        }
    }

    pub fn descripcion(self) -> &'static str {
        match self {
            Self::Flexa => "Compara el BOM de Syteline con un placement FLEXA.",
            Self::Nexim => "Compara el BOM de Syteline con un placement NEXIM.",
            Self::Bom => {
                "Compara el BOM anterior con el reciente para identificar cambios de operación, parte o referencia."
            }
        }
    }

    pub fn archivos(self) -> [&'static str; 2] {
        match self {
            Self::Flexa => ["Archivo BOM", "Placement FLEXA"],
            Self::Nexim => ["Archivo BOM", "Placement NEXIM"],
            Self::Bom => ["BOM anterior", "BOM reciente"],
        }
    }
}

#[derive(Default)]
pub struct ComparisonState {
    pub archivos: [Option<crate::services::file_import::Archivo>; 2],
    pub errores: Vec<String>,
}

impl ComparisonState {
    pub fn archivos_validos(&self, tab: Tab) -> bool {
        self.archivos.iter().enumerate().all(|(indice, archivo)| {
            archivo
                .as_ref()
                .is_some_and(|archivo| archivo.admite(tab, indice))
        })
    }
}
