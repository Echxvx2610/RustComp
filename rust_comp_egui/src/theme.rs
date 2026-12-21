use eframe::egui::{self, Color32, Margin, Stroke, Theme, Visuals};

pub const MARGEN: Margin = Margin::same(24);
pub const ANCHO_CONTENIDO: f32 = 960.0;

pub fn configurar(ctx: &egui::Context) {
    for tema in [Theme::Light, Theme::Dark] {
        configurar_tema(ctx, tema);
    }
    ctx.options_mut(|opciones| opciones.fallback_theme = Theme::Light);
}

fn configurar_tema(ctx: &egui::Context, tema: Theme) {
    let (mut visuales, fondo, superficie, borde, texto, acento) = match tema {
        Theme::Light => (
            Visuals::light(),
            Color32::from_rgb(244, 247, 249),
            Color32::WHITE,
            Color32::from_rgb(215, 224, 233),
            Color32::from_rgb(23, 35, 51),
            Color32::from_rgb(49, 93, 204),
        ),
        Theme::Dark => (
            Visuals::dark(),
            Color32::from_rgb(17, 22, 30),
            Color32::from_rgb(26, 34, 46),
            Color32::from_rgb(48, 62, 80),
            Color32::from_rgb(229, 237, 247),
            Color32::from_rgb(59, 106, 213),
        ),
    };
    visuales.panel_fill = fondo;
    visuales.window_fill = superficie;
    visuales.window_stroke = Stroke::new(1.0_f32, borde);
    visuales.widgets.noninteractive.fg_stroke.color = texto;
    visuales.selection.bg_fill = acento;
    visuales.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuales.widgets.inactive.bg_fill = superficie;
    visuales.widgets.inactive.weak_bg_fill = superficie;
    visuales.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, borde);
    ctx.style_mut_of(tema, |estilo| {
        estilo.visuals = visuales;
        estilo.spacing.item_spacing = egui::vec2(8.0, 6.0);
        estilo.spacing.button_padding = egui::vec2(9.0, 5.0);
        estilo
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        estilo
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    });
}

pub fn superficie(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(8)
        .inner_margin(16)
}

pub fn texto_secundario(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(148, 163, 184)
    } else {
        Color32::from_rgb(91, 108, 130)
    }
}

pub fn acento(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(143, 177, 255)
    } else {
        Color32::from_rgb(47, 85, 194)
    }
}

pub fn fondo_acento(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(33, 48, 76)
    } else {
        Color32::from_rgb(233, 239, 252)
    }
}

pub fn fondo_seleccion(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(43, 65, 102)
    } else {
        Color32::from_rgb(220, 231, 252)
    }
}

pub fn exito(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(89, 201, 157)
    } else {
        Color32::from_rgb(31, 117, 82)
    }
}
