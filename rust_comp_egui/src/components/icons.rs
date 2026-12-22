use eframe::egui::{self, Color32, TextureHandle};
use resvg::{tiny_skia, usvg};

pub struct Iconos {
    pub cargar: TextureHandle,
    pub hoja: TextureHandle,
    pub intercambiar: TextureHandle,
    pub eliminar: TextureHandle,
    pub luna: TextureHandle,
    pub sol: TextureHandle,
    pub subir: TextureHandle,
    pub bajar: TextureHandle,
    pub cerrar: TextureHandle,
}

impl Iconos {
    pub fn cargar(ctx: &egui::Context) -> Self {
        Self {
            cargar: textura(
                ctx,
                "Cargar",
                include_bytes!("../../assets/icons/upload.svg"),
            ),
            hoja: textura(ctx, "Excel", include_bytes!("../../assets/icons/sheet.svg")),
            intercambiar: textura(
                ctx,
                "Intercambiar",
                include_bytes!("../../assets/icons/swap.svg"),
            ),
            eliminar: textura(
                ctx,
                "Eliminar",
                include_bytes!("../../assets/icons/trash.svg"),
            ),
            luna: textura(
                ctx,
                "Tema oscuro",
                include_bytes!("../../assets/icons/moon.svg"),
            ),
            sol: textura(
                ctx,
                "Tema claro",
                include_bytes!("../../assets/icons/sun.svg"),
            ),
            subir: textura(
                ctx,
                "Subir",
                include_bytes!("../../assets/icons/arrow-up.svg"),
            ),
            bajar: textura(
                ctx,
                "Bajar",
                include_bytes!("../../assets/icons/arrow-down.svg"),
            ),
            cerrar: textura(
                ctx,
                "Quitar",
                include_bytes!("../../assets/icons/close.svg"),
            ),
        }
    }
}

fn textura(ctx: &egui::Context, nombre: &str, svg: &[u8]) -> TextureHandle {
    const LADO: u32 = 96;
    let arbol = usvg::Tree::from_data(svg, &usvg::Options::default())
        .expect("El SVG empaquetado debe ser válido");
    let mut pixmap = tiny_skia::Pixmap::new(LADO, LADO).expect("Tamaño de icono válido");
    let escala = tiny_skia::Transform::from_scale(
        LADO as f32 / arbol.size().width(),
        LADO as f32 / arbol.size().height(),
    );
    resvg::render(&arbol, escala, &mut pixmap.as_mut());
    let pixeles = pixmap
        .pixels()
        .iter()
        .map(|pixel| Color32::from_white_alpha(pixel.alpha()))
        .collect();
    let imagen = egui::ColorImage::new([LADO as usize; 2], pixeles);
    ctx.load_texture(nombre, imagen, egui::TextureOptions::LINEAR)
}

pub fn imagen(textura: &TextureHandle, lado: f32, color: Color32) -> egui::Image<'static> {
    egui::Image::new((textura.id(), egui::Vec2::splat(lado))).tint(color)
}
