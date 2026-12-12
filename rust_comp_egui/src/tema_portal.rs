use std::sync::mpsc::{self, Receiver};

use ashpd::desktop::settings::{ColorScheme, Settings};
use eframe::egui;
use futures_util::{StreamExt, pin_mut};

pub fn observar(ctx: egui::Context) -> Receiver<egui::Theme> {
    let (envio, recepcion) = mpsc::channel();
    std::thread::spawn(move || {
        pollster::block_on(async {
            let Ok(ajustes) = Settings::new().await else {
                return;
            };
            let publicar = |preferencia| {
                let tema = match preferencia {
                    ColorScheme::PreferDark => egui::Theme::Dark,
                    _ => egui::Theme::Light,
                };
                if envio.send(tema).is_err() {
                    return false;
                }
                ctx.request_repaint();
                true
            };

            let cambios = ajustes.receive_color_scheme_changed().await;
            if let Ok(preferencia) = ajustes.color_scheme().await {
                publicar(preferencia);
            }
            if let Ok(cambios) = cambios {
                pin_mut!(cambios);
                while let Some(preferencia) = cambios.next().await {
                    if !publicar(preferencia) {
                        break;
                    }
                }
            }
        });
    });
    recepcion
}
